// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write};

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_RECORD;
use windows_sys::Win32::System::Memory::GetProcessHeap;

use super::super::unwind::diagnostic_bytes;

const TOLD: usize = 0x48;
const TOLD_MOST: usize = 0x2000;
const ROW: usize = 32;
const AROUND: usize = 8 * ROW;
const BEGINNING: usize = 4 * ROW;
const LETTERS: usize = 4;
const WIDE_LETTERS: usize = 2;

pub(super) struct Damage {
    kind: u32,
    heap: usize,
    block: usize,
    before: usize,
    after: usize,
}

impl Damage {
    pub(super) fn told_by(record: &EXCEPTION_RECORD) -> Option<Damage> {
        let at = (record.NumberParameters >= 1).then_some(record.ExceptionInformation[0])?;
        let told = diagnostic_bytes::<TOLD>(at)?;
        let word = |from: usize| usize::from_le_bytes(std::array::from_fn(|i| told[from + i]));
        let half = |from: usize| u32::from_le_bytes(std::array::from_fn(|i| told[from + i]));
        let damage =
            Damage { kind: half(8), heap: word(0x10), block: word(0x18), before: word(0x38), after: word(0x40) };
        ((TOLD..TOLD_MOST).contains(&(half(4) as usize)) && damage.heap != 0).then_some(damage)
    }

    pub(super) fn write_around(&self, out: &mut impl Write) -> fmt::Result {
        if self.block == 0 {
            return Ok(());
        }
        if self.before != 0 && self.before < self.block.saturating_sub(AROUND + BEGINNING) {
            self.write_rows(out, self.before, self.before + BEGINNING)?;
            out.write_str("  ...\n")?;
        }
        self.write_rows(out, self.block.saturating_sub(AROUND), self.block.saturating_add(AROUND))
    }

    fn write_rows(&self, out: &mut impl Write, from: usize, to: usize) -> fmt::Result {
        for at in (from..to).step_by(ROW) {
            write!(out, "  {at:#x}:")?;
            for at in (at..at + ROW).step_by(8) {
                match diagnostic_bytes::<8>(at) {
                    None => out.write_str(" unreadable")?,
                    Some(word) if is_text(word) => out.write_str(" (text)")?,
                    Some(word) => write!(out, " {:016x}", u64::from_le_bytes(word))?,
                }
            }
            out.write_str(if at == self.block { "  the block's head\n" } else { "\n" })?;
        }
        Ok(())
    }
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let own = self.heap == unsafe { GetProcessHeap() } as usize;
        let whose = if own { "the process's own" } else { "a library's own" };
        write!(f, "{}, {}; heap {:#x}, {whose}; block {:#x}", self.kind, name(self.kind), self.heap, self.block)?;
        if self.before != 0 || self.after != 0 {
            write!(f, ", between {:#x} and {:#x}", self.before, self.after)?;
        }
        Ok(())
    }
}

fn name(kind: u32) -> &'static str {
    match kind {
        3 => "a block's head is overwritten, or another heap gave the block",
        4 => "the heads of several blocks are overwritten",
        5 => "a large block's head is overwritten",
        6 => "a block was written past its end",
        7 => "a block was written before its start",
        8 => "a block given back twice, or never given by this heap",
        9 => "an address where no block can start",
        11 => "a block was written after it was given back",
        12 => "a block given back to another heap than its own",
        13 | 14 => "the list of the free blocks is overwritten",
        15 | 16 => "the map of the small blocks is overwritten",
        17 => "a small block given back twice",
        _ => "a kind this engine has no name for",
    }
}

fn is_text(word: [u8; 8]) -> bool {
    let letter = |byte: u8| byte.is_ascii_alphanumeric() || b" \\/._-:".contains(&byte);
    let narrow = word.windows(LETTERS).any(|run| run.iter().all(|&b| letter(b)) && run.iter().any(|&b| b != run[0]));
    let wide = |from: usize| {
        let pairs = word[from..].chunks_exact(2).map(|pair| letter(pair[0]) && pair[1] == 0);
        pairs.scan(0, |run, is| {
            *run = if is { *run + 1 } else { 0 };
            Some(*run)
        })
        .any(|run| run >= WIDE_LETTERS)
    };
    narrow || wide(0) || wide(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_read_as_text_are_left_out() {
        let words = |text: &[u8]| -> [u8; 8] { std::array::from_fn(|i| text.get(i).copied().unwrap_or(0)) };
        let wide: [&[u8]; 3] = [b"n\0a\0m\0e\0", b"\0n\0a\0m\0e", b"\x01\0a\0b\0\0\0"];
        for text in [&b"C:\\Users"[..], b"name", b"\0\0name\0\0"].into_iter().chain(wide) {
            assert!(is_text(words(text)), "{text:?}");
        }
        let numbers = [0, 7, 0x41, u64::MAX, 0x5a5a_5a5a_5a5a_5a5a, 0x3f80_0000_3f80_0000];
        let addresses = [0x7ffd_55a8_2f75, 0x1ec_0a48_5ea0];
        for plain in numbers.into_iter().chain(addresses) {
            assert!(!is_text(plain.to_le_bytes()), "{plain:#x}");
        }
    }

    #[test]
    fn what_windows_tells_is_read_with_care() {
        let mut told = [0u64; 9];
        let mut record: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        assert!(Damage::told_by(&record).is_none());
        record.NumberParameters = 1;
        record.ExceptionInformation[0] = 0x10;
        assert!(Damage::told_by(&record).is_none());
        record.ExceptionInformation[0] = told.as_ptr() as usize;
        assert!(Damage::told_by(&record).is_none());

        let room: [u64; 128] = std::array::from_fn(|i| i as u64);
        let block = room.as_ptr() as usize + 0x200;
        told[..4].copy_from_slice(&[0x6d0_0000_0002, 6, 0x1_0000, block as u64]);
        (told[7], told[8]) = (block as u64 - 0x40, block as u64 + 0x40);
        record.ExceptionInformation[0] = told.as_ptr() as usize;
        let damage = Damage::told_by(&record).unwrap();
        let (before, after) = (block - 0x40, block + 0x40);
        let whose = "6, a block was written past its end; heap 0x10000, a library's own";
        assert_eq!(damage.to_string(), format!("{whose}; block {block:#x}, between {before:#x} and {after:#x}"));
        let mut around = String::new();
        damage.write_around(&mut around).unwrap();
        assert_eq!(around.lines().count(), 16, "{around}");
        let head = format!("  {block:#x}: {:016x} {:016x} {:016x} {:016x}  the block's head\n", 0x40, 0x41, 0x42, 0x43);
        assert!(around.contains(&head), "{around}");
    }
}
