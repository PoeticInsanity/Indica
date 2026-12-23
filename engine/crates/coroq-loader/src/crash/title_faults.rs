// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{EXCEPTION_ACCESS_VIOLATION, EXCEPTION_INT_DIVIDE_BY_ZERO, HMODULE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_POINTERS};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_GUARD, PAGE_READWRITE, VirtualQuery,
};

use super::script_vm::{self, End};
use super::unwind::diagnostic_read;

const KNOWN_IMAGE: &str = "coroq-image-b99f876b74d4a77f.dll";
pub(super) const NULL_PAGE_END: usize = 0x1_0000;
const NOT_ALIGNED: (usize, usize) = (0, usize::MAX);
const PATH_CHARS: usize = 260;

static SCRIPT_FAULT_ENDS: AtomicBool = AtomicBool::new(false);
static ENTITY_FAULT_ENDS: AtomicBool = AtomicBool::new(false);

pub(super) struct ScriptVm {
    pub(super) body: std::ops::Range<usize>,
    pub(super) thread_slot: usize,
    pub(super) stack_slot: usize,
    pub(super) stack_field: usize,
    pub(super) state_field: usize,
    pub(super) running: u8,
    pub(super) returned: u8,
    pub(super) exit: usize,
    pub(super) return_slot: usize,
    pub(super) called_from: usize,
    pub(super) wrapper_slot: usize,
    pub(super) wrapper_return: usize,
    pub(super) code: &'static [(usize, &'static [u8])],
}

pub(super) const SCRIPT_VM: ScriptVm = ScriptVm {
    body: 0x3de256c..0x3de9bab,
    thread_slot: 0x58,
    stack_slot: 0x70,
    stack_field: 0x90,
    state_field: 0x10,
    running: 1,
    returned: 2,
    exit: 0x3de7d66,
    return_slot: 0x518,
    called_from: 0x3de2054,
    wrapper_slot: 0x588,
    wrapper_return: 0x5188f,
    code: &[
        (0x3de256c, &[0x80, 0x79, 0x10, 0x01]),
        (0x3de25d0, &[0x4c, 0x8d, 0xad, 0x90, 0x00, 0x00, 0x00]),
        (0x3de25e1, &[0x48, 0x89, 0x6c, 0x24, 0x58, 0x4c, 0x89, 0x6c, 0x24, 0x70]),
        (0x3de7d62, &[0xc6, 0x45, 0x10, 0x02, 0xc5, 0xf8, 0x77, 0xe8]),
        (0x3de9bab, &[0xcc]),
        (0x3de1f10, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x30]),
        (0x3de204f, &[0xe8, 0xec, 0x04, 0x00, 0x00]),
        (0x3de206b, &[0x80, 0x7e, 0x10, 0x02]),
        (0x51872, &[0x8a, 0x5e, 0x10, 0xc6, 0x46, 0x10, 0x01]),
        (0x51888, &[0x41, 0xff, 0x92, 0x88, 0x00, 0x00, 0x00, 0x88, 0x5e, 0x10]),
    ],
};

#[derive(Clone, Copy)]
pub(super) enum Holder {
    R14,
    Rax,
    Rcx,
}

pub(super) struct NullRead {
    pub(super) at: usize,
    pub(super) holder: Holder,
    pub(super) field: usize,
    pub(super) resume: usize,
    pub(super) answer: Option<u8>,
    pub(super) code: &'static [(usize, &'static [u8])],
    what: &'static str,
    then: &'static str,
    times: AtomicU64,
}

static NULL_READS: [NullRead; 6] = [
    NullRead {
        at: 0x4aad563,
        holder: Holder::R14,
        field: 0x8,
        resume: 0x4aad5e9,
        answer: None,
        code: &[
            (0x4aad3a0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x78]),
            (0x4aad519, &[0xe8, 0x62, 0x62, 0x40, 0x00, 0x49, 0x89, 0xc7, 0x49, 0x89, 0xc6]),
            (0x4aad563, &[0x49, 0x8b, 0x4e, 0x08]),
            (
                0x4aad5e9,
                &[
                    0x31, 0xed, 0x89, 0xe8, 0x48, 0x83, 0xc4, 0x78, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41,
                    0x5e, 0x41, 0x5f, 0xc3,
                ],
            ),
            (0x4ab3863, &[0xe8, 0x38, 0x9b, 0xff, 0xff, 0x84, 0xc0, 0x74, 0x15]),
        ],
        what: "entity test read the model of an entity whose model it does not know",
        then: "that entity counts as no match",
        times: AtomicU64::new(0),
    },
    NullRead {
        at: 0x56edab,
        holder: Holder::Rax,
        field: 0xe,
        resume: 0x56edae,
        answer: Some(0xff),
        code: &[
            (
                0x56eda1,
                &[
                    0x48, 0x89, 0xf9, 0x89, 0xf2, 0xe8, 0x75, 0xe4, 0x35, 0x02, 0x8a, 0x40, 0x0e, 0x0f, 0xb6, 0xc0, 0x48,
                    0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xc3,
                ],
            ),
            (0x55aec90, &[0x81, 0xf9, 0xff, 0x00, 0x00, 0x00, 0x74, 0x0f]),
            (0x55aeca7, &[0x31, 0xc0, 0xc3]),
        ],
        what: "search for the type of an entry read the last of its three tables, where that entry is not either",
        then: "it answers no type, as the title does elsewhere,",
        times: AtomicU64::new(0),
    },
    NullRead {
        at: 0x4bebb60,
        holder: Holder::Rax,
        field: 0x650,
        resume: 0x4bebbb1,
        answer: None,
        code: &[
            (0x4beba70, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x85, 0xc9]),
            (
                0x4bebb55,
                &[
                    0x8b, 0x8e, 0x9c, 0x00, 0x00, 0x00, 0xe8, 0x90, 0x55, 0x1b, 0x00, 0x48, 0x8b, 0x80, 0x50, 0x06, 0x00,
                    0x00,
                ],
            ),
            (0x4bebbb1, &[0x31, 0xff, 0x89, 0xf8, 0x48, 0x83, 0xc4, 0x28, 0x5b, 0x5d, 0x5f, 0x5e, 0xc3]),
        ],
        what: "search for a free character read the tasks of one that has none yet",
        then: "that character counts as not free",
        times: AtomicU64::new(0),
    },
    NullRead {
        at: 0x33ae9a0,
        holder: Holder::Rcx,
        field: 0x8,
        resume: 0x33ae9d9,
        answer: Some(0),
        code: &[
            (0x33ae304, &[0xe8, 0xe7, 0x05, 0x00, 0x00, 0x89, 0xc7]),
            (0x33ae8f0, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x70]),
            (0x33ae923, &[0x0f, 0xb7, 0x5e, 0x1e, 0x66, 0x85, 0xdb, 0x0f, 0x84, 0xa3, 0x00, 0x00, 0x00]),
            (0x33ae999, &[0x48, 0x8b, 0x0e, 0x48, 0xc1, 0xe0, 0x06, 0xc5, 0xfa, 0x10, 0x44, 0x01, 0x08]),
            (
                0x33ae9d3,
                &[
                    0x66, 0x85, 0xdb, 0x0f, 0x95, 0xc0, 0x48, 0x83, 0xc4, 0x70, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0x41, 0x5f,
                    0xc3,
                ],
            ),
        ],
        what: "search for the ground under a character read a list of contacts that is gone while its count is not",
        then: "it answers no ground, as with no contact,",
        times: AtomicU64::new(0),
    },
    NullRead {
        at: 0x33ae356,
        holder: Holder::Rcx,
        field: 0x8,
        resume: 0x33ae309,
        answer: Some(0),
        code: &[
            (0x33ae260, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x78]),
            (
                0x33ae2bb,
                &[
                    0x83, 0x7e, 0x20, 0x04, 0x8a, 0x84, 0x24, 0xe8, 0x00, 0x00, 0x00, 0x75, 0x0f, 0x66, 0x83, 0x7e, 0x1e,
                    0x00, 0x74, 0x08, 0x84, 0xc0, 0x74, 0x3a, 0x31, 0xc0, 0xeb, 0x78,
                ],
            ),
            (0x33ae304, &[0xe8, 0xe7, 0x05, 0x00, 0x00, 0x89, 0xc7, 0xeb, 0x7f]),
            (0x33ae34f, &[0x48, 0x8b, 0x0e, 0x48, 0xc1, 0xe0, 0x06, 0xc5, 0xfa, 0x10, 0x44, 0x01, 0x08]),
            (
                0x33ae38c,
                &[
                    0x8b, 0x4e, 0x18, 0xe8, 0x9c, 0x2d, 0xac, 0x01, 0x66, 0xc7, 0x46, 0x1e, 0x00, 0x00, 0xc7, 0x46, 0x20,
                    0x00, 0x00, 0x00, 0x00,
                ],
            ),
        ],
        what: "answer about the ground under a character read a list of contacts that is gone while its count is not",
        then: "it answers no ground, as with no contact,",
        times: AtomicU64::new(0),
    },
    NullRead {
        at: 0x33adb05,
        holder: Holder::Rax,
        field: 0x30,
        resume: 0x33adee9,
        answer: None,
        code: &[
            (
                0x33ad9b0,
                &[
                    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x38, 0x01,
                    0x00, 0x00,
                ],
            ),
            (0x33ada3f, &[0x66, 0x83, 0x7e, 0x1e, 0x00, 0x0f, 0x84, 0x9f, 0x04, 0x00, 0x00]),
            (
                0x33adaf5,
                &[
                    0x48, 0x8b, 0x06, 0xc4, 0xc1, 0x78, 0x28, 0x06, 0x80, 0xbc, 0x24, 0xa8, 0x01, 0x00, 0x00, 0x00, 0xc5,
                    0xf8, 0x59, 0x44, 0x38, 0x10,
                ],
            ),
            (0x33adee9, &[0x31, 0xed, 0xc5, 0xf8, 0x28, 0xb4, 0x24, 0x90, 0x00, 0x00, 0x00]),
            (
                0x33adf45,
                &[
                    0x89, 0xe8, 0x48, 0x81, 0xc4, 0x38, 0x01, 0x00, 0x00, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d,
                    0x41, 0x5e, 0x41, 0x5f, 0xc3,
                ],
            ),
        ],
        what: "choice of the closest contact read a list of contacts that is gone while its count is not",
        then: "it answers the first one, as for an empty list,",
        times: AtomicU64::new(0),
    },
];

fn ends(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) fn read_switches() {
    SCRIPT_FAULT_ENDS.store(ends(std::env::var("COROQ_SCRIPT_FAULT").ok().as_deref()), Relaxed);
    ENTITY_FAULT_ENDS.store(ends(std::env::var("COROQ_ENTITY_FAULT").ok().as_deref()), Relaxed);
    script_vm::read_switch();
}

fn same_name(name: &[u16], known: &str) -> bool {
    name.len() == known.len()
        && name.iter().zip(known.bytes()).all(|(&c, k)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&k)))
}

fn known_image_at(address: usize) -> Option<usize> {
    let mut module: HMODULE = std::ptr::null_mut();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    if unsafe { GetModuleHandleExW(flags, address as *const u16, &mut module) } == 0 {
        return None;
    }
    let mut path = [0u16; PATH_CHARS];
    let len = (unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), PATH_CHARS as u32) } as usize).min(PATH_CHARS);
    let path = &path[..len];
    let file = path.iter().rposition(|&c| c == u16::from(b'\\')).map_or(path, |at| &path[at + 1..]);
    same_name(file, KNOWN_IMAGE).then_some(module as usize)
}

pub(super) fn writable(address: usize) -> bool {
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(address as *const _, &mut info, size_of_val(&info)) };
    n != 0
        && info.State == MEM_COMMIT
        && info.Protect & PAGE_GUARD == 0
        && matches!(info.Protect & 0xff, PAGE_READWRITE | PAGE_EXECUTE_READWRITE)
}

pub(super) fn code_holds(base: usize, code: &[(usize, &[u8])], read: &impl Fn(usize, &mut [u8]) -> bool) -> bool {
    let mut found = [0u8; 48];
    code.iter().all(|&(rva, want)| {
        let Some(found) = found.get_mut(..want.len()) else { return false };
        base.checked_add(rva).is_some_and(|at| read(at, found)) && found == want
    })
}

pub(super) fn word(at: usize, read: &impl Fn(usize, &mut [u8]) -> bool) -> Option<usize> {
    let mut bytes = [0u8; 8];
    read(at, &mut bytes).then(|| usize::from_le_bytes(bytes))
}

pub(super) fn running_thread(
    vm: &ScriptVm,
    base: usize,
    rsp: usize,
    read: &impl Fn(usize, &mut [u8]) -> bool,
) -> Option<usize> {
    if !code_holds(base, vm.code, read) {
        return None;
    }
    let thread = word(rsp.checked_add(vm.thread_slot)?, read)?;
    let stack = word(rsp.checked_add(vm.stack_slot)?, read)?;
    let mut state = [0u8];
    let runs = thread >= NULL_PAGE_END
        && stack == thread.checked_add(vm.stack_field)?
        && read(thread.checked_add(vm.state_field)?, &mut state)
        && state[0] == vm.running;
    runs.then_some(thread)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ScriptCallEnd {
    pub(super) thread: usize,
    pub(super) resume: usize,
}

pub(super) fn script_call_end(
    vm: &ScriptVm,
    base: usize,
    rip: usize,
    rsp: usize,
    kind: usize,
    address: usize,
    read: impl Fn(usize, &mut [u8]) -> bool,
) -> Option<ScriptCallEnd> {
    if !matches!(kind, 0 | 1) || address >= NULL_PAGE_END {
        return None;
    }
    end_from(vm, base, rip, rsp, &read)
}

fn end_from(
    vm: &ScriptVm,
    base: usize,
    rip: usize,
    rsp: usize,
    read: &impl Fn(usize, &mut [u8]) -> bool,
) -> Option<ScriptCallEnd> {
    if !vm.body.contains(&rip.checked_sub(base)?) {
        return None;
    }
    let thread = running_thread(vm, base, rsp, read)?;
    let called = word(rsp.checked_add(vm.return_slot)?, read)? == base.checked_add(vm.called_from)?
        && word(rsp.checked_add(vm.wrapper_slot)?, read)? == base.checked_add(vm.wrapper_return)?;
    called.then_some(ScriptCallEnd { thread, resume: base.checked_add(vm.exit)? })
}

impl NullRead {
    fn held(&self, context: &CONTEXT) -> u64 {
        match self.holder {
            Holder::R14 => context.R14,
            Holder::Rax => context.Rax,
            Holder::Rcx => context.Rcx,
        }
    }

    pub(super) fn resumes_at(
        &self,
        base: usize,
        rip: usize,
        held: u64,
        kind: usize,
        address: usize,
        read: impl Fn(usize, &mut [u8]) -> bool,
    ) -> Option<usize> {
        if kind != 0 || held != 0 || address != self.field || rip != base.checked_add(self.at)? {
            return None;
        }
        if !code_holds(base, self.code, &read) {
            return None;
        }
        base.checked_add(self.resume)
    }
}

fn said(count: &AtomicU64) -> Option<u64> {
    let n = count.fetch_add(1, Relaxed) + 1;
    n.is_power_of_two().then_some(n)
}

unsafe fn past_script_null_pointer(info: *mut EXCEPTION_POINTERS) -> bool {
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let told = (record.ExceptionInformation[0], record.ExceptionInformation[1]);
    let (kind, address) = if told == NOT_ALIGNED { script_vm::meant(context).unwrap_or(told) } else { told };
    if !matches!(kind, 0 | 1) || address >= NULL_PAGE_END || SCRIPT_FAULT_ENDS.load(Relaxed) {
        return false;
    }
    let rip = context.Rip as usize;
    if let Some(base) = script_vm::image_of(rip).or_else(|| known_image_at(rip)) {
        return kind == 0 && script_vm::skip(base, address, context)
            || past_the_script_call(base, kind, address, context);
    }
    let Some((base, mut script)) = script_vm::copying(context) else { return false };
    let past = kind == 0 && script_vm::skip_a_copy(base, address, &mut script)
        || past_the_script_call(base, kind, address, &mut script);
    if past {
        *context = script;
    }
    past
}

fn past_the_script_call(base: usize, kind: usize, address: usize, context: &mut CONTEXT) -> bool {
    let (rip, rsp) = (context.Rip as usize, context.Rsp as usize);
    let end = script_call_end(&SCRIPT_VM, base, rip, rsp, kind, address, diagnostic_read);
    let what = if kind == 1 { "wrote" } else { "read" };
    end.is_some_and(|end| {
        ends_there(base, &end, format_args!("{what} through an empty pointer (address {address:#x})"), context)
    })
}

fn past_a_script_s_division(context: &mut CONTEXT) -> bool {
    let Some(base) = script_vm::inside(context).filter(|_| !SCRIPT_FAULT_ENDS.load(Relaxed)) else { return false };
    let end = end_from(&SCRIPT_VM, base, context.Rip as usize, context.Rsp as usize, &diagnostic_read);
    end.is_some_and(|end| ends_there(base, &end, format_args!("divided by zero"), context))
}

fn ends_there(base: usize, end: &ScriptCallEnd, what: fmt::Arguments, context: &mut CONTEXT) -> bool {
    let rip = context.Rip as usize;
    let state = end.thread + SCRIPT_VM.state_field;
    if !writable(state) {
        return false;
    }
    let told = script_vm::ended(end.thread, context);
    match script_vm::end(base, end.thread, context) {
        End::GivenBack => {}
        End::Left => {
            unsafe { (state as *mut u8).write_volatile(SCRIPT_VM.returned) };
            context.Rip = end.resume as u64;
        }
        End::Endless => {
            tracing::error!(
                "title fault: calls of the title's scripts end at once, again and again, at title+{:#x}: the run ends \
                 there, with its report",
                rip - base
            );
            return false;
        }
    }
    if let Some((count, script)) = told {
        tracing::warn!(
            count,
            "title fault: a script of the title's, program {script}, {what} at title+{:#x}, in a script call the game \
             made: that call ended there and the game goes on (COROQ_SCRIPT_FAULT=1 ends the run there instead)",
            rip - base
        );
    }
    true
}

unsafe fn past_null_read(info: *mut EXCEPTION_POINTERS) -> bool {
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let (kind, address) = (record.ExceptionInformation[0], record.ExceptionInformation[1]);
    let known = |case: &&NullRead| kind == 0 && address == case.field && case.held(context) == 0;
    if ENTITY_FAULT_ENDS.load(Relaxed) || !NULL_READS.iter().any(|case| known(&case)) {
        return false;
    }
    let rip = context.Rip as usize;
    let Some(base) = known_image_at(rip) else { return false };
    let found = NULL_READS.iter().filter(known).find_map(|case| {
        case.resumes_at(base, rip, case.held(context), kind, address, diagnostic_read).map(|resume| (case, resume))
    });
    let Some((case, resume)) = found else { return false };
    if let Some(answer) = case.answer {
        context.Rax = u64::from(answer);
    }
    context.Rip = resume as u64;
    if let Some(n) = said(&case.times) {
        let script = script_vm::running(Some(context), crate::tls::this_thread_block());
        tracing::warn!(
            count = n,
            "title fault: the title's {} (address {address:#x}) at title+{:#x}{}: {} and the game goes on \
             (COROQ_ENTITY_FAULT=1 ends the run there instead)",
            case.what,
            rip - base,
            script.map_or_else(String::new, |script| format!(", for its script {script}")),
            case.then
        );
    }
    true
}

pub(super) unsafe fn recover(info: *mut EXCEPTION_POINTERS) -> bool {
    let record = unsafe { &*(*info).ExceptionRecord };
    if record.ExceptionFlags != 0 {
        return false;
    }
    match record.ExceptionCode {
        EXCEPTION_ACCESS_VIOLATION if record.NumberParameters >= 2 => unsafe {
            past_script_null_pointer(info) || past_null_read(info)
        },
        EXCEPTION_INT_DIVIDE_BY_ZERO => past_a_script_s_division(unsafe { &mut *(*info).ContextRecord }),
        _ => false,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::crash) struct Memory(Vec<(usize, Vec<u8>)>);

    impl Memory {
        pub(in crate::crash) fn of_a_script_call(base: usize, rsp: usize, thread: usize) -> Memory {
            let mut regions: Vec<(usize, Vec<u8>)> =
                SCRIPT_VM.code.iter().map(|&(rva, bytes)| (base + rva, bytes.to_vec())).collect();
            let mut word = |at: usize, value: usize| regions.push((at, value.to_le_bytes().to_vec()));
            word(rsp + 0x58, thread);
            word(rsp + 0x70, thread + 0x90);
            word(rsp + 0x518, base + 0x3de2054);
            word(rsp + 0x588, base + 0x5188f);
            regions.push((thread + 0x10, vec![1]));
            Memory(regions)
        }

        pub(in crate::crash) fn set(&mut self, at: usize, bytes: &[u8]) {
            self.0.retain(|(start, b)| at + bytes.len() <= *start || *start + b.len() <= at);
            self.0.push((at, bytes.to_vec()));
        }

        pub(in crate::crash) fn read(&self, at: usize, buf: &mut [u8]) -> bool {
            let Some((start, bytes)) =
                self.0.iter().find(|(start, b)| at >= *start && at + buf.len() <= start + b.len())
            else {
                return false;
            };
            buf.copy_from_slice(&bytes[at - start..at - start + buf.len()]);
            true
        }
    }

    fn end_of(memory: &Memory, base: usize, rva: usize, rsp: usize, kind: usize, address: usize) -> Option<ScriptCallEnd> {
        script_call_end(&SCRIPT_VM, base, base + rva, rsp, kind, address, |at, buf| memory.read(at, buf))
    }

    #[test]
    fn a_script_reading_through_an_empty_pointer_in_a_call_the_game_made_ends_that_call() {
        let (base, rsp, thread) = (0x7ffd2f090000, 0x84b54fdf30, 0x93aba1230);
        let memory = Memory::of_a_script_call(base, rsp, thread);
        assert_eq!(
            end_of(&memory, base, 0x3de5030, rsp, 0, 0x2c),
            Some(ScriptCallEnd { thread, resume: base + 0x3de7d66 })
        );
        let (base, rsp, thread) = (0x7ffca34b0000, 0x3877f0ded0, 0x117becf20 - 0x90);
        let memory = Memory::of_a_script_call(base, rsp, thread);
        assert_eq!(
            end_of(&memory, base, 0x3de5cea, rsp, 0, 0),
            Some(ScriptCallEnd { thread, resume: base + 0x3de7d66 })
        );
        assert!(end_of(&memory, base, 0x3de5f4f, rsp, 1, 0x8).is_some());
    }

    #[test]
    fn any_other_fault_or_frame_is_left_to_end_the_run() {
        let (base, rsp, thread) = (0x7ffd2f090000, 0x84b54fdf30, 0x93aba1230);
        let memory = Memory::of_a_script_call(base, rsp, thread);
        assert!(end_of(&memory, base, 0x3de5030, rsp, 0, 0x1_0000).is_none());
        assert!(end_of(&memory, base, 0x3de5030, rsp, 8, 0x2c).is_none());
        assert!(end_of(&memory, base, 0x3de2563, rsp, 0, 0x2c).is_none());
        assert!(end_of(&memory, base, 0x3de9bab, rsp, 0, 0x2c).is_none());
        assert!(end_of(&memory, base, 0x3de2054, rsp, 0, 0x2c).is_none());
        let changed = |at: usize, bytes: &[u8]| {
            let mut m = Memory::of_a_script_call(base, rsp, thread);
            m.set(at, bytes);
            end_of(&m, base, 0x3de5030, rsp, 0, 0x2c)
        };
        assert!(changed(base + 0x3de7d62, &[0xc6, 0x45, 0x10, 0x03]).is_none());
        assert!(changed(rsp + 0x70, &(thread + 0x98).to_le_bytes()).is_none());
        assert!(changed(thread + 0x10, &[2]).is_none());
        assert!(changed(rsp + 0x518, &(base + 0x3de10d0).to_le_bytes()).is_none());
        assert!(changed(rsp + 0x588, &(base + 0x29d17f4).to_le_bytes()).is_none());
        let mut m = Memory::of_a_script_call(base, rsp, thread);
        m.0.retain(|(at, _)| *at != rsp + 0x58);
        assert!(end_of(&m, base, 0x3de5030, rsp, 0, 0x2c).is_none());
    }

    fn code_at(case: &NullRead, base: usize) -> Vec<(usize, Vec<u8>)> {
        case.code.iter().map(|&(rva, bytes)| (base + rva, bytes.to_vec())).collect()
    }

    fn resumes(
        case: &NullRead,
        regions: &[(usize, Vec<u8>)],
        base: usize,
        rva: usize,
        held: u64,
        kind: usize,
        address: usize,
    ) -> Option<usize> {
        case.resumes_at(base, base + rva, held, kind, address, |at, buf| {
            let Some((start, bytes)) =
                regions.iter().find(|(start, b)| at >= *start && at + buf.len() <= start + b.len())
            else {
                return false;
            };
            buf.copy_from_slice(&bytes[at - start..at - start + buf.len()]);
            true
        })
    }

    #[test]
    fn a_null_the_title_does_not_check_gets_the_answer_the_title_has_for_nothing_found() {
        for base in [0x7ffb61c20000, 0x7ffb6ff10000] {
            for (case, (at, field, resume, answer)) in NULL_READS.iter().zip([
                (0x4aad563, 0x8, 0x4aad5e9, None),
                (0x56edab, 0xe, 0x56edae, Some(0xff)),
                (0x4bebb60, 0x650, 0x4bebbb1, None),
                (0x33ae9a0, 0x8, 0x33ae9d9, Some(0)),
                (0x33ae356, 0x8, 0x33ae309, Some(0)),
                (0x33adb05, 0x30, 0x33adee9, None),
            ]) {
                assert_eq!(resumes(case, &code_at(case, base), base, at, 0, 0, field), Some(base + resume), "{at:#x}");
                assert_eq!(case.answer, answer, "{at:#x}");
            }
        }
    }

    #[test]
    fn any_other_null_read_or_code_is_left_to_end_the_run() {
        let base = 0x7ffb61c20000;
        for case in &NULL_READS {
            let code = code_at(case, base);
            let (at, field) = (case.at, case.field);
            assert_eq!(resumes(case, &code, base, at, 0, 1, field), None);
            assert_eq!(resumes(case, &code, base, at, 0, 0, field + 8), None);
            assert_eq!(resumes(case, &code, base, at, 0x1_0000_0000, 0, field), None);
            assert_eq!(resumes(case, &code, base, at + 4, 0, 0, field), None);
            for (i, &(rva, bytes)) in case.code.iter().enumerate() {
                let mut other = code.clone();
                other[i].1[bytes.len() - 1] ^= 0xff;
                assert_eq!(resumes(case, &other, base, at, 0, 0, field), None, "{rva:#x}");
            }
            assert_eq!(resumes(case, &code[1..], base, at, 0, 0, field), None);
        }
    }

    #[test]
    fn a_null_read_is_told_from_the_register_that_held_the_pointer() {
        let mut context: CONTEXT = unsafe { std::mem::zeroed() };
        context.R14 = 1;
        assert_eq!(NULL_READS.each_ref().map(|case| case.held(&context)), [1, 0, 0, 0, 0, 0]);
        context.Rax = 2;
        context.R14 = 0;
        assert_eq!(NULL_READS.each_ref().map(|case| case.held(&context)), [0, 2, 2, 0, 0, 2]);
        context.Rax = 0;
        context.Rcx = 3;
        assert_eq!(NULL_READS.each_ref().map(|case| case.held(&context)), [0, 0, 0, 3, 3, 0]);
    }

    #[test]
    fn the_known_image_is_told_by_its_file_name() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert!(same_name(&wide("coroq-image-b99f876b74d4a77f.dll"), KNOWN_IMAGE));
        assert!(same_name(&wide("COROQ-IMAGE-B99F876B74D4A77F.DLL"), KNOWN_IMAGE));
        assert!(!same_name(&wide("coroq-image-0000000000000000.dll"), KNOWN_IMAGE));
        assert!(!same_name(&wide("coroq-image-b99f876b74d4a77f.dll.bak"), KNOWN_IMAGE));
        let code = NULL_READS.iter().flat_map(|case| case.code).chain(SCRIPT_VM.code);
        assert!(code.into_iter().all(|(_, bytes)| !bytes.is_empty() && bytes.len() <= 32));
        for rva in [0x3de5030, 0x3de5cea, 0x3de5f4f] {
            assert!(SCRIPT_VM.body.contains(&rva));
        }
        assert!(!SCRIPT_VM.body.contains(&0x3de2550) && !SCRIPT_VM.body.contains(&0x3de2054));
    }

    #[test]
    fn the_switches_end_the_run_only_when_set_to_one() {
        assert!(!ends(None));
        assert!(!ends(Some("0")));
        assert!(ends(Some(" 1 ")));
    }
}
