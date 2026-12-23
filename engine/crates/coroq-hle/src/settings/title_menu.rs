// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;

use super::{Opt, Pick, State, hdr_refresh, menu};
use crate::modules::input::gameinput::leave_menu;

pub(super) const SWITCH: &str = "COROQ_TITLE_MENU_PICKS";
const PEAK: &str = "hdr_peak_brightness";
const WRITTEN_TOGETHER: [&str; 3] = [PEAK, hdr_refresh::KEY, "hdr_brightness"];

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var(SWITCH).map_or(true, |v| v.trim() != "0"));

struct Row {
    i: usize,
    pick: Pick,
    value: Option<f64>,
    given: Option<f64>,
}

#[derive(Default)]
pub(super) struct TitleMenu {
    page: Option<Vec<Row>>,
    picked: Vec<usize>,
    own_peak: bool,
    peak_given_up: bool,
}

fn shared(key: &str) -> bool {
    key == "gamma" || WRITTEN_TOGETHER.contains(&key)
}

impl TitleMenu {
    pub(super) fn turn(&mut self, opts: &[Opt], open: bool) {
        if !open {
            self.page = None;
        } else if self.page.is_none() {
            let rows = opts.iter().enumerate().filter(|(_, o)| o.env.is_none() && shared(o.def.key));
            self.page = Some(rows.map(|(i, o)| Row { i, pick: o.wanted, value: o.value(), given: o.value() }).collect());
        }
    }

    pub(super) fn peak(&mut self, own: bool) {
        self.peak_given_up = own && !self.own_peak;
        self.own_peak = own;
    }

    pub(super) fn takes(&mut self, i: usize, o: &mut Opt, was: f64) -> bool {
        let Some(row) = self.page.iter_mut().flatten().find(|row| row.i == i) else { return false };
        let was = if o.def.key == hdr_refresh::KEY { hdr_refresh::title_value(was) } else { was };
        let own = self.own_peak && o.def.key == PEAK;
        let left_alone = if own {
            !self.peak_given_up || o.wanted.is_none()
        } else {
            o.value() == Some(was) || (row.given.replace(was) == Some(was) && WRITTEN_TOGETHER.contains(&o.def.key))
        };
        if left_alone {
            return false;
        }
        let to = if own {
            None
        } else if row.value == Some(was) {
            row.pick
        } else {
            o.def.choices.iter().position(|c| c.value == was)
        };
        (o.wanted, o.running, o.queued, o.title) = (to, to, None, Some(was));
        if !self.picked.contains(&i) {
            self.picked.push(i);
        }
        true
    }
}

pub(super) fn page_open() -> bool {
    *ON && leave_menu::page_open()
}

pub(super) fn look(s: &mut State) {
    s.title_menu.turn(&s.opts, page_open());
    let picks: Vec<_> = std::mem::take(&mut s.title_menu.picked).into_iter().map(|i| (i, s.opts[i].wanted)).collect();
    if !picks.is_empty() {
        menu::keep_title_picks(s, picks);
    }
}

#[cfg(test)]
mod tests {
    use coroq_game::settings::PLAYER_OPTIONS;

    use super::*;

    struct Title {
        menu: TitleMenu,
        opts: Vec<Opt>,
    }

    impl Title {
        fn started() -> Title {
            let own = |key: &str| if key == "gamma" { 15. } else if key == PEAK { 1000. } else { 50. };
            let rows = PLAYER_OPTIONS.iter().filter(|def| shared(def.key));
            let opts = rows.map(|def| Opt { title: Some(own(def.key)), ..super::super::first(def) }).collect();
            Title { menu: TitleMenu::default(), opts }
        }

        fn page(&mut self, open: bool) {
            self.menu.turn(&self.opts, open);
        }

        fn at(&self, key: &str) -> usize {
            self.opts.iter().position(|o| o.def.key == key).unwrap()
        }

        fn f10(&mut self, key: &str, value: f64) {
            let i = self.at(key);
            let pick = self.opts[i].def.choices.iter().position(|c| c.value == value);
            assert!(pick.is_some(), "{key} {value}");
            (self.opts[i].wanted, self.opts[i].running) = (pick, pick);
        }

        fn gives(&mut self, key: &str, value: f64) -> bool {
            let i = self.at(key);
            self.menu.takes(i, &mut self.opts[i], value)
        }

        fn chosen(&self, key: &str) -> Option<f64> {
            let o = &self.opts[self.at(key)];
            assert_eq!(o.wanted, o.running);
            o.wanted.map(|k| o.def.choices[k].value)
        }
    }

    #[test]
    fn a_step_of_a_slider_of_the_title_is_a_choice_like_one_of_f10() {
        for (key, value) in [("gamma", 16.), (PEAK, 1200.), (hdr_refresh::KEY, 45.), ("hdr_brightness", 60.)] {
            let mut title = Title::started();
            title.page(true);
            assert!(title.gives(key, value), "{key}");
            assert_eq!(title.chosen(key), Some(value));
            assert_eq!(title.menu.picked, [title.at(key)]);
        }
    }

    #[test]
    fn a_value_the_title_gives_with_its_page_closed_is_not_a_choice() {
        let mut title = Title::started();
        title.f10("gamma", 20.);
        assert!(!title.gives("gamma", 15.));
        title.page(true);
        title.page(false);
        assert!(!title.gives("gamma", 15.));
        assert_eq!(title.chosen("gamma"), Some(20.));
        assert!(title.menu.picked.is_empty());
    }

    #[test]
    fn the_last_choice_wins_on_either_side() {
        let mut title = Title::started();
        title.f10("hdr_brightness", 70.);
        title.page(true);
        assert!(title.gives("hdr_brightness", 75.));
        title.f10("hdr_brightness", 30.);
        assert!(!title.gives("hdr_brightness", 75.));
        assert_eq!(title.chosen("hdr_brightness"), Some(30.));
        assert!(title.gives("hdr_brightness", 80.));
        assert_eq!(title.chosen("hdr_brightness"), Some(80.));
    }

    #[test]
    fn the_brightness_goes_back_to_a_step_the_title_already_gave() {
        let mut title = Title::started();
        title.page(true);
        assert!(title.gives("gamma", 16.));
        title.f10("gamma", 17.);
        assert!(title.gives("gamma", 16.));
        assert_eq!(title.chosen("gamma"), Some(16.));
    }

    #[test]
    fn a_value_held_by_the_environment_is_never_taken() {
        let mut title = Title::started();
        let i = title.at("gamma");
        title.opts[i].env = Some(("25".into(), 25.));
        title.page(true);
        assert!(!title.gives("gamma", 16.));
        assert_eq!((title.opts[i].value(), title.opts[i].wanted), (Some(25.), None));
        assert!(title.menu.picked.is_empty());
    }

    #[test]
    fn a_slider_given_up_brings_the_former_choice_back() {
        for former in [None, Some(20.)] {
            let mut title = Title::started();
            if let Some(value) = former {
                title.f10("gamma", value);
            }
            title.page(true);
            let start = former.unwrap_or(15.);
            assert!(title.gives("gamma", start + 1.) && title.gives("gamma", start));
            assert_eq!(title.chosen("gamma"), former);
            assert_eq!(title.opts[title.at("gamma")].value(), Some(start));
        }
    }

    #[test]
    fn a_value_our_list_does_not_have_stays_the_title_s_own() {
        let mut title = Title::started();
        title.f10(hdr_refresh::KEY, 20.);
        title.page(true);
        assert!(title.gives(hdr_refresh::KEY, 53.));
        assert_eq!(title.chosen(hdr_refresh::KEY), None);
        assert_eq!(title.opts[title.at(hdr_refresh::KEY)].value(), Some(53.));
    }

    #[test]
    fn the_peak_the_title_reads_from_the_screen_is_not_a_choice() {
        let mut title = Title::started();
        title.f10(PEAK, 1000.);
        title.menu.peak(true);
        title.page(true);
        title.menu.peak(true);
        assert!(!title.gives(PEAK, 800.));
        assert_eq!(title.chosen(PEAK), Some(1000.));
        title.menu.peak(false);
        assert!(title.gives(PEAK, 1200.));
        assert_eq!(title.chosen(PEAK), Some(1200.));
    }

    #[test]
    fn the_peak_given_back_to_the_screen_in_the_title_menu_is_no_longer_ours() {
        for given_back in [1000., 1200.] {
            let mut title = Title::started();
            title.menu.peak(true);
            title.page(true);
            title.menu.peak(false);
            assert!(title.gives(PEAK, 1200.));
            title.menu.peak(true);
            assert!(title.gives(PEAK, given_back));
            assert_eq!(title.chosen(PEAK), None);
            assert_eq!(title.opts[title.at(PEAK)].value(), Some(given_back));
            title.f10(PEAK, 1400.);
            title.menu.peak(true);
            assert!(!title.gives(PEAK, 1000.));
            assert_eq!(title.chosen(PEAK), Some(1400.));
        }
    }
}
