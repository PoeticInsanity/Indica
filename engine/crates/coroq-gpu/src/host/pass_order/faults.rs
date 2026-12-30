// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

pub(crate) const NONE: u8 = 0;
pub(crate) const STATE: u8 = 1;
pub(crate) const WAIT: u8 = 2;
pub(crate) const SHARES: u8 = 3;
pub(crate) const LAYOUT: u8 = 4;
pub(crate) const HELD: u8 = 5;
pub(crate) const ENDS: u8 = 6;
pub(crate) const MIDDLE: u8 = 7;
pub(crate) const LAST: u8 = 8;
pub(crate) const SCOPE: u8 = 9;
pub(crate) const RECORDS: u8 = 10;
pub(crate) const APART: u8 = 11;

thread_local! {
    static MADE: Cell<u8> = const { Cell::new(NONE) };
}

pub(crate) fn make(fault: u8) {
    MADE.set(fault);
}

pub(crate) fn is(fault: u8) -> bool {
    MADE.get() == fault
}
