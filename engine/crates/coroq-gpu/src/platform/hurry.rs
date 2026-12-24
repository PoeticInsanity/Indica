// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};

pub(crate) struct Hurry(Option<i32>);

impl Hurry {
    pub(crate) fn new() -> Self {
        static ON: OnceLock<bool> = OnceLock::new();
        if !*ON.get_or_init(|| std::env::var_os("COROQ_GIVE_BACK_HURRY").is_none_or(|v| v != "0")) {
            return Self(None);
        }
        let me = unsafe { GetCurrentThread() };
        let usual = unsafe { GetThreadPriority(me) };
        let raised = usual < THREAD_PRIORITY_HIGHEST && unsafe { SetThreadPriority(me, THREAD_PRIORITY_HIGHEST) } != 0;
        Self(raised.then_some(usual))
    }
}

impl Drop for Hurry {
    fn drop(&mut self) {
        if let Some(usual) = self.0 {
            unsafe { SetThreadPriority(GetCurrentThread(), usual) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hurry_inside_another_ends_with_the_outer_one() {
        let pace = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let usual = pace();
        let outer = Hurry::new();
        drop(Hurry::new());
        assert_eq!(pace(), THREAD_PRIORITY_HIGHEST);
        drop(outer);
        assert_eq!(pace(), usual);
    }
}
