// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write};

use super::super::unwind::{diagnostic_bytes, diagnostic_read};
use crate::report::{Foreign, foreign_name, module_from_elsewhere};

const MOST: usize = 4096;
const PATH_UNITS: usize = 512;
const PATH_BYTES: usize = 3 * PATH_UNITS;
const NAMED: usize = 5;
const PATH: usize = 0x48;
const NAME: usize = 0x58;

fn word(at: usize) -> Option<usize> {
    diagnostic_bytes::<8>(at).map(usize::from_le_bytes)
}

fn each(mut take: impl FnMut(usize, usize) -> bool) -> Option<()> {
    let peb: usize;
    unsafe {
        std::arch::asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, readonly, preserves_flags));
    }
    let head = word(peb.wrapping_add(0x18))?.wrapping_add(0x10);
    let mut entry = word(head)?;
    for _ in 0..MOST {
        if entry == head || take(entry, word(entry.wrapping_add(0x30))?) {
            break;
        }
        entry = word(entry)?;
    }
    Some(())
}

fn text(entry: usize, field: usize, units: &mut [u16]) -> Option<usize> {
    let bytes = u16::from_le_bytes(diagnostic_bytes(entry.wrapping_add(field))?);
    let kept = (usize::from(bytes) / 2).min(units.len());
    let buffer = word(entry.wrapping_add(field + 8))?;
    let out = unsafe { std::slice::from_raw_parts_mut(units.as_mut_ptr().cast::<u8>(), kept * 2) };
    diagnostic_read(buffer, out).then_some(kept)
}

pub(super) fn image_name(base: usize, name: &mut [u16]) -> Option<usize> {
    let mut found = None;
    each(|entry, at| {
        if at == base {
            found = text(entry, NAME, name);
        }
        at == base
    })?;
    found
}

struct Path {
    bytes: [u8; PATH_BYTES],
    len: usize,
}

impl Path {
    fn of(entry: usize) -> Option<Path> {
        let mut units = [0u16; PATH_UNITS];
        let kept = text(entry, PATH, &mut units)?;
        let mut path = Path { bytes: [0; PATH_BYTES], len: 0 };
        for c in char::decode_utf16(units[..kept].iter().copied()) {
            let _ = path.write_char(c.unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        Some(path)
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

impl fmt::Write for Path {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = self.bytes.get_mut(self.len..self.len + s.len()).ok_or(fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

fn each_from_elsewhere(mut take: impl FnMut(&str, Foreign)) {
    for overlays in [false, true] {
        each(|entry, base| {
            if let Some(path) = Path::of(entry)
                && let Some(kind) = module_from_elsewhere(base, path.text())
                && (kind == Foreign::Overlay) == overlays
            {
                take(path.text().rsplit(['\\', '/']).next().unwrap_or_default(), kind);
            }
            false
        });
    }
}

pub(super) fn sentence(out: &mut impl Write) -> fmt::Result {
    let mut count = 0;
    each_from_elsewhere(|_, _| count += 1);
    if count == 0 {
        return Ok(());
    }
    out.write_str(" Third-party modules in the game: ")?;
    let (named, mut i) = (count.min(NAMED), 0);
    each_from_elsewhere(|name, _| {
        let between = match i {
            0 => "",
            _ if i + 1 == named && named == count => " and ",
            _ => ", ",
        };
        if i < named {
            let _ = write!(out, "{between}{name}");
        }
        i += 1;
    });
    if named < count { write!(out, " and {} more.", count - named) } else { out.write_str(".") }
}

pub(super) fn line(out: &mut impl Write) -> fmt::Result {
    let mut count = 0;
    each_from_elsewhere(|_, _| count += 1);
    if count == 0 {
        return out.write_str("third-party modules: none\n");
    }
    write!(out, "third-party modules ({count}, a fault may be theirs):")?;
    let mut between = " ";
    each_from_elsewhere(|name, kind| {
        let _ = write!(out, "{between}{name}{}", foreign_name(name, kind));
        between = ", ";
    });
    out.write_str("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_modules_are_read_as_windows_lists_them() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

        let (mut count, mut program) = (0, false);
        let exe = std::env::current_exe().unwrap();
        each(|entry, base| {
            count += 1;
            if base == unsafe { GetModuleHandleW(std::ptr::null()) } as usize {
                program = Path::of(entry).is_some_and(|path| path.text().eq_ignore_ascii_case(&exe.to_string_lossy()));
            }
            false
        })
        .unwrap();
        assert!(count > 3 && program, "{count} {program}");
        let mut name = [0u16; 128];
        let kernel = unsafe { GetModuleHandleW(windows_sys::core::w!("kernel32.dll")) } as usize;
        let units = image_name(kernel, &mut name).unwrap();
        assert!(String::from_utf16(&name[..units]).unwrap().eq_ignore_ascii_case("kernel32.dll"));
        assert_eq!(image_name(kernel + 1, &mut name), None);
    }
}
