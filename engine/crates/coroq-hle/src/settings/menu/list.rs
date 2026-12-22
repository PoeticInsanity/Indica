// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::overlay::menu::ENTRIES;

use super::model::Item;
use super::{DOWN, FIRST, LAST, NEXT_PAGE, PREV_PAGE, UP};

pub(super) struct Open {
    pub item: Item,
    pub count: usize,
    pub focus: usize,
    pub first: usize,
}

impl Open {
    pub(super) fn new(item: Item, count: usize, now: Option<usize>) -> Open {
        let focus = now.unwrap_or(0).min(count.saturating_sub(1));
        let mut open = Open { item, count, focus, first: focus.saturating_sub(ENTRIES / 2) };
        open.reveal();
        open
    }

    pub(super) fn step(&mut self, act: u32) {
        let last = self.count.saturating_sub(1) as i32;
        let at = self.focus as i32;
        let page = ENTRIES as i32;
        let to = if act & FIRST != 0 {
            0
        } else if act & LAST != 0 {
            last
        } else if act & UP != 0 {
            at - 1
        } else if act & DOWN != 0 {
            at + 1
        } else if act & PREV_PAGE != 0 {
            at - page
        } else if act & NEXT_PAGE != 0 {
            at + page
        } else {
            at
        };
        self.focus = to.clamp(0, last) as usize;
        self.reveal();
    }

    pub(super) fn hover(&mut self, k: usize) -> bool {
        let moved = k < self.count && k != self.focus;
        if moved {
            self.focus = k;
        }
        moved
    }

    pub(super) fn wheel(&mut self, notches: i32) {
        let most = self.count.saturating_sub(ENTRIES) as i32;
        self.first = (self.first as i32 - notches).clamp(0, most) as usize;
        self.focus = self.focus.clamp(self.first, (self.first + ENTRIES).min(self.count).saturating_sub(1));
    }

    fn reveal(&mut self) {
        let most = self.count.saturating_sub(ENTRIES);
        self.first = self.first.clamp((self.focus + 1).saturating_sub(ENTRIES), self.focus).min(most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_opens_on_the_choice_in_use_and_stops_at_its_ends() {
        let mut open = Open::new(Item::Language, 11, Some(9));
        assert_eq!((open.focus, open.first), (9, 3));
        open.step(DOWN);
        open.step(DOWN);
        assert_eq!((open.focus, open.first), (10, 3));
        open.step(FIRST);
        open.step(UP);
        assert_eq!((open.focus, open.first), (0, 0));
        open.step(NEXT_PAGE);
        assert_eq!((open.focus, open.first), (8, 1));
    }

    #[test]
    fn the_wheel_keeps_the_focus_among_the_lines_shown() {
        let mut open = Open::new(Item::Language, 12, None);
        open.wheel(-3);
        assert_eq!((open.focus, open.first), (3, 3));
        open.wheel(-9);
        assert_eq!((open.focus, open.first), (4, 4));
        open.wheel(20);
        assert_eq!((open.focus, open.first), (4, 0));
        assert!(open.hover(2) && !open.hover(2) && !open.hover(40));
    }
}
