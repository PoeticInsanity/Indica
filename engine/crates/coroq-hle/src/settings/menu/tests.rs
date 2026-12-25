// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::{GuestFunction, GuestSettingsManager};
use coroq_game::settings::PLAYER_OPTIONS;
use coroq_gpu::overlay::menu::{Control, Kind, Passage, Timing};
use coroq_gpu::presentation::display::set_title_output;
use coroq_gpu::presentation::framegen::offer::{self, Tier};

use super::super::{Opt, bindings::Action, editor, profile_text::VehicleKind, switches::SWITCHES};
use super::model::{Look, card, choices::stored, input_rows::InputRow};
use super::placement::{items_of, table};
use super::*;
use crate::modules::input::gameinput::truekeys::{self, Phase};

const NOWHERE: GuestFunction = GuestFunction { rva: 0, entry: &[], rip_relative: &[] };

pub(super) static MANAGER: GuestSettingsManager = GuestSettingsManager {
    apply: NOWHERE,
    update: NOWHERE,
    needs_update: NOWHERE,
    current_at: 0,
    pending_flag_at: 0,
    restart_flag_at: 0,
    set_slot: 0,
    world_lod_scale: 0,
    open_page: 0,
    saved_in: "",
    hdr_peak_chosen_at: 0x480,
};

pub(super) fn menu() -> State {
    offer::tier();
    let opt = |def| Opt { def, wanted: None, running: None, queued: None, title: Some(1.), env: None };
    let mut s = State {
        opts: PLAYER_OPTIONS.iter().map(opt).collect(),
        menu: Menu::closed(),
        manager: Some(&MANAGER),
        live: true,
        applied: false,
        lod_put: None,
        title_menu: Default::default(),
    };
    open(&mut s, None);
    s
}

fn press(s: &mut State, act: u32) {
    nav::act(s, act);
}

fn turned_to(s: &mut State, page: usize) {
    while s.menu.page != page {
        press(s, NEXT_PAGE);
    }
}

fn rows(s: &State) -> Vec<Item> {
    nav::laid(s).slots.iter().filter(|slot| slot.takes_focus()).map(|slot| slot.item).collect()
}

fn focused(s: &State) -> Item {
    s.menu.focus.expect("a row in focus")
}

fn all_items(s: &State) -> Vec<Item> {
    let mut items = Vec::new();
    for id in table().groups.iter().flat_map(|group| &group.rows) {
        items_of(s, id, &mut items);
    }
    items
}

pub(super) fn that_waits(s: &State) -> Item {
    let waits = |item: &Item| matches!(*item, Item::Setting(i) if model::timing::heavy(s, i));
    let free = |item: &Item| model::visible(s, *item) && model::reason(s, *item).is_none();
    let steps = |item: &Item| model::choices(s, *item).is_some_and(|c| c.look == Look::Levels && c.names.len() > 3);
    all_items(s).into_iter().find(|item| waits(item) && free(item) && steps(item)).expect("a row that waits for a pause")
}

#[test]
fn only_the_page_of_the_panel_leaves_room_for_a_sample_of_it() {
    let mut s = menu();
    for (page, &label) in table().pages.iter().enumerate() {
        turned_to(&mut s, page);
        assert_eq!(view::sheet(&s).sets_panel, label == "menu.tab.overlay", "{label}");
    }
    nav::go_to(&mut s, Item::Corner);
    assert!(view::sheet(&s).sets_panel && view::see_offered(&s));
    press(&mut s, FIND);
    assert!(s.menu.search.is_some() && !view::sheet(&s).sets_panel);
}

#[test]
fn down_goes_through_every_row_then_to_quit_and_back_to_the_first() {
    for page in 0..table().pages.len() {
        let mut s = menu();
        nav::expand_all(&mut s);
        turned_to(&mut s, page);
        let all = rows(&s);
        let mut seen = vec![focused(&s)];
        while s.menu.zone == Zone::Page {
            press(&mut s, DOWN);
            if s.menu.zone == Zone::Page {
                seen.push(focused(&s));
            }
            assert!(seen.len() <= all.len(), "page {page}");
        }
        assert_eq!(seen, all, "page {page}");
        assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Quit), "page {page}");
        press(&mut s, DOWN);
        assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, all[0]), "page {page}");
        press(&mut s, UP);
        assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Quit), "page {page}");
        press(&mut s, UP);
        assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, all[all.len() - 1]), "page {page}");
    }
}

#[test]
fn a_held_key_stops_at_the_ends_of_the_page() {
    let mut s = menu();
    turned_to(&mut s, placement::DISPLAY);
    let all = rows(&s);
    s.menu.again = true;
    for _ in 0..all.len() + 5 {
        press(&mut s, DOWN);
    }
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, all[all.len() - 1]));
    for _ in 0..all.len() + 5 {
        press(&mut s, UP);
    }
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, all[0]));
}

#[test]
fn the_row_in_focus_is_always_in_view() {
    let mut s = menu();
    nav::expand_all(&mut s);
    turned_to(&mut s, placement::GRAPHICS);
    for act in [DOWN, UP] {
        s.menu.again = true;
        for _ in 0..rows(&s).len() {
            press(&mut s, act);
            let laid = nav::laid(&s);
            let slot = laid.slots[laid.position(focused(&s)).unwrap()];
            let bottom = s.menu.scroll + overlay::menu::view_height(false);
            assert!(slot.y >= s.menu.scroll - 0.1 && slot.bottom() <= bottom + 0.1, "{:?}", slot.item);
        }
    }
}

#[test]
fn a_fold_opened_with_the_keys_brings_its_rows_into_view() {
    let mut s = menu();
    let view = overlay::menu::view_height(false);
    let mut moved = 0;
    for page in 0..table().pages.len() {
        turned_to(&mut s, page);
        for fold in rows(&s).into_iter().filter(|item| matches!(item, Item::Fold(_))) {
            for act in [CONFIRM, RIGHT] {
                s.menu.folds = 0;
                nav::turn_to(&mut s, page);
                nav::settle(&mut s);
                while focused(&s) != fold {
                    press(&mut s, DOWN);
                }
                let before = s.menu.scroll;
                press(&mut s, act);
                assert_eq!(focused(&s), fold);
                let laid = nav::laid(&s);
                let header = laid.slots[laid.position(fold).unwrap()];
                let well = laid.wells.iter().find(|well| well.key == fold.key()).unwrap();
                let (top, bottom) = (header.y - s.menu.scroll, well.bottom - s.menu.scroll);
                assert!(top >= -0.1 && top + header.kind.height() <= view + 0.1, "{fold:?}: its name stays in view");
                assert!(bottom <= view + 0.1 || top <= 40.1, "{fold:?}: {bottom} of {view}, its name at {top}");
                moved += usize::from(s.menu.scroll > before + 0.1);
            }
        }
    }
    assert!(moved > 0);
}

#[test]
fn back_leaves_a_fold_closes_it_then_closes_the_menu() {
    let mut s = menu();
    turned_to(&mut s, placement::GRAPHICS);
    let fold = rows(&s).into_iter().find(|item| matches!(item, Item::Fold(_))).unwrap();
    while focused(&s) != fold {
        press(&mut s, DOWN);
    }
    press(&mut s, CONFIRM);
    press(&mut s, DOWN);
    let laid = nav::laid(&s);
    let inner = laid.slots[laid.position(focused(&s)).unwrap()];
    assert!(inner.fold.is_some() && nav::deeper(&s, Some(&inner)));
    press(&mut s, BACK);
    assert_eq!(focused(&s), fold);
    press(&mut s, BACK);
    let laid = nav::laid(&s);
    assert_eq!(laid.slots[laid.position(fold).unwrap()].kind, Kind::Fold { open: false });
    assert!(s.menu.open);
    press(&mut s, BACK);
    assert!(!s.menu.open);
}

#[test]
fn the_shoulder_buttons_turn_the_pages_in_a_ring() {
    let mut s = menu();
    let pages = table().pages.len();
    for page in (1..pages).chain([0]) {
        press(&mut s, NEXT_PAGE);
        assert_eq!((s.menu.page, s.menu.zone), (page, Zone::Page));
        assert_eq!(focused(&s), rows(&s)[0]);
    }
    press(&mut s, PREV_PAGE);
    assert_eq!(s.menu.page, pages - 1);
}

#[test]
fn a_change_that_pauses_the_picture_waits_in_the_bar_until_it_is_given_up() {
    let mut s = menu();
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    assert_eq!(focused(&s), item);
    assert!(!changes::shown(&s));
    press(&mut s, RIGHT);
    assert!(changes::shown(&s) && s.menu.staged.waiting());
    press(&mut s, CHANGES);
    assert_eq!(s.menu.zone, Zone::Bar);
    let acts = changes::acts(&s);
    assert_eq!(acts.len(), 2);
    assert_eq!(s.menu.button, 1);
    press(&mut s, LEFT);
    press(&mut s, CONFIRM);
    assert!(!s.menu.staged.waiting() && !changes::shown(&s));
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, item));
}

#[test]
fn a_value_no_row_shows_is_not_counted_beside_one_that_has_a_row() {
    let mut s = menu();
    let item = that_waits(&s);
    let hidden = all_items(&s).into_iter().find_map(|other| match other {
        Item::Setting(i) if model::timing::heavy(&s, i) && !model::visible(&s, other) => Some(i),
        _ => None,
    });
    pick::hold(&mut s, vec![(hidden.expect("a setting without a row"), Some(1))]);
    let bar = |s: &State| changes::bar(s, String::new()).unwrap();
    assert_eq!(bar(&s).title, model::tr("menu.changes.one"));
    nav::go_to(&mut s, item);
    press(&mut s, RIGHT);
    assert_eq!(s.menu.staged.pending().count(), 2);
    assert_eq!((bar(&s).title, bar(&s).lines), (model::tr("menu.changes.one"), vec![model::label(&s, item)]));
    pick::discard(&mut s);
}

#[test]
fn in_the_bar_the_help_says_what_each_change_becomes() {
    let mut s = menu();
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    press(&mut s, RIGHT);
    assert!(nav::hover(&mut s, Hit::Bar) && !nav::hover(&mut s, Hit::Bar));
    assert_eq!((s.menu.zone, s.menu.button), (Zone::Bar, 1));
    let value = model::choices(&s, item).unwrap().value().to_owned();
    let row = Passage::Pair { name: model::label(&s, item), value, picked: false };
    assert_eq!(view::sheet(&s).help.passages, [view::when(Timing::Pause).unwrap(), row]);
    assert!(nav::hover(&mut s, Hit::BarButton(0)));
    assert_eq!(s.menu.button, 0);
    let at = nav::laid(&s).position(item).unwrap();
    assert!(nav::hover(&mut s, Hit::Row(at)));
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, item));
    pick::discard(&mut s);
}

#[test]
fn the_bar_comes_after_the_last_row_and_before_quit() {
    let mut s = menu();
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    press(&mut s, RIGHT);
    press(&mut s, LAST);
    let last = focused(&s);
    press(&mut s, DOWN);
    assert_eq!(s.menu.zone, Zone::Bar);
    press(&mut s, DOWN);
    assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Quit));
    press(&mut s, UP);
    assert_eq!(s.menu.zone, Zone::Bar);
    press(&mut s, UP);
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, last));
    pick::discard(&mut s);
}

#[test]
fn a_list_opens_on_the_value_and_back_leaves_it_alone() {
    let mut s = menu();
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    press(&mut s, RIGHT);
    let now = model::choices(&s, item).unwrap().now.unwrap();
    press(&mut s, CONFIRM);
    assert_eq!(s.menu.list.as_ref().map(|open| (open.item, open.focus)), Some((item, now)));
    press(&mut s, DOWN);
    press(&mut s, BACK);
    assert!(s.menu.list.is_none() && s.menu.open);
    assert_eq!(model::choices(&s, item).unwrap().now, Some(now));
    press(&mut s, CONFIRM);
    press(&mut s, LAST);
    press(&mut s, CONFIRM);
    assert!(s.menu.list.is_none());
    assert_eq!(model::choices(&s, item).unwrap().now, Some(model::choices(&s, item).unwrap().names.len() - 1));
    pick::discard(&mut s);
}

#[test]
fn quitting_and_restarting_ask_first_and_no_is_the_answer_in_focus() {
    let mut s = menu();
    press(&mut s, UP);
    press(&mut s, CONFIRM);
    assert_eq!((s.menu.question, s.menu.button), (Some(Question::Quit), 1));
    press(&mut s, BACK);
    assert_eq!((s.menu.question, s.menu.zone, s.menu.rail), (None, Zone::Rail, Spot::Quit));
    nav::go_to(&mut s, Item::Restart);
    press(&mut s, CONFIRM);
    assert_eq!((s.menu.question, s.menu.button, s.menu.zone), (Some(Question::Restart), 0, Zone::Bar));
    press(&mut s, CONFIRM);
    assert_eq!((s.menu.question, s.menu.zone, focused(&s)), (None, Zone::Page, Item::Restart));
}

#[test]
fn a_restart_button_joins_quit_only_when_it_is_asked_for() {
    let mut s = menu();
    s.menu.by_quit = true;
    press(&mut s, LAST);
    press(&mut s, DOWN);
    assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Restart));
    press(&mut s, DOWN);
    assert_eq!(s.menu.rail, Spot::Quit);
    press(&mut s, UP);
    assert_eq!(s.menu.rail, Spot::Restart);
}

#[test]
fn a_search_finds_rows_in_closed_folds_and_goes_to_them() {
    let mut s = menu();
    press(&mut s, FIND);
    for &key in b"GRASS" {
        search::type_keys(&mut s, &[key], false);
    }
    nav::settle(&mut s);
    let found = focused(&s);
    assert!(rows(&s).len() < 10 && model::label(&s, found).to_lowercase().contains("grass"));
    press(&mut s, CONFIRM);
    assert!(s.menu.search.is_none());
    assert_eq!((s.menu.page, focused(&s)), (placement::home(&s, found).unwrap().page, found));
    press(&mut s, FIND);
    press(&mut s, BACK);
    assert!(s.menu.search.is_none() && s.menu.open && s.menu.zone == Zone::Page);
}

#[test]
fn a_search_knows_each_maker_s_upscaler_and_generator() {
    let s = menu();
    let every = ["dlss", "fsr", "xess", "nvidia", "amd", "intel"];
    for (key, words) in [("upscaler", &every[..]), ("frame_generation", &every[..3]), ("frame_generator", &every[..3])] {
        let row = |item: &Item| matches!(*item, Item::Setting(i) if s.opts[i].def.key == key);
        let (labels, others) = search::texts(&s, all_items(&s).into_iter().find(row).expect(key));
        for word in words {
            assert!(search::matches(word, &others) || search::matches(word, &labels), "{key}: {word}");
        }
    }
}

#[test]
fn a_search_says_which_setting_hides_a_row_and_leads_to_it() {
    let _card = Shown::on(Tier::Rtx50);
    let mut s = menu();
    let (upscaler, mode, scale) = (setting(&s, "upscaler"), setting(&s, "upscaler_mode"), setting(&s, "render_scale"));
    put(&mut s, "upscaler_mode", Some("quality"));
    for (upscaling, by) in [("dlss", mode), ("off", upscaler)] {
        put(&mut s, "upscaler", Some(upscaling));
        let query = model::label(&s, scale);
        let rows = search::find(&s, &query);
        assert_eq!(rows.last(), Some(&scale), "{upscaling}");
        s.menu.search = Some(search::Search { query, rows, ..search::Search::default() });
        (s.menu.zone, s.menu.focus) = (Zone::Page, Some(scale));
        let now = model::choices(&s, by).unwrap().value().to_owned();
        let why = model::tell("menu.hidden", &[&model::label(&s, by), &now]);
        let sheet = view::sheet(&s);
        let row = sheet.rows.iter().find(|row| row.key == scale.key()).expect("the hidden row in the results");
        assert_eq!((&row.under, row.enabled, &row.control), (&why, false, &Control::None));
        assert_eq!(sheet.help.passages.last(), Some(&Passage::Locked(why)));
        let wanted = s.opts.iter().map(|o| o.wanted).collect::<Vec<_>>();
        for act in [LEFT, RIGHT, DEFAULT, CLEAR] {
            press(&mut s, act);
        }
        assert!(!s.menu.staged.waiting() && s.opts.iter().map(|o| o.wanted).eq(wanted), "{upscaling}: a hidden row keeps its value");
        press(&mut s, CONFIRM);
        assert_eq!((s.menu.search.is_none(), focused(&s)), (true, by), "{upscaling}");
    }
}

#[test]
fn a_search_leaves_out_what_the_card_does_not_offer() {
    for (card, upscaling, listed) in [(Tier::Rtx50, "fsr", true), (Tier::Rtx50, "dlss", true), (Tier::OtherNvidia, "fsr", false), (Tier::Amd, "fsr", false)] {
        let _card = Shown::on(card);
        let mut s = menu();
        put(&mut s, "upscaler", Some(upscaling));
        let model = Item::DlssModel;
        assert_eq!(search::find(&s, &model::label(&s, model)).contains(&model), listed, "{card:?}, {upscaling}");
        assert_eq!(model::hidden_by(&s, model).is_some(), listed && upscaling == "fsr", "{card:?}, {upscaling}");
    }
}

#[test]
fn every_list_of_search_words_belongs_to_a_row() {
    let s = menu();
    let carried: Vec<String> = all_items(&s).into_iter().flat_map(|item| search::texts(&s, item).1).collect();
    let texts: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("../locales/en.json")).expect("the English texts are JSON");
    let elsewhere = ["search.title", "search.none", "search.menu.dlss_sharpener", "search.menu.keys.native"];
    for (key, words) in texts.iter().filter(|(key, _)| key.starts_with("search.") && !elsewhere.contains(&key.as_str())) {
        assert!(carried.contains(words), "{key}: no row carries these words");
    }
}

#[test]
fn a_restart_that_is_refused_says_why_in_the_left_column_too() {
    let mut s = menu();
    (s.menu.zone, s.menu.rail) = (Zone::Rail, Spot::Restart);
    s.menu.note = Some("not written".to_owned());
    let why = Passage::Locked("not written".to_owned());
    assert_eq!(view::sheet(&s).help.passages, [why, Passage::Text(model::tr("menu.restart.help"))]);
}

#[test]
fn a_line_that_only_informs_offers_nothing_to_select() {
    let mut s = menu();
    turned_to(&mut s, table().pages.len() - 1);
    let selects = |s: &State| view::sheet(s).hints.iter().any(|hint| hint.word == model::tr("menu.hint.choose"));
    assert!(selects(&s));
    nav::expand_all(&mut s);
    press(&mut s, LAST);
    assert!(matches!(focused(&s), Item::About(_)) && !selects(&s));
}

#[test]
fn the_mouse_points_opens_and_picks() {
    let mut s = menu();
    nav::click(&mut s, Hit::Tab(placement::GRAPHICS));
    assert_eq!((s.menu.page, s.menu.zone), (placement::GRAPHICS, Zone::Rail));
    let laid = nav::laid(&s);
    let fold = laid.slots.iter().position(|slot| matches!(slot.kind, Kind::Fold { .. })).unwrap();
    assert!(nav::hover(&mut s, Hit::Row(fold)) && !nav::hover(&mut s, Hit::Row(fold)));
    assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, laid.slots[fold].item));
    nav::click(&mut s, Hit::Row(fold));
    assert_eq!(nav::laid(&s).slots[fold].kind, Kind::Fold { open: true });
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    let at = nav::laid(&s).position(item).unwrap();
    nav::click(&mut s, Hit::More(at));
    assert!(s.menu.staged.waiting());
    nav::click(&mut s, Hit::BarButton(0));
    assert!(!s.menu.staged.waiting());
    nav::click(&mut s, Hit::Value(at));
    assert!(s.menu.list.is_some());
    nav::click(&mut s, Hit::Row(at));
    assert!(s.menu.list.is_none() && s.menu.open);
    nav::click(&mut s, Hit::Outside);
    assert!(!s.menu.open);
}

#[test]
fn while_the_menu_steps_aside_only_the_value_moves() {
    let mut s = menu();
    let item = that_waits(&s);
    nav::go_to(&mut s, item);
    s.menu.see = true;
    press(&mut s, DOWN);
    press(&mut s, BACK);
    assert_eq!((focused(&s), s.menu.open), (item, true));
    press(&mut s, RIGHT);
    assert!(s.menu.staged.waiting());
    pick::discard(&mut s);
}

#[test]
fn under_the_output_a_line_says_which_one_plays_when_it_is_not_the_chosen_one() {
    use crate::modules::media::audio_start;
    let mut s = menu();
    let group = table().groups.iter().find(|group| group.rows.contains(&"audio.device")).expect("a group for the sound");
    turned_to(&mut s, group.page);
    let look = |s: &State| {
        let row = view::sheet(s).rows.into_iter().find(|row| row.key == Item::SoundDevice.key()).expect("a row for the output");
        let laid = nav::laid(s);
        let after = laid.position(Item::SoundDevice).expect("a place for the output") + 1;
        (row, model::facts(s, Item::SoundDevice).join(" "), laid.slots[after].y)
    };
    let (row, why, next) = look(&s);
    assert_eq!((row.kind, row.under.as_str(), why.as_str()), (Kind::Row, "", ""));
    for (plays, refused) in [("Headphones", "HDMI"), ("Headphones", ""), ("", "HDMI"), ("", "")] {
        audio_start::show(Some((plays, refused)));
        let (row, why, moved) = look(&s);
        assert_eq!(row.kind, Kind::Noted);
        assert!(!row.under.is_empty() && row.under.contains(plays) && !row.under.contains("HDMI"), "{}", row.under);
        assert!(why.contains(refused) && !why.contains("Headphones"), "{why}");
        assert_eq!(why.is_empty(), plays == "Headphones" && refused.is_empty());
        assert_eq!(moved - next, Kind::Noted.height() - Kind::Row.height());
    }
    audio_start::show(None);
    assert_eq!(look(&s).0.kind, Kind::Row);
}

#[test]
fn off_comes_first_wherever_it_is_a_choice() {
    let s = menu();
    for item in all_items(&s) {
        let Some(choices) = model::choices(&s, item) else { continue };
        let off = choices.names.iter().position(|name| *name == tr("off"));
        assert!(off.is_none_or(|at| at == 0), "{} {:?}", model::label(&s, item), choices.names);
        let mut places: Vec<usize> = (0..choices.names.len()).map(|k| stored(item, k)).collect();
        places.sort_unstable();
        assert!(places.iter().copied().eq(0..choices.names.len()), "{}", model::label(&s, item));
    }
}

#[test]
fn a_row_stored_with_off_first_keeps_the_order_of_the_contract() {
    let order = |item| [0, 1, 2].map(|k| stored(item, k));
    let haptics = SWITCHES.iter().position(|switch| switch.key == "ps5_feel").unwrap();
    assert_eq!(order(Item::Switch(haptics as u8)), [0, 1, 2]);
    assert_eq!(order(Item::Hdr), [2, 1, 0]);
}

#[test]
fn figures_rise_whatever_the_default_is_and_names_keep_their_order() {
    let shown = |key: &str| {
        let at = SWITCHES.iter().position(|switch| switch.key == key).expect("a switch of that name");
        (0..SWITCHES[at].words.len()).map(|k| SWITCHES[at].words[stored(Item::Switch(at as u8), k)]).collect::<Vec<_>>()
    };
    assert_eq!(shown("dlss_nr_strength"), ["20", "40", "60", "80", "100"]);
    assert_eq!(shown("dlss_nr_scale"), ["25", "50", "75", "100"]);
    assert_eq!(shown("rt_probes"), ["8", "16", "32"]);
    assert_eq!(shown("tree_distance"), ["100%", "150%", "200%", "300%", "400%"]);
    assert_eq!(shown("dlss_nr_style"), ["1", "0", "2"], "Natural, Standard, Cinematic");
}

#[test]
fn a_gauge_lights_nothing_at_the_first_value_that_means_none() {
    let s = menu();
    for item in all_items(&s) {
        let Some((choices, (lit, all))) = model::choices(&s, item).and_then(|c| c.gauge.map(|gauge| (c, gauge))) else { continue };
        assert!(lit <= all && all > 1, "{}", model::label(&s, item));
        if choices.now == Some(0) && choices.names[0] == tr("off") {
            assert_eq!(lit, 0, "{}", model::label(&s, item));
        }
    }
}

#[test]
fn the_texture_budget_of_a_first_start_leaves_no_key() {
    let s = menu();
    let written = |k| pick::of(&s, Item::TextureBudget, k).map(|change| change.fields);
    assert_eq!(written(0), Some(vec![("texture_budget".to_owned(), None)]));
    assert_eq!(written(1), Some(vec![("texture_budget".to_owned(), Some("reduced".into()))]));
    assert_eq!(written(3), None);
}

#[test]
fn the_texture_sharpness_is_written_by_its_word_and_waits_for_nothing() {
    let s = menu();
    let choices = model::choices(&s, Item::TextureSharpness).unwrap();
    assert_eq!(choices.names, ["off", "menu.texture_sharpness.soft", "menu.texture_sharpness.sharp"].map(tr));
    let written = |k| pick::of(&s, Item::TextureSharpness, k).map(|change| change.fields);
    for (k, word) in ["off", "soft", "sharp"].into_iter().enumerate() {
        assert_eq!(written(k), Some(vec![("texture_sharpness".to_owned(), Some(word.into()))]));
    }
    assert_eq!(written(3), None);
    assert_eq!(crate::settings::graphics_live::key("texture_sharpness"), crate::settings::graphics_live::Key::Live);
}

#[test]
fn the_panel_background_has_its_own_default_among_its_steps() {
    use crate::settings::profile::{Profile, opacity_percent};
    let own = Profile::default().opacity;
    let steps = model::choices::opacity_steps(own);
    assert!(steps.contains(&own) && steps.windows(2).all(|pair| pair[0] < pair[1]), "{steps:?}");
    assert!(steps.iter().all(|&v| v % 5 == 0 || v == own), "{steps:?}");
    for now in [opacity_percent(0), 73, 100] {
        let steps = model::choices::opacity_steps(now);
        assert!(steps.contains(&now) && steps.contains(&own), "{now}: {steps:?}");
    }
}

#[test]
fn what_the_limit_counts_is_chosen_right_under_it_on_both_pages() {
    let mut s = menu();
    let limit = model::option(&s, "frame_rate").expect("the frame rate limit");
    let pages: Vec<usize> = (0..table().pages.len())
        .filter(|&page| placement::page(&s, page).position(Item::Setting(limit)).is_some())
        .collect();
    assert_eq!(pages.len(), 2, "the quick settings and the graphics");
    for (word, counts) in [(None, false), (Some("unlocked"), false), (Some("30"), true), (Some("60"), true), (Some("75"), true), (Some("144"), true)] {
        s.opts[limit].wanted = word.map(|word| s.opts[limit].def.choices.iter().position(|c| c.text == word).unwrap());
        for &page in &pages {
            let laid = placement::page(&s, page);
            let at = laid.position(Item::Setting(limit)).unwrap();
            assert_eq!(laid.slots[at + 1].item == Item::CapFrames, counts, "{word:?} on page {page}");
        }
    }
    s.opts[limit].env = Some(("60".to_owned(), 60.));
    assert!(placement::page(&s, pages[0]).position(Item::CapFrames).is_none());
}

struct Shown;

impl Shown {
    fn on(card: Tier) -> Shown {
        card::shown_as(Some(card));
        Shown
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        card::shown_as(None);
    }
}

struct Output {
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Output {
    fn of(size: [u32; 2]) -> Output {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let held = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        set_title_output(size);
        Output { _held: held }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        set_title_output([0, 0]);
    }
}

struct TrueKeys;

impl TrueKeys {
    fn found(phase: Phase) -> TrueKeys {
        truekeys::found_as(Some(phase));
        TrueKeys
    }
}

impl Drop for TrueKeys {
    fn drop(&mut self) {
        truekeys::found_as(None);
    }
}

struct OwnWait;

impl OwnWait {
    fn offered() -> OwnWait {
        card::own_wait_as(Some(true));
        OwnWait
    }
}

impl Drop for OwnWait {
    fn drop(&mut self) {
        card::own_wait_as(None);
    }
}

fn put(s: &mut State, key: &str, word: Option<&str>) {
    let i = model::option(s, key).expect("a setting of that name");
    s.opts[i].wanted = word.map(|word| s.opts[i].def.choices.iter().position(|c| c.text == word).expect("a choice of that name"));
}

fn trace_rays(s: &mut State, on: bool) {
    s.menu.launch = Some(editor::Launch { rt_off: !on, ..model::launch(s) });
}

fn setting(s: &State, key: &str) -> Item {
    Item::Setting(model::option(s, key).expect("a setting of that name"))
}

#[test]
fn an_upscaler_left_alone_is_the_one_the_card_takes() {
    let mut s = menu();
    put(&mut s, "upscaler", None);
    let row = setting(&s, "upscaler");
    for (card, own) in [(Tier::Rtx50, "DLSS"), (Tier::Rtx20, "DLSS"), (Tier::OtherNvidia, "FSR"), (Tier::Amd, "FSR"), (Tier::Intel, "XeSS")] {
        let _card = Shown::on(card);
        let choices = model::choices(&s, row).unwrap();
        assert_eq!(choices.now.map(|k| choices.names[k].as_str()), Some(own), "{card:?}");
    }
}

#[test]
fn the_generator_and_its_automatic_mode_stay_in_sight_with_generation_off() {
    for (card, own) in [(Tier::Rtx50, "DLSS"), (Tier::Rtx40, "DLSS"), (Tier::Rtx30, "DLSS"), (Tier::Amd, "FSR"), (Tier::Intel, "XeSS")] {
        let _card = Shown::on(card);
        let mut s = menu();
        let generator = setting(&s, "frame_generator");
        let value = |s: &State| model::choices(s, generator).unwrap().value().to_owned();
        for word in ["off", "2x"] {
            put(&mut s, "frame_generation", Some(word));
            assert!(model::visible(&s, generator) && model::visible(&s, Item::FgAuto), "{card:?}, {word}");
            assert!(model::reason(&s, generator).is_none() && model::reason(&s, Item::FgAuto).is_none(), "{card:?}, {word}");
            assert_eq!(value(&s), own, "{card:?}, {word}");
            put(&mut s, "frame_generator", Some("xess"));
            assert_eq!(value(&s), "XeSS", "{card:?}, {word}");
            put(&mut s, "frame_generator", None);
        }
    }
    let _card = Shown::on(Tier::Rtx30);
    let mut s = menu();
    s.menu.launch = Some(editor::Launch { fg_route: false, ..model::launch(&s) });
    assert_eq!(model::choices(&s, setting(&s, "frame_generator")).unwrap().value(), "FSR");
}

#[test]
fn a_level_of_several_settings_is_mixed_only_when_they_are_known_to_differ() {
    let mut s = menu();
    for (at, together) in table().together.iter().enumerate() {
        let said = |s: &State| model::choices(s, Item::Together(at as u8)).unwrap().value().to_owned();
        let (first, last) = (&together.levels[0], together.levels.last().unwrap());
        for &(i, _) in &first.values {
            s.opts[i].title = None;
        }
        assert_eq!(said(&s), model::tr("menu.hint.default"), "{}: the game has said nothing yet", together.name);
        let (one, k) = last.values[0];
        s.opts[one].wanted = Some(k);
        assert_eq!(said(&s), model::tr("menu.mixed"), "{}: one of them chosen", together.name);
        s.opts[one].wanted = None;
        for &(i, k) in &first.values {
            s.opts[i].title = Some(s.opts[i].def.choices[k].value);
        }
        assert_eq!(said(&s), model::tr(&format!("choice.{}", first.word)), "{}: the lowest level of the game", together.name);
        s.opts[one].title = Some(s.opts[one].def.choices[k].value);
        assert_eq!(said(&s), model::tr("menu.mixed"), "{}: the game's own differ", together.name);
    }
}

#[test]
fn the_choices_that_wait_are_judged_together() {
    let _card = Shown::on(Tier::Rtx50);
    let mut s = menu();
    put(&mut s, "frame_generator", Some("fsr"));
    let pick = |s: &State, key: &str, word: &str| {
        let i = model::option(s, key).expect("a setting of that name");
        (i, s.opts[i].def.choices.iter().position(|c| c.text == word))
    };
    let (dlss, fsr, four) =
        (pick(&s, "frame_generator", "dlss"), pick(&s, "frame_generator", "fsr"), pick(&s, "frame_generation", "4x"));
    pick::hold(&mut s, vec![dlss, four]);
    assert_eq!(pick::offered(&s), (vec![dlss, four], Vec::new()));
    pick::hold(&mut s, vec![fsr]);
    let (given, locked) = pick::offered(&s);
    assert!(given.is_empty() && matches!(&locked[..], [(i, why)] if *i == four.0 && why.contains("FSR")), "{given:?} {locked:?}");
    pick::discard(&mut s);
}

#[test]
fn the_internal_resolution_stays_in_sight_where_it_is_that_of_ultra_quality() {
    let _card = Shown::on(Tier::Rtx40);
    let mut s = menu();
    let (mode, scale) = (setting(&s, "upscaler_mode"), setting(&s, "render_scale"));
    put(&mut s, "upscaler", Some("dlss"));
    put(&mut s, "upscaler_mode", Some("custom"));
    for (word, name) in [("76%", "choice.custom"), ("77%", "choice.ultra_quality"), ("78%", "choice.custom")] {
        put(&mut s, "render_scale", Some(word));
        assert!(model::visible(&s, scale), "{word}");
        assert_eq!(model::choices(&s, mode).unwrap().value(), model::tr(name), "{word}");
    }
    put(&mut s, "upscaler_mode", Some("quality"));
    assert!(!model::visible(&s, scale));
}

#[test]
fn the_upscaling_mode_opens_as_a_list_with_the_size_each_mode_renders() {
    let _card = Shown::on(Tier::Rtx40);
    let mut s = menu();
    put(&mut s, "upscaler", Some("dlss"));
    put(&mut s, "upscaler_mode", Some("quality"));
    let mode = setting(&s, "upscaler_mode");
    let index = model::option(&s, "upscaler_mode").unwrap();
    let list = |s: &State| view::sheet(s).list.expect("an open list");
    let told = |s: &State, pair: bool| {
        let one = |passage: &&Passage| if pair { matches!(passage, Passage::Pair { .. }) } else { matches!(passage, Passage::Locked(_)) };
        view::sheet(s).help.passages.iter().filter(one).count()
    };
    let _output = Output::of([2560, 1440]);
    nav::go_to(&mut s, mode);
    let row = view::sheet(&s).rows.into_iter().find(|row| row.focused).expect("the mode in focus");
    assert_eq!(row.control, Control::List { value: tr("choice.quality"), figures: false });
    assert_eq!(told(&s, true), 6);
    press(&mut s, CONFIRM);
    let shown = list(&s);
    let names = ["ultra_performance", "performance", "balanced", "quality", "ultra_quality", "dlaa", "custom"];
    assert_eq!(shown.entries.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>(), names.map(|name| tr(&format!("choice.{name}"))));
    assert_eq!((shown.picked, shown.focus, told(&s, true)), (Some(3), 3, 0));
    let widths: Vec<u32> = shown.entries.iter().filter_map(|entry| entry.note.split(' ').next()?.parse().ok()).collect();
    assert!(widths.len() == 6 && widths.windows(2).all(|pair| pair[0] < pair[1]) && widths[5] == 2560, "{widths:?}");
    assert!(shown.entries.iter().all(|entry| entry.enabled) && shown.entries[6].note.is_empty());
    let given = pick::of(&s, mode, 2).unwrap();
    let word = |&(i, to): &(usize, Pick)| (i == index).then(|| to.map(|k| s.opts[i].def.choices[k].text))?;
    assert_eq!((given.picks.iter().filter_map(word).collect::<Vec<_>>(), given.fields), (vec!["balanced"], Vec::new()));
    press(&mut s, UP);
    press(&mut s, BACK);
    assert!(s.menu.list.is_none() && s.menu.open && !s.menu.staged.waiting());
    set_title_output([7680, 4320]);
    press(&mut s, CONFIRM);
    let held = list(&s);
    assert!(!held.entries[5].enabled && held.entries[5].note.is_empty() && held.entries[1].enabled && !held.entries[1].note.is_empty());
    let at = nav::laid(&s).position(mode).unwrap();
    assert!(nav::hover(&mut s, Hit::Entry(5)));
    assert_eq!(told(&s, false), 1);
    press(&mut s, CONFIRM);
    assert_eq!((told(&s, false), list(&s).focus), (1, 5));
    nav::click(&mut s, Hit::Entry(5));
    assert_eq!((told(&s, false), list(&s).focus), (1, 5));
    assert_eq!(s.opts[index].text(model::wanted(&s, index)), "quality");
    nav::click(&mut s, Hit::Value(at));
    assert!(s.menu.list.is_none() && s.menu.open);
}

#[test]
fn each_scale_of_the_title_says_the_size_it_renders() {
    let _card = Shown::on(Tier::Rtx40);
    let mut s = menu();
    put(&mut s, "upscaler", Some("off"));
    put(&mut s, "scaling_mode", Some("3/4"));
    let scale = setting(&s, "scaling_mode");
    let _output = Output::of([3440, 1440]);
    nav::go_to(&mut s, scale);
    let mut told = Vec::new();
    for passage in view::sheet(&s).help.passages {
        if let Passage::Pair { name, value, picked } = passage {
            told.push((name, value, picked));
        }
    }
    let line = |name: &str, value: &str, picked: bool| (name.to_owned(), value.to_owned(), picked);
    assert_eq!(told.len(), 11, "{told:?}");
    assert_eq!(told[..3], [line("1/2", "1728 \u{d7} 720", false), line("2/3", "2304 \u{d7} 960", false), line("3/4", "2592 \u{d7} 1088", true)]);
    assert_eq!(told[10], line("1/1", "3440 \u{d7} 1440", false));
}

#[test]
fn choices_between_names_open_as_a_list_and_no_figures_do() {
    let _card = Shown::on(Tier::Rtx40);
    let mut s = menu();
    let mut items = all_items(&s);
    items.sort_by_key(|item| item.key());
    items.dedup();
    let keys = ["resolution", "upscaler_mode"].map(|key| setting(&s, key));
    let named = ["fsr_version", "rr_model", "rt_tuning", "truekeys"];
    let switches = named.map(|key| Item::Switch(SWITCHES.iter().position(|sw| sw.key == key).unwrap() as u8));
    let inputs = [InputRow::SprintMode, InputRow::Touchpad].into_iter().chain(VehicleKind::ALL.map(InputRow::Camera)).map(Item::Input);
    let system = [Item::DlssModel, Item::Cores, Item::Ecores, Item::Corner, Item::BenchPlace, Item::SoundDevice, Item::Language];
    let pads = [Item::KeyContext, Item::PadContext, Item::IgnoreKbm, Item::VehicleCamera, Item::PadMenu, Item::Prompts];
    let wanted: Vec<Item> = keys.into_iter().chain(switches).chain(inputs).chain(system).chain(pads).collect();
    let figures = |name: &String| name.chars().any(|c| c.is_ascii_digit());
    for item in items {
        let Some(all) = model::choices(&s, item) else { continue };
        assert_eq!(all.look == Look::List, wanted.contains(&item), "{}: {:?}", model::label(&s, item), all.names);
        let stepped = all.look == Look::Steps && all.names.len() > 1;
        assert!(!stepped || all.names.iter().any(figures), "{}: {:?}", model::label(&s, item), all.names);
    }
    for item in [Item::Cores, Item::BenchPlace, Item::Corner, Item::Prompts] {
        nav::go_to(&mut s, item);
        let before = model::choices(&s, item).unwrap();
        press(&mut s, CONFIRM);
        let list = view::sheet(&s).list.expect("an open list");
        assert_eq!(list.entries.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>(), before.names);
        assert_eq!((list.picked, Some(list.focus)), (before.now, before.now));
        press(&mut s, DOWN);
        press(&mut s, BACK);
        assert!(s.menu.list.is_none() && s.menu.open);
        assert_eq!(model::choices(&s, item).unwrap().now, before.now);
    }
}

#[test]
fn a_switch_left_to_the_title_rests_in_the_middle_and_turns_either_way() {
    let mut s = menu();
    let item = setting(&s, "vrs_enabled");
    let i = model::option(&s, "vrs_enabled").unwrap();
    let turned = |s: &State| {
        let row = view::sheet(s).rows.into_iter().find(|row| row.key == item.key()).expect("its row");
        let Control::Switch { on, .. } = row.control else { panic!("{:?}", row.control) };
        on
    };
    for (act, to) in [(LEFT, false), (RIGHT, true), (CONFIRM, true)] {
        s.opts[i] = Opt { def: s.opts[i].def, wanted: None, running: None, queued: None, title: None, env: None };
        nav::go_to(&mut s, item);
        assert_eq!(turned(&s), None);
        press(&mut s, act);
        assert_eq!(turned(&s), Some(to));
    }
}

fn arrows(s: &State, item: Item) -> [bool; 2] {
    let row = view::sheet(s).rows.into_iter().find(|row| row.key == item.key()).expect("its row");
    let Control::Stepper { less, more, .. } = row.control else { panic!("{:?}", row.control) };
    [less, more]
}

#[test]
fn nothing_is_on_the_left_of_a_value_left_to_the_game() {
    let mut s = menu();
    let now = |s: &State, item: Item| model::choices(s, item).unwrap().now;
    let shadows = table().together.iter().position(|together| together.name == "shadow_quality").unwrap();
    let members: Vec<usize> = table().together[shadows].levels[0].values.iter().map(|&(i, _)| i).collect();
    let alone = ["gamma", "directional_shadow_quality", "directional_screen_space_shadow_quality"];
    let mut rows = vec![(Item::Together(shadows as u8), members)];
    rows.extend(alone.map(|key| (setting(&s, key), vec![model::option(&s, key).unwrap()])));
    for (item, members) in rows {
        let label = model::label(&s, item);
        for i in members {
            s.opts[i] = Opt { def: s.opts[i].def, wanted: None, running: None, queued: None, title: None, env: None };
        }
        nav::go_to(&mut s, item);
        let at = nav::laid(&s).position(item).unwrap_or_else(|| panic!("{label}: no row"));
        if model::choices(&s, item).unwrap().look != Look::Segments {
            assert_eq!(arrows(&s, item), [false, true], "{label}");
        }
        for pad in [false, true] {
            s.menu.pad = pad;
            press(&mut s, LEFT);
            assert_eq!(now(&s, item), None, "{label}, controller: {pad}");
        }
        nav::click(&mut s, Hit::Less(at));
        assert_eq!(now(&s, item), None, "{label}: the pointer");
        for notches in [1, -1] {
            nav::wheel(&mut s, notches);
            assert_eq!(now(&s, item), None, "{label}: the wheel");
        }
        press(&mut s, RIGHT);
        assert_eq!(now(&s, item), Some(0), "{label}");
        press(&mut s, LEFT);
        nav::wheel(&mut s, -1);
        assert_eq!(now(&s, item), Some(0), "{label}");
        pick::discard(&mut s);
    }
}

#[test]
fn a_value_of_the_game_beyond_the_words_of_its_row_is_left_to_the_game() {
    let mut s = menu();
    let starts_from = |s: &mut State, key: &str, title: f64| {
        let i = model::option(s, key).unwrap();
        s.opts[i] = Opt { def: s.opts[i].def, wanted: None, running: None, queued: None, title: Some(title), env: None };
        let item = Item::Setting(i);
        nav::go_to(s, item);
        (item, model::choices(s, item).unwrap().value().to_owned())
    };
    for key in ["water_quality", "volumetrics_quality"] {
        let (item, said) = starts_from(&mut s, key, 4.0);
        assert_eq!(said, model::tr("menu.hint.default"), "{key}");
        assert_eq!(arrows(&s, item), [false, true], "{key}");
        assert_eq!(starts_from(&mut s, key, 2.0).1, model::tr("choice.high"), "{key}");
    }
    assert_eq!(starts_from(&mut s, "motion_blur_scale", 1.25).1, model::number("1.25"));
    assert_eq!(starts_from(&mut s, "vehicle_lod_bias", -0.75).1, model::number("-0.75"));
}

#[test]
fn a_mixed_level_steps_to_the_one_below_or_above_all_of_it() {
    let mut s = menu();
    let at = table().together.iter().position(|together| together.name == "ray_tracing_quality").unwrap();
    let (item, levels) = (Item::Together(at as u8), &table().together[at].levels);
    for pair in levels.windows(2) {
        assert!(pair[0].values.iter().zip(&pair[1].values).all(|(low, high)| low.0 == high.0 && low.1 <= high.1), "{}", pair[1].word);
    }
    let own = [
        ("bvh_quality", "high"),
        ("reflection_quality", "low"),
        ("rt_directional_shadows", "low"),
        ("rt_local_shadows", "low"),
        ("rt_lod_light_shadows", "off"),
        ("rt_dynamic_shadows", "on"),
    ];
    let mut cases = vec![(own.to_vec(), Some("low"), Some("high"))];
    let changed = |changes: &[(&'static str, &'static str)]| {
        let word = |key| changes.iter().find(|(k, _)| *k == key).map(|(_, word)| *word);
        own.iter().map(|&(key, was)| (key, word(key).unwrap_or(was))).collect::<Vec<_>>()
    };
    cases.push((changed(&[("bvh_quality", "ultra")]), Some("low"), Some("ultra")));
    cases.push((changed(&[("bvh_quality", "medium"), ("rt_dynamic_shadows", "off")]), Some("low"), Some("medium")));
    cases.push((changed(&[("reflection_quality", "ultra"), ("rt_directional_shadows", "high"), ("rt_local_shadows", "high"), ("rt_lod_light_shadows", "on")]), Some("high"), Some("ultra")));
    cases.push((changed(&[("rt_local_shadows", "")]), None, Some("high")));
    for (values, left, right) in cases {
        for (key, to) in [(LEFT, left), (RIGHT, right)] {
            for &(key, word) in &values {
                let i = model::option(&s, key).unwrap();
                let def = s.opts[i].def;
                let title = def.choices.iter().find(|choice| choice.text == word).map(|choice| choice.value);
                s.opts[i] = Opt { def, wanted: None, running: None, queued: None, title, env: None };
            }
            nav::go_to(&mut s, item);
            assert_eq!(model::choices(&s, item).unwrap().now, None, "{values:?}");
            assert_eq!(arrows(&s, item), [left.is_some(), right.is_some()], "{values:?}");
            press(&mut s, key);
            let now = model::choices(&s, item).unwrap().now.map(|k| levels[k].word);
            assert_eq!(now, to, "{values:?}");
            pick::discard(&mut s);
        }
    }
}

#[test]
fn an_arrow_is_gray_where_the_card_offers_nothing_more() {
    let _card = Shown::on(Tier::Amd);
    let mut s = menu();
    let item = setting(&s, "frame_generation");
    put(&mut s, "frame_generator", Some("fsr"));
    put(&mut s, "frame_generation", Some("2x"));
    let twice = model::choices(&s, item).unwrap();
    assert!(twice.now.unwrap() + 1 < twice.names.len());
    nav::go_to(&mut s, item);
    assert_eq!(arrows(&s, item), [true, false]);
    press(&mut s, RIGHT);
    assert_eq!(model::choices(&s, item).unwrap().now, twice.now);
}

#[test]
fn the_left_column_shows_what_the_pointer_is_over_and_what_it_presses() {
    let mut s = menu();
    let shown = |s: &State| {
        let sheet = view::sheet(s);
        (sheet.over, sheet.pressed)
    };
    let (first, second) = (Hit::Tab(1), Hit::Tab(2));
    assert_eq!(shown(&s), (None, false));
    assert!(over_column(&mut s, Some(first), false, false));
    assert_eq!(shown(&s), (Some(first), false));
    assert!(!over_column(&mut s, None, false, false));
    assert!(!over_column(&mut s, Some(first), false, false));
    assert!(over_column(&mut s, Some(first), true, true));
    nav::click(&mut s, first);
    assert_eq!((shown(&s), view::sheet(&s).page), ((Some(first), true), 1));
    assert!(over_column(&mut s, Some(second), false, true));
    assert_eq!(shown(&s), (None, false));
    over_column(&mut s, Some(first), false, true);
    assert_eq!(shown(&s), (Some(first), true));
    assert!(over_column(&mut s, None, false, false));
    assert_eq!(shown(&s), (Some(first), false));
    over_column(&mut s, Some(Hit::Row(0)), true, true);
    assert_eq!(shown(&s), (None, false));
    over_column(&mut s, Some(second), false, true);
    assert_eq!(shown(&s), (None, false));
    over_column(&mut s, Some(second), false, false);
    assert_eq!(shown(&s), (Some(second), false));
    nav::go_to(&mut s, Item::Language);
    press(&mut s, CONFIRM);
    assert!(s.menu.list.is_some());
    assert_eq!(shown(&s), (None, false));
    close(&mut s);
    assert_eq!((s.menu.over, s.menu.press), (None, None));
}

#[test]
fn the_preset_lines_name_their_console_profile_or_upscaling() {
    let _card = Shown::on(Tier::Rtx40);
    let s = menu();
    let list = presets::picker(&s).list;
    let line_of = |name: &str| list.iter().find(|one| one.name == model::tr(name)).map(|one| one.line.clone()).unwrap_or_default();
    let (series_x, series_s) = (line_of("preset.seriesx"), line_of("preset.seriess"));
    assert_eq!(series_x, model::tr("preset.seriesx.line"));
    assert_eq!(series_s, model::tr("preset.seriess.line"));
    assert_ne!(series_x, series_s);
    let ps5pro = line_of("preset.ps5pro");
    assert_eq!(ps5pro, model::tr("preset.ps5pro.line"));
    assert!(ps5pro.contains("1440p") && ps5pro.contains("×2") && !ps5pro.contains("32:9"), "{ps5pro}");
    let ultra = line_of("preset.ultra");
    let ultrawide = line_of("preset.ultrawide");
    assert!(ultra.contains("DLSS Quality") && ultra.contains("×2"), "{ultra}");
    assert!(ultrawide.contains("DLSS Quality") && ultrawide.contains("32:9") && ultrawide.contains("×2"), "{ultrawide}");
    assert!(list.iter().all(|one| one.name != "Performance" && !one.name.contains("5090")));
}

#[test]
fn the_engines_own_low_latency_is_offered_beside_the_one_of_the_cards_maker() {
    let _own = OwnWait::offered();
    for (card, maker) in [(Tier::Amd, "menu.antilag"), (Tier::Intel, "menu.xell")] {
        let _card = Shown::on(card);
        let mut s = menu();
        let row = setting(&s, "reflex");
        assert_eq!((model::label(&s, row), model::help(&s, row)), (model::tr("menu.latency"), model::tr("menu.latency.help")));
        let names = [model::tr("off"), "Indica".to_owned(), model::tr(maker)];
        for (level, asked, now, waits) in [
            (None, false, 1, Timing::None),
            (Some("off"), false, 0, Timing::None),
            (Some("off"), true, 0, Timing::None),
            (Some("on"), false, 1, Timing::None),
            (Some("on"), true, 2, Timing::Launch),
            (Some("boost"), false, 1, Timing::None),
            (Some("boost"), true, 2, Timing::Launch),
        ] {
            put(&mut s, "reflex", level);
            s.menu.launch = Some(editor::Launch { vendor_latency: asked, ..model::launch(&s) });
            let choices = model::choices(&s, row).unwrap();
            assert_eq!((choices.look, choices.now), (Look::List, Some(now)), "{card:?}, {level:?}, {asked}");
            assert_eq!(choices.names, names, "{card:?}, {level:?}, {asked}");
            assert_eq!(model::waits(&s, row), waits, "{card:?}, {level:?}, {asked}");
        }
    }
    let _card = Shown::on(Tier::Rtx50);
    let s = menu();
    assert_eq!(model::label(&s, setting(&s, "reflex")), model::tr("panel.reflex"));
}

#[test]
fn without_a_generator_the_row_of_frame_generation_says_why() {
    let mut s = menu();
    turned_to(&mut s, placement::GRAPHICS);
    let generation = setting(&s, "frame_generation");
    assert!(rows(&s).contains(&generation));
    assert!(model::reason(&s, generation).is_some_and(|why| why.contains("DLSS") && why.contains("FSR")));
    assert!(!rows(&s).contains(&setting(&s, "frame_generator")) && !rows(&s).contains(&Item::FgAuto));
}

#[test]
fn the_row_of_frame_generation_tells_what_the_amd_driver_needs_to_pace_it() {
    let _card = Shown::on(Tier::Amd);
    let mut s = menu();
    let row = setting(&s, "frame_generation");
    let told = model::tell("fg.amd_driver_paces", &[&model::tr("menu.tearing")]);
    for (can, generation, says_so) in [(false, "off", false), (false, "2x", false), (true, "off", false), (true, "2x", true)] {
        model::card::AMD_DRIVER_CAN_PACE.set(can);
        put(&mut s, "frame_generation", Some(generation));
        assert_eq!(model::facts(&s, row).contains(&told), says_so, "{can}, {generation}");
    }
}

#[test]
fn the_row_of_the_console_says_on_a_card_under_ten_gigabytes_that_series_x_does_not_fit() {
    let s = menu();
    let told = model::tr("panel.help.console_small_card");
    for small in [false, true] {
        model::card::UNDER_TEN_GB.set(small);
        assert_eq!(model::facts(&s, Item::Console).contains(&told), small);
    }
}

#[test]
fn generated_frames_keep_reflex_on_and_its_row_says_so() {
    let _card = Shown::on(Tier::Rtx50);
    let mut s = menu();
    let reflex = setting(&s, "reflex");
    for (generation, generator, held) in
        [("off", Some("dlss"), false), ("2x", Some("dlss"), true), ("2x", Some("fsr"), true), ("2x", None, true), ("2x", Some("xess"), false)]
    {
        put(&mut s, "frame_generation", Some(generation));
        put(&mut s, "frame_generator", generator);
        let offers_off = model::choices(&s, reflex).unwrap().names.contains(&model::tr("off"));
        let says_so = model::facts(&s, reflex).contains(&model::tr("menu.reflex.with_fg"));
        assert_eq!((offers_off, says_so), (!held, held), "{generation}, {generator:?}");
    }
}

#[test]
fn generated_frames_keep_the_engines_own_low_latency_on_and_the_makers_row_says_so() {
    for card in [Tier::Amd, Tier::Intel, Tier::Rtx50] {
        let _card = Shown::on(card);
        for beside in [false, true] {
            let _own = beside.then(OwnWait::offered);
            let mut s = menu();
            let row = setting(&s, "reflex");
            for (generation, generator, by_coroq) in [
                ("off", Some("fsr"), false),
                ("2x", Some("fsr"), true),
                ("2x", Some("dlss"), true),
                ("2x", Some("xess"), false),
                ("2x", None, card == Tier::Amd),
            ] {
                put(&mut s, "frame_generation", Some(generation));
                put(&mut s, "frame_generator", generator);
                for (level, asked) in [("off", false), ("off", true), ("on", false), ("on", true)] {
                    put(&mut s, "reflex", Some(level));
                    s.menu.launch = Some(editor::Launch { vendor_latency: asked, ..model::launch(&s) });
                    let named = level == "on" && (asked || beside);
                    let says_so = model::facts(&s, row).contains(&model::tr("menu.latency.with_fg"));
                    let held = by_coroq && !named && card != Tier::Rtx50;
                    assert_eq!(says_so, held, "{card:?}, {beside}, {generation}, {generator:?}, {level}, {asked}");
                }
            }
        }
    }
}

#[test]
fn an_older_rtx_card_generates_with_fsr_once_its_own_route_is_off() {
    let _card = Shown::on(Tier::Rtx30);
    let mut s = menu();
    let generator = setting(&s, "frame_generator");
    for (route, names) in [(true, ["DLSS", "XeSS"]), (false, ["FSR", "XeSS"])] {
        s.menu.launch = Some(editor::Launch { fg_route: route, ..model::launch(&s) });
        assert_eq!(model::choices(&s, generator).unwrap().names, names, "{route}");
    }
}

#[test]
fn the_rows_of_the_keyboard_and_the_mouse_say_when_truekeys_has_them() {
    let s = menu();
    let row = Item::Switch(SWITCHES.iter().position(|sw| sw.key == "truekeys").unwrap() as u8);
    assert!(!model::visible(&s, row), "not in the game's folder");
    let (has_it, silent) = (tr("menu.sw.truekeys.has_it"), tr("menu.sw.truekeys.silent"));
    let sticks = [InputRow::LeftStick, InputRow::LeftCurve, InputRow::RightStick, InputRow::RightCurve, InputRow::Touchpad];
    let pads = [Item::PadMenu, Item::PadContext, Item::ResetPad].into_iter().chain(sticks.map(Item::Input));
    let keyed = [Item::Bind(Action::A), Item::KeyLayout, Item::MouseSensitivity, Item::VehicleCamera, Item::Prompts, Item::IgnoreKbm];
    for (phase, has) in [(Phase::Aside, false), (Phase::Expected, true), (Phase::Running, true), (Phase::Silent, false)] {
        let _found = TrueKeys::found(phase);
        assert!(model::visible(&s, row) && model::reason(&s, row).is_none(), "{phase:?}");
        assert_eq!(model::facts(&s, row).contains(&silent), phase == Phase::Silent, "{phase:?}");
        let its = |item: Item| model::reason(&s, item).as_ref() == Some(&has_it);
        for item in keyed {
            assert_eq!(its(item), has, "{}: {phase:?}", model::label(&s, item));
        }
        assert!(!pads.clone().any(its), "the controller stays ours: {phase:?}");
        let yaw = model::reason(&s, Item::Input(InputRow::BumperYaw));
        assert_eq!(yaw == Some(tr("menu.sw.truekeys.aside")), has, "{phase:?}");
    }
}

#[test]
fn ray_reconstruction_stays_in_sight_without_ray_tracing_and_says_what_it_needs() {
    let _card = Shown::on(Tier::Rtx40);
    let mut s = menu();
    put(&mut s, "upscaler", Some("dlss"));
    let shadows = Item::Switch(SWITCHES.iter().position(|switch| switch.key == "rr_raw_shadows").unwrap() as u8);
    for on in [true, false, true] {
        trace_rays(&mut s, on);
        assert!(model::visible(&s, Item::DlssRr), "{on}");
        assert_eq!(model::reason(&s, Item::DlssRr), (!on).then(|| model::tr("menu.dlss_rr.why.rt_off")), "{on}");
        assert_eq!(model::visible(&s, shadows), on);
    }
    put(&mut s, "upscaler", Some("fsr"));
    assert!(!model::visible(&s, Item::DlssRr));
}

#[test]
fn what_the_limit_counts_keeps_its_place_where_frames_can_be_generated() {
    for card in [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Amd, Tier::Intel] {
        let _card = Shown::on(card);
        let mut s = menu();
        let limit = setting(&s, "frame_rate");
        for (rate, generation) in [(None, "off"), (Some("unlocked"), "off"), (Some("60"), "off"), (None, "2x"), (Some("60"), "2x")] {
            put(&mut s, "frame_rate", rate);
            put(&mut s, "frame_generation", Some(generation));
            for page in [placement::QUICK, placement::GRAPHICS] {
                let laid = placement::page(&s, page);
                let at = laid.position(limit).unwrap();
                assert_eq!(laid.slots[at + 1].item, Item::CapFrames, "{card:?}, page {page}, {rate:?}, {generation}");
            }
        }
    }
}

#[test]
fn no_choice_moves_the_rows_above_the_one_it_is_made_on() {
    let above = |s: &State, page: usize, item: Item| {
        let mut slots = placement::page(s, page).slots;
        slots.truncate(slots.iter().position(|slot| slot.item == item)?);
        Some(slots)
    };
    for card in [Tier::Rtx40, Tier::Amd] {
        let _card = Shown::on(card);
        for (upscaler, generation, rays) in [("off", "off", false), ("dlss", "2x", true), ("fsr", "off", true)] {
            let mut s = menu();
            nav::expand_all(&mut s);
            put(&mut s, "upscaler", Some(upscaler));
            put(&mut s, "frame_generation", Some(generation));
            trace_rays(&mut s, rays);
            for page in [placement::QUICK, placement::GRAPHICS, placement::DISPLAY] {
                for item in rows_on(&s, page) {
                    let before = above(&s, page, item);
                    let label = model::label(&s, item);
                    match item {
                        Item::Setting(i) => {
                            let was = s.opts[i].wanted;
                            for k in (0..s.opts[i].def.choices.len()).map(Some).chain([None]) {
                                s.opts[i].wanted = k;
                                let now = above(&s, page, item);
                                assert!(now.is_none() || now == before, "{card:?}, page {page}, {label}, choice {k:?}");
                            }
                            s.opts[i].wanted = was;
                        }
                        Item::RayTracing => {
                            trace_rays(&mut s, !rays);
                            assert_eq!(above(&s, page, item), before, "{card:?}, page {page}, {label}");
                            trace_rays(&mut s, rays);
                        }
                        Item::Switch(at) => {
                            let was = model::launch(&s);
                            for k in 0..2 {
                                let mut launch = was;
                                launch.switches[usize::from(at)] = k;
                                s.menu.launch = Some(launch);
                                assert_eq!(above(&s, page, item), before, "{card:?}, page {page}, {label}, choice {k}");
                            }
                            s.menu.launch = Some(was);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[test]
fn sentences_in_chinese_follow_without_a_gap() {
    use crate::settings::lang::Lang;
    let said = ["One.".to_owned(), "Two.".to_owned()];
    for lang in Lang::ALL {
        assert_eq!(lang.sentences(&said), if lang == Lang::ZhCn { "One.Two." } else { "One. Two." });
    }
}

#[test]
fn a_name_and_its_value_are_written_as_the_language_does() {
    use crate::settings::lang::Lang;
    for lang in Lang::ALL {
        let written = match lang {
            Lang::ZhCn => "1\u{ff1a}2",
            Lang::Fr => "1\u{a0}: 2",
            _ => "1: 2",
        };
        assert_eq!(lang.named("1", "2"), written);
    }
}

fn rows_on(s: &State, page: usize) -> Vec<Item> {
    placement::page(s, page).slots.iter().filter(|slot| slot.takes_focus()).map(|slot| slot.item).collect()
}
