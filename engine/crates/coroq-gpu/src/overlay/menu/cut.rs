// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::font::{self, Face, Font};
use super::icon::Icon;
use super::motion::Motion;
use super::{DrawList, Sheet, Touch, lay_out, scale};

thread_local! {
    static CUT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn note(text: &str) {
    CUT.with_borrow_mut(|cut| {
        if !cut.iter().any(|old| old == text) {
            cut.push(text.to_owned());
        }
    });
}

pub(super) fn undrawn(face: &Face, text: &str) {
    if text.chars().any(|c| face.own(c).is_none() && Icon::symbol(c).is_none()) {
        note(&format!("{text} (a letter without a drawing)"));
    }
}

pub fn texts() -> Vec<String> {
    CUT.take()
}

pub struct Ruler {
    font: Font,
    size: [u32; 2],
}

impl Ruler {
    pub fn new(size: [u32; 2]) -> Option<Ruler> {
        let script = crate::presentation::window::script();
        let font = font::build(scale(size[0], size[1]).clamp(0.5, 4.), script, font::Set::Menu).ok()?;
        Some(Ruler { font, size })
    }

    pub fn cut(&self, sheet: &Sheet) -> Vec<String> {
        texts();
        let mut touch = Touch { size: self.size, ..Touch::default() };
        lay_out(&mut DrawList::new(), &self.font, &mut Motion::new(true), &mut touch, sheet, true);
        texts()
    }
}
