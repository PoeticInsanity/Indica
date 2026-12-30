// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use coroq_gpu::overlay::menu::{
    Button, Control, Entry, Foot, Help, Hint, Kind, List, Passage, Row, Search, Sheet, Spot, Tab, Timing, Weight, view_height,
};
use coroq_gpu::presentation::upscale::dlss;

use super::super::{State, bindings, profile};
use super::model::{self, Item, Look, choices, size_words, tell, tr};
use super::placement::{self, GRAPHICS, Laid, QUICK, Slot};
use super::since::Since;
use super::{Question, Zone, changes, nav, pick, presets, save_line, search};
use crate::modules::input::gameinput::{Family, last_family};

const AROUND: f32 = 96.;

struct Names {
    confirm: String,
    back: String,
    x: String,
    y: String,
    pages: Vec<String>,
    find: String,
    changes: String,
    see: String,
}

fn names(pad: bool) -> Names {
    let own = |keys: [&str; 9]| {
        let [confirm, back, x, y, left, right, find, changes, see] = keys.map(str::to_owned);
        Names { confirm, back, x, y, pages: vec![left, right], find, changes, see }
    };
    if !pad {
        return Names {
            confirm: tr("key.enter"),
            back: tr("key.esc"),
            x: tr("key.delete"),
            y: "S".into(),
            pages: vec![tr("key.tab")],
            find: format!("{}+F", tr("key.ctrl")),
            changes: format!("{}+{}", tr("key.ctrl"), tr("key.enter")),
            see: "C".into(),
        };
    }
    match last_family() {
        Family::PlayStation => own(["\u{d7}", "\u{25cb}", "\u{25a1}", "\u{25b3}", "L1", "R1", &tr("menu.pad.create"), "R3", "L2"]),
        Family::Nintendo => own(["B", "A", "Y", "X", "L", "R", "\u{2212}", "R3", "ZL"]),
        Family::Xbox => own(["A", "B", "X", "Y", "LB", "RB", &tr("menu.pad.view"), "RS", "LT"]),
    }
}

fn figures(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '\u{d7}' | '\u{2212}' | '-'))
        && text.chars().filter(|c| c.is_alphabetic()).count() <= 4
}

fn button(word: &str, key: &str, weight: Weight) -> Button {
    Button { word: tr(word), key: key.to_owned(), weight }
}

fn control(s: &State, item: Item, names: &Names, focused: bool) -> Control {
    let p = profile::current();
    match item {
        Item::Title(_) | Item::Fold(_) => Control::None,
        Item::AchFilter => Control::Segments {
            names: super::achievements::filter_names(),
            picked: Some(usize::from(s.menu.ach_filter.min(3))),
            lists: true,
        },
        Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_) => Control::None,
        Item::Picker => {
            let picker = presets::picker(s);
            let buttons = if picker.custom {
                vec![button("preset.revert", &names.x, Weight::Quiet), button("preset.save", &names.y, Weight::Quiet)]
            } else if s.menu.undo.is_some() {
                vec![button("preset.undo", &names.x, Weight::Quiet)]
            } else {
                Vec::new()
            };
            let lines = [Some(picker.now.line), picker.now.short].into_iter().flatten().collect();
            Control::Preset { name: picker.now.name, note: picker.now.note, lines, buttons }
        }
        Item::Limiter => {
            let index = coroq_gpu::overlay::limiter::index();
            Control::Info { text: index.map_or_else(|| tr("off"), |k| tr(&format!("panel.limit.{k}"))), figures: false }
        }
        Item::About(at) => Control::Info { text: model::about(usize::from(at)), figures: false },
        Item::CycleKey | Item::Hotkey => {
            let (which, vk) = match item {
                Item::CycleKey => (super::PanelKey::Cycle, p.cycle_key),
                _ => (super::PanelKey::Advanced, p.hotkey),
            };
            let waiting = s.menu.hotkey == Some(which);
            let name = if waiting { tr("menu.capture.press") } else { bindings::key_label(vk) };
            Control::Keys { keys: vec![name], at: waiting.then_some(0), waiting }
        }
        Item::Bind(action) => {
            let own = model::key_names(s, &p, action);
            let waiting = s.menu.capture.as_ref().is_some_and(|capture| capture.action == action);
            let slot = s.menu.slot.min(1);
            let mut keys: Vec<String> = own.to_vec();
            if waiting {
                keys[slot] = tr("menu.capture.press");
            }
            if !focused && keys[1] == model::NO_KEY {
                keys.pop();
            }
            Control::Keys { keys, at: focused.then_some(slot), waiting }
        }
        Item::PadButton(button) => {
            let waiting = s.menu.pad_capture.as_ref().is_some_and(|capture| capture.console == button);
            let sources: Vec<String> = model::pad_map(s, &p).sources(button).map(model::pad_label).collect();
            let name = if waiting {
                tr("menu.capture.button")
            } else if sources.is_empty() {
                model::NO_KEY.into()
            } else {
                sources.join(", ")
            };
            Control::Keys { keys: vec![name], at: waiting.then_some(0), waiting }
        }
        Item::ResetKeys | Item::ResetPad | Item::BodyReset => Control::Action { word: tr("menu.action.reset") },
        Item::Restart => Control::Action { word: tr("menu.changes.restart") },
        _ => model::choices(s, item).map_or(Control::None, |choices| of_choices(s, item, choices)),
    }
}

fn of_choices(s: &State, item: Item, choices: choices::Choices) -> Control {
    let (count, at) = (choices.names.len(), choices.now);
    let leads = |up| nav::beside(s, item, &choices, up).is_some();
    let value = choices.value().to_owned();
    let figures = figures(&value);
    match choices.look {
        Look::Switch => Control::Switch { on: at.map(|k| k == 1), word: value },
        Look::Segments if at.is_some() => {
            Control::Segments { names: choices.names, picked: at, lists: choices::listed_when_squeezed() }
        }
        Look::Segments if choices::listed_when_squeezed() => Control::List { value, figures },
        Look::Segments | Look::Steps | Look::Levels => {
            Control::Stepper { value, figures, less: leads(false), more: leads(true), gauge: choices.gauge }
        }
        Look::Slider => match at {
            Some(at) => Control::Slider { value, figures, at, last: count.saturating_sub(1) },
            None => Control::Stepper { value, figures, less: leads(false), more: leads(true), gauge: None },
        },
        Look::List => Control::List { value, figures },
    }
}

fn waits_in(s: &State, group: usize) -> Timing {
    model::timing::latest(placement::inside(s, group).into_iter().map(|item| model::waits(s, item)))
}

fn row(s: &State, laid: &Laid, at: usize, focus: Option<usize>, names: &Names) -> Row {
    let slot = laid.slots[at];
    let item = slot.item;
    if super::achievements::is_item(item) {
        return super::achievements::row(s, at, focus, slot);
    }
    let waits = match item {
        Item::Title(_) | Item::Picker => Timing::None,
        Item::Fold(fold) => waits_in(s, usize::from(fold)),
        _ => model::waits(s, item),
    };
    let word = match (item, waits) {
        (Item::Fold(_), _) => String::new(),
        (_, Timing::Pause) => tr("menu.badge.held"),
        _ => tr("menu.badge.next"),
    };
    let focused = focus == Some(at);
    let hidden = why_hidden(s, slot);
    Row {
        at,
        key: item.key(),
        kind: slot.kind,
        depth: slot.depth,
        y: slot.y,
        label: model::label(s, item),
        under: match slot.kind {
            Kind::Found => hidden.clone().unwrap_or_else(|| placement::path(s, item)),
            Kind::Noted => model::line(item).unwrap_or_default(),
            _ => String::new(),
        },
        flag: model::flag(s, item),
        waits: (waits != Timing::None).then_some((waits, word)),
        control: if hidden.is_some() { Control::None } else { control(s, item, names, focused) },
        enabled: hidden.is_none() && model::reason(s, item).is_none(),
        focused,
    }
}

fn why_hidden(s: &State, slot: Slot) -> Option<String> {
    (slot.kind == Kind::Found).then(|| model::hidden(s, slot.item)).flatten()
}

pub(super) fn when(timing: Timing) -> Option<Passage> {
    let key = match timing {
        Timing::None => return None,
        Timing::Live => "menu.when.live",
        Timing::Pause => "menu.when.pause",
        Timing::Launch => "menu.when.launch",
    };
    Some(Passage::When(timing, tr(key)))
}

fn text(said: String) -> Option<Passage> {
    (!said.is_empty()).then_some(Passage::Text(said))
}

fn help(s: &State, slot: Option<&Slot>) -> Help {
    let m = &s.menu;
    if m.zone == Zone::Rail && m.rail != Spot::Tab {
        let (title, said) = match m.rail {
            Spot::Restart => ("menu.restart", tr("menu.restart.help")),
            _ => ("menu.quit", save_line()),
        };
        let note = m.note.clone().map(Passage::Locked);
        return Help { title: tr(title), passages: note.into_iter().chain([Passage::Text(said)]).collect() };
    }
    if m.zone == Zone::Bar {
        return match m.question {
            Some(_) => Help { title: tr("menu.restart"), passages: vec![Passage::Text(tr("menu.restart.help"))] },
            None => changes::help(s),
        };
    }
    let Some(slot) = slot else { return Help::default() };
    let item = slot.item;
    if super::achievements::is_item(item) {
        return super::achievements::help(s, item);
    }
    let listed = m.list.as_ref().filter(|open| open.item == item);
    let barred = listed.and_then(|open| {
        let own = usize::from(pick::own_rate(s, item).is_some());
        model::choice_reason(s, item, open.focus.checked_sub(own)?)
    });
    let mut passages: Vec<Passage> = m.note.clone().filter(|note| barred.as_ref() != Some(note)).map(Passage::Locked).into_iter().collect();
    if item == Item::Picker {
        let picker = presets::picker(s);
        let focused = listed.and_then(|open| picker.list.get(open.focus));
        let barred = focused.and_then(|one| one.barred.clone());
        passages.retain(|passage| !matches!((passage, &barred), (Passage::Locked(note), Some(why)) if note == why));
        passages.extend(text(focused.unwrap_or(&picker.now).help.clone()));
        passages.extend(barred.map(Passage::Locked));
        passages.extend(measured(s).filter(|_| listed.is_none()));
        return Help { title: focused.map_or_else(|| model::label(s, item), |one| one.name.clone()), passages };
    }
    let capturing = m.capture.is_some() || m.hotkey.is_some();
    if capturing || m.pad_capture.is_some() {
        if m.note.is_none() {
            passages.extend(text(tr(if capturing { "menu.capture.help" } else { "menu.pad.help" })));
        }
        return Help { title: model::label(s, item), passages };
    }
    passages.extend(text(model::help(s, item)));
    if let Some(why) = why_hidden(s, *slot) {
        passages.push(Passage::Locked(why));
        return Help { title: model::label(s, item), passages };
    }
    passages.extend(model::facts(s, item).into_iter().filter_map(text));
    passages.extend(barred.map(Passage::Locked));
    if listed.is_none() || !matches!(item, Item::Setting(_)) {
        let parts = model::parts(s, item);
        passages.extend(parts.into_iter().map(|part| Passage::Pair { name: part.name, value: part.value, picked: part.picked }));
    }
    match model::reason(s, item) {
        Some(why) => passages.push(Passage::Locked(why)),
        None => {
            passages.extend(when(match item {
                Item::Fold(_) => Timing::None,
                _ => model::timing(s, item),
            }));
            passages.extend(model::beyond(s, item).filter(|_| listed.is_none()).map(Passage::Note));
        }
    }
    passages.extend(measured(s));
    Help { title: model::label(s, item), passages }
}

fn measured(s: &State) -> Option<Passage> {
    let limit = model::option(s, "frame_rate").and_then(|i| s.opts[i].value()).map(|rate| rate as f32);
    let since = s.menu.since.on(s.menu.focus, limit.filter(|&rate| rate > 0. && rate < 1000.))?;
    let (line, figures) = match since {
        Since::Measuring => (tr("menu.since.measuring"), false),
        Since::Rates(before, after) => (format!("{before} \u{2192} {}", choices::fps(&after.to_string())), true),
        Since::Held(limit) => (tell("menu.since.held", &[&limit.to_string()]), false),
        Since::Nothing => (tr("menu.since.none"), false),
    };
    Some(Passage::Since { title: tr("menu.since"), line, figures })
}

fn list(s: &State, laid: &Laid) -> Option<List> {
    let open = s.menu.list.as_ref()?;
    let row = laid.position(open.item)?;
    let (entries, picked) = if open.item == Item::Picker {
        let picker = presets::picker(s);
        let entries = picker.list.into_iter().map(|one| Entry { name: one.name, note: one.note, line: one.line, enabled: one.barred.is_none() });
        (entries.collect(), picker.at)
    } else {
        let choices = model::choices(s, open.item)?;
        let mut entries: Vec<Entry> = choices
            .names
            .into_iter()
            .enumerate()
            .map(|(k, name)| Entry {
                name,
                note: model::entry_note(s, open.item, k).unwrap_or_default(),
                line: String::new(),
                enabled: model::choice_reason(s, open.item, k).is_none(),
            })
            .collect();
        let mut picked = choices.now;
        if let Some(i) = pick::own_rate(s, open.item) {
            let own = s.opts[i].title.map_or_else(String::new, |rate| choices::fps(&rate.to_string()));
            entries.insert(0, Entry { name: tr("menu.rate.own"), note: own, line: String::new(), enabled: true });
            picked = if model::wanted(s, i).is_none() { Some(0) } else { picked.map(|k| k + 1) };
        }
        (entries, picked)
    };
    Some(List { row, entries, picked, focus: open.focus, first: open.first })
}

fn hints(s: &State, slot: Option<&Slot>, names: &Names) -> Vec<Hint> {
    let m = &s.menu;
    let hint = |keys: &[&str], word: &str| Hint { keys: keys.iter().map(|&key| key.to_owned()).collect(), word: tr(word) };
    let (up, down, left, right) = ("\u{2191}", "\u{2193}", "\u{2190}", "\u{2192}");
    let pages: Vec<&str> = names.pages.iter().map(String::as_str).collect();
    let (confirm, back) = (names.confirm.as_str(), names.back.as_str());
    if m.capture.is_some() || m.hotkey.is_some() || m.pad_capture.is_some() {
        let mut said = vec![hint(&[&tr("key.esc")], "menu.hint.cancel")];
        if m.capture.as_ref().is_some_and(bindings::Capture::awaiting_swap) {
            said.insert(0, hint(&[&tr("key.tab")], "menu.capture.swap"));
        } else if m.capture.is_some() {
            said.push(hint(&[&tr("key.delete")], "menu.hint.clear"));
        }
        return said;
    }
    if m.question.is_some() {
        return vec![hint(&[left, right], "menu.hint.move"), hint(&[confirm], "menu.hint.choose"), hint(&[back], "menu.hint.cancel")];
    }
    if m.list.is_some() {
        return vec![hint(&[up, down], "menu.hint.move"), hint(&[confirm], "menu.hint.choose"), hint(&[back], "back")];
    }
    let mut said = Vec::new();
    match m.zone {
        Zone::Rail if m.rail == Spot::Tab => {
            said.push(hint(&[up, down], "menu.hint.pages"));
            said.push(hint(&[confirm], "menu.hint.open"));
            said.push(hint(&[back], "menu.hint.close"));
        }
        Zone::Rail => {
            said.push(hint(&[confirm], "menu.hint.choose"));
            said.push(hint(&[back], "menu.hint.close"));
        }
        Zone::Bar => {
            said.push(hint(&[left, right], "menu.hint.move"));
            said.push(hint(&[confirm], "menu.hint.choose"));
            said.push(hint(&[back], "back"));
        }
        Zone::Page => {
            let typing = m.search.as_ref().is_some_and(|search| search.keyboard.is_some());
            if typing {
                said.push(hint(&[confirm], "menu.hint.type"));
                said.push(hint(&[&names.x], "menu.hint.erase"));
                said.push(hint(&[back], "back"));
                return said;
            }
            let item = slot.map(|slot| slot.item);
            let kind = slot.map(|slot| slot.kind);
            let readonly_ach = matches!(item, Some(Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_)));
            let bind = matches!(item, Some(Item::Bind(_)));
            let waits = bind || matches!(item, Some(Item::PadButton(_) | Item::CycleKey | Item::Hotkey));
            let valued = waits || item.is_some_and(|item| item == Item::Picker || model::choices(s, item).is_some());
            if valued && !(waits && !bind) {
                said.push(hint(&[left, right], if bind { "menu.hint.slot" } else { "menu.hint.change" }));
            }
            let told = matches!(item, Some(Item::Limiter | Item::About(_)));
            let act = if readonly_ach {
                None
            } else {
                match kind {
                    Some(Kind::Fold { open: true }) => Some("menu.hint.close"),
                    Some(Kind::Fold { .. } | Kind::Found) => Some("menu.hint.open"),
                    Some(_) if waits => Some("menu.hint.change"),
                    Some(_) if !told => Some("menu.hint.choose"),
                    _ => None,
                }
            };
            said.extend(act.map(|word| hint(&[confirm], word)));
            said.push(hint(&[back], if nav::deeper(s, slot) { "back" } else { "menu.hint.close" }));
            if valued && !matches!(kind, Some(Kind::Found)) && item != Some(Item::Picker) && item != Some(Item::AchFilter) {
                if m.pad || !bind {
                    said.push(hint(&[if m.pad { &names.y } else { &names.x }], "menu.hint.default"));
                }
                if bind {
                    said.push(hint(&[&names.x], "menu.hint.clear"));
                }
            }
            if see_offered(s) {
                said.push(hint(&[&names.see], "menu.hint.see"));
            }
        }
    }
    if m.zone != Zone::Rail || m.rail != Spot::Tab {
        said.push(hint(&pages, "menu.hint.pages"));
    }
    if m.pad && m.search.is_none() {
        said.push(hint(&[&names.find], "search.title"));
    }
    said
}

pub(super) fn see_offered(s: &State) -> bool {
    s.menu.zone == Zone::Page
        && s.menu.search.is_none()
        && s.menu.list.is_none()
        && matches!(
            placement::page_label(s.menu.ach_gate, s.menu.page),
            "menu.tab.graphics" | "menu.tab.display" | "menu.tab.overlay"
        )
        && s.menu.focus.is_some_and(|item| !matches!(item, Item::Fold(_) | Item::Picker) && model::choices(s, item).is_some())
}

fn readout() -> String {
    let (output, render) = dlss::render_now();
    match (render, output) {
        ([0, _] | [_, 0], [0, _] | [_, 0]) => String::new(),
        ([0, _] | [_, 0], output) => size_words(output),
        (render, output) if render == output => size_words(output),
        (render, output) => format!("{} \u{2192} {}", size_words(render), size_words(output)),
    }
}

pub(super) fn sheet(s: &State) -> Sheet {
    let m = &s.menu;
    let names = names(m.pad);
    let laid = nav::laid(s);
    let at = nav::position(s, &laid);
    let focus = at.filter(|_| m.zone == Zone::Page);
    let slot = at.map(|at| &laid.slots[at]);
    let bar = changes::bar(s, names.changes.clone());
    let table = placement::table();
    let waits: Vec<Timing> = (0..table.groups.len()).map(|group| waits_in(s, group)).collect();
    let tabs = (0..placement::page_count(m.ach_gate))
        .map(|page| Tab {
            label: tr(placement::page_label(m.ach_gate, page)),
            waits: model::timing::latest(
                table
                    .groups
                    .iter()
                    .zip(&waits)
                    .filter(|(group, _)| placement::display_page(m.ach_gate, group.page) == page)
                    .map(|(_, &w)| w),
            ),
        })
        .collect();
    let view = view_height(bar.is_some());
    let listed = m.list.as_ref().and_then(|open| laid.position(open.item));
    let near = |slot: &Slot| slot.bottom() > m.scroll - AROUND && slot.y < m.scroll + view + AROUND;
    let rows = (0..laid.slots.len())
        .filter(|&row_at| near(&laid.slots[row_at]) || Some(row_at) == focus || Some(row_at) == listed)
        .map(|row_at| row(s, &laid, row_at, focus, &names))
        .collect();
    let quitting = m.question == Some(Question::Quit);
    let searching = m.search.as_ref();
    let over = m.over.filter(|_| m.list.is_none());
    let sets_panel = searching.is_none() && placement::page_label(m.ach_gate, m.page) == "menu.tab.overlay";
    Sheet {
        opening: m.opening,
        view: m.view,
        tabs,
        page: if searching.is_some() { usize::MAX } else { m.page },
        over,
        pressed: over.is_some() && over == m.press,
        rail: match m.zone {
            _ if quitting => Some(Spot::Answer(m.button == 0)),
            Zone::Rail => Some(m.rail),
            _ => None,
        },
        foot: Foot {
            rate: if quitting { String::new() } else { tr("panel.fps_unit") },
            quit: tr("menu.quit"),
            restart: m.by_quit.then(|| tr("menu.restart")),
            question: quitting.then(|| ["menu.quit.question", "menu.quit.now", "menu.quit.stay"].map(tr)),
        },
        title: if searching.is_some() { tr("search.title") } else { tr(placement::page_label(m.ach_gate, m.page)) },
        readout: if searching.is_none() && m.page == GRAPHICS { readout() } else { String::new() },
        rows,
        wells: laid.wells.clone(),
        length: laid.length,
        scroll: m.scroll,
        help: if quitting { Help { title: tr("menu.quit"), passages: vec![Passage::Text(save_line())] } } else { help(s, slot) },
        search: Search {
            open: searching.is_some(),
            typing: searching.is_some_and(|search| !search.pad || search.keyboard.is_some()),
            query: searching.map_or_else(String::new, |search| search.query.clone()),
            label: tr("search.title"),
            key: if m.pad { String::new() } else { names.find.clone() },
            nothing: if searching.is_some_and(|search| !search.query.trim().is_empty()) { tr("search.none") } else { String::new() },
            keyboard: searching
                .and_then(|search| search.keyboard)
                .map(|k| (search::KEYS.iter().map(|&key| key.to_owned()).collect(), k)),
        },
        hints: hints(s, slot, &names),
        bar,
        list: list(s, &laid),
        see_game: m.see && focus.is_some(),
        sets_panel,
        strip_high: sets_panel && coroq_gpu::overlay::panel_stands_low(),
    }
}

pub(super) fn on_quick(s: &State) -> bool {
    s.menu.page == QUICK && s.menu.search.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::lang::{self, Lang};

    #[test]
    fn the_foot_and_the_rows_give_a_key_the_same_name() {
        for spoken in Lang::ALL {
            lang::speaking(spoken, || {
                let foot = names(false);
                let page = foot.pages[0].clone();
                assert_eq!([foot.confirm, foot.back, foot.x, page], [0x0D, 0x1B, 0x2E, 0x09].map(bindings::key_label), "{}", spoken.code());
                for side in [0xA2, 0xA3] {
                    assert!(bindings::key_label(side).contains(foot.find.trim_end_matches("+F")), "{}: {}", spoken.code(), foot.find);
                }
            });
        }
    }

    #[test]
    fn a_number_with_its_unit_is_a_figure_and_a_name_is_not() {
        for figure in ["60 fps", "77%", "\u{d7}2", "2560 \u{d7} 1440", "1.5\u{d7}", "8 GiB", "\u{2212}0.5"] {
            assert!(figures(figure), "{figure}");
        }
        for name in ["High", "DLSS 4", "1 level down", "Quality", "NIS 4"] {
            assert!(!figures(name), "{name}");
        }
    }

    #[test]
    fn the_hints_name_the_keys_of_the_device_in_use() {
        assert_eq!(names(false).find, "Ctrl+F");
        assert_ne!(names(true).confirm, names(false).confirm);
    }
}
