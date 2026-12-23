// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod absence;
pub mod automatic;
mod clarity;
pub mod confirmed;
pub mod dlssfg;
pub(crate) mod frame_tags;
pub(crate) mod fsrfg;
pub(crate) mod fsrswap;
pub(crate) mod hudless;
pub mod offer;
pub mod segment;
pub(crate) mod streamline;
pub mod swap_maker;
pub(crate) mod trace;
pub mod unlocker;
pub mod xefg;
pub mod xefg_mfg;

pub fn another_presents() -> bool {
    streamline::live() || xefg::live() || fsrswap::taken()
}

pub fn title_menu_open(open: bool) {
    streamline::set_menu_fg_pause(open);
}

pub fn title_menu_pause_asked() -> bool {
    streamline::menu_fg_pause_asked()
}

pub(crate) fn title_menu_paused() -> bool {
    streamline::title_menu_paused()
}

pub fn report_line() -> String {
    report_words(dlssfg::requested(), dlssfg::running().map(dlssfg::Generator::name), dlssfg::generated_each())
}

fn report_words(asked: bool, running: Option<&str>, each: u32) -> String {
    match running {
        Some(name) if each > 0 => format!("{name}, {}x", each + 1),
        _ if asked => "asked, not generating".to_owned(),
        _ => "off".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{report_words, title_menu_open, title_menu_paused};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn generation_pauses_while_a_menu_of_the_title_is_open() {
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), "generation_pauses_while_a_menu_of_the_title_is_open", false);
            return;
        }
        assert!(!title_menu_paused());
        title_menu_open(true);
        assert!(title_menu_paused());
        title_menu_open(false);
        assert!(!title_menu_paused());
    }

    #[test]
    fn a_report_says_off_only_when_nothing_was_asked_and_nothing_generates() {
        assert_eq!(report_words(false, None, 0), "off");
        assert_eq!(report_words(true, None, 0), "asked, not generating");
        assert_eq!(report_words(true, Some("DLSS"), 0), "asked, not generating");
        assert_eq!(report_words(true, Some("DLSS"), 3), "DLSS, 4x");
        assert_eq!(report_words(false, Some("FSR"), 1), "FSR, 2x");
    }
}
