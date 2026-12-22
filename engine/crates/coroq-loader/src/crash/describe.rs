// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write as _};
use std::ops::Range;

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD;
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_IMAGE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
    PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
    VirtualQuery,
};

use super::unwind::{diagnostic_bytes, diagnostic_read};

const EXECUTE: usize = 8;
const READABLE_CODE: u32 = PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
const CODE: u32 = PAGE_EXECUTE | READABLE_CODE;
const READABLE: u32 = PAGE_READONLY | PAGE_READWRITE | PAGE_WRITECOPY | READABLE_CODE;
const LONGEST_INSTRUCTION: usize = 15;
const LONGEST_TEXT: usize = 512;
const PATH_CHARS: usize = 260;
const MOST_TYPES: usize = 64;
const INTEGER_TYPES: [&str; 4] = [".H", ".I", ".J", ".K"];
const STD_EXCEPTION: &str = ".?AVexception@std@@";

pub(crate) struct Place(pub(crate) usize);

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(module) = module_of(self.0) else { return write!(f, "{:#x}", self.0) };
        let mut path = [0u16; PATH_CHARS];
        let len = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), PATH_CHARS as u32) } as usize;
        let path = &path[..len.min(PATH_CHARS)];
        let file = path.rsplit(|&unit| unit == u16::from(b'\\')).next().unwrap_or(path);
        for c in char::decode_utf16(file.iter().copied()) {
            f.write_char(c.unwrap_or(char::REPLACEMENT_CHARACTER))?;
        }
        write!(f, "+{:#x}", self.0 - module as usize)
    }
}

pub fn locate(address: usize) -> String {
    Place(address).to_string()
}

pub(crate) fn module_of(address: usize) -> Option<HMODULE> {
    let mut module: HMODULE = std::ptr::null_mut();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let found = unsafe { GetModuleHandleExW(flags, address as *const u16, &mut module) } != 0;
    found.then_some(module)
}

fn region_at(address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut region: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let written = unsafe { VirtualQuery(address as *const _, &mut region, size_of::<MEMORY_BASIC_INFORMATION>()) };
    (written != 0).then_some(region)
}

fn allows(region: &MEMORY_BASIC_INFORMATION, protections: u32) -> bool {
    region.State == MEM_COMMIT && region.Protect & PAGE_GUARD == 0 && region.Protect & protections != 0
}

pub(super) fn is_code(address: usize) -> bool {
    region_at(address).is_some_and(|region| allows(&region, CODE))
}

pub(super) fn readable_from(from: usize, high: usize) -> Range<usize> {
    let mut at = from;
    let mut skip = |readable: bool| {
        while at < high
            && let Some(region) = region_at(at).filter(|region| allows(region, READABLE) == readable)
        {
            at = region.BaseAddress as usize + region.RegionSize;
        }
        at.min(high)
    };
    skip(false)..skip(true)
}

pub(super) fn jumped_off_code(record: &EXCEPTION_RECORD) -> bool {
    executed(record).is_some_and(|address| !is_code(address))
}

pub(crate) fn jumped_to_data(record: &EXCEPTION_RECORD) -> bool {
    let data = |region: MEMORY_BASIC_INFORMATION| region.State == MEM_COMMIT && region.Protect & CODE == 0;
    executed(record).and_then(region_at).is_some_and(data)
}

fn executed(record: &EXCEPTION_RECORD) -> Option<usize> {
    let [kind, address, ..] = record.ExceptionInformation;
    let fault = record.ExceptionCode == EXCEPTION_ACCESS_VIOLATION && record.NumberParameters >= 2;
    (fault && kind == EXECUTE).then_some(address)
}

pub(crate) fn format_module_offset(address: usize) -> Option<String> {
    module_of(address).map(|_| locate(address))
}

pub(crate) struct Memory(pub(crate) usize);

impl fmt::Display for Memory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(region) = region_at(self.0) else { return f.write_str("outside the address space") };
        let state = match region.State {
            MEM_FREE => Some("nothing mapped there"),
            MEM_RESERVE => Some("reserved, never committed"),
            _ => (region.Protect & PAGE_GUARD != 0).then_some("a guard page"),
        };
        if let Some(words) = state {
            return f.write_str(words);
        }
        write_protection(f, region.Protect)?;
        if region.Type == MEM_IMAGE && module_of(self.0).is_some() {
            write!(f, ", in {}", Place(self.0))?;
        }
        Ok(())
    }
}

pub(crate) fn describe_memory(address: usize) -> String {
    Memory(address).to_string()
}

const PROTECTIONS: [&str; 8] = [
    "no access",
    "read-only",
    "read-write",
    "copy-on-write",
    "execute-only",
    "read-execute",
    "read-write-execute",
    "copy-on-write, executable",
];

fn write_protection(f: &mut fmt::Formatter<'_>, protect: u32) -> fmt::Result {
    let base = protect & 0xFF;
    match base.is_power_of_two() {
        true => f.write_str(PROTECTIONS[base.trailing_zeros() as usize]),
        false => write!(f, "protection {protect:#x}"),
    }
}

pub(crate) fn describe_throw(p: &[usize]) -> String {
    thrown(p).unwrap_or_default()
}

fn thrown(p: &[usize]) -> Option<String> {
    let (object, throw_info, module) = (p[1], p[2], p[3]);
    let word = |at: usize| diagnostic_bytes(at).map(u32::from_le_bytes);
    let at_rva = |field: usize| word(field).map(|rva| module.wrapping_add(rva as usize));
    let types = at_rva(throw_info.wrapping_add(12))?;
    let count = word(types)? as usize;
    let name_of = |i: usize| {
        let catchable = at_rva(types.wrapping_add(4 + 4 * i))?;
        let descriptor = at_rva(catchable.wrapping_add(4))?;
        Some(text_at(descriptor.wrapping_add(16)))
    };
    let names: Vec<String> = (0..count.min(MOST_TYPES)).map_while(name_of).collect();
    let first = names.first()?;
    let mut text = first.clone();
    if INTEGER_TYPES.contains(&first.as_str())
        && let Some(value) = word(object)
    {
        let _ = write!(text, " = {value:#010x}");
    } else if names.iter().any(|n| n == STD_EXCEPTION)
        && let Some(message) = diagnostic_bytes(object.wrapping_add(8)).map(usize::from_le_bytes)
        && message != 0
    {
        let _ = write!(text, ": {}", text_at(message));
    }
    Some(text)
}

fn text_at(at: usize) -> String {
    let bytes: Vec<u8> = (0..LONGEST_TEXT)
        .map_while(|i| diagnostic_bytes::<1>(at.wrapping_add(i)))
        .map(|[byte]| byte)
        .take_while(|&byte| byte != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub(crate) fn dump_instruction_bytes(at: usize) -> String {
    let page_left = 0x1000 - (at & 0xFFF);
    let mut bytes = [0u8; LONGEST_INSTRUCTION];
    let bytes = &mut bytes[..LONGEST_INSTRUCTION.min(page_left)];
    if !diagnostic_read(at, bytes) {
        return "unreadable".to_owned();
    }
    let mut text = String::with_capacity(3 * bytes.len());
    for (k, byte) in bytes.iter().enumerate() {
        let gap = if k == 0 { "" } else { " " };
        let _ = write!(text, "{gap}{byte:02x}");
    }
    text
}
