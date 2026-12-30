// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

use coroq_gpu::overlay::menu::{Hit, Kind, Spot, closed_list, view_height};

use super::super::bindings::Capture;
use super::super::{State, padmap};
use super::list::Open;
use super::model::{self, Item, Look, choices, tr};
use super::placement::{self, Laid, Slot};
use super::{
    BACK, CHANGES, CLEAR, CLOSE, CONFIRM, DEFAULT, DOWN, FIND, FIRST, LAST, LEFT, NEXT_PAGE, PREV_PAGE, PanelKey, Question, RIGHT, UP,
    Zone, answered, ask, changes, close, pick, presets, search, turn,
};

const OVER: f32 = 40.;
const UNDER: f32 = 12.;
const FOUND_AT: f32 = 140.;
const NOTCH: f32 = 96.;

pub(super) fn laid(s: &State) -> Laid {
    match &s.menu.search {
        Some(search) => {
            let rows: Vec<Item> = search.rows.iter().copied().filter(|&item| search::shown(s, item)).collect();
            placement::found(&rows)
        }
        None => placement::page(s, s.menu.page),
    }
}

pub(super) fn position(s: &State, laid: &Laid) -> Option<usize> {
    let near = || {
        let takes = |&at: &usize| laid.slots[at].takes_focus();
        let at = s.menu.at.min(laid.slots.len());
        (at..laid.slots.len()).find(takes).or_else(|| (0..at).rev().find(takes))
    };
    s.menu.focus.and_then(|item| laid.position(item)).or_else(near)
}

fn view(s: &State) -> f32 {
    view_height(changes::shown(s))
}

fn most(s: &State, laid: &Laid) -> f32 {
    (laid.length - view(s)).max(0.)
}

fn focus(s: &mut State, laid: &Laid, at: usize) {
    let Some(slot) = laid.slots.get(at) else { return };
    s.menu.focus = Some(slot.item);
    s.menu.at = at;
    let first = laid.slots.iter().take(at).all(|slot| !slot.takes_focus());
    let top = if first { 0. } else { slot.y - OVER };
    let scroll = s.menu.scroll.min(top).max(slot.bottom() + UNDER - view(s));
    s.menu.scroll = scroll.clamp(0., most(s, laid));
}

pub(super) fn settle(s: &mut State) {
    if !changes::shown(s) && s.menu.zone == Zone::Bar {
        s.menu.zone = Zone::Page;
    }
    let laid = laid(s);
    let most = most(s, &laid);
    s.menu.scroll = s.menu.scroll.clamp(0., most);
    if let Some(at) = position(s, &laid) {
        s.menu.focus = Some(laid.slots[at].item);
        s.menu.at = at;
    }
}

fn next(laid: &Laid, from: usize, down: bool) -> Option<usize> {
    let takes = |&at: &usize| laid.slots[at].takes_focus();
    if down { (from + 1..laid.slots.len()).find(takes) } else { (0..from).rev().find(takes) }
}

fn ends(laid: &Laid, last: bool) -> Option<usize> {
    if last { next(laid, laid.slots.len(), false) } else { laid.slots.iter().position(Slot::takes_focus) }
}

fn to_bar(s: &mut State) {
    let count = changes::acts(s).len();
    if changes::shown(s) && count > 0 {
        s.menu.zone = Zone::Bar;
        s.menu.button = count - 1;
    }
}

pub(super) fn turn_to(s: &mut State, page: usize) {
    s.menu.search = None;
    s.menu.page = page;
    s.menu.rail = Spot::Tab;
    turn(s);
    super::sync_achievements(s);
}

pub(super) fn act(s: &mut State, act: u32) {
    s.menu.note = None;
    if s.menu.see {
        let laid = laid(s);
        if act & (LEFT | RIGHT) != 0
            && let Some(at) = position(s, &laid)
        {
            change(s, laid.slots[at].item, if act & RIGHT != 0 { 1 } else { -1 });
        }
    } else if let Some(question) = s.menu.question {
        answer(s, question, act);
    } else if s.menu.list.is_some() {
        in_list(s, act);
    } else if act & CLOSE != 0 {
        close(s);
    } else if act & FIND != 0 {
        search::open(s, s.menu.pad);
    } else if act & CHANGES != 0 {
        to_bar(s);
    } else if s.menu.zone == Zone::Page && search::keyboard(s, act) {
    } else if act & (PREV_PAGE | NEXT_PAGE) != 0 {
        let pages = placement::page_count(s.menu.ach_gate);
        let by = if act & NEXT_PAGE != 0 { 1 } else { pages - 1 };
        turn_to(s, (s.menu.page + by) % pages);
        if s.menu.zone == Zone::Bar {
            s.menu.zone = Zone::Page;
        }
    } else {
        match s.menu.zone {
            Zone::Rail => rail(s, act),
            Zone::Page => page(s, act),
            Zone::Bar => bar(s, act),
        }
    }
    if s.menu.open {
        settle(s);
    }
}

fn answer(s: &mut State, question: Question, act: u32) {
    if act & (BACK | CLOSE) != 0 {
        answered(s);
    } else if act & CONFIRM != 0 {
        match (question, s.menu.button) {
            (Question::Quit, 0) => super::quit(s),
            (Question::Restart, 1) => super::relaunch(s),
            _ => answered(s),
        }
    } else if act & (LEFT | UP) != 0 {
        s.menu.button = 0;
    } else if act & (RIGHT | DOWN) != 0 {
        s.menu.button = 1;
    }
}

fn rail(s: &mut State, act: u32) {
    match s.menu.rail {
        Spot::Tab => tabs(s, act),
        _ => foot(s, act),
    }
}

fn tabs(s: &mut State, act: u32) {
    let last = placement::page_count(s.menu.ach_gate) - 1;
    let at = s.menu.page;
    if act & (UP | DOWN | FIRST | LAST) != 0 {
        let to = match act {
            _ if act & FIRST != 0 => 0,
            _ if act & LAST != 0 => last,
            _ if act & UP != 0 => at.saturating_sub(1),
            _ if at == last => return to_foot(s, false),
            _ => at + 1,
        };
        if to != at || s.menu.search.is_some() {
            turn_to(s, to);
        }
    } else if act & BACK != 0 {
        close(s);
    } else if act & (CONFIRM | RIGHT) != 0 {
        s.menu.zone = Zone::Page;
    }
}

fn to_foot(s: &mut State, last: bool) {
    if !s.menu.again {
        s.menu.zone = Zone::Rail;
        s.menu.rail = if s.menu.by_quit && !last { Spot::Restart } else { Spot::Quit };
    }
}

fn foot(s: &mut State, act: u32) {
    let restart = s.menu.rail == Spot::Restart;
    if act & CONFIRM != 0 {
        ask(s, if restart { Question::Restart } else { Question::Quit });
    } else if act & BACK != 0 {
        close(s);
    } else if act & UP != 0 && !restart && s.menu.by_quit {
        s.menu.rail = Spot::Restart;
    } else if act & DOWN != 0 && restart {
        s.menu.rail = Spot::Quit;
    } else if act & UP != 0 && changes::shown(s) {
        to_bar(s);
    } else if act & (UP | DOWN | FIRST | LAST) != 0 {
        to_end(s, act & (UP | LAST) != 0);
    } else if act & RIGHT != 0 {
        s.menu.zone = Zone::Page;
    }
}

fn to_end(s: &mut State, last: bool) {
    s.menu.zone = Zone::Page;
    let laid = laid(s);
    if let Some(at) = ends(&laid, last) {
        focus(s, &laid, at);
    }
}

fn bar(s: &mut State, act: u32) {
    let acts = changes::acts(s);
    let at = s.menu.button.min(acts.len().saturating_sub(1));
    if act & CONFIRM != 0 {
        if let Some(&chosen) = acts.get(at) {
            changes::run(s, chosen);
        }
    } else if act & FIRST != 0 {
        to_end(s, false);
    } else if act & (UP | BACK) != 0 {
        s.menu.zone = Zone::Page;
    } else if act & DOWN != 0 && s.menu.search.is_none() {
        to_foot(s, false);
    } else if act & LEFT != 0 {
        s.menu.button = at.saturating_sub(1);
    } else if act & RIGHT != 0 {
        s.menu.button = (at + 1).min(acts.len().saturating_sub(1));
    }
}

fn page(s: &mut State, act: u32) {
    let laid = laid(s);
    let Some(at) = position(s, &laid) else {
        if act & (BACK | LEFT) != 0 {
            search::leave(s);
        }
        return;
    };
    let slot = laid.slots[at];
    let fixed = slot.kind == Kind::Found && model::hidden_by(s, slot.item).is_some();
    let act = if fixed { act & !(LEFT | RIGHT | DEFAULT | CLEAR) } else { act };
    if act & (UP | DOWN) != 0 {
        match next(&laid, at, act & DOWN != 0) {
            Some(to) => focus(s, &laid, to),
            None if s.menu.again => {}
            None if act & DOWN != 0 && changes::shown(s) => to_bar(s),
            None if s.menu.search.is_none() => to_foot(s, act & UP != 0),
            None => {}
        }
    } else if act & (FIRST | LAST) != 0 {
        if let Some(to) = ends(&laid, act & LAST != 0) {
            focus(s, &laid, to);
        }
    } else if act & (LEFT | RIGHT) != 0 {
        change(s, slot.item, if act & RIGHT != 0 { 1 } else { -1 });
    } else if act & CONFIRM != 0 {
        confirm(s, slot);
    } else if act & BACK != 0 {
        back(s, &laid, slot);
    } else if act & (DEFAULT | CLEAR) != 0 {
        restore(s, slot.item, act & CLEAR != 0);
    }
    if act & (LEFT | RIGHT | CONFIRM) != 0 && matches!(slot.kind, Kind::Fold { .. }) {
        show_inside(s, slot.item);
    }
}

fn show_inside(s: &mut State, fold: Item) {
    let laid = laid(s);
    let Some(header) = laid.position(fold).map(|at| laid.slots[at]) else { return };
    let Some(well) = laid.wells.iter().find(|well| well.key == fold.key()) else { return };
    let scroll = (well.bottom + UNDER - view(s)).min(header.y - OVER);
    s.menu.scroll = s.menu.scroll.max(scroll).clamp(0., most(s, &laid));
}

fn back(s: &mut State, laid: &Laid, slot: Slot) {
    if s.menu.search.is_some() {
        search::leave(s);
        return;
    }
    match (slot.kind, slot.item, slot.fold) {
        (Kind::Fold { open: true }, Item::Fold(at), _) => toggle(s, usize::from(at)),
        (_, _, Some(fold)) if let Some(at) = laid.position(Item::Fold(fold as u8)) => focus(s, laid, at),
        _ => close(s),
    }
}

pub(super) fn deeper(s: &State, slot: Option<&Slot>) -> bool {
    s.menu.search.is_some() || slot.is_some_and(|slot| slot.fold.is_some() || slot.kind == Kind::Fold { open: true })
}

fn toggle(s: &mut State, at: usize) {
    s.menu.folds ^= 1 << at;
    if s.menu.folds & (1 << at) == 0 {
        let groups = &placement::table().groups;
        for (inner, _) in groups.iter().enumerate().filter(|(_, group)| group.within == Some(at)) {
            s.menu.folds &= !(1 << inner);
        }
    }
    let laid = laid(s);
    if let Some(header) = laid.position(Item::Fold(at as u8)) {
        focus(s, &laid, header);
    }
}

pub(super) fn change(s: &mut State, item: Item, by: i32) {
    match item {
        Item::Fold(at) => {
            let at = usize::from(at);
            if (s.menu.folds & (1 << at) == 0) == (by > 0) {
                toggle(s, at);
            }
        }
        Item::Picker => {
            let picker = presets::picker(s);
            let to = (picker.near as i32 + by).clamp(0, picker.steps as i32 - 1) as usize;
            if to != picker.near {
                presets::choose(s, to);
            }
        }
        Item::Bind(_) => s.menu.slot = usize::from(by > 0),
        _ => step(s, item, by > 0),
    }
}

fn step(s: &mut State, item: Item, up: bool) {
    let Some(choices) = model::choices(s, item) else { return };
    if let Some(why) = model::reason(s, item) {
        s.menu.note = Some(why);
        return;
    }
    let to = match choices.now {
        _ if choices.look != Look::Switch => beside(s, item, &choices, up),
        Some(k) => Some(1 - k.min(1)),
        None => Some(usize::from(up)),
    };
    if let Some(to) = to {
        pick::choose(s, item, to);
    }
}

pub(super) fn beside(s: &State, item: Item, choices: &choices::Choices, up: bool) -> Option<usize> {
    let free = |&k: &usize| model::choice_reason(s, item, k).is_none();
    let (below, above) = match (choices.now, item) {
        (Some(k), _) => (k, k + 1),
        (None, Item::Together(at)) => choices::around(s, at),
        (None, _) => (0, 0),
    };
    if up { (above..choices.names.len()).find(free) } else { (0..below).rev().find(free) }
}

fn squeezed(s: &State, item: Item) -> bool {
    if item == Item::AchFilter {
        return laid(s).position(item).is_some_and(closed_list);
    }
    choices::listed_when_squeezed() && laid(s).position(item).is_some_and(closed_list)
}

pub(super) fn list_of(s: &State, item: Item) -> Option<Open> {
    let (count, now) = if item == Item::Picker {
        let picker = presets::picker(s);
        (picker.list.len(), picker.at.or(Some(picker.near)))
    } else {
        let choices = model::choices(s, item).filter(|choices| match choices.look {
            Look::Switch => false,
            Look::Segments => squeezed(s, item),
            _ => true,
        })?;
        let own = usize::from(pick::own_rate(s, item).is_some());
        (choices.names.len() + own, choices.now.map(|k| k + own))
    };
    (count > 0).then(|| Open::new(item, count, now))
}

fn confirm(s: &mut State, slot: Slot) {
    let item = slot.item;
    if slot.kind == Kind::Found {
        return go_to(s, model::hidden_by(s, item).unwrap_or(item));
    }
    match item {
        Item::Fold(at) => return toggle(s, usize::from(at)),
        Item::Picker => {
            s.menu.list = list_of(s, item);
            return;
        }
        _ => {}
    }
    if let Some(why) = model::reason(s, item) {
        s.menu.note = Some(why);
        return;
    }
    match item {
        Item::Bind(action) => s.menu.capture = Some(Capture::new(action, s.menu.slot)),
        Item::PadButton(button) => s.menu.pad_capture = Some(padmap::Capture { console: button }),
        Item::CycleKey => s.menu.hotkey = Some(PanelKey::Cycle),
        Item::Hotkey => s.menu.hotkey = Some(PanelKey::Advanced),
        Item::ResetKeys => {
            let context = s.menu.key_context;
            if pick::edit_profile(s, |p| {
                let base = p.base;
                p.layout_mut(context).reset_in(base, context);
            }) {
                s.menu.note = Some(tr("menu.keys.reset.done"));
            }
        }
        Item::ResetPad => {
            let context = s.menu.pad_context;
            if pick::edit_profile(s, |p| p.reset_pad(context)) {
                s.menu.note = Some(tr("menu.pad.reset.done"));
            }
        }
        Item::Restart => ask(s, Question::Restart),
        // The first press only asks: this drops every value of the character.
        Item::BodyReset if s.menu.body_reset.is_none_or(|(who, at)| who != s.menu.body_who || at.elapsed().as_secs() >= 5) => {
            s.menu.body_reset = Some((s.menu.body_who, std::time::Instant::now()));
            s.menu.note = Some(tr("candybody.reset.again"));
        }
        Item::BodyReset => {
            s.menu.body_reset = None;
            let all: Vec<(usize, i16)> = (0..crate::body_shape::BODY.len()).map(|part| (part, 0)).collect();
            if pick::body(s, &all) {
                s.menu.note = Some(tr("candybody.reset.done"));
            }
        }
        _ => {
            let Some(choices) = model::choices(s, item) else { return };
            let count = choices.names.len();
            match choices.look {
                Look::Switch => step(s, item, true),
                Look::Segments if !squeezed(s, item) => {
                    let from = choices.now.unwrap_or(count - 1);
                    let free = |&k: &usize| model::choice_reason(s, item, k).is_none();
                    if let Some(to) = (1..count).map(|by| (from + by) % count).find(free) {
                        pick::choose(s, item, to);
                    }
                }
                _ => s.menu.list = list_of(s, item),
            }
        }
    }
}

pub(super) fn go_to(s: &mut State, item: Item) {
    let Some(home) = placement::home(s, item) else { return };
    turn_to(s, home.page);
    s.menu.zone = Zone::Page;
    s.menu.folds |= home.folds.iter().fold(0, |all, at| all | 1 << at);
    let laid = laid(s);
    if let Some(at) = laid.position(item) {
        focus(s, &laid, at);
        s.menu.scroll = (laid.slots[at].y - FOUND_AT).clamp(0., most(s, &laid));
    }
}

fn restore(s: &mut State, item: Item, clear: bool) {
    match item {
        Item::Picker => {
            let custom = presets::picker(s).custom;
            match (custom, clear) {
                (true, true) => presets::revert(s),
                (true, false) => presets::save(s),
                (false, _) => presets::undo(s),
            };
        }
        Item::Fold(at) => {
            let all = placement::inside(s, usize::from(at));
            pick::reset(s, &all);
        }
        Item::Bind(action) if clear && model::reason(s, item).is_none() => {
            let context = placement::steering_context(s.menu.key_context, action);
            let slot = s.menu.slot;
            pick::edit_profile(s, |p| p.layout_mut(context).clear(action, slot));
        }
        Item::AchFilter | Item::AchTrophy | Item::AchEntry(_) | Item::AchInfo(_) => {}
        _ => {
            pick::reset(s, &[item]);
        }
    }
}

fn in_list(s: &mut State, act: u32) {
    if act & CLOSE != 0 {
        close(s);
    } else if act & BACK != 0 {
        s.menu.list = None;
    } else if act & CONFIRM != 0 {
        let at = s.menu.list.as_ref().map_or(0, |open| open.focus);
        take(s, at);
    } else if let Some(open) = s.menu.list.as_mut() {
        open.step(act);
    }
}

fn take(s: &mut State, at: usize) {
    let Some(item) = s.menu.list.as_ref().filter(|open| at < open.count).map(|open| open.item) else { return };
    let done = if item == Item::Picker {
        presets::picker(s).at == Some(at) || presets::choose(s, at)
    } else {
        match pick::own_rate(s, item) {
            Some(i) if at == 0 => pick::own(s, i),
            Some(_) => pick::choose(s, item, at - 1),
            None => pick::choose(s, item, at),
        }
    };
    if done {
        s.menu.list = None;
    }
}

pub(super) fn click(s: &mut State, hit: Hit) {
    s.menu.note = None;
    if s.menu.list.is_some() {
        match hit {
            Hit::Entry(at) => {
                if let Some(open) = s.menu.list.as_mut() {
                    open.hover(at);
                }
                take(s, at);
            }
            Hit::Outside => close(s),
            _ => s.menu.list = None,
        }
        if s.menu.open {
            settle(s);
        }
        return;
    }
    if s.menu.question.is_some() && !matches!(hit, Hit::Answer(_) | Hit::BarButton(_) | Hit::Card | Hit::Bar) {
        answered(s);
    }
    match hit {
        Hit::Outside | Hit::Close => return close(s),
        Hit::Field => search::open(s, false),
        Hit::Key(k) => search::press(s, k),
        Hit::Tab(page) => {
            turn_to(s, page);
            s.menu.zone = Zone::Rail;
        }
        Hit::Restart => ask(s, Question::Restart),
        Hit::Quit => ask(s, Question::Quit),
        Hit::Answer(true) => return super::quit(s),
        Hit::Answer(false) => answered(s),
        Hit::BarButton(at) => {
            if let Some(&chosen) = changes::acts(s).get(at) {
                changes::run(s, chosen);
            }
        }
        _ => on_row(s, hit),
    }
    if s.menu.open {
        settle(s);
    }
}

pub(super) fn row_at(hit: Hit) -> Option<usize> {
    match hit {
        Hit::Row(at) | Hit::Less(at) | Hit::More(at) | Hit::Choice(at, _) | Hit::Value(at) | Hit::Track(at, _) | Hit::Button(at, _) => Some(at),
        _ => None,
    }
}

fn on_row(s: &mut State, hit: Hit) {
    if let Hit::Scroll(share) = hit {
        let laid = laid(s);
        s.menu.scroll = share * most(s, &laid);
        return;
    }
    let laid = laid(s);
    let Some((at, &slot)) = row_at(hit).and_then(|at| Some((at, laid.slots.get(at)?))) else { return };
    if !slot.takes_focus() {
        return;
    }
    let item = slot.item;
    s.menu.zone = Zone::Page;
    s.menu.focus = Some(item);
    s.menu.at = at;
    match hit {
        Hit::Less(_) => change(s, item, -1),
        Hit::More(_) => change(s, item, 1),
        Hit::Choice(_, k) => match item {
            Item::Bind(_) => {
                s.menu.slot = k.min(1);
                confirm(s, slot);
            }
            Item::PadButton(_) | Item::CycleKey | Item::Hotkey => confirm(s, slot),
            _ => {
                pick::choose(s, item, k);
            }
        },
        Hit::Track(_, share) => track(s, item, share),
        Hit::Button(_, at) => preset_button(s, at),
        Hit::Value(_) => confirm(s, Slot { kind: Kind::Row, ..slot }),
        _ => {
            let whole = matches!(slot.kind, Kind::Fold { .. } | Kind::Found | Kind::Preset);
            if whole || model::choices(s, item).is_some_and(|c| c.look == Look::Switch) {
                confirm(s, slot);
            }
        }
    }
}

fn preset_button(s: &mut State, at: usize) {
    match (presets::picker(s).custom, at) {
        (true, 0) => presets::revert(s),
        (true, _) => presets::save(s),
        (false, _) => presets::undo(s),
    };
}

pub(super) fn track(s: &mut State, item: Item, share: f32) {
    if let Some(why) = model::reason(s, item) {
        s.menu.note = Some(why);
        return;
    }
    let Some(choices) = model::choices(s, item) else { return };
    let last = choices.names.len().saturating_sub(1);
    let asked = (share * last as f32).round() as usize;
    let to = (0..=asked.min(last)).rev().chain(asked.min(last) + 1..=last).find(|&k| model::choice_reason(s, item, k).is_none());
    if let Some(to) = to.filter(|&to| choices.now != Some(to)) {
        pick::choose(s, item, to);
    }
}

pub(super) fn hover(s: &mut State, hit: Hit) -> bool {
    if s.menu.question.is_some() {
        return false;
    }
    if let Some(open) = s.menu.list.as_mut() {
        return if let Hit::Entry(at) = hit { open.hover(at) } else { false };
    }
    if matches!(hit, Hit::Bar | Hit::BarButton(_)) {
        let before = (s.menu.zone, s.menu.button);
        if s.menu.zone != Zone::Bar {
            to_bar(s);
        }
        if let Hit::BarButton(at) = hit {
            s.menu.button = at;
        }
        return (s.menu.zone, s.menu.button) != before;
    }
    let laid = laid(s);
    let Some((at, slot)) = row_at(hit).and_then(|at| Some((at, laid.slots.get(at)?))) else { return false };
    if !slot.takes_focus() || (s.menu.zone == Zone::Page && s.menu.focus == Some(slot.item)) {
        return false;
    }
    s.menu.zone = Zone::Page;
    s.menu.focus = Some(slot.item);
    s.menu.at = at;
    true
}

pub(super) fn wheel(s: &mut State, notches: i32) {
    if let Some(open) = s.menu.list.as_mut() {
        open.wheel(notches);
        return;
    }
    let laid = laid(s);
    s.menu.scroll = (s.menu.scroll - notches as f32 * NOTCH).clamp(0., most(s, &laid));
}

pub(super) fn expand_all(s: &mut State) {
    let all = placement::table().groups.iter().enumerate().filter(|(_, group)| group.fold);
    s.menu.folds = all.fold(0, |folds, (at, _)| folds | 1 << at);
}
