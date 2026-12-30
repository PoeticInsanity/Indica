// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod cue;
pub(crate) mod flight;
pub(crate) mod names;
pub(crate) mod pressure;
pub(crate) mod table;
pub(crate) mod translate;
pub(crate) mod values;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_game::hooks::NativeActions;

use super::driving::Title;
use super::{KeyState, PadState};
use crate::settings::bindings::Context;
use translate::{Console, Named};

pub(crate) fn switch(value: Option<&str>) -> bool {
    !value
        .map(str::trim)
        .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch(std::env::var("COROQ_NATIVE_KBM").ok().as_deref()))
}

struct Placed {
    base: u64,
    layout: NativeActions,
}

static PLACED: OnceLock<Placed> = OnceLock::new();

pub(crate) struct Prepared {
    pub table: table::Table,
    pub named: Named,
}

static PREPARED: Mutex<Option<Arc<Prepared>>> = Mutex::new(None);

fn prepared() -> Option<Arc<Prepared>> {
    PREPARED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn live(prepared: &Prepared, index: u16) -> bool {
    PLACED
        .get()
        .is_some_and(|p| table::live(&Title, prepared.table.actions.at(index, &p.layout), index, &p.layout))
}

pub(crate) fn serving() -> bool {
    readers_replaced() && values::active()
}

pub(super) fn readers_replaced() -> bool {
    PLACED.get().is_some()
}

fn follow(enabled: bool) {
    if values::OPEN.load(Relaxed) == enabled {
        return;
    }
    if enabled {
        values::BANK.clear();
    }
    values::OPEN.store(enabled, Relaxed);
    tracing::info!(
        "native keyboard: {} ([keys.native] enabled = {enabled})",
        if enabled { "on" } else { "off: the keys press the stand-in pad" }
    );
}

pub fn install(blake3_hex: &str, base: usize) {
    if !wanted() {
        tracing::info!(
            "native keyboard: off (COROQ_NATIVE_KBM=0): the keys press the stand-in pad"
        );
        return;
    }
    let Some(l) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.native_actions)
    else {
        tracing::info!("native keyboard: none for this build: the keys press the stand-in pad");
        return;
    };
    let same = |f: &coroq_game::hooks::GuestFunction| {
        unsafe { std::slice::from_raw_parts((base + f.rva) as *const u8, f.entry.len()) == f.entry }
    };
    if let Some(f) = [&l.value_now, &l.value_before, &l.pressed, &l.filter]
        .into_iter()
        .find(|f| !same(f))
    {
        tracing::warn!(
            "native keyboard: the code at title+{:#x} is not this build's: the keys press the stand-in pad",
            f.rva
        );
        return;
    }
    let filter: unsafe extern "win64" fn(*const u8, f32, u32) -> f32 =
        unsafe { std::mem::transmute(base + l.filter.rva) };
    let _ = values::READERS.set(values::Readers {
        filter,
        no_row: (base + l.no_row) as u64,
    });
    values::STATE_AT.store(l.state_at, Relaxed);
    let replaced = [
        (&l.value_now, values::value_now as *const () as usize),
        (&l.value_before, values::value_before as *const () as usize),
        (&l.pressed, values::pressed as *const () as usize),
    ];
    for (f, hook) in replaced {
        if let Err(e) = unsafe { coroq_loader::replace(base + f.rva, f.entry, hook) } {
            tracing::warn!(
                "native keyboard: title+{:#x} not replaced ({e}): the keys press the stand-in pad",
                f.rva
            );
            return;
        }
    }
    if PLACED
        .set(Placed {
            base: base as u64,
            layout: l,
        })
        .is_err()
    {
        return;
    }
    tracing::info!(
        "native keyboard: the title's action readers replaced; while [keys.native] enabled is on (default {}), each key \
         gives the title its own actions for the context in play once its binding table is read \
         (COROQ_NATIVE_KBM=0: the stand-in pad)",
        crate::settings::profile_text::NATIVE_KBM_DEFAULT
    );
    let spawned = std::thread::Builder::new()
        .name("native keys table".into())
        .spawn(read_tables);
    if let Err(e) = spawned {
        tracing::warn!(
            "native keyboard: no thread to read the binding table ({e}): the keys press the stand-in pad"
        );
    }
}

fn read_tables() {
    let Some(p) = PLACED.get() else { return };
    let mut said: Option<String> = None;
    loop {
        let wait = match table::read(&Title, p.base, &p.layout) {
            Ok(table) => {
                let changed = prepared().is_none_or(|old| old.table != table);
                if changed {
                    let named = Named::of(&table);
                    let counts: Vec<String> = table
                        .buttons
                        .iter()
                        .map(|(b, list)| format!("{} {}", b.name(), list.len()))
                        .collect();
                    tracing::info!(
                        "native keyboard: the title's binding table read: {} actions, per button {}, {} chords, {} stick \
                         actions; names the title lacks: {:?}",
                        table.actions.len,
                        counts.join(", "),
                        table.chords.len(),
                        named.left.len() + named.right.len(),
                        named.missing,
                    );
                    let asked = std::env::var("COROQ_ACTION_BUTTONS").unwrap_or_default();
                    for name in asked.split(',').map(str::trim).filter(|name| !name.is_empty()) {
                        tracing::info!("controls: {} (COROQ_ACTION_BUTTONS)", table.told(name));
                    }
                    values::BANK.set_axes(&named.axes());
                    values::VIEW.set(
                        table.actions.base,
                        table.actions.len,
                        p.layout.action_size as u64,
                        p.layout.state_at as u64,
                    );
                    *PREPARED.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(Arc::new(Prepared { table, named }));
                    values::SERVING.store(true, Relaxed);
                    said = None;
                }
                Duration::from_secs(5)
            }
            Err(why) => {
                let line = format!("{why:?}");
                if said.as_deref() != Some(line.as_str()) {
                    tracing::info!(
                        "native keyboard: the binding table cannot be read yet ({line}): the stand-in pad meanwhile"
                    );
                    said = Some(line);
                }
                if prepared().is_some() {
                    values::SERVING.store(false, Relaxed);
                    values::BANK.clear();
                    values::VIEW.set(0, 0, 1, 0);
                    *PREPARED.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                Duration::from_secs(1)
            }
        };
        std::thread::sleep(wait);
    }
}

static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn at_tick() {
    if values::given() {
        values::BANK.tick();
    }
    values::LAST_TICK_US.store(super::now().max(1), Relaxed);
    TICKS.fetch_add(1, Relaxed);
}

fn stalled() -> bool {
    super::now().saturating_sub(values::LAST_TICK_US.load(Relaxed)) > values::STALL
}

pub(super) fn tick_now() -> Option<u64> {
    (!stalled()).then(|| TICKS.load(Relaxed))
}

static PAD_HANDS: AtomicBool = AtomicBool::new(false);
static KEYS_WERE: AtomicBool = AtomicBool::new(false);

pub(crate) fn hands(
    pad_pressed: bool,
    keys_pressed: bool,
    pad_before: bool,
    keys_before: bool,
) -> bool {
    if pad_pressed {
        true
    } else if keys_pressed && !keys_before {
        false
    } else {
        pad_before
    }
}

pub(super) fn layout_keys(keys: &[KeyState]) -> Vec<KeyState> {
    if !serving() {
        return keys.to_vec();
    }
    let gauge = gauge_key();
    if gauge == 0 {
        return keys.to_vec();
    }
    keys.iter()
        .filter(|k| k.virtual_key != gauge)
        .copied()
        .collect()
}

fn gauge_key() -> u8 {
    gauge_of(&crate::settings::profile::current())
}

fn gauge_of(profile: &crate::settings::profile::Profile) -> u8 {
    if *crate::settings::profile::KEYS_FIXED {
        crate::settings::profile_text::NativeKeys::PRESSURE
    } else {
        profile.native.pressure
    }
}

static WAS_SERVING: AtomicBool = AtomicBool::new(false);

pub(super) fn take(
    full: &PadState,
    mouse: &PadState,
    keys: &[KeyState],
    keys_press: bool,
    pad_pressed: bool,
    flown: u32,
) -> Option<PadState> {
    PLACED.get()?;
    let profile = crate::settings::profile::current();
    follow(profile.native.enabled);
    take_with(full, mouse, keys, keys_press, pad_pressed, flown, gauge_of(&profile))
}

fn console(full: &PadState, cue: bool) -> Console {
    let stick = |x: f32, y: f32| if cue { [0.0; 2] } else { [x, y] };
    Console {
        buttons: full.buttons,
        left_trigger: full.left_trigger,
        right_trigger: full.right_trigger,
        left: stick(full.left_x, full.left_y),
        right: stick(full.right_x, full.right_y),
    }
}

fn take_with(
    full: &PadState,
    mouse: &PadState,
    keys: &[KeyState],
    keys_press: bool,
    pad_pressed: bool,
    flown: u32,
    gauge: u8,
) -> Option<PadState> {
    let serves = values::active();
    if WAS_SERVING.swap(serves, Relaxed) && !serves {
        values::BANK.clear();
        PAD_HANDS.store(false, Relaxed);
        KEYS_WERE.store(false, Relaxed);
        let mut g = pressure::lock();
        g.close();
        pressure::show(&g);
    }
    if !values::given() {
        return None;
    }
    let prepared = prepared()?;
    let flown = flight::values_of(&prepared.named, flown);
    if !serves {
        values::BANK.publish(&flown);
        if stalled() {
            values::BANK.tick();
        }
        return None;
    }
    let keys_pressed = keys_press || keys.iter().any(|k| k.virtual_key == gauge);
    let pad_before = PAD_HANDS.load(Relaxed);
    let pad = hands(
        pad_pressed,
        keys_pressed,
        pad_before,
        KEYS_WERE.swap(keys_pressed, Relaxed),
    );
    if pad != pad_before {
        PAD_HANDS.store(pad, Relaxed);
        tracing::debug!(pad, "native keyboard: the hands in play changed");
    }
    let context = super::driving::context_now();
    let level = {
        let mut g = pressure::lock();
        g.key(
            !pad && gauge != 0 && keys.iter().any(|k| k.virtual_key == gauge),
            Instant::now(),
        );
        if pad || context == Context::Menu {
            g.close();
        }
        pressure::show(&g);
        g.level
    };
    let cue = !pad && cue::in_hand();
    if pad {
        values::BANK.publish(&flown);
    } else {
        let mut given = translate::values(&prepared.table, &prepared.named, &console(full, cue), level);
        given.extend(flown);
        values::BANK.publish(&given);
    }
    if stalled() {
        values::BANK.tick();
    }
    if cue {
        return Some(cue::sticks(full));
    }
    let lean = if context == Context::Vehicle && !pad {
        full.left_y
    } else {
        0.0
    };
    Some(PadState {
        left_y: if lean != 0.0 { lean } else { mouse.left_y },
        right_x: mouse.right_x,
        right_y: mouse.right_y,
        ..PadState::default()
    })
}
