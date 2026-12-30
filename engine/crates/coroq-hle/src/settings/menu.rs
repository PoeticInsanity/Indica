// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

mod achievements;
#[cfg(test)]
mod cards;
mod changes;
#[cfg(test)]
mod hard_tests;
mod list;
pub(super) mod model;
mod nav;
mod pick;
mod placement;
mod presets;
#[cfg(test)]
mod restart_tests;
mod search;
mod second_press;
mod since;
mod staged;
#[cfg(test)]
mod sizes_tests;
#[cfg(test)]
mod start_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod values_tests;
mod view;

use super::{
    Pick, QUEUED, State,
    achievements_view::{self, Handle as AchievementsHandle},
    bindings::{self, Capture, Outcome, Reserved},
    editor, lang, notice, padmap, profile,
    quality_change::{self, Stage},
    state, switches,
};
use coroq_game::settings::TakesEffect;
use coroq_gpu::overlay::{
    self,
    menu::{Hit, Sheet, Spot, Timing},
};
use coroq_gpu::presentation::upscale::nr;
use model::{Item, tell, tr};
pub(super) use placement::contract;
use std::time::{Duration, Instant};

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 16;
pub const BACK: u32 = 32;
pub const PREV_PAGE: u32 = 64;
pub const NEXT_PAGE: u32 = 128;
pub const TOGGLE: u32 = 256;
pub const DEFAULT: u32 = 512;
pub const CLEAR: u32 = 1024;
pub const FIRST: u32 = 2048;
pub const LAST: u32 = 4096;
pub const CLOSE: u32 = 8192;
pub(crate) const CYCLE: u32 = 16384;
pub const FIND: u32 = 32768;
pub(crate) const PANEL: u32 = 65536;
pub const CHANGES: u32 = 262144;
pub const SEE: u32 = 524288;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelKey {
    Cycle,
    Advanced,
}

fn pressed_since(held: u32, previous: &mut u32) -> u32 {
    held & !std::mem::replace(previous, held)
}

fn panel_step(now: Option<bool>, key: PanelKey, p: &profile::Profile, bench: bool) -> Option<bool> {
    match key {
        PanelKey::Cycle => overlay::panel_cycle(now, p.opens_wide(bench), p.simple_close && !bench),
        PanelKey::Advanced => (now != Some(true)).then_some(true),
    }
}

fn panel_key(key: PanelKey) {
    let p = profile::current();
    let now = overlay::perf::visible().then(overlay::perf::advanced);
    let vk = match key {
        PanelKey::Cycle => p.cycle_key,
        PanelKey::Advanced => p.hotkey,
    };
    let name = bindings::key_name(vk);
    let bench = overlay::bench_runs();
    let (panel, views) = if bench { ("benchmark panel", ["compact", "full"]) } else { ("performance panel", ["simple view", "advanced view"]) };
    match panel_step(now, key, &p, bench) {
        None => {
            if now.is_some() {
                overlay::perf::toggle();
            }
            tracing::info!("{panel}: hidden by {name}");
        }
        Some(advanced) => {
            overlay::perf::configure(advanced, p.hidden);
            let view = views[usize::from(advanced)];
            if now.is_none() {
                overlay::perf::toggle();
                tracing::info!("{panel}: shown ({view}) by {name}");
            } else {
                tracing::info!("{panel}: {view} by {name}");
            }
        }
    }
}

pub(crate) fn dlss5_key() {
    if overlay::bench_runs() {
        return;
    }
    if let Some(said) = state().as_mut().and_then(|s| turn_dlss5(s, nr::standing)) {
        tracing::info!("settings: the key of DLSS 5: {said}");
        notice::answer("dlss5", &said);
    }
}

fn turn_dlss5(s: &mut State, standing: fn() -> nr::Standing) -> Option<String> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static MODE: AtomicUsize = AtomicUsize::new(1);
    let item = Item::Switch(switches::of("dlss_nr")? as u8);
    let choices = model::choices(s, item)?;
    let to = match choices.now {
        Some(on) if on != 0 => {
            MODE.store(on, Relaxed);
            0
        }
        _ => MODE.load(Relaxed),
    };
    let locked = model::locks::dlss5_key().or_else(|| model::reason(s, item));
    let locked = locked.or_else(|| model::choice_reason(s, item, to));
    if locked.is_some() {
        return locked;
    }
    let change = pick::of(s, item, model::choices::stored(item, to))?;
    if !pick::give(s, change) {
        return s.menu.note.take();
    }
    s.menu.undo = None;
    let now = tell("fg.why.generator", &[&model::label(s, item), &choices.names[to]]);
    let mut more = Vec::new();
    if model::timing(s, item) == Timing::Launch {
        more.push(tr("menu.when.launch"));
    }
    if to != 0 {
        more.extend(model::neural_kept_off(standing()));
    }
    if more.is_empty() {
        return Some(now);
    }
    let lang = lang::current();
    let stop = lang.stop();
    let said: Vec<String> =
        std::iter::once(now).chain(more).map(|said| if said.ends_with(stop) { said } else { said + stop }).collect();
    Some(lang.sentences(&said))
}

static TYPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn search_typing() -> bool {
    TYPING.load(std::sync::atomic::Ordering::Relaxed)
}

const SWALLOW_MOST: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Zone {
    Rail,
    #[default]
    Page,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    Quit,
    Restart,
}

pub(super) struct Menu {
    open: bool,
    opening: u32,
    view: u32,
    zone: Zone,
    asked_from: Zone,
    question: Option<Question>,
    button: usize,
    rail: Spot,
    page: usize,
    focus: Option<Item>,
    at: usize,
    scroll: f32,
    folds: u64,
    body_who: usize,
    body_reset: Option<(usize, std::time::Instant)>,
    slot: usize,
    pub(super) launch: Option<editor::Launch>,
    held: u32,
    keys: Vec<u8>,
    pad: bool,
    repeat: Option<(u32, Instant)>,
    again: bool,
    swallow: bool,
    swallow_at: Option<Instant>,
    capture: Option<Capture>,
    key_context: bindings::Context,
    pad_context: bindings::Context,
    pad_capture: Option<padmap::Capture>,
    pad_down: u32,
    hotkey: Option<PanelKey>,
    note: Option<String>,
    refresh: Option<Instant>,
    mouse: Option<(f32, f32)>,
    over: Option<Hit>,
    press: Option<Hit>,
    last_press: Option<second_press::Press>,
    drag: Option<Hit>,
    last: Option<Sheet>,
    see: bool,
    pub(super) explicit: bool,
    by_quit: bool,
    search: Option<search::Search>,
    staged: staged::Staged,
    list: Option<list::Open>,
    shelf: presets::Shelf,
    undo: Option<presets::Undo>,
    since: since::Watch,
    ach_gate: bool,
    ach_filter: u8,
    ach: AchievementsHandle,
}

fn switched(name: &str) -> Option<bool> {
    match std::env::var(name).ok()?.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

impl Menu {
    pub(in crate::settings) fn new() -> Menu {
        let explicit = switched("COROQ_F10_APPLY") != Some(false);
        let when = if explicit { "wait for Apply or for the menu to close" } else { "are given 1.5 s after the last one" };
        tracing::info!(explicit, "settings menu: changes that pause the picture {when}");
        let by_quit = switched("COROQ_RESTART_BY_QUIT") == Some(true);
        tracing::info!(by_quit, "settings menu: a restart button over the quit button");
        let ach_gate = achievements_view::gate_on();
        let ach = AchievementsHandle::production(ach_gate);
        if ach_gate {
            tracing::info!("settings menu: Achievements tab enabled by COROQ_ACHIEVEMENTS");
        }
        Menu { explicit, by_quit, ach_gate, ach, ..Menu::closed() }
    }

    fn closed() -> Menu {
        Menu {
            open: false,
            opening: 0,
            view: 0,
            zone: Zone::Page,
            asked_from: Zone::Page,
            question: None,
            button: 0,
            rail: Spot::Tab,
            page: 0,
            focus: None,
            at: 0,
            scroll: 0.,
            folds: 0,
            body_who: 0,
            body_reset: None,
            slot: 0,
            launch: None,
            held: 0,
            keys: Vec::new(),
            pad: false,
            repeat: None,
            again: false,
            swallow: false,
            swallow_at: None,
            capture: None,
            key_context: bindings::Context::default(),
            pad_context: bindings::Context::default(),
            pad_capture: None,
            pad_down: 0,
            hotkey: None,
            note: None,
            refresh: None,
            mouse: None,
            over: None,
            press: None,
            last_press: None,
            drag: None,
            last: None,
            see: false,
            explicit: true,
            by_quit: false,
            search: None,
            staged: staged::Staged::default(),
            list: None,
            shelf: presets::Shelf::default(),
            undo: None,
            since: since::Watch::default(),
            ach_gate: false,
            ach_filter: 0,
            ach: AchievementsHandle::loading(),
        }
    }
}

fn sync_achievements(s: &State) {
    let visible = s.menu.open && s.menu.ach_gate && s.menu.page == placement::ACHIEVEMENTS;
    s.menu.ach.set_visible(visible);
}

fn open(s: &mut State, pointer: Option<(f32, f32)>) {
    s.menu.open = true;
    s.menu.opening = s.menu.opening.wrapping_add(1).max(1);
    s.menu.zone = Zone::Page;
    s.menu.mouse = pointer;
    if switched("COROQ_F10_EXPAND") == Some(true) {
        nav::expand_all(s);
    }
    nav::settle(s);
    pick::kept_apart(s, editor::refused_file().or_else(profile::refused_file));
    sync_achievements(s);
    tracing::info!("settings menu: opened");
}

fn close(s: &mut State) {
    if s.menu.open {
        tracing::info!("settings menu: closed");
    }
    pick::commit(s, "the menu closed");
    let m = &mut s.menu;
    m.open = false;
    m.capture = None;
    m.pad_capture = None;
    m.hotkey = None;
    m.note = None;
    m.swallow = true;
    m.swallow_at = Some(Instant::now());
    m.repeat = None;
    m.last = None;
    m.over = None;
    m.press = None;
    m.drag = None;
    m.list = None;
    m.see = false;
    m.undo = None;
    m.since.forget();
    m.question = None;
    m.rail = Spot::Tab;
    m.ach_filter = 0;
    if m.search.take().is_some() {
        m.focus = None;
        m.scroll = 0.;
    }
    TYPING.store(false, std::sync::atomic::Ordering::Relaxed);
    sync_achievements(s);
    overlay::hide();
}

pub(super) fn keep_for_next_start(s: &mut State) {
    pick::keep_for_next_start(s);
}

pub(super) fn keep_title_picks(s: &mut State, picks: Vec<(usize, Pick)>) {
    if !pick::write(s, pick::Change { picks, fields: Vec::new() }, "chosen in the game's own menu") {
        tracing::warn!("settings menu: a choice of the game's own menu is not kept: {} not written", editor::path().display());
    }
}

fn turn(s: &mut State) {
    s.menu.view = s.menu.view.wrapping_add(1);
    s.menu.scroll = 0.;
    s.menu.focus = None;
    s.menu.at = 0;
    s.menu.list = None;
}

fn ask(s: &mut State, question: Question) {
    if s.menu.question.is_none() {
        s.menu.asked_from = s.menu.zone;
    }
    s.menu.question = Some(question);
    let (zone, button) = match question {
        Question::Quit => (Zone::Rail, 1),
        Question::Restart => (Zone::Bar, 0),
    };
    s.menu.zone = zone;
    s.menu.button = button;
}

fn answered(s: &mut State) {
    if s.menu.question.take().is_some() {
        s.menu.zone = s.menu.asked_from;
        s.menu.button = changes::acts(s).len().saturating_sub(1);
    }
}

fn relaunch(s: &mut State) {
    if crate::modules::storage::xgamesave::saving() {
        tracing::info!("settings menu: restart held back: a save is being written");
        return;
    }
    if !pick::commit(s, "the restart") {
        answered(s);
        return;
    }
    tracing::info!("settings menu: restart the game");
    close(s);
    crate::modules::system::lifecycle::restart();
}

fn save_line() -> String {
    use crate::modules::storage::xgamesave;
    if xgamesave::saving() {
        return tr("menu.restart.saving");
    }
    match xgamesave::since_last_save() {
        Some(ago) => tell("menu.restart.saved", &[&(ago.as_secs() / 60).max(1).to_string()]),
        None => tr("menu.restart.unsaved"),
    }
}

fn quit(s: &mut State) {
    tracing::info!("settings menu: quit the game (the menu's quit button)");
    close(s);
    crate::modules::system::lifecycle::quit(crate::modules::system::lifecycle::Quit::Menu);
}

fn count(at: Instant) -> since::Count {
    let generated = coroq_gpu::presentation::framegen::dlssfg::running().is_some();
    let by_displayed = generated && !profile::current().large_rendered;
    since::Count { at, pictures: overlay::menu::pictures(), by_displayed }
}

fn show(s: &mut State) {
    if view::on_quick(s) {
        presets::look(s, Instant::now());
    }
    let typing = s.menu.search.as_ref().is_some_and(|search| !search.pad);
    TYPING.store(typing, std::sync::atomic::Ordering::Relaxed);
    sync_achievements(s);
    let sheet = view::sheet(s);
    if s.menu.last.as_ref() != Some(&sheet) {
        s.menu.last = Some(sheet.clone());
        overlay::show_menu(sheet);
    }
}

pub(super) fn apply(s: &mut State, i: usize, to: Pick) {
    if s.menu.staged.get(i).is_some() {
        tracing::info!("settings menu: {} changed by another program: the choice held for it is dropped", s.opts[i].def.key);
        s.menu.staged.put(i, to, to, Instant::now());
    }
    let opt = &mut s.opts[i];
    let def = opt.def;
    opt.wanted = to;
    match opt.when(s.live) {
        TakesEffect::Start(_) => quality_change::choice(opt, to, Stage::NextStart),
        _ if def.target.writes_guest_block() => {
            opt.queued = Some(to);
            quality_change::choice(opt, to, Stage::Queued);
            QUEUED.store(true, std::sync::atomic::Ordering::Release);
        }
        _ => {
            opt.running = to;
            super::ours(def.target, opt.written());
            if def.target == coroq_game::settings::Target::DrawDistance {
                super::draw_distance_changed(s);
            }
        }
    }
}

pub(super) fn extra_image() -> overlay::ExtraImage {
    state().as_ref().map_or(overlay::ExtraImage::Off, model::extra_image)
}

pub(super) fn update_launch(s: &mut State, next: editor::Launch) {
    s.menu.launch = Some(next);
    super::effects::follow(next);
}

fn capture_hotkey(s: &mut State, which: PanelKey, vk: u8) {
    s.menu.note = None;
    if vk == 0x1b {
        s.menu.hotkey = None;
        return;
    }
    let name = bindings::key_name(vk);
    let p = profile::current();
    let (other, what) = match which {
        PanelKey::Cycle => (p.hotkey, "the key that cycles the panel"),
        PanelKey::Advanced => (p.cycle_key, "the advanced panel's key"),
    };
    if bindings::Context::ALL.into_iter().any(|c| profile::panel_key_refused(vk, other, p.layout(c))) {
        tracing::info!(
            "settings menu: {name} refused as {what} (it takes Insert, F1 to F6, F9, F12 to F24 or a punctuation key, none of the stand-in pad's nor the panel's other key)"
        );
        s.menu.note = Some(tr("panel.key_refused"));
        return;
    }
    let done = pick::edit_profile(s, |p| match which {
        PanelKey::Cycle => p.cycle_key = vk,
        PanelKey::Advanced => p.hotkey = vk,
    });
    if done {
        tracing::info!("settings menu: {what} is now {name} ({})", profile::path().display());
        s.menu.held |= match which {
            PanelKey::Cycle => PANEL,
            PanelKey::Advanced => CYCLE,
        };
    }
    s.menu.hotkey = None;
}

fn capture(s: &mut State, vk: u8, swap: bool) {
    if let Some(which) = s.menu.hotkey {
        return capture_hotkey(s, which, vk);
    }
    let Some(cap) = s.menu.capture.as_mut() else {
        return;
    };
    let (action, slot) = (cap.action, cap.slot);
    let context = placement::steering_context(s.menu.key_context, action);
    let p = profile::current();
    let mut keys = *p.layout(context);
    if vk == 0x2e {
        keys.clear(action, slot);
    } else {
        let outcome = if !swap && vk != 0 && vk == p.cycle_key {
            Outcome::Refused { key: vk, why: Reserved::Panel }
        } else if swap {
            cap.swap(&mut keys, p.hotkey)
        } else {
            cap.press(vk, &mut keys, p.hotkey)
        };
        match outcome {
            Outcome::Cancelled => {
                s.menu.capture = None;
                s.menu.note = None;
                return;
            }
            Outcome::Taken { key, by, slot: other } => {
                tracing::info!(
                    "settings menu: {} is {} key {}: pressed again it moves to {} key {}, Tab swaps them",
                    bindings::key_name(key),
                    by.name(),
                    other + 1,
                    action.name(),
                    slot + 1
                );
                s.menu.note = Some(tell("menu.capture.taken", &[&model::action_label(by)]));
                return;
            }
            Outcome::Refused { key, why } => {
                tracing::info!("settings menu: {} refused for {} ({why:?})", bindings::key_name(key), action.name());
                s.menu.note = Some(tr(match why {
                    Reserved::Panel => "menu.capture.reserved.panel",
                    Reserved::Window => "menu.capture.reserved.window",
                    Reserved::System => "menu.capture.reserved.system",
                }));
                return;
            }
            Outcome::Bound { .. } => {}
        }
    }
    s.menu.note = None;
    if pick::edit_profile(s, |p| *p.layout_mut(context) = keys) {
        let now = keys.keys(action)[slot];
        tracing::info!(
            "settings menu: {} key {} ({}) is now {} ({})",
            action.name(),
            slot + 1,
            context.word(),
            if now == 0 { "none".to_owned() } else { bindings::key_name(now) },
            profile::path().display()
        );
    }
    s.menu.capture = None;
}

fn pad_capture(s: &mut State, pressed: u32) {
    let Some(cap) = s.menu.pad_capture else {
        return;
    };
    let context = s.menu.pad_context;
    let mut map = *profile::current().pad_layout(context);
    match cap.press(pressed, &mut map) {
        None => return,
        Some(padmap::Outcome::Kept | padmap::Outcome::Cancelled) => s.menu.note = None,
        Some(padmap::Outcome::Swapped { physical, with }) => {
            if pick::edit_profile(s, |p| p.set_pad_layout(context, map)) {
                tracing::info!(
                    "settings: the controller's {} plays {} now, and what played it plays {} ({})",
                    physical.name(),
                    cap.console.name(),
                    with.name(),
                    context.word()
                );
                s.menu.note = Some(tell("menu.pad.swapped", &[&model::pad_label(with)]));
            }
        }
    }
    s.menu.pad_capture = None;
}

fn refused(file: &std::path::Path, e: &std::io::Error) -> String {
    tracing::warn!("settings: {} not written: {e}", file.display());
    tell("menu.file_refused", &[&file.display().to_string()])
}

/// F11: DLSS 5 off, or on with the look last chosen.
pub(super) fn neural_switched(s: &mut State) {
    let row = Item::Switch(switches::of("dlss_nr").expect("dlss_nr is a switch") as u8);
    if let Some(why) = model::reason(s, row) {
        tracing::warn!("DLSS 5: not switched by F11: {why}");
        return;
    }
    s.menu.undo = None;
    let mut on = false;
    let done = pick::edit(s, |_, fields| {
        on = switch_neural(fields);
        Ok(())
    });
    if done {
        tracing::info!(on, "DLSS 5: switched by F11");
    } else {
        tracing::warn!(on, "DLSS 5: not switched by F11, the settings were not written");
    }
    if s.menu.open {
        show(s);
    }
}

fn switch_neural(fields: &mut serde_json::Map<String, serde_json::Value>) -> bool {
    let at = switches::of("dlss_nr").expect("dlss_nr is a switch");
    let on = switches::picks_of(fields)[at] == 0;
    if on {
        fields.insert("dlss_nr".into(), "on".into());
    } else {
        fields.remove("dlss_nr");
    }
    on
}

pub(super) fn mode_not_kept(s: Option<&mut State>, e: &std::io::Error) {
    let why = refused(editor::path(), e);
    if let Some(s) = s {
        s.menu.note = Some(why);
        show(s);
    }
}

fn waiting_for_a_key(s: &mut State, pressed: u32, new_key: Option<u8>, pad_pressed: u32) -> bool {
    if s.menu.pad_capture.is_some() {
        if matches!(new_key, Some(0x1b | 2)) {
            s.menu.pad_capture = None;
            s.menu.note = None;
            show(s);
        } else if pad_pressed != 0 {
            pad_capture(s, pad_pressed);
            show(s);
        }
        return true;
    }
    if s.menu.capture.is_none() && s.menu.hotkey.is_none() {
        return false;
    }
    if let Some(vk) = new_key {
        let swap = vk == 9 && s.menu.capture.as_ref().is_some_and(Capture::awaiting_swap);
        capture(s, vk, swap);
        show(s);
    } else if pressed & (BACK | CLOSE) != 0 {
        s.menu.capture = None;
        s.menu.hotkey = None;
        s.menu.note = None;
        show(s);
    }
    true
}

const FIRST_REPEAT: Duration = Duration::from_millis(350);
const REPEAT: Duration = Duration::from_millis(90);

fn repeated(s: &mut State, pressed: u32, held: u32, now: Instant) -> u32 {
    let directions = pressed & (UP | DOWN | LEFT | RIGHT);
    if directions != 0 {
        s.menu.repeat = Some((directions & directions.wrapping_neg(), now + FIRST_REPEAT));
    } else if let Some((direction, at)) = s.menu.repeat {
        if held & direction == 0 {
            s.menu.repeat = None;
        } else if now >= at {
            s.menu.repeat = Some((direction, now + REPEAT));
            return direction;
        }
    }
    0
}

fn over_column(s: &mut State, hit: Option<Hit>, click: bool, held: bool) -> bool {
    let before = (s.menu.over, s.menu.press);
    if let Some(hit) = hit {
        let free = click || !held || s.menu.press == Some(hit);
        s.menu.over = (free && matches!(hit, Hit::Tab(_) | Hit::Quit | Hit::Restart)).then_some(hit);
    }
    s.menu.press = if click { s.menu.over } else { s.menu.press.filter(|_| held) };
    (s.menu.over, s.menu.press) != before
}

fn pointed(s: &mut State, new_key: Option<u8>, keys: &[u8], pointer: Option<(f32, f32)>) -> bool {
    let hit = pointer.map(|(x, y)| overlay::menu::hit(x, y));
    let moved = pointer != s.menu.mouse;
    s.menu.mouse = pointer;
    if new_key == Some(1) {
        s.menu.drag = hit.filter(|hit| matches!(hit, Hit::Track(..) | Hit::Scroll(_)));
        return hit.is_some_and(|hit| {
            nav::click(s, hit);
            true
        });
    }
    if !keys.contains(&1) {
        s.menu.drag = None;
    } else if moved && let (Some(from), Some(hit)) = (s.menu.drag, hit) {
        let same = match (from, hit) {
            (Hit::Scroll(_), Hit::Scroll(_)) => true,
            (Hit::Track(row, _), Hit::Track(at, _)) => row == at,
            _ => false,
        };
        if same {
            nav::click(s, hit);
        }
        return same;
    }
    moved && hit.is_some_and(|hit| nav::hover(s, hit))
}

pub(crate) fn poll(held: u32, anything: bool, keys: &[u8], pointer: Option<(f32, f32)>, wheel: i32, pad: u32) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    super::title_menu::look(s);
    super::graphics::reread(s, false);
    super::applied::look_once_a_second(&s.opts);
    super::measured::look(&s.opts);
    let pressed = pressed_since(held, &mut s.menu.held);
    let mut fresh: Vec<u8> = keys.iter().copied().filter(|k| !s.menu.keys.contains(k)).collect();
    let now = Instant::now();
    if s.menu.open
        && fresh.contains(&1)
        && let Some(place) = pointer
        && second_press::stray(s, overlay::menu::hit(place.0, place.1), place, now)
    {
        fresh.retain(|&k| k != 1);
    }
    let new_key = fresh.first().copied();
    s.menu.keys.clear();
    s.menu.keys.extend_from_slice(keys);
    let pad_pressed = pad & !s.menu.pad_down;
    s.menu.pad_down = pad;
    let mut dirty = !s.menu.explicit && s.menu.staged.due(now) && pick::commit(s, "1.5 s with no change");
    if new_key.is_some() || pad_pressed != 0 {
        dirty |= std::mem::replace(&mut s.menu.pad, pad_pressed != 0) != s.menu.pad;
    }
    if s.menu.open && waiting_for_a_key(s, pressed, new_key, pad_pressed) {
        return true;
    }
    if pressed & (PANEL | CYCLE) != 0 {
        panel_key(if pressed & PANEL != 0 { PanelKey::Cycle } else { PanelKey::Advanced });
        dirty = true;
    }
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            open(s, pointer);
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if fresh.contains(&1) && second_press::follows(s, now) {
            s.menu.swallow = true;
            s.menu.swallow_at = Some(now);
        }
        s.menu.swallow &= anything && s.menu.swallow_at.is_none_or(|at| now.duration_since(at) < SWALLOW_MOST);
        return s.menu.swallow;
    }
    let applied = s.opts.iter().all(|opt| opt.queued.is_none());
    s.menu.since.look(count(now), applied);
    let again = repeated(s, pressed, held, now);
    s.menu.again = again != 0;
    let mut act = pressed | again;
    let holds = |any: [u8; 3]| keys.iter().any(|k| any.contains(k));
    let (ctrl, alt, shift) = (holds([0x11, 0xA2, 0xA3]), holds([0x12, 0xA4, 0xA5]), holds([0x10, 0xA0, 0xA1]));
    let slash = s.menu.search.is_none() && fresh.iter().any(|k| matches!(k, 0xBF | 0x6F));
    if s.menu.list.is_none() && !alt && (ctrl && fresh.contains(&b'F') || !ctrl && slash) {
        act |= FIND;
    } else if !ctrl && !alt && search::type_keys(s, &fresh, shift) {
        act &= !(CONFIRM | BACK | CLEAR | DEFAULT | PREV_PAGE | NEXT_PAGE);
        dirty = true;
    } else if new_key == Some(b'S') && s.menu.list.is_none() && s.menu.zone == Zone::Page && s.menu.focus == Some(Item::Picker) {
        act |= DEFAULT;
    }
    if new_key == Some(2) {
        act |= BACK;
    }
    let see = held & SEE != 0 && view::see_offered(s);
    dirty |= std::mem::replace(&mut s.menu.see, see) != see;
    if !see {
        let click = new_key == Some(1);
        let hit = (click || pointer != s.menu.mouse).then(|| pointer.map_or(Hit::Outside, |(x, y)| overlay::menu::hit(x, y)));
        dirty |= over_column(s, hit, click, keys.contains(&1));
        dirty |= pointed(s, new_key, keys, pointer);
    }
    if act & !(SEE | TOGGLE | PANEL | CYCLE) != 0 && s.menu.open {
        s.menu.over = None;
        nav::act(s, act);
        dirty = true;
    }
    if wheel != 0 && s.menu.open && !see {
        nav::wheel(s, wheel);
        dirty = true;
    }
    if s.menu.refresh.is_none_or(|t| now >= t) {
        s.menu.refresh = Some(now + Duration::from_secs(1));
        dirty = true;
    }
    if dirty && s.menu.open {
        nav::settle(s);
        show(s);
    }
    true
}

pub fn input(held: u32, anything: bool) -> bool {
    poll(held, anything, &[], None, 0, 0)
}

#[cfg(feature = "overlay-shot")]
pub fn show_card(name: &str) -> bool {
    use coroq_gpu::presentation::framegen::offer::Tier;
    let all = [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown];
    let card = all.into_iter().find(|tier| tier.word() == name);
    model::card::shown_as(card);
    coroq_gpu::presentation::upscale::dlss::show_live();
    if let Some(s) = state().as_mut() {
        s.live = true;
    }
    card.is_some()
}

#[cfg(feature = "overlay-shot")]
pub fn show_own(capabilities: &str) -> bool {
    let said: serde_json::Value = serde_json::from_str(capabilities).unwrap_or_default();
    let mut guard = state();
    let (Some(values), Some(s)) = (said["title_own"]["values"].as_object(), guard.as_mut()) else { return false };
    for o in &mut s.opts {
        let Some(word) = values.get(o.def.key).and_then(|value| value.as_str()) else { continue };
        o.title = o.def.choices.iter().find(|choice| choice.text == word).map(|choice| choice.value).or_else(|| word.parse().ok());
    }
    true
}

#[cfg(feature = "overlay-shot")]
pub fn show_pad(family: &str) -> bool {
    let known = crate::modules::input::gameinput::show_family(family);
    if let Some(s) = state().as_mut() {
        s.menu.pad = known;
    }
    known
}

#[cfg(feature = "overlay-shot")]
pub fn show_sound(plays: &str, refused: &str) {
    crate::modules::media::audio_start::show(Some((plays, refused)));
}

#[cfg(feature = "overlay-shot")]
pub fn show_truekeys(state: &str) -> bool {
    use crate::modules::input::gameinput::truekeys::{self, Phase};
    let phase = match state {
        "running" => Phase::Running,
        "silent" => Phase::Silent,
        "aside" => Phase::Aside,
        _ => return false,
    };
    truekeys::found_as(Some(phase));
    true
}

#[cfg(feature = "overlay-shot")]
pub fn show_extra_image(stopped: &str) -> bool {
    use coroq_gpu::presentation::middle_image::{self, GivesWay, Stopped};
    let by = match stopped {
        "start" => {
            model::card::EXTRA_IMAGE_WAITS.set(Some(true));
            return true;
        }
        "next" => Stopped::NextStart,
        "held_at_start" => Stopped::HeldAtStart(GivesWay::FrameWarp),
        "lost" => Stopped::CardLost,
        "screen" => Stopped::OtherCardsScreen,
        "queue" => Stopped::QueueLimited,
        "rays" => Stopped::RaysNotTried,
        "rays_memory" => Stopped::RaysNeedMemory,
        "shared" => Stopped::SurfacesShared,
        "settings" => Stopped::SettingsFillTheCard,
        "card" => Stopped::CardShort,
        "steps" => Stopped::TooFewSteps,
        "fed" => Stopped::ScreenFed,
        "limit" => Stopped::LimitFed,
        "limit_low" => Stopped::LimitTooLow,
        "limit_low_alone" => Stopped::LimitTooLowAlone,
        "none" => Stopped::NoneDrawn,
        "windows" => Stopped::NotTakenByWindows,
        "not_taken" => Stopped::NotTakenByTheCard,
        "card_late" => Stopped::CardLate,
        "room" => Stopped::NoRoom,
        "generation_held" => Stopped::GenerationHeld,
        "generation" => Stopped::BesideGeneration,
        "settings_open" => Stopped::WhileInTheSettings,
        "neural" => Stopped::BesideNeural,
        "later" => Stopped::Later,
        "vsync" => Stopped::ScreenTooSlow(58),
        "unseen" => Stopped::Unseen,
        "virtual_screen" => Stopped::VirtualScreen,
        "menu" => Stopped::NoWorld,
        "upscaler_once" => Stopped::UpscaledOnce,
        _ => return false,
    };
    middle_image::stopped_by(Some(by));
    true
}

#[cfg(feature = "overlay-shot")]
pub fn type_text(text: &str) {
    for key in text.bytes().map(|letter| letter.to_ascii_uppercase()) {
        poll(0, true, &[key], None, 0, 0);
        poll(0, true, &[], None, 0, 0);
    }
}

#[cfg(feature = "overlay-shot")]
pub fn cut_texts(size: [u32; 2]) -> Vec<String> {
    let mut guard = state();
    let (Some(s), Some(ruler)) = (guard.as_mut(), overlay::menu::Ruler::new(size)) else { return Vec::new() };
    let mut said: Vec<String> = Vec::new();
    let mut check = |s: &State, about: &str| {
        let sheet = view::sheet(s);
        for text in ruler.cut(&sheet) {
            if !said.iter().any(|old| old.ends_with(&text)) {
                said.push(format!("{} / {about}: {text}", sheet.title));
            }
        }
    };
    for page in 0..placement::page_count(s.menu.ach_gate) {
        nav::turn_to(s, page);
        nav::expand_all(s);
        presets::look(s, Instant::now());
        for slot in nav::laid(s).slots.iter().filter(|slot| slot.takes_focus()) {
            nav::go_to(s, slot.item);
            for (pad, listed) in [(false, false), (true, false), (false, true)] {
                s.menu.pad = pad;
                s.menu.list = nav::list_of(s, slot.item).filter(|_| listed);
                check(s, &model::label(s, slot.item));
            }
            s.menu.list = None;
        }
    }
    nav::turn_to(s, 0);
    for at in 0..presets::picker(s).list.len() {
        presets::choose(s, at);
        check(s, "a preset picked");
        s.menu.zone = Zone::Bar;
        nav::settle(s);
        check(s, "the changes of a preset");
        s.menu.zone = Zone::Page;
        pick::discard(s);
        check(s, "a preset picked in part");
    }
    for question in [Question::Quit, Question::Restart] {
        ask(s, question);
        check(s, "a question");
        s.menu.question = None;
    }
    let hidden: Vec<Item> = placement::all(s).filter(|&item| model::hidden(s, item).is_some()).collect();
    search::open(s, false);
    for item in hidden {
        let query = model::label(s, item);
        if let Some(search) = s.menu.search.as_mut() {
            (search.query, search.rows) = (query, vec![item]);
        }
        check(s, "a search");
    }
    search::leave(s);
    said
}

#[cfg(feature = "overlay-shot")]
pub const PANEL_KEYS: [u32; 2] = [PANEL, CYCLE];

#[cfg(feature = "overlay-shot")]
pub fn show_row(row: &str) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return false };
    let mut items = Vec::new();
    placement::items_of(s, row, &mut items);
    let Some(&item) = items.first() else { return false };
    nav::go_to(s, item);
    show(s);
    true
}
