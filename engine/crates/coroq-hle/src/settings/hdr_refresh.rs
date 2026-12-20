// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::time::Duration;

use coroq_game::hooks::GuestSettingsManager;
use coroq_game::settings::{Kind, PLAYER_OPTIONS, SETTINGS_BLOCK_LEN, Target};

pub(super) const KEY: &str = "hdr_black_level";
pub(super) const SWITCH: &str = "COROQ_HDR_REFRESH";
const WORLD_FOR: Duration = Duration::from_secs(2);

static STEP: AtomicU8 = AtomicU8::new(WAITING);
const WAITING: u8 = 0;
const GIVEN: u8 = 1;
const BACK: u8 = 2;
const DONE: u8 = 3;
static FROM: AtomicU32 = AtomicU32::new(0);

pub(super) fn done() -> bool {
    STEP.load(Ordering::Acquire) == DONE
}

fn stepped(level: u32) -> u32 {
    if level < 100 { level + 1 } else { level - 1 }
}

fn black_level_at() -> Option<usize> {
    PLAYER_OPTIONS.iter().find(|o| o.key == KEY).and_then(|o| match o.target {
        Target::Field { at, .. } => Some(at),
        _ => None,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Pending {
    Applied,
    Restore(u32),
    Changed(u32),
    NotApplied(u32),
}

fn pending(step: u8, level: u32, from: u32) -> Pending {
    let to = stepped(from);
    match (step, level) {
        (GIVEN, level) if level == to => Pending::Applied,
        (GIVEN, level) if level == from => Pending::NotApplied(level),
        (GIVEN, level) => Pending::Changed(level),
        (BACK, level) if level == to => Pending::Restore(from),
        (BACK, level) => Pending::Changed(level),
        _ => Pending::NotApplied(level),
    }
}

fn keep(level: u32, from: u32) -> Option<u32> {
    let to = stepped(from);
    (level == from || level == to).then_some(to)
}

fn title_level(was: f64, step: u8, from: u32) -> f64 {
    if matches!(step, GIVEN | BACK) && was == f64::from(stepped(from)) { f64::from(from) } else { was }
}

pub(super) fn title_value(was: f64) -> f64 {
    title_level(was, STEP.load(Ordering::Acquire), FROM.load(Ordering::Relaxed))
}

fn parse_switch(value: &str) -> bool {
    !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(true, |v| parse_switch(&v));
        if !on {
            println!("settings       startup HDR refresh turned off by {SWITCH}");
        }
        on
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Startup {
    Unavailable,
    Wait,
    Ready,
}

fn startup(available: Option<bool>, active: bool, refused: bool) -> Startup {
    match available {
        Some(false) => Startup::Unavailable,
        _ if refused => Startup::Unavailable,
        None => Startup::Wait,
        Some(true) if !active => Startup::Wait,
        Some(true) => Startup::Ready,
    }
}

fn available() -> Option<bool> {
    use coroq_gpu::presentation::hdr;
    if !enabled() || hdr::asked() == hdr::Mode::Off {
        return Some(false);
    }
    hdr::decision().map(|d| d.given.is_some())
}

fn world_drawn() -> bool {
    coroq_gpu::diag::capture::world_drawn_for().is_some_and(|t| t >= WORLD_FOR)
}

pub(super) unsafe fn applying(block: *mut u8) {
    if STEP.load(Ordering::Acquire) != GIVEN {
        return;
    }
    let Some(at) = black_level_at() else {
        STEP.store(DONE, Ordering::Release);
        return;
    };
    let level = unsafe { super::read(block, at, Kind::U32) } as u32;
    match keep(level, FROM.load(Ordering::Relaxed)) {
        Some(to) => {
            unsafe { super::write(block, at, Kind::U32, f64::from(to)) };
            STEP.store(BACK, Ordering::Release);
        }
        None => {
            STEP.store(DONE, Ordering::Release);
            println!("settings       HDR refresh left the title's changed black level ({level}) alone");
        }
    }
}

pub(super) unsafe fn step(manager: usize, m: &GuestSettingsManager) {
    let step = STEP.load(Ordering::Acquire);
    if step == DONE {
        return;
    }
    if step == WAITING {
        use coroq_gpu::presentation::hdr;
        match startup(available(), hdr::output_pq(), hdr::output_refused()) {
            Startup::Unavailable => {
                STEP.store(DONE, Ordering::Release);
                return;
            }
            Startup::Wait => return,
            Startup::Ready if !world_drawn() => return,
            Startup::Ready => {}
        }
    }
    let Some(at) = black_level_at() else {
        STEP.store(DONE, Ordering::Release);
        return;
    };
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0 || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        return;
    }
    let mut copy = vec![0u128; SETTINGS_BLOCK_LEN.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    unsafe { std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, SETTINGS_BLOCK_LEN) };
    let level = unsafe { super::read(block, at, Kind::U32) } as u32;
    let to = if step == WAITING {
        FROM.store(level, Ordering::Relaxed);
        STEP.store(GIVEN, Ordering::Release);
        stepped(level)
    } else {
        match pending(step, level, FROM.load(Ordering::Relaxed)) {
            Pending::Applied => {
                STEP.store(BACK, Ordering::Release);
                println!("settings       HDR refresh: the step was applied; it goes back at the next pass");
                return;
            }
            Pending::Restore(value) => {
                STEP.store(DONE, Ordering::Release);
                value
            }
            Pending::Changed(value) => {
                STEP.store(DONE, Ordering::Release);
                println!("settings       HDR refresh kept the title's changed black level ({value})");
                return;
            }
            Pending::NotApplied(value) => {
                STEP.store(DONE, Ordering::Release);
                println!("settings       HDR refresh was not applied; the black level stays {value}");
                return;
            }
        }
    };
    unsafe { super::write(block, at, Kind::U32, f64::from(to)) };
    let changed = unsafe { super::give(manager, m, block) };
    if !changed {
        STEP.store(DONE, Ordering::Release);
    }
    println!(
        "settings       the title's HDR picture: black level {level} -> {to} {}{}",
        if step == WAITING { "for a frame, so the picture takes its HDR settings" } else { "(back)" },
        if changed { "" } else { " (no change)" }
    );
    drop(copy);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refresh_waits_for_the_title_hdr_and_its_output() {
        assert_eq!(startup(Some(false), false, false), Startup::Unavailable);
        assert_eq!(startup(Some(true), false, true), Startup::Unavailable);
        assert_eq!(startup(None, false, false), Startup::Wait);
        assert_eq!(startup(Some(true), false, false), Startup::Wait);
        assert_eq!(startup(Some(true), true, false), Startup::Ready);
    }

    #[test]
    fn the_refresh_is_on_unless_turned_off() {
        for value in ["0", " off ", "FaLsE", "NO"] {
            assert!(!parse_switch(value), "{value:?}");
        }
        for value in ["", "1", "on", "true", "yes", "other"] {
            assert!(parse_switch(value), "{value:?}");
        }
    }

    #[test]
    fn the_step_is_never_kept_as_the_title_value() {
        for step in [GIVEN, BACK] {
            assert_eq!(title_level(51.0, step, 50), 50.0);
            assert_eq!(title_level(99.0, step, 100), 100.0);
            assert_eq!(title_level(55.0, step, 50), 55.0);
        }
        assert_eq!(title_level(51.0, DONE, 50), 51.0);
    }

    #[test]
    fn a_change_of_the_title_wins_and_a_missed_apply_recovers() {
        assert_eq!(keep(50, 50), Some(51));
        assert_eq!(keep(51, 50), Some(51));
        assert_eq!(keep(55, 50), None);
        assert_eq!(keep(100, 100), Some(99));
        assert_eq!(pending(GIVEN, 50, 50), Pending::NotApplied(50));
        assert_eq!(pending(GIVEN, 51, 50), Pending::Applied);
        assert_eq!(pending(GIVEN, 55, 50), Pending::Changed(55));
        assert_eq!(pending(BACK, 51, 50), Pending::Restore(50));
        assert_eq!(pending(BACK, 50, 50), Pending::Changed(50));
    }
}
