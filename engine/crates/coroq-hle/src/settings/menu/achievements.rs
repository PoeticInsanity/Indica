// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dedicated F10 Achievements page. It only formats the in-memory snapshot
//! owned by the worker handle; it never touches the file system or JSON.

use coroq_gpu::overlay::menu::{Control, Flag, Help, Kind, Passage, Row};

use super::super::achievements_view::{self, AchievementView, BaseEntry, ViewState};
use super::super::State;
use super::model::choices::Look;
use super::model::{Item, tell, tr};
use super::placement::{Laid, Slot};
use std::sync::Arc;

pub(super) const INFO_SUMMARY: u8 = 0;
pub(super) const INFO_LOCAL_NOTE: u8 = 1;
pub(super) const INFO_PROFILE: u8 = 2;
pub(super) const INFO_WARNING: u8 = 3;
pub(super) const INFO_NO_PROGRESS: u8 = 4;
pub(super) const INFO_FILTER_EMPTY: u8 = 5;
pub(super) const INFO_LOADING: u8 = 6;
pub(super) const INFO_UNAVAILABLE: u8 = 7;
pub(super) const INFO_INVALID: u8 = 8;

const FILTER_KEYS: [&str; 4] = [
    "menu.ach.filter.all",
    "menu.ach.filter.inProgress",
    "menu.ach.filter.unlocked",
    "menu.ach.filter.locked",
];

pub(super) fn is_item(item: Item) -> bool {
    matches!(item, Item::AchFilter | Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_))
}

fn filter_index(s: &State) -> usize {
    usize::from(s.menu.ach_filter.min(3))
}

pub(super) fn filter_names() -> Vec<String> {
    FILTER_KEYS.iter().map(|key| tr(key)).collect()
}

pub(super) fn filter_choices(s: &State) -> super::model::choices::Choices {
    super::model::choices::Choices {
        names: filter_names(),
        now: Some(filter_index(s)),
        other: String::new(),
        look: Look::Segments,
        gauge: None,
    }
}

fn matches_filter(percent: u8, filter: u8) -> bool {
    match filter {
        0 => true,
        1 => percent > 0 && percent < 100,
        2 => percent == 100,
        3 => percent == 0,
        _ => true,
    }
}

fn status_key(percent: u8) -> &'static str {
    if percent == 100 {
        "menu.ach.status.unlocked"
    } else if percent == 0 {
        "menu.ach.status.locked"
    } else {
        "menu.ach.status.inProgress"
    }
}

fn unlocked_line(date: &Option<String>) -> String {
    match date {
        Some(day) => tell("menu.ach.unlockedOn", &[day]),
        None => tr("menu.ach.dateUnknown"),
    }
}

fn snapshot(s: &State) -> Arc<ViewState> {
    s.menu.ach.snapshot()
}

fn banner_text(s: &State, kind: u8) -> String {
    match kind {
        INFO_SUMMARY => match &*snapshot(s) {
            ViewState::Valid(view) => {
                let unlocked = view.unlocked_base.to_string();
                let total = achievements_view::BASE_COUNT.to_string();
                tell("menu.ach.summary", &[&unlocked, &total])
            }
            _ => String::new(),
        },
        INFO_LOCAL_NOTE => tr("menu.ach.localNote"),
        INFO_PROFILE => match &*snapshot(s) {
            ViewState::Valid(view) => {
                let name = view.profile_label(&tr("menu.ach.defaultProfile"));
                tell("menu.ach.profile", &[&name])
            }
            _ => String::new(),
        },
        INFO_WARNING => tr("menu.ach.dataWarning"),
        INFO_NO_PROGRESS => tr("menu.ach.noProgress"),
        INFO_FILTER_EMPTY => tr("menu.ach.filterEmpty"),
        INFO_LOADING => tr("menu.ach.loading"),
        INFO_UNAVAILABLE => tr("menu.ach.unavailable"),
        INFO_INVALID => tr("menu.ach.invalid"),
        _ => String::new(),
    }
}

pub(super) fn laid(s: &State) -> Laid {
    let mut laid = Laid::default();
    laid.push(Item::AchFilter, Kind::Filter, 0, None);
    let view = snapshot(s);
    match &*view {
        ViewState::Loading => laid.push(Item::AchInfo(INFO_LOADING), Kind::Banner, 0, None),
        ViewState::Unavailable => laid.push(Item::AchInfo(INFO_UNAVAILABLE), Kind::Banner, 0, None),
        ViewState::Invalid => laid.push(Item::AchInfo(INFO_INVALID), Kind::Banner, 0, None),
        ViewState::Valid(view) => {
            laid.push(Item::AchInfo(INFO_SUMMARY), Kind::Banner, 0, None);
            laid.push(Item::AchInfo(INFO_LOCAL_NOTE), Kind::Banner, 0, None);
            laid.push(Item::AchInfo(INFO_PROFILE), Kind::Banner, 0, None);
            if view.warning {
                laid.push(Item::AchInfo(INFO_WARNING), Kind::Banner, 0, None);
            }
            if !view.has_progress {
                laid.push(Item::AchInfo(INFO_NO_PROGRESS), Kind::Banner, 0, None);
            }
            laid.push(Item::AchTrophy, Kind::Achievement { trophy: true }, 0, None);
            let filter = s.menu.ach_filter;
            let mut shown = 0usize;
            for entry in &view.base {
                if matches_filter(entry.percent, filter) {
                    laid.push(Item::AchEntry(entry.catalog.id), Kind::Achievement { trophy: false }, 0, None);
                    shown += 1;
                }
            }
            if shown == 0 {
                laid.push(Item::AchInfo(INFO_FILTER_EMPTY), Kind::Banner, 0, None);
            }
        }
    }
    laid
}

fn entry_texts(entry: &BaseEntry) -> (String, String) {
    if entry.catalog.hidden && entry.percent < 100 {
        (tr("menu.ach.hiddenTitle"), tr("menu.ach.hiddenDescription"))
    } else {
        (entry.catalog.name.clone(), entry.catalog.description.clone())
    }
}

fn entry_of(view: &AchievementView, id: u8) -> Option<&BaseEntry> {
    view.base.iter().find(|entry| entry.catalog.id == id)
}

pub(super) fn label(s: &State, item: Item) -> String {
    match item {
        Item::AchFilter => tr("menu.ach.filterName"),
        Item::AchInfo(kind) => banner_text(s, kind),
        Item::AchTrophy => match &*snapshot(s) {
            ViewState::Valid(view) => view.completion.name.clone(),
            _ => tr("menu.ach.trophy"),
        },
        Item::AchEntry(id) => match &*snapshot(s) {
            ViewState::Valid(view) => entry_of(view, id).map_or_else(String::new, |entry| entry_texts(entry).0),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

pub(super) fn help(s: &State, item: Item) -> Help {
    match item {
        Item::AchFilter => Help {
            title: tr("menu.ach.filterName"),
            passages: vec![Passage::Pair {
                name: tr("menu.ach.filterName"),
                value: tr(FILTER_KEYS[filter_index(s)]),
                picked: true,
            }],
        },
        Item::AchInfo(kind) => Help { title: banner_text(s, kind), passages: Vec::new() },
        Item::AchTrophy => match &*snapshot(s) {
            ViewState::Valid(view) => {
                let completion = &view.completion;
                let status = if completion.unlocked { tr("menu.ach.status.unlocked") } else { tr("menu.ach.status.locked") };
                let progress = tell(
                    "menu.ach.trophyProgress",
                    &[&completion.completed_base_count.to_string(), &completion.total_base_count.to_string()],
                );
                let mut passages = vec![
                    Passage::Heading(tr("menu.ach.trophy")),
                    Passage::Text(completion.description.clone()),
                    Passage::Text(progress),
                    Passage::Text(status),
                ];
                if completion.unlocked {
                    passages.push(Passage::Text(unlocked_line(&completion.unlocked_date)));
                }
                Help { title: completion.name.clone(), passages }
            }
            _ => Help { title: tr("menu.ach.trophy"), passages: Vec::new() },
        },
        Item::AchEntry(id) => match &*snapshot(s) {
            ViewState::Valid(view) => {
                let Some(entry) = entry_of(view, id) else { return Help::default() };
                let (name, description) = entry_texts(entry);
                let unlocked = entry.percent == 100;
                let progress_name = tell("menu.ach.progressName", &[&name, &entry.percent.to_string()]);
                let mut passages = vec![
                    Passage::Text(description),
                    Passage::Text(progress_name),
                    Passage::Pair {
                        name: tr(status_key(entry.percent)),
                        value: tell("menu.ach.percent", &[&entry.percent.to_string()]),
                        picked: unlocked,
                    },
                ];
                if unlocked {
                    passages.push(Passage::Text(unlocked_line(&entry.unlocked_date)));
                }
                Help { title: name, passages }
            }
            _ => Help::default(),
        },
        _ => Help::default(),
    }
}

pub(super) fn help_text(s: &State, item: Item) -> String {
    let help = help(s, item);
    let mut said: Vec<String> = help
        .passages
        .into_iter()
        .filter_map(|passage| match passage {
            Passage::Text(text) | Passage::Locked(text) | Passage::Note(text) | Passage::Heading(text) => Some(text),
            Passage::Pair { name, value, .. } => Some(format!("{name}: {value}")),
            Passage::When(_, text) => Some(text),
            Passage::Since { title, line, .. } => Some(format!("{title}: {line}")),
        })
        .filter(|text| !text.is_empty())
        .collect();
    if !help.title.is_empty() {
        said.insert(0, help.title);
    }
    said.join(" ")
}

fn base_row(slot: Slot, focused: bool) -> Row {
    Row {
        at: 0,
        key: slot.item.key(),
        kind: slot.kind,
        depth: slot.depth,
        y: slot.y,
        label: String::new(),
        under: String::new(),
        flag: None,
        waits: None,
        control: Control::None,
        enabled: true,
        focused,
    }
}

pub(super) fn row(s: &State, at: usize, focus: Option<usize>, slot: Slot) -> Row {
    let focused = focus == Some(at);
    let mut out = base_row(slot, focused);
    out.at = at;
    match slot.item {
        Item::AchFilter => {
            out.label = tr("menu.ach.filterName");
            out.control = Control::Segments { names: filter_names(), picked: Some(filter_index(s)), lists: true };
        }
        Item::AchInfo(kind) => {
            out.label = banner_text(s, kind);
        }
        Item::AchTrophy => {
            out.label = tr("menu.ach.trophy");
            if let ViewState::Valid(view) = &*snapshot(s) {
                let completion = &view.completion;
                let unlocked = completion.unlocked;
                out.label = completion.name.clone();
                out.under = completion.description.clone();
                out.flag = Some(Flag { word: tr("menu.ach.trophy"), strong: true });
                out.control = Control::Progress {
                    value: tell(
                        "menu.ach.trophyProgress",
                        &[&completion.completed_base_count.to_string(), &completion.total_base_count.to_string()],
                    ),
                    status: tr(if unlocked { "menu.ach.status.unlocked" } else { "menu.ach.status.locked" }),
                    line: if unlocked { unlocked_line(&completion.unlocked_date) } else { String::new() },
                    at: completion.completed_base_count,
                    of: completion.total_base_count.max(1),
                    trophy: true,
                    unlocked,
                };
            }
        }
        Item::AchEntry(id) => {
            if let ViewState::Valid(view) = &*snapshot(s) {
                if let Some(entry) = entry_of(view, id) {
                    let (name, description) = entry_texts(entry);
                    let unlocked = entry.percent == 100;
                    out.label = name;
                    out.under = description;
                    out.control = Control::Progress {
                        value: tell("menu.ach.percent", &[&entry.percent.to_string()]),
                        status: tr(status_key(entry.percent)),
                        line: if unlocked { unlocked_line(&entry.unlocked_date) } else { String::new() },
                        at: entry.percent,
                        of: 100,
                        trophy: false,
                        unlocked,
                    };
                }
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{model, placement};
    use super::*;
    use crate::settings::achievements_view::{Handle, ViewState, parse_view, test_handle};
    use crate::settings::menu::{
        BACK, CONFIRM, DOWN, FIND, FIRST, LAST, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, UP, Zone, nav, search, tests, view,
    };
    use crate::settings::{State, lang};
    use coroq_gpu::overlay;
    use coroq_gpu::overlay::menu::{Control, Help, Hit, Kind, Row, Spot};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    fn raw_view() -> Value {
        let catalog: Vec<Value> = (1..=54)
            .map(|id| {
                json!({
                    "id": id,
                    "name": format!("Achievement {id}"),
                    "description": format!("Description {id}."),
                    "target": 100,
                    "hidden": false,
                })
            })
            .collect();
        json!({
            "schema": 1,
            "title_id": "7952987A",
            "profile_id": "default",
            "profile_name": "",
            "updated_at_utc": "2026-12-28T12:00:00Z",
            "warning": false,
            "catalog": catalog,
            "entries": {},
            "completion": {
                "id": 1000,
                "name": "King of Leonida",
                "description": "Unlock all 54 base achievements.",
                "target": 54,
                "derived": true,
                "counted_in_base": false,
                "unlocked": false,
                "completed_base_count": 0,
                "total_base_count": 54,
                "unlocked_at_utc": null,
            },
        })
    }

    fn state_with(mut value: Value, entries: &[(u8, u8, Option<&str>)]) -> ViewState {
        let mut map = serde_json::Map::new();
        let mut completed = 0i64;
        for &(id, percent, date) in entries {
            map.insert(id.to_string(), json!({"percent": percent, "unlocked_at_utc": date}));
            if percent == 100 {
                completed += 1;
            }
        }
        value["entries"] = Value::Object(map);
        value["completion"]["completed_base_count"] = json!(completed);
        value["completion"]["unlocked"] = json!(completed == 54);
        let view = parse_view(value.to_string().as_bytes()).expect("valid test view");
        ViewState::Valid(view)
    }

    fn valid_state(entries: &[(u8, u8, Option<&str>)]) -> ViewState {
        state_with(raw_view(), entries)
    }

    fn all_unlocked(dates: impl Fn(u8) -> Option<&'static str>, completion_date: Option<&str>) -> ViewState {
        let entries: Vec<(u8, u8, Option<&'static str>)> = (1..=54).map(|id| (id, 100, dates(id))).collect();
        let mut value = raw_view();
        if completion_date.is_some() {
            value["completion"]["unlocked_at_utc"] = json!(completion_date);
        }
        state_with(value, &entries)
    }

    fn ach_menu(state: ViewState) -> State {
        let mut s = tests::menu();
        s.menu.ach_gate = true;
        s.menu.ach = Handle::stub(state);
        nav::turn_to(&mut s, placement::ACHIEVEMENTS);
        nav::settle(&mut s);
        s
    }

    fn press(s: &mut State, act: u32) {
        nav::act(s, act);
    }

    fn focused(s: &State) -> Item {
        s.menu.focus.expect("a row in focus")
    }

    fn laid_rows(s: &State) -> Vec<(Slot, Row)> {
        let laid = nav::laid(s);
        laid.slots.iter().enumerate().map(|(at, &slot)| (slot, super::row(s, at, None, slot))).collect()
    }

    fn row_of(s: &State, item: Item) -> Row {
        let laid = nav::laid(s);
        let at = laid.position(item).expect("row in laid out page");
        super::row(s, at, Some(at), laid.slots[at])
    }

    fn help_joined(help: &Help) -> String {
        let mut parts = vec![help.title.clone()];
        for passage in &help.passages {
            match passage {
                Passage::Text(text) | Passage::Locked(text) | Passage::Note(text) | Passage::Heading(text) => {
                    parts.push(text.clone());
                }
                Passage::Pair { name, value, .. } => parts.push(format!("{name} {value}")),
                Passage::When(_, text) => parts.push(text.clone()),
                Passage::Since { title, line, .. } => parts.push(format!("{title} {line}")),
            }
        }
        parts.join(" ")
    }

    fn progress(row: &Row) -> (&str, &str, &str, u8, u8, bool, bool) {
        match &row.control {
            Control::Progress { value, status, line, at, of, trophy, unlocked } => {
                (value, status, line, *at, *of, *trophy, *unlocked)
            }
            other => panic!("not a progress control: {other:?}"),
        }
    }

    #[test]
    fn gate_off_keeps_nine_pages_and_gate_on_inserts_achievements_before_system() {
        let s = tests::menu();
        assert!(!s.menu.ach_gate);
        assert_eq!(placement::page_count(false), 9);
        let old = [
            "menu.tab.quick",
            "menu.tab.graphics",
            "menu.tab.display",
            "menu.tab.controls",
            "menu.page.sound",
            "menu.tab.overlay",
            "menu.tab.candyfx",
            "menu.tab.candybody",
            "menu.tab.system",
        ];
        let labels: Vec<&str> = (0..9).map(|page| placement::page_label(false, page)).collect();
        assert_eq!(labels, old);
        let sheet = view::sheet(&s);
        assert_eq!(sheet.tabs.len(), 9);
        let expected: Vec<String> = placement::table().pages.iter().map(|label| model::tr(label)).collect();
        assert_eq!(sheet.tabs.iter().map(|tab| tab.label.clone()).collect::<Vec<_>>(), expected);

        let mut s = tests::menu();
        s.menu.ach_gate = true;
        s.menu.ach = Handle::stub(ViewState::Loading);
        assert_eq!(placement::page_count(true), 10);
        let labels: Vec<&str> = (0..10).map(|page| placement::page_label(true, page)).collect();
        assert_eq!(&labels[..8], &old[..8]);
        assert_eq!(labels[8], "menu.tab.achievements");
        assert_eq!(labels[9], "menu.tab.system");
        let sheet = view::sheet(&s);
        assert_eq!(sheet.tabs.len(), 10);
        assert_eq!(sheet.tabs[8].label, model::tr("menu.tab.achievements"));
        assert_eq!(sheet.tabs[9].label, model::tr("menu.tab.system"));

        nav::turn_to(&mut s, 8);
        nav::settle(&mut s);
        assert_eq!(focused(&s), Item::AchFilter);
        assert_eq!(view::sheet(&s).title, model::tr("menu.tab.achievements"));
        nav::turn_to(&mut s, 9);
        nav::settle(&mut s);
        assert_eq!(view::sheet(&s).title, model::tr("menu.tab.system"));
        assert!(!nav::laid(&s).slots.is_empty(), "System rows still render on page 9");
        assert_eq!(placement::home(&s, Item::Restart).unwrap().page, 9);
        let off = tests::menu();
        assert_eq!(placement::home(&off, Item::Restart).unwrap().page, 8);
    }

    #[test]
    fn loading_unavailable_and_invalid_keep_the_filter_and_show_a_banner() {
        for (state, key, info) in [
            (ViewState::Loading, "menu.ach.loading", INFO_LOADING),
            (ViewState::Unavailable, "menu.ach.unavailable", INFO_UNAVAILABLE),
            (ViewState::Invalid, "menu.ach.invalid", INFO_INVALID),
        ] {
            let s = ach_menu(state);
            assert_eq!(focused(&s), Item::AchFilter);
            let rows = laid_rows(&s);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].0.item, Item::AchFilter);
            assert_eq!(rows[1].0.item, Item::AchInfo(info));
            assert_eq!(rows[1].1.kind, Kind::Banner);
            assert_eq!(rows[1].1.label, model::tr(key));
            assert!(!rows[1].0.takes_focus());
            let laid = nav::laid(&s);
            assert_eq!(laid.slots.iter().filter(|slot| slot.takes_focus()).count(), 1);
            match &rows[0].1.control {
                Control::Segments { names, picked, lists } => {
                    assert_eq!(names, &filter_names());
                    assert_eq!(*picked, Some(0));
                    assert!(*lists);
                }
                other => panic!("filter control: {other:?}"),
            }
            assert!(!view::sheet(&s).rows.iter().any(|row| matches!(row.kind, Kind::Achievement { .. })));
        }
    }

    #[test]
    fn filter_is_focusable_segmented_click_left_right_confirm_and_kept_on_page() {
        let mut s = ach_menu(valid_state(&[(1, 25, None), (2, 100, Some("2026-01-02T03:04:05Z"))]));
        assert_eq!(focused(&s), Item::AchFilter);
        assert_eq!(s.menu.ach_filter, 0);
        let sheet = view::sheet(&s);
        let row = sheet.rows.iter().find(|row| row.key == Item::AchFilter.key()).expect("filter row");
        assert_eq!(row.label, model::tr("menu.ach.filterName"));
        match &row.control {
            Control::Segments { names, picked, lists } => {
                assert_eq!(names, &filter_names());
                assert_eq!(*picked, Some(0));
                assert!(*lists);
            }
            other => panic!("filter control: {other:?}"),
        }
        press(&mut s, RIGHT);
        assert_eq!(s.menu.ach_filter, 1);
        press(&mut s, LEFT);
        assert_eq!(s.menu.ach_filter, 0);
        press(&mut s, CONFIRM);
        assert_eq!(s.menu.ach_filter, 1);
        let at = nav::laid(&s).position(Item::AchFilter).unwrap();
        nav::click(&mut s, Hit::Choice(at, 2));
        assert_eq!(s.menu.ach_filter, 2);
        nav::click(&mut s, Hit::Choice(at, 3));
        assert_eq!(s.menu.ach_filter, 3);
        nav::click(&mut s, Hit::Choice(at, 9));
        assert_eq!(s.menu.ach_filter, 3, "out-of-range segment is ignored");
        let choices = model::choices(&s, Item::AchFilter).expect("filter choices");
        assert_eq!(choices.names, filter_names());
        assert_eq!(choices.now, Some(3));
        assert_eq!(choices.look, Look::Segments);

        press(&mut s, NEXT_PAGE);
        assert_eq!(s.menu.page, 9);
        press(&mut s, PREV_PAGE);
        assert_eq!(s.menu.page, 8);
        assert_eq!(focused(&s), Item::AchFilter);
        assert_eq!(s.menu.ach_filter, 3, "filter kept while the page stays open");
        let row = row_of(&s, Item::AchFilter);
        assert!(matches!(row.control, Control::Segments { picked: Some(3), .. }));

        press(&mut s, BACK);
        assert!(!s.menu.open);
        assert_eq!(s.menu.ach_filter, 0, "closing reopens on All");
    }

    #[test]
    fn valid_view_shows_summary_profile_trophy_54_rows_dates_and_masking() {
        let mut value = raw_view();
        for (id, name, description) in [
            (5u8, "Secret Five", "Secret Five description"),
            (6u8, "Secret Six", "Secret Six description"),
        ] {
            value["catalog"][id as usize - 1]["name"] = json!(name);
            value["catalog"][id as usize - 1]["description"] = json!(description);
            value["catalog"][id as usize - 1]["hidden"] = json!(true);
        }
        let state = state_with(
            value,
            &[
                (1, 0, None),
                (2, 25, None),
                (3, 100, Some("2026-03-04T05:06:07.5Z")),
                (4, 100, None),
                (5, 50, None),
                (6, 100, Some("2026-05-06T07:08:09Z")),
            ],
        );
        let mut s = ach_menu(state);
        let laid = nav::laid(&s);
        let slots = &laid.slots;
        assert_eq!(slots[0].item, Item::AchFilter);
        let trophy_at = slots.iter().position(|slot| slot.item == Item::AchTrophy).expect("trophy row");
        let entries: Vec<(usize, u8)> = slots
            .iter()
            .enumerate()
            .filter_map(|(at, slot)| match slot.item {
                Item::AchEntry(id) => Some((at, id)),
                _ => None,
            })
            .collect();
        assert_eq!(entries.len(), 54);
        assert_eq!(entries.iter().map(|&(_, id)| id).collect::<Vec<_>>(), (1..=54).collect::<Vec<_>>());
        assert!(entries.iter().all(|&(at, _)| at > trophy_at), "trophy sits before the base list");
        assert!(slots[trophy_at].takes_focus());
        assert_eq!(slots.iter().filter(|slot| slot.takes_focus()).count(), 56);
        assert_eq!(slots.iter().filter(|slot| matches!(slot.kind, Kind::Banner)).count(), 3);

        let rows = laid_rows(&s);
        let banner = |kind: u8| rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(kind)).map(|(_, row)| row.label.clone());
        assert_eq!(
            banner(INFO_SUMMARY).unwrap(),
            tell("menu.ach.summary", &["3", "54"]),
            "trophy never increments base counts"
        );
        assert_eq!(banner(INFO_LOCAL_NOTE).unwrap(), model::tr("menu.ach.localNote"));
        assert_eq!(
            banner(INFO_PROFILE).unwrap(),
            tell("menu.ach.profile", &[&model::tr("menu.ach.defaultProfile")])
        );
        assert!(banner(INFO_WARNING).is_none());
        assert!(banner(INFO_NO_PROGRESS).is_none());

        let trophy = row_of(&s, Item::AchTrophy);
        assert_eq!(trophy.kind, Kind::Achievement { trophy: true });
        assert_eq!(trophy.label, "King of Leonida");
        assert_eq!(trophy.under, "Unlock all 54 base achievements.");
        let flag = trophy.flag.as_ref().expect("trophy flag");
        assert_eq!(flag.word, model::tr("menu.ach.trophy"));
        assert!(flag.strong);
        let (value, status, line, at, of, is_trophy, unlocked) = progress(&trophy);
        assert_eq!((at, of, is_trophy, unlocked), (3, 54, true, false));
        assert_eq!(value, tell("menu.ach.trophyProgress", &["3", "54"]));
        assert_eq!(status, model::tr("menu.ach.status.locked"));
        assert_eq!(line, "");

        let one = row_of(&s, Item::AchEntry(1));
        assert_eq!(one.label, "Achievement 1");
        assert_eq!(one.under, "Description 1.");
        let (_, status, line, at, of, is_trophy, unlocked) = progress(&one);
        assert_eq!(status, model::tr("menu.ach.status.locked"));
        assert_eq!((line, at, of, is_trophy, unlocked), ("", 0, 100, false, false));

        let two = row_of(&s, Item::AchEntry(2));
        let (value, status, line, at, of, _, unlocked) = progress(&two);
        assert_eq!(value, tell("menu.ach.percent", &["25"]));
        assert_eq!(status, model::tr("menu.ach.status.inProgress"));
        assert_eq!((line, at, of, unlocked), ("", 25, 100, false));

        let three = row_of(&s, Item::AchEntry(3));
        let (value, status, line, at, _, _, unlocked) = progress(&three);
        assert_eq!(value, tell("menu.ach.percent", &["100"]));
        assert_eq!(status, model::tr("menu.ach.status.unlocked"));
        assert_eq!(line, tell("menu.ach.unlockedOn", &["2026-03-04"]));
        assert_eq!((at, unlocked), (100, true));

        let four = row_of(&s, Item::AchEntry(4));
        let (_, status, line, _, _, _, unlocked) = progress(&four);
        assert_eq!(status, model::tr("menu.ach.status.unlocked"));
        assert_eq!(line, model::tr("menu.ach.dateUnknown"));
        assert!(unlocked);

        let five = row_of(&s, Item::AchEntry(5));
        assert_eq!(five.label, model::tr("menu.ach.hiddenTitle"));
        assert_eq!(five.under, model::tr("menu.ach.hiddenDescription"));
        let help5 = super::help(&s, Item::AchEntry(5));
        assert_eq!(help5.title, model::tr("menu.ach.hiddenTitle"));
        let joined5 = help_joined(&help5);
        assert!(joined5.contains(&model::tr("menu.ach.hiddenDescription")));
        assert!(joined5.contains(&model::tr("menu.ach.status.inProgress")));
        assert!(joined5.contains(&tell("menu.ach.percent", &["50"])));
        for secret in ["Secret Five", "Secret Five description"] {
            assert!(!joined5.contains(secret));
            assert!(!format!("{five:?}").contains(secret));
            assert!(!model::label(&s, Item::AchEntry(5)).contains(secret));
            assert!(!model::help(&s, Item::AchEntry(5)).contains(secret));
        }

        let six = row_of(&s, Item::AchEntry(6));
        assert_eq!(six.label, "Secret Six");
        assert_eq!(six.under, "Secret Six description");
        let (_, status, line, _, _, _, unlocked) = progress(&six);
        assert_eq!(status, model::tr("menu.ach.status.unlocked"));
        assert_eq!(line, tell("menu.ach.unlockedOn", &["2026-05-06"]));
        assert!(unlocked);
        let help6 = super::help(&s, Item::AchEntry(6));
        assert_eq!(help6.title, "Secret Six");
        assert!(help_joined(&help6).contains("Secret Six description"));
        let help2 = help_joined(&super::help(&s, Item::AchEntry(2)));
        assert!(help2.contains(&tell("menu.ach.progressName", &["Achievement 2", "25"])));

        let help_filter = super::help(&s, Item::AchFilter);
        assert_eq!(help_filter.title, model::tr("menu.ach.filterName"));
        assert!(matches!(help_filter.passages.first(), Some(Passage::Pair { .. })));
        let help_trophy = super::help(&s, Item::AchTrophy);
        assert_eq!(help_trophy.title, "King of Leonida");
        assert!(help_trophy.passages.iter().any(|p| matches!(p, Passage::Heading(text) if *text == model::tr("menu.ach.trophy"))));
        let joined_trophy = help_joined(&help_trophy);
        assert!(joined_trophy.contains("Unlock all 54 base achievements."));
        assert!(joined_trophy.contains(&tell("menu.ach.trophyProgress", &["3", "54"])));
        let unknown_date = model::tr("menu.ach.dateUnknown");
        if !unknown_date.is_empty() {
            assert!(!joined_trophy.contains(&unknown_date));
        }
        assert!(!help_trophy.passages.iter().any(|p| matches!(p, Passage::Text(text) if !unknown_date.is_empty() && *text == unknown_date)));

        // Hidden secrets never appear on any rendered sheet surface, including scrolled views.
        for entry in 1..=54u8 {
            s.menu.focus = Some(Item::AchEntry(entry));
            let laid = nav::laid(&s);
            let at = laid.position(Item::AchEntry(entry)).unwrap();
            let max = (laid.length - overlay::menu::view_height(false)).max(0.);
            s.menu.scroll = (laid.slots[at].y - 100.).clamp(0., max);
            let sheet = view::sheet(&s);
            let debug = format!("{sheet:?}");
            assert!(!debug.contains("Secret Five"), "hidden row {entry} leaked a secret");
            assert!(!debug.contains("Secret Five description"), "hidden row {entry} leaked a secret description");
        }
        assert!(!search::find(&s, "Secret Five").iter().any(|item| super::is_item(*item)));
        assert!(search::find(&s, "Secret Five").is_empty());
        press(&mut s, FIND);
        assert!(s.menu.search.is_some());
        let debug = format!("{:?}", view::sheet(&s));
        assert!(!debug.contains("Secret Five") && !debug.contains("Secret Five description"));
        press(&mut s, BACK);
        assert!(s.menu.search.is_none());
        assert_eq!(s.menu.page, placement::ACHIEVEMENTS);
    }

    #[test]
    fn every_filter_includes_the_trophy_and_handles_an_empty_list() {
        let state = valid_state(&[
            (1, 25, None),
            (2, 100, Some("2026-01-02T03:04:05Z")),
            (3, 0, None),
            (4, 100, Some("2026-02-03T04:05:06Z")),
        ]);
        let mut s = ach_menu(state);
        let check = |s: &State, filter: u8, expected: &[u8]| {
            assert_eq!(s.menu.ach_filter, filter);
            let rows = laid_rows(s);
            let trophy_at = rows.iter().position(|(slot, _)| slot.item == Item::AchTrophy).expect("trophy always shown");
            let entries: Vec<u8> = rows
                .iter()
                .filter_map(|(slot, _)| match slot.item {
                    Item::AchEntry(id) => Some(id),
                    _ => None,
                })
                .collect();
            assert_eq!(entries, expected, "filter {filter}");
            let first_entry = rows.iter().position(|(slot, _)| matches!(slot.item, Item::AchEntry(_)));
            assert!(first_entry.is_none_or(|at| trophy_at < at));
            assert_eq!(rows.iter().filter(|(slot, _)| slot.item == Item::AchInfo(INFO_FILTER_EMPTY)).count(), usize::from(expected.is_empty()));
        };
        check(&s, 0, &(1..=54).collect::<Vec<_>>());
        press(&mut s, RIGHT);
        check(&s, 1, &[1]);
        press(&mut s, RIGHT);
        check(&s, 2, &[2, 4]);
        press(&mut s, RIGHT);
        check(&s, 3, &(1..=54).filter(|&id| id != 1 && id != 2 && id != 4).collect::<Vec<_>>());

        let all_done = all_unlocked(|_| Some("2026-01-02T03:04:05Z"), Some("2026-01-03T00:00:00Z"));
        let mut s = ach_menu(all_done);
        s.menu.ach_filter = 1; // In progress is now empty
        nav::settle(&mut s);
        let rows = laid_rows(&s);
        assert!(rows.iter().any(|(slot, row)| slot.item == Item::AchTrophy && row.kind == Kind::Achievement { trophy: true }));
        assert!(rows.iter().any(|(slot, row)| slot.item == Item::AchInfo(INFO_FILTER_EMPTY) && row.label == model::tr("menu.ach.filterEmpty")));
        assert_eq!(rows.iter().filter(|(slot, _)| matches!(slot.item, Item::AchEntry(_))).count(), 0);
    }

    #[test]
    fn completion_trophy_stays_locked_at_53_and_unlocks_at_54_with_known_or_unknown_date() {
        let mut entries: Vec<(u8, u8, Option<&str>)> = (1..=53).map(|id| (id, 100, Some("2026-01-02T03:04:05Z"))).collect();
        entries.push((54, 0, None));
        let mut s = ach_menu(valid_state(&entries));
        let trophy = row_of(&s, Item::AchTrophy);
        let (value, status, line, at, of, is_trophy, unlocked) = progress(&trophy);
        assert_eq!((at, of, is_trophy, unlocked), (53, 54, true, false));
        assert_eq!(value, tell("menu.ach.trophyProgress", &["53", "54"]));
        assert_eq!(status, model::tr("menu.ach.status.locked"));
        assert_eq!(line, "");
        let rows = laid_rows(&s);
        assert_eq!(rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(INFO_SUMMARY)).unwrap().1.label, tell("menu.ach.summary", &["53", "54"]));

        s.menu.ach_filter = 2; // Unlocked: 53 base rows, trophy stays locked and uncounted
        nav::settle(&mut s);
        assert_eq!(laid_rows(&s).iter().filter(|(slot, _)| matches!(slot.item, Item::AchEntry(_))).count(), 53);
        s.menu.ach_filter = 3; // Locked: just entry 54
        nav::settle(&mut s);
        let locked: Vec<u8> = laid_rows(&s).iter().filter_map(|(slot, _)| if let Item::AchEntry(id) = slot.item { Some(id) } else { None }).collect();
        assert_eq!(locked, vec![54]);

        let all = all_unlocked(|id| (id != 1).then_some("2026-01-02T03:04:05Z"), None);
        let s = ach_menu(all);
        let trophy = row_of(&s, Item::AchTrophy);
        let (value, status, line, at, of, is_trophy, unlocked) = progress(&trophy);
        assert_eq!((at, of, is_trophy, unlocked), (54, 54, true, true));
        assert_eq!(value, tell("menu.ach.trophyProgress", &["54", "54"]));
        assert_eq!(status, model::tr("menu.ach.status.unlocked"));
        assert_eq!(line, model::tr("menu.ach.dateUnknown"));
        let first = row_of(&s, Item::AchEntry(1));
        let (_, status, line, _, _, _, unlocked) = progress(&first);
        assert_eq!(status, model::tr("menu.ach.status.unlocked"));
        assert_eq!(line, model::tr("menu.ach.dateUnknown"));
        assert!(unlocked);
        let help = super::help(&s, Item::AchTrophy);
        let joined = help_joined(&help);
        assert!(joined.contains(&model::tr("menu.ach.dateUnknown")));
        assert_eq!(laid_rows(&s).iter().find(|(slot, _)| slot.item == Item::AchInfo(INFO_SUMMARY)).unwrap().1.label, tell("menu.ach.summary", &["54", "54"]));

        let dated = all_unlocked(|_| Some("2026-01-02T03:04:05Z"), Some("2026-12-28T12:00:00Z"));
        let s = ach_menu(dated);
        let trophy = row_of(&s, Item::AchTrophy);
        let line = progress(&trophy).2;
        assert_eq!(line, tell("menu.ach.unlockedOn", &["2026-12-28"]));
        assert!(help_joined(&super::help(&s, Item::AchTrophy)).contains(&tell("menu.ach.unlockedOn", &["2026-12-28"])));
    }

    #[test]
    fn empty_store_shows_no_progress_54_locked_rows_and_profile_fallback() {
        let mut value = raw_view();
        value["profile_id"] = json!("alice");
        value["profile_name"] = json!("");
        value["warning"] = json!(true);
        let state = state_with(value, &[]);
        let s = ach_menu(state);
        let rows = laid_rows(&s);
        let banner = |kind: u8| rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(kind)).map(|(_, row)| row.label.clone());
        assert_eq!(banner(INFO_SUMMARY), Some(tell("menu.ach.summary", &["0", "54"])));
        assert_eq!(banner(INFO_PROFILE), Some(tell("menu.ach.profile", &["alice"])));
        assert_eq!(banner(INFO_WARNING), Some(model::tr("menu.ach.dataWarning")));
        assert_eq!(banner(INFO_NO_PROGRESS), Some(model::tr("menu.ach.noProgress")));
        let entries: Vec<&Row> = rows.iter().filter(|(slot, _)| matches!(slot.item, Item::AchEntry(_))).map(|(_, row)| row).collect();
        assert_eq!(entries.len(), 54);
        for row in entries {
            let (value, status, line, at, _, _, unlocked) = progress(row);
            assert_eq!(value, tell("menu.ach.percent", &["0"]));
            assert_eq!(status, model::tr("menu.ach.status.locked"));
            assert_eq!((line, at, unlocked), ("", 0, false));
        }
        let trophy = row_of(&s, Item::AchTrophy);
        let (_, status, line, at, of, _, unlocked) = progress(&trophy);
        assert_eq!(status, model::tr("menu.ach.status.locked"));
        assert_eq!((line, at, of, unlocked), ("", 0, 54, false));

        let mut value = raw_view();
        value["profile_id"] = json!("alice");
        value["profile_name"] = json!("Alice");
        let s = ach_menu(state_with(value, &[(1, 100, Some("2026-01-02T03:04:05Z"))]));
        let rows = laid_rows(&s);
        assert_eq!(rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(INFO_PROFILE)).unwrap().1.label, tell("menu.ach.profile", &["Alice"]));
        assert_eq!(rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(INFO_SUMMARY)).unwrap().1.label, tell("menu.ach.summary", &["1", "54"]));
        assert!(rows.iter().all(|(slot, _)| slot.item != Item::AchInfo(INFO_NO_PROGRESS)));
    }

    #[test]
    fn navigation_reaches_filter_trophy_and_every_base_row_without_traps() {
        let state = valid_state(&[(1, 50, None), (2, 100, Some("2026-01-02T03:04:05Z"))]);
        let mut s = ach_menu(state.clone());
        assert_eq!(focused(&s), Item::AchFilter);
        press(&mut s, DOWN);
        assert_eq!(focused(&s), Item::AchTrophy);
        press(&mut s, DOWN);
        assert_eq!(focused(&s), Item::AchEntry(1));
        press(&mut s, UP);
        assert_eq!(focused(&s), Item::AchTrophy);
        press(&mut s, UP);
        assert_eq!(focused(&s), Item::AchFilter);
        press(&mut s, UP);
        assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Quit));
        press(&mut s, DOWN);
        assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, Item::AchFilter));

        press(&mut s, LAST);
        assert_eq!(focused(&s), Item::AchEntry(54));
        assert!(s.menu.scroll > 0.);
        let laid = nav::laid(&s);
        let last = laid.slots[laid.position(Item::AchEntry(54)).unwrap()];
        let view_h = overlay::menu::view_height(false);
        assert!(last.y >= s.menu.scroll - 0.1 && last.bottom() <= s.menu.scroll + view_h + 0.1);
        press(&mut s, FIRST);
        assert_eq!(focused(&s), Item::AchFilter);
        assert_eq!(s.menu.scroll, 0.);

        let all: Vec<Item> = nav::laid(&s).slots.iter().filter(|slot| slot.takes_focus()).map(|slot| slot.item).collect();
        assert_eq!(all.len(), 56);
        let mut seen = vec![focused(&s)];
        while s.menu.zone == Zone::Page {
            press(&mut s, DOWN);
            if s.menu.zone == Zone::Page {
                seen.push(focused(&s));
            }
            assert!(seen.len() <= all.len() + 1);
        }
        assert_eq!(seen, all);
        assert_eq!((s.menu.zone, s.menu.rail), (Zone::Rail, Spot::Quit));

        // Click row/tab, wheel, confirm no-op, back closes, and page ring has 10 entries.
        nav::click(&mut s, Hit::Tab(8));
        assert_eq!(s.menu.page, placement::ACHIEVEMENTS);
        nav::settle(&mut s);
        let at = nav::laid(&s).position(Item::AchTrophy).unwrap();
        nav::click(&mut s, Hit::Row(at));
        assert_eq!(focused(&s), Item::AchTrophy);
        let before = s.menu.scroll;
        nav::wheel(&mut s, -4);
        assert!(s.menu.scroll > before);
        press(&mut s, CONFIRM);
        assert!(s.menu.open && focused(&s) == Item::AchTrophy);
        let help = view::sheet(&s).help;
        assert_eq!(help.title, "King of Leonida");
        assert!(help_joined(&help).contains("Unlock all 54 base achievements."));
        for (act, page) in [(NEXT_PAGE, 9usize), (NEXT_PAGE, 0), (PREV_PAGE, 9), (PREV_PAGE, 8)] {
            press(&mut s, act);
            assert_eq!(s.menu.page, page);
        }
        assert_eq!(focused(&s), Item::AchFilter);
        nav::turn_to(&mut s, 0);
        nav::click(&mut s, Hit::Tab(9));
        assert_eq!(s.menu.page, 9);
        nav::click(&mut s, Hit::Tab(8));
        assert_eq!(s.menu.page, 8);
        press(&mut s, RIGHT);
        assert_eq!((s.menu.zone, focused(&s)), (Zone::Page, Item::AchFilter));
        press(&mut s, DOWN);
        press(&mut s, DOWN);
        assert_eq!(focused(&s), Item::AchEntry(1));
        let help = view::sheet(&s).help;
        assert_eq!(help.title, "Achievement 1");
        assert!(help_joined(&help).contains("Description 1."));
        assert!(help_joined(&help).contains(&model::tr("menu.ach.status.inProgress")));
        assert!(help_joined(&help).contains(&tell("menu.ach.percent", &["50"])));
        press(&mut s, BACK);
        assert!(!s.menu.open);
    }

    #[test]
    fn long_names_and_descriptions_stay_complete_in_help_and_rows() {
        let long_name = "N".repeat(128);
        let long_desc = "D".repeat(256);
        let mut value = raw_view();
        value["catalog"][0]["name"] = json!(long_name);
        value["catalog"][0]["description"] = json!(long_desc);
        value["completion"]["name"] = json!("T".repeat(128));
        value["completion"]["description"] = json!("C".repeat(256));
        value["profile_name"] = json!("P".repeat(64));
        let s = ach_menu(state_with(value, &[(1, 100, Some("2026-01-02T03:04:05Z"))]));
        let row = row_of(&s, Item::AchEntry(1));
        assert_eq!(row.label, long_name);
        assert_eq!(row.under, long_desc);
        let help = super::help(&s, Item::AchEntry(1));
        assert_eq!(help.title, long_name);
        let joined = help_joined(&help);
        assert!(joined.contains(&long_desc));
        assert!(joined.contains(&tell("menu.ach.unlockedOn", &["2026-01-02"])));
        let trophy = row_of(&s, Item::AchTrophy);
        assert_eq!(trophy.label, "T".repeat(128));
        assert_eq!(trophy.under, "C".repeat(256));
        let joined_trophy = help_joined(&super::help(&s, Item::AchTrophy));
        assert!(joined_trophy.contains(&"C".repeat(256)));
        let rows = laid_rows(&s);
        let profile = rows.iter().find(|(slot, _)| slot.item == Item::AchInfo(INFO_PROFILE)).unwrap().1.label.clone();
        let long_profile = "P".repeat(64);
        assert_eq!(profile, tell("menu.ach.profile", &[&long_profile]));
        // Every locale is allowed to format the page without panicking.
        for spoken in lang::Lang::ALL {
            lang::speaking(spoken, || {
                let _ = view::sheet(&s);
                let _ = super::help(&s, Item::AchEntry(1));
            });
        }
    }

    #[derive(Default)]
    struct Gate {
        state: Mutex<(bool, bool)>,
        cv: Condvar,
    }

    impl Gate {
        fn block(&self) {
            let mut state = self.state.lock().unwrap();
            state.0 = true;
            self.cv.notify_all();
            while !state.1 {
                state = self.cv.wait(state).unwrap();
            }
        }
        fn release(&self) {
            let mut state = self.state.lock().unwrap();
            state.1 = true;
            self.cv.notify_all();
        }
        fn blocked(&self) -> bool {
            self.state.lock().unwrap().0
        }
    }

    fn wait_for(mut check: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if check() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        check()
    }

    #[test]
    fn menu_visibility_drives_the_worker_and_removes_it_on_other_tabs_and_close() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Gate::default());
        let first = valid_state(&[(1, 100, Some("2026-01-02T03:04:05Z"))]);
        let handle = test_handle(Duration::from_millis(25), {
            let calls = Arc::clone(&calls);
            let gate = Arc::clone(&gate);
            let first = first.clone();
            move || {
                calls.fetch_add(1, Ordering::SeqCst);
                gate.block();
                first.clone()
            }
        });
        let mut s = tests::menu();
        s.menu.ach_gate = true;
        s.menu.ach = handle;
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no reads while F10 is on another page");
        for page in [1usize, 2, 3, 4, 5, 6, 7, 9] {
            nav::turn_to(&mut s, page);
        }
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no reads on other F10 tabs");

        nav::turn_to(&mut s, placement::ACHIEVEMENTS);
        assert!(wait_for(|| gate.blocked()), "entering the tab loads immediately");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let sheet = view::sheet(&s);
        assert!(sheet.rows.iter().any(|row| row.label == model::tr("menu.ach.loading")), "loading is shown until the first result");
        gate.release();
        assert!(wait_for(|| matches!(&*s.menu.ach.snapshot(), ViewState::Valid(_))));

        nav::turn_to(&mut s, 9);
        std::thread::sleep(Duration::from_millis(50));
        let after_leave = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(calls.load(Ordering::SeqCst), after_leave, "no timed refresh after leaving the tab");

        nav::turn_to(&mut s, placement::ACHIEVEMENTS);
        assert!(wait_for(|| calls.load(Ordering::SeqCst) > after_leave), "re-entry loads again");
        assert!(wait_for(|| matches!(&*s.menu.ach.snapshot(), ViewState::Valid(_))));
        press(&mut s, BACK);
        assert!(!s.menu.open);
        std::thread::sleep(Duration::from_millis(50));
        let after_close = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(calls.load(Ordering::SeqCst), after_close, "no timed refresh after closing F10");
    }
}
