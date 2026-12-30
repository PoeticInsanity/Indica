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
pub mod losses;
pub mod offer;
mod runtime_middle;
pub mod segment;
pub(crate) mod streamline;
pub mod swap_maker;
pub(crate) mod trace;
pub mod unlocker;
pub mod world_first;
pub mod xefg;
pub mod xefg_mfg;

pub fn another_presents() -> bool {
    streamline::live() || xefg::live() || fsrswap::taken()
}

pub(crate) fn another_generates() -> bool {
    streamline::live() || xefg::live() || fsrswap::generates()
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

pub(crate) fn waits_after_loading() -> bool {
    streamline::waits_after_loading()
}

pub(crate) fn pause_of_the_title() -> (&'static str, &'static str) {
    if waits_after_loading() {
        ("paused_after_loading", "a loading screen, or the world is not back from one for long enough")
    } else {
        ("paused_menu", "a title menu is open")
    }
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

pub(crate) fn stood() -> String {
    let by = if streamline::live() {
        "Streamline"
    } else if xefg::live() {
        "the swap chain of XeSS"
    } else if fsrswap::taken() {
        "the swap chain of FSR"
    } else {
        "the engine"
    };
    stood_by(report_line(), dlssfg::running().map(|_| by), dlssfg::left_the_last_alone())
}

fn stood_by(told: String, by: Option<&str>, alone: Option<bool>) -> String {
    let Some(by) = by else { return told };
    let last = match alone {
        Some(true) => "; the title's last picture went to the window alone",
        Some(false) => "; the title's last picture went with generated ones",
        None => "",
    };
    format!("{told}, by {by}{last}")
}

#[cfg(test)]
mod tests {
    use super::{pause_of_the_title, report_words, stood_by, title_menu_open, title_menu_paused, world_first};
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
        world_first::after_loading_for_test(true);
        assert!(title_menu_paused());
        assert_eq!(pause_of_the_title().0, "paused_after_loading");
        title_menu_open(true);
        assert_eq!(pause_of_the_title(), ("paused_menu", "a title menu is open"), "the menu is what the player sees");
        world_first::after_loading_for_test(false);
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

    #[test]
    fn a_lost_card_s_report_says_whether_the_last_picture_had_generated_ones() {
        let told = |alone| stood_by("DLSS, 2x".to_owned(), Some("the engine"), alone);
        assert_eq!(told(Some(true)), "DLSS, 2x, by the engine; the title's last picture went to the window alone");
        assert_eq!(told(Some(false)), "DLSS, 2x, by the engine; the title's last picture went with generated ones");
        assert_eq!(told(None), "DLSS, 2x, by the engine");
        assert_eq!(stood_by("off".to_owned(), None, Some(true)), "off");
    }
}
