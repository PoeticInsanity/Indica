// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

const SWITCH: &str = "COROQ_BENCH_MENU_S";
const MENU_WAIT: usize = 0x21B_75BD;
const LEAVES: [u8; 4] = [0x84, 0xC0, 0xEB, 0x22];
const WAITS: [u8; 4] = [0x84, 0xC0, 0x75, 0x22];
const LONGEST: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(20);

fn stay_of(value: Option<&str>) -> Option<Duration> {
    let seconds = value?.trim().parse::<f64>().ok().filter(|s| (0.0..=60.0).contains(s))?;
    Some(Duration::from_secs_f64(seconds))
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let Some(stay) = stay_of(std::env::var(SWITCH).ok().as_deref()) else { return };
    if coroq_game::hooks::find_build_hooks(blake3_hex).is_none() {
        tracing::warn!("bench menu: none for this build ({SWITCH})");
        return;
    }
    if let Err(e) = unsafe { coroq_loader::patch(base + MENU_WAIT, &LEAVES, &WAITS) } {
        tracing::warn!("bench menu: no benchmark leaves the menu by itself at title+{MENU_WAIT:#x}: {e} ({SWITCH})");
        return;
    }
    let spawned = std::thread::Builder::new().name("coroq-bench-menu".into()).spawn(move || leave_after(base, stay));
    match spawned {
        Ok(_) => tracing::info!("bench menu: the title stays at its menu until {stay:?} after the end of the hold ({SWITCH})"),
        Err(e) => {
            tracing::warn!("bench menu: no thread to leave it ({e})");
            let _ = unsafe { coroq_loader::patch(base + MENU_WAIT, &WAITS, &LEAVES) };
        }
    }
}

fn leave_after(base: usize, stay: Duration) {
    let began = Instant::now();
    while !coroq_hle::modules::graphics::d3d12x::prepare::menu_hold_over() && began.elapsed() < LONGEST {
        std::thread::sleep(LOOK);
    }
    std::thread::sleep(stay);
    let left = unsafe { coroq_loader::patch(base + MENU_WAIT, &WAITS, &LEAVES) };
    tracing::info!(
        after_ms = began.elapsed().as_millis() as u64,
        left = left.is_ok(),
        "bench menu: the title leaves its menu now, as at a player's click ({SWITCH})"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stay_is_a_number_of_seconds_up_to_a_minute() {
        assert_eq!(stay_of(Some(" 5 ")), Some(Duration::from_secs(5)));
        assert_eq!(stay_of(Some("0.5")), Some(Duration::from_millis(500)));
        for none in [None, Some(""), Some("x"), Some("-1"), Some("61"), Some("inf"), Some("nan")] {
            assert_eq!(stay_of(none), None, "{none:?}");
        }
    }

    #[test]
    fn the_title_waits_at_its_menu_where_the_benchmark_jumps_over_it() {
        crate::hooks::title_image::assert_holds(MENU_WAIT, &WAITS);
        assert_eq!(LEAVES[2] & 0xF0, 0xE0);
        assert_eq!((LEAVES[..2] == WAITS[..2], LEAVES[3]), (true, WAITS[3]));
    }
}
