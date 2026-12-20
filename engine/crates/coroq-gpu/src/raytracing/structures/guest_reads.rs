// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::OnceLock;

struct Switches {
    one_read: bool,
    said_local: bool,
}

fn switches() -> &'static Switches {
    static SWITCHES: OnceLock<Switches> = OnceLock::new();
    SWITCHES.get_or_init(|| {
        let s = Switches {
            one_read: wanted(std::env::var("COROQ_RT_ONE_READ").ok().as_deref()),
            said_local: wanted(std::env::var("COROQ_RT_SAID_LOCAL").ok().as_deref()),
        };
        tracing::info!(
            one_read = s.one_read,
            said_local = s.said_local,
            "host ray tracing: a build's header and each geometry description read from title memory in one read \
             (COROQ_RT_ONE_READ); programs already said looked up on the thread first (COROQ_RT_SAID_LOCAL)"
        );
        s
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

const WINDOW_MOST: usize = 64;

#[derive(Clone, Copy)]
struct Window {
    at: u64,
    len: usize,
    bytes: [u8; WINDOW_MOST],
}

thread_local! {
    static WINDOW: Cell<Option<Window>> = const { Cell::new(None) };
}

pub(super) struct Opened {
    restore: Option<Option<Window>>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some(before) = self.restore {
            WINDOW.with(|w| w.set(before));
        }
    }
}

pub(super) fn window(at: u64, len: usize) -> Opened {
    if !switches().one_read || at == 0 || len > WINDOW_MOST {
        return Opened { restore: None };
    }
    let before = WINDOW.with(Cell::get);
    let mut bytes = [0u8; WINDOW_MOST];
    let now = super::fast_read::read_into(at, &mut bytes[..len]).then_some(Window { at, len, bytes });
    WINDOW.with(|w| w.set(now));
    Opened { restore: Some(before) }
}

pub(super) fn windowed<T: Copy + Default>(at: u64) -> Option<T> {
    let w = WINDOW.with(Cell::get)?;
    from_window(&w, at)
}

fn from_window<T: Copy + Default>(w: &Window, at: u64) -> Option<T> {
    let off = usize::try_from(at.checked_sub(w.at)?).ok()?;
    let n = size_of::<T>();
    if off.checked_add(n)? > w.len {
        return None;
    }
    let mut v = T::default();
    unsafe { std::ptr::copy_nonoverlapping(w.bytes.as_ptr().add(off), (&raw mut v).cast::<u8>(), n) };
    Some(v)
}

pub(super) const SAID_BOUND: usize = 0;
pub(super) const SAID_UNBUILT: usize = 1;

thread_local! {
    static SAID_HERE: RefCell<[HashSet<String>; 2]> = RefCell::new([HashSet::new(), HashSet::new()]);
}

pub(super) fn said_here(which: usize, hash: &str) -> bool {
    if !switches().said_local {
        return false;
    }
    SAID_HERE.with(|s| {
        let Ok(mut sets) = s.try_borrow_mut() else { return false };
        let seen = &mut sets[which];
        if seen.contains(hash) {
            return true;
        }
        seen.insert(hash.to_owned());
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_gives_whole_values_only() {
        let mut bytes = [0u8; WINDOW_MOST];
        bytes[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        bytes[16..24].copy_from_slice(&0xdead_beef_cafe_babeu64.to_le_bytes());
        let w = Window { at: 0x10_0000, len: 24, bytes };
        assert_eq!(from_window::<u32>(&w, 0x10_0000), Some(0x1234_5678));
        assert_eq!(from_window::<u64>(&w, 0x10_0010), Some(0xdead_beef_cafe_babe));
        assert_eq!(from_window::<u32>(&w, 0x10_0016), None);
        assert_eq!(from_window::<u32>(&w, 0x0f_fffc), None);
        assert!(wanted(None) && !wanted(Some("no")));
    }
}
