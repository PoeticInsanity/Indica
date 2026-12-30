// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::settings::Target;
use coroq_gpu::overlay::menu::{Bar, Button, Help, Passage, Timing, Weight};
use coroq_gpu::presentation::{
    display::{self, tearing},
    hdr,
};
use serde_json::{Value, json};

use super::super::{State, editor, frame_warp_at_start, graphics::warp_shape_at_start};
use super::model::{self, Item, card, choices, input_rows, sharpening, tell, tr};
use super::pick::{self, Change};
use super::{Question, placement};
use crate::framewarp::{Edges, REACHES};

const NAMED: usize = 6;
const OFF: usize = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Discard,
    Restart,
    Apply,
    Cancel,
    RestartNow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Waiting {
    held: Vec<Item>,
    launch: Vec<Item>,
}

fn held(s: &State) -> Vec<Item> {
    let all: Vec<Item> = s.menu.staged.pending().map(|(i, _)| Item::Setting(i)).collect();
    let rows: Vec<Item> = all.iter().copied().filter(|&item| model::visible(s, item)).collect();
    if rows.is_empty() { all } else { rows }
}

pub(super) fn waiting(s: &State) -> Waiting {
    let held = if s.menu.explicit { held(s) } else { Vec::new() };
    let launch = placement::everywhere(s)
        .filter(|&item| !matches!(item, Item::Together(_)) && model::waits(s, item) == Timing::Launch)
        .collect();
    Waiting { held, launch }
}

fn named(s: &State, items: &[Item]) -> Vec<(String, Item)> {
    let group = |item: Item| {
        let Item::Setting(i) = item else { return None };
        placement::table().together.iter().position(|t| t.levels.iter().any(|level| level.values.iter().any(|&(o, _)| o == i)))
    };
    let mut names: Vec<(String, Item)> = Vec::new();
    for &item in items {
        let shared = group(item).filter(|&at| items.iter().filter(|&&other| group(other) == Some(at)).count() > 1);
        let row = shared.map_or(item, |at| Item::Together(at as u8));
        let name = model::label(s, row);
        if names.iter().all(|(other, _)| *other != name) {
            names.push((name, row));
        }
    }
    names
}

fn names(s: &State, items: &[Item]) -> Vec<String> {
    named(s, items).into_iter().map(|(name, _)| name).collect()
}

pub(super) fn help(s: &State) -> Help {
    let waiting = waiting(s);
    let mut passages: Vec<Passage> = s.menu.note.clone().map(Passage::Locked).into_iter().collect();
    for (timing, items) in [(Timing::Pause, &waiting.held), (Timing::Launch, &waiting.launch)] {
        let rows = named(s, items);
        passages.extend(super::view::when(timing).filter(|_| !rows.is_empty()));
        passages.extend(rows.into_iter().map(|(name, row)| {
            let value = model::choices(s, row).map_or_else(String::new, |choices| choices.value().to_owned());
            Passage::Pair { name, value, picked: false }
        }));
    }
    Help { title: tr("menu.changes"), passages }
}

impl Waiting {
    pub(super) fn any(&self) -> bool {
        !self.held.is_empty() || !self.launch.is_empty()
    }

    fn acts(&self) -> Vec<Act> {
        let restart = (!self.launch.is_empty()).then_some(Act::Restart);
        let apply = (!self.held.is_empty()).then_some(Act::Apply);
        [Some(Act::Discard), restart, apply].into_iter().flatten().collect()
    }
}

pub(super) fn shown(s: &State) -> bool {
    matches!(s.menu.question, Some(Question::Restart)) || waiting(s).any()
}

pub(super) fn acts(s: &State) -> Vec<Act> {
    if s.menu.question == Some(Question::Restart) { vec![Act::Cancel, Act::RestartNow] } else { waiting(s).acts() }
}

fn lines(held: Vec<String>, launch: Vec<String>) -> Vec<String> {
    let count = held.len() + launch.len();
    let mut lines = Vec::new();
    let mut last = None;
    let names = if held.is_empty() || launch.is_empty() {
        [held, launch].concat()
    } else {
        let pause = held.iter().map(|name| tell("menu.changes.pause", &[name]));
        let next: Vec<String> = launch.iter().map(|name| tell("menu.changes.next", &[name])).collect();
        lines.push(pause.chain(next.iter().cloned()).collect::<Vec<_>>().join(", "));
        last = Some(format!("{}, +{}", launch[0], count - 1));
        [next, held].concat()
    };
    lines.push(names.join(", "));
    lines.extend((1..count.min(NAMED)).rev().map(|k| format!("{}, +{}", names[..k].join(", "), count - k)));
    lines.extend(last);
    lines
}

pub(super) fn bar(s: &State, key: String) -> Option<Bar> {
    let focus = |acts: &[Act]| (s.menu.zone == super::Zone::Bar).then(|| s.menu.button.min(acts.len().saturating_sub(1)));
    if s.menu.question == Some(Question::Restart) {
        let word = |key: &str, weight| Button { word: tr(key), key: String::new(), weight };
        return Some(Bar {
            waits: Timing::Launch,
            title: tr("menu.restart.question"),
            lines: vec![super::save_line()],
            key: String::new(),
            buttons: vec![word("menu.hint.cancel", Weight::Quiet), word("menu.changes.restart", Weight::Main)],
            focus: Some(s.menu.button.min(1)),
        });
    }
    let waiting = waiting(s);
    if !waiting.any() {
        return None;
    }
    let (held, launch) = (names(s, &waiting.held), names(s, &waiting.launch));
    let count = held.len() + launch.len();
    let title = match (held.is_empty(), count) {
        (false, 1) => tr("menu.changes.one"),
        (false, n) => tell("menu.changes.many", &[&n.to_string()]),
        (true, 1) => tr("menu.changes.next.one"),
        (true, n) => tell("menu.changes.next.many", &[&n.to_string()]),
    };
    let acts = waiting.acts();
    let buttons = acts
        .iter()
        .map(|act| {
            let (word, main) = match act {
                Act::Discard | Act::Cancel => ("menu.changes.discard", false),
                Act::Restart | Act::RestartNow => ("menu.changes.restart", !acts.contains(&Act::Apply)),
                Act::Apply => ("menu.apply", true),
            };
            Button { word: tr(word), key: String::new(), weight: if main { Weight::Main } else { Weight::Quiet } }
        })
        .collect();
    let focus = focus(&acts);
    Some(Bar {
        waits: if waiting.launch.is_empty() { Timing::Pause } else { Timing::Launch },
        title,
        lines: lines(held, launch),
        key: if focus.is_some() { String::new() } else { key },
        buttons,
        focus,
    })
}

fn running(s: &State, item: Item) -> Option<Change> {
    use coroq_gpu::memory::pager::texture_budget::WORDS;
    let start = editor::startup();
    let field = |key: &str, value: Value| Some(Change { picks: Vec::new(), fields: vec![(key.to_owned(), Some(value))] });
    let k = match item {
        Item::Setting(i) if card::latency_waiting(s, i) => return field(editor::VENDOR_LATENCY, json!(start.vendor_latency)),
        Item::Setting(i) if matches!(s.opts[i].def.target, Target::OutputSize { .. }) => {
            let start = display::at_start();
            return Some(pick::size_put_back(i, s.opts[i].running, start.size, start.lines));
        }
        Item::Setting(i) => return Some(Change { picks: vec![(i, s.opts[i].running)], fields: Vec::new() }),
        Item::Sharpening => {
            let at = sharpening::fsr_switch()?;
            let (key, value) = super::super::switches::field(at, usize::from(start.switches[at]))?;
            return Some(Change { picks: Vec::new(), fields: vec![(key.into(), Some(value).filter(|v| !v.is_null()))] });
        }
        Item::Vram => return field("vram_limit_mb", json!(start.limit)),
        Item::DlssModel => start.preset,
        Item::TextureBudget => WORDS.iter().position(|&word| word == start.texture_budget.word())?,
        Item::AliasShare => start.alias_share,
        Item::DlssFgRoute => usize::from(start.fg_route),
        Item::XefgMfg => usize::from(start.xefg_mfg),
        Item::FrameWarp => usize::from(frame_warp_at_start()),
        Item::FrameWarpReach => REACHES.iter().position(|&reach| reach == warp_shape_at_start().0)?,
        Item::FrameWarpEdges => Edges::ALL.iter().position(|&edges| edges == warp_shape_at_start().1)?,
        Item::RayTracing => usize::from(!start.rt_off),
        Item::RtOffLight => usize::from(!start.light_off),
        Item::ScreenEffect(at) => usize::from(!start.effects_off[usize::from(at)]),
        Item::MfgUnlocker => usize::from(start.mfg_unlocker),
        Item::Cores => start.placement,
        Item::Ecores => start.ecores,
        Item::PipelineWorkers => start.workers,
        Item::KeepAwake => usize::from(!start.keep_awake_off),
        Item::Switch(at) => {
            let word = usize::from(start.switches[usize::from(at)]);
            choices::on_word(usize::from(at)).map_or(word, |on| usize::from(word == on))
        }
        Item::Console => usize::from(start.series_s()),
        Item::Tearing => usize::from(tearing::current()),
        Item::Shape => display::shape().index(),
        Item::WideUi => display::wide_ui().index(),
        Item::Hdr => hdr::chosen().0.index(),
        Item::HdrPeak => hdr::PEAKS.iter().position(|&nits| nits == hdr::chosen().1)?,
        Item::HdrBlack => hdr::BLACKS.iter().position(|&units| units == hdr::chosen_tone().1)?,
        _ => return None,
    };
    pick::of(s, item, k)
}

fn discard(s: &mut State) {
    let waiting = waiting(s);
    pick::discard(s);
    let mut back = Change::default();
    for &item in &waiting.launch {
        if let Some(change) = running(s, item) {
            back.join(change);
        }
    }
    let done = pick::write(s, back, "the changes discarded");
    if done && waiting.launch.iter().any(|item| matches!(item, Item::Dlc | Item::DlcAddon(_))) {
        let start = crate::modules::online::xstore::dlc_at_start();
        pick::edit_profile(s, |p| p.dlc = start);
    }
    let pads: Vec<_> = waiting.launch.iter().filter_map(|item| if let Item::Input(row) = item { Some(*row) } else { None }).collect();
    if done && !pads.is_empty() {
        pick::edit_profile(s, |p| pads.iter().for_each(|&row| input_rows::pick(p, row, OFF)));
    }
    s.menu.undo = None;
}

pub(super) fn run(s: &mut State, act: Act) {
    match act {
        Act::Discard => discard(s),
        Act::Apply => {
            pick::commit(s, "the Changes bar");
        }
        Act::Restart => {
            super::ask(s, Question::Restart);
            return;
        }
        Act::Cancel => {
            super::answered(s);
            return;
        }
        Act::RestartNow => {
            super::relaunch(s);
            return;
        }
    }
    let left = acts(s).len();
    if left == 0 {
        s.menu.zone = super::Zone::Page;
    }
    s.menu.button = left.saturating_sub(1);
}

#[cfg(test)]
mod tests {
    use super::{lines, tell};

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn the_bar_has_a_shorter_line_for_every_width() {
        assert_eq!(lines(names(&["A", "B"]), Vec::new()), ["A, B", "A, +1"]);
        assert_eq!(lines(Vec::new(), names(&["A", "B"])), ["A, B", "A, +1"]);
        assert_eq!(lines(names(&["A"]), Vec::new()), ["A"]);
    }

    #[test]
    fn a_short_line_still_says_what_waits_for_the_next_launch() {
        let next = |name: &str| tell("menu.changes.next", &[name]);
        let both = lines(names(&["A", "B"]), names(&["C"]));
        assert!(both[0].ends_with(&next("C")), "{both:?}");
        assert_eq!(both[1..], [format!("{}, A, B", next("C")), format!("{}, A, +1", next("C")), format!("{}, +2", next("C")), "C, +2".to_owned()]);
        let many = lines(names(&["A", "B", "C", "D", "E", "F"]), names(&["G", "H"]));
        assert_eq!(many[many.len() - 3..], [format!("{}, {}, +6", next("G"), next("H")), format!("{}, +7", next("G")), "G, +7".to_owned()]);
    }
}
