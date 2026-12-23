// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, ID3D12Resource};

const KEPT: usize = 32;
const SHOWN: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Kind {
    width: u64,
    height: u32,
    slices: u16,
    mips: u16,
    format: i32,
}

impl Kind {
    fn of(desc: &D3D12_RESOURCE_DESC) -> Self {
        Self {
            width: desc.Width,
            height: desc.Height,
            slices: desc.DepthOrArraySize,
            mips: desc.MipLevels,
            format: desc.Format.0,
        }
    }
}

struct Kinds {
    copies: Vec<(Kind, [u64; 2])>,
    others: [u64; 2],
    views: Vec<([i32; 2], u64)>,
}

impl Kinds {
    const fn new() -> Self {
        Self { copies: Vec::new(), others: [0; 2], views: Vec::new() }
    }

    fn copied(&mut self, kind: Kind, back: bool) {
        let at = self.copies.iter().position(|(k, _)| *k == kind).or_else(|| {
            (self.copies.len() < KEPT).then(|| {
                self.copies.push((kind, [0; 2]));
                self.copies.len() - 1
            })
        });
        at.map_or(&mut self.others, |at| &mut self.copies[at].1)[usize::from(back)] += 1;
    }

    fn viewed(&mut self, formats: [i32; 2]) {
        match self.views.iter_mut().find(|(f, _)| *f == formats) {
            Some((_, n)) => *n += 1,
            None => self.views.push((formats, 1)),
        }
    }

    fn line(&self) -> Option<String> {
        if self.copies.is_empty() && self.views.is_empty() {
            return None;
        }
        let mut most: Vec<_> = self.copies.iter().collect();
        most.sort_by_key(|(_, n)| std::cmp::Reverse(n[0] + n[1]));
        let mut line = String::from("depth twins by texture, copies to the twin and back since the start:");
        for (k, [to, back]) in most.iter().take(SHOWN) {
            let _ = write!(line, " {}x{}x{}, {} mips, format {}: {to} and {back};", k.width, k.height, k.slices, k.mips, k.format);
        }
        let left = most.iter().skip(SHOWN).fold(self.others, |[a, b], (_, [to, back])| [a + to, b + back]);
        let _ = write!(line, " others: {} and {}; formats of the twins and of the title's views that write them:", left[0], left[1]);
        for ([twin, view], n) in &self.views {
            let _ = write!(line, " {twin} as {view} ({n})");
        }
        Some(line)
    }
}

static KINDS: Mutex<Kinds> = Mutex::new(Kinds::new());

fn with<T>(f: impl FnOnce(&mut Kinds) -> T) -> T {
    f(&mut KINDS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(crate) fn copied(depth: &ID3D12Resource, back: bool) {
    let kind = Kind::of(&unsafe { depth.GetDesc() });
    with(|k| k.copied(kind, back));
}

pub(crate) fn viewed(twin: i32, view: i32) {
    with(|k| k.viewed([twin, view]));
}

pub(super) fn line() {
    if let Some(line) = with(|k| k.line()) {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(width: u64) -> Kind {
        Kind { width, height: 1088, slices: 1, mips: 1, format: 39 }
    }

    #[test]
    fn copies_are_told_apart_by_texture_and_way() {
        let mut kinds = Kinds::new();
        assert_eq!(kinds.line(), None);
        for back in [false, true, false] {
            kinds.copied(kind(1920), back);
        }
        kinds.copied(Kind { slices: 6, format: 53, ..kind(512) }, true);
        kinds.viewed([39, 41]);
        kinds.viewed([39, 41]);
        kinds.viewed([53, 0]);
        let line = kinds.line().expect("a line");
        for part in ["1920x1088x1, 1 mips, format 39: 2 and 1;", "512x1088x6, 1 mips, format 53: 0 and 1;"] {
            assert!(line.contains(part), "{line}");
        }
        assert!(line.ends_with("others: 0 and 0; formats of the twins and of the title's views that write them: 39 as 41 (2) 53 as 0 (1)"));
    }

    #[test]
    fn only_the_textures_copied_most_are_named() {
        let mut kinds = Kinds::new();
        for width in 1..=KEPT as u64 + 5 {
            (0..width).for_each(|_| kinds.copied(kind(width), false));
        }
        assert_eq!((kinds.copies.len(), kinds.others), (KEPT, [33 + 34 + 35 + 36 + 37, 0]));
        let line = kinds.line().expect("a line");
        assert_eq!(line.matches("mips").count(), SHOWN);
        assert!(line.contains(" 32x1088x1,") && line.contains(" 25x1088x1,") && !line.contains(" 24x1088x1,"), "{line}");
        assert!(line.contains(&format!(" others: {} and 0;", 175 + (1..=24).sum::<u64>())), "{line}");
    }
}
