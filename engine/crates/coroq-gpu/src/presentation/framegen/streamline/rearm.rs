// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};
use std::time::{Duration, Instant};

pub(super) const STALL_WATCHDOG_FRAMES: u32 = 60;
pub(super) const REARM_COOLDOWN: Duration = Duration::from_secs(2);
pub(super) const MOST_FUTILE_REARMS: u32 = 3;
pub(super) const HISTORY_GAP: Duration = Duration::from_millis(100);
const HISTORY_GAP_TIMES: u32 = 3;

static NEEDS_REARM: AtomicBool = AtomicBool::new(false);
static FORCE_RESET: AtomicBool = AtomicBool::new(false);
static LAST_FOCUSED: AtomicBool = AtomicBool::new(true);
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static REARMS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(super) struct Watch {
    pub(super) stall_frames: u32,
    pub(super) futile_rearms: u32,
    pub(super) last_rearm_at: Option<Instant>,
    pub(super) force_reset: bool,
    last_present: Option<Instant>,
    usual: Option<Duration>,
}

fn gap_of(usual: Option<Duration>, interval: Duration) -> bool {
    interval > HISTORY_GAP || usual.is_some_and(|step| interval > step * HISTORY_GAP_TIMES)
}

fn history_gap(usual: &mut Option<Duration>, interval: Duration) -> bool {
    if gap_of(*usual, interval) {
        *usual = None;
        return true;
    }
    if !interval.is_zero() {
        *usual = Some(usual.map_or(interval, |step| (step * 7 + interval) / 8));
    }
    false
}

impl Watch {
    pub(super) const fn new() -> Watch {
        Watch { stall_frames: 0, futile_rearms: 0, last_rearm_at: None, force_reset: false, last_present: None, usual: None }
    }

    pub(super) fn presenting(&mut self, now: Instant) {
        if let Some(last) = self.last_present.replace(now)
            && history_gap(&mut self.usual, now.saturating_duration_since(last))
        {
            self.force_reset = true;
        }
    }

    pub(super) fn gap_at(&self, now: Instant) -> bool {
        self.last_present.is_some_and(|last| gap_of(self.usual, now.saturating_duration_since(last)))
    }

    pub(super) fn absorb_focus_reset(&mut self) {
        if FORCE_RESET.swap(false, AcqRel) {
            self.force_reset = true;
            self.stall_frames = 0;
            self.futile_rearms = 0;
        }
    }

    pub(super) fn rearmed(&mut self, now: Instant) {
        NEEDS_REARM.store(false, Release);
        self.stall_frames = 0;
        self.last_rearm_at = Some(now);
        REARMS.fetch_add(1, Relaxed);
    }
}

pub(super) fn needs_rearm() -> bool {
    NEEDS_REARM.load(Acquire)
}

pub(super) fn drop_rearm() {
    NEEDS_REARM.store(false, Release);
}

pub(super) fn arm() {
    NEEDS_REARM.store(true, Release);
}

pub(super) fn rearms() -> u64 {
    REARMS.load(Relaxed)
}

pub(super) fn focused() -> bool {
    LAST_FOCUSED.load(Acquire)
}

pub(super) fn should_rearm_on_focus(was_focused: bool, now_focused: bool) -> bool {
    !was_focused && now_focused
}

pub(super) fn focus_changed(active: bool, live: bool) -> bool {
    let was = LAST_FOCUSED.swap(active, AcqRel);
    if should_rearm_on_focus(was, active) && live {
        FORCE_RESET.store(true, Release);
        NEEDS_REARM.store(true, Release);
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(super) fn step_stall_watchdog(
    given_on: bool,
    focused: bool,
    shown_each: u32,
    status: u32,
    stall_frames: &mut u32,
    futile_rearms: &mut u32,
    last_rearm_at: Option<Instant>,
    now: Instant,
) -> bool {
    if !given_on || !focused {
        *stall_frames = 0;
        return false;
    }
    if shown_each > 1 {
        *stall_frames = 0;
        *futile_rearms = 0;
        return false;
    }
    if status != 0 || *futile_rearms >= MOST_FUTILE_REARMS {
        *stall_frames = 0;
        return false;
    }
    *stall_frames = stall_frames.saturating_add(1);
    if *stall_frames >= STALL_WATCHDOG_FRAMES
        && last_rearm_at.is_none_or(|at| now.saturating_duration_since(at) >= REARM_COOLDOWN)
    {
        *stall_frames = 0;
        *futile_rearms += 1;
        return true;
    }
    false
}

fn parse_menu_pause(raw: Option<&str>) -> bool {
    !raw.map(str::trim).is_some_and(|v| {
        v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("no")
    })
}

pub(super) fn menu_pause_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_menu_pause(std::env::var("COROQ_MENU_FG_PAUSE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: {} while a title menu is open (COROQ_MENU_FG_PAUSE)",
            if on { "paused" } else { "kept on" }
        );
        on
    })
}

pub(super) fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, Release);
}

fn pauses_in_a_menu() -> bool {
    MENU_OPEN.load(Acquire) && menu_pause_enabled()
}

pub(super) fn menu_pause_active() -> bool {
    pauses_in_a_menu() || super::super::world_first::after_loading()
}

pub(super) fn waits_after_loading() -> bool {
    super::super::world_first::after_loading() && !pauses_in_a_menu()
}

pub(super) fn settings_pause_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_menu_pause(std::env::var("COROQ_SETTINGS_FG_PAUSE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DLSS frame generation, through Streamline or direct: {} while the settings menu is open (COROQ_SETTINGS_FG_PAUSE)",
            if on { "paused" } else { "kept on" }
        );
        on
    })
}

pub(super) fn settings_pause_active() -> bool {
    crate::overlay::menu_visible() && settings_pause_enabled()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stall_watchdog_rearms_after_sixty_focused_single_frames_with_cooldown_and_bound() {
        let t0 = Instant::now();
        let (mut streak, mut futile) = (0, 0);
        for _ in 0..STALL_WATCHDOG_FRAMES - 1 {
            assert!(!step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, None, t0));
        }
        assert!(step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, None, t0));
        assert_eq!(futile, 1);
        for _ in 0..STALL_WATCHDOG_FRAMES - 1 {
            assert!(!step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, Some(t0), t0));
        }
        assert!(!step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, Some(t0), t0));
        assert!(step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, Some(t0), t0 + REARM_COOLDOWN));
        assert_eq!(futile, 2);
        futile = MOST_FUTILE_REARMS;
        for _ in 0..STALL_WATCHDOG_FRAMES * 2 {
            assert!(!step_stall_watchdog(true, true, 1, 0, &mut streak, &mut futile, None, t0 + REARM_COOLDOWN * 4));
        }
    }

    #[test]
    fn stall_watchdog_resets_on_generated_frames_focus_loss_and_bad_status() {
        let t0 = Instant::now();
        let (mut streak, mut futile) = (10, 2);
        assert!(!step_stall_watchdog(true, true, 2, 0, &mut streak, &mut futile, None, t0));
        assert_eq!((streak, futile), (0, 0));
        streak = 10;
        assert!(!step_stall_watchdog(true, false, 1, 0, &mut streak, &mut futile, None, t0));
        assert_eq!(streak, 0);
        streak = 10;
        assert!(!step_stall_watchdog(true, true, 1, 4, &mut streak, &mut futile, None, t0));
        assert_eq!(streak, 0);
        streak = 10;
        assert!(!step_stall_watchdog(false, true, 1, 0, &mut streak, &mut futile, None, t0));
        assert_eq!(streak, 0);
    }

    #[test]
    fn history_starts_anew_after_a_present_gap() {
        let start = Instant::now();
        let mut watch = Watch::new();
        watch.presenting(start);
        assert!(!watch.force_reset);
        watch.presenting(start + HISTORY_GAP);
        assert!(!watch.force_reset);
        watch.presenting(start + HISTORY_GAP * 3);
        assert!(watch.force_reset);
    }

    #[test]
    fn history_gap_enforces_both_limits_and_recovers() {
        let ms = Duration::from_millis;
        let mut usual = None;
        assert!(!history_gap(&mut usual, ms(0)));
        assert_eq!(usual, None);
        assert!(!history_gap(&mut usual, ms(16)));
        assert!(!history_gap(&mut usual, ms(48)));
        assert_eq!(usual, Some(ms(20)));
        assert!(history_gap(&mut usual, ms(60) + Duration::from_micros(1)));
        assert_eq!(usual, None);
        assert!(!history_gap(&mut usual, ms(40)));
        assert!(!history_gap(&mut usual, ms(100)));
        assert!(history_gap(&mut usual, ms(100) + Duration::from_micros(1)));
        assert!(history_gap(&mut usual, ms(200)));
        assert!(!history_gap(&mut usual, ms(16)));
        assert_eq!(usual, Some(ms(16)));
    }

    #[test]
    fn history_starts_anew_after_three_usual_intervals() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let mut watch = Watch::new();
        let mut at = start;
        for _ in 0..10 {
            at += ms(16);
            watch.presenting(at);
        }
        assert!(!watch.force_reset);
        assert!(!watch.gap_at(at + ms(40)));
        assert!(watch.gap_at(at + ms(60)));
        watch.presenting(at + ms(60));
        assert!(watch.force_reset);
    }

    #[test]
    fn focus_return_arms_only_on_a_rise() {
        assert!(should_rearm_on_focus(false, true));
        assert!(!should_rearm_on_focus(true, true));
        assert!(!should_rearm_on_focus(true, false));
        assert!(!should_rearm_on_focus(false, false));
    }

    #[test]
    fn menu_pause_is_on_unless_turned_off() {
        assert!(parse_menu_pause(None));
        assert!(!parse_menu_pause(Some("0")));
        assert!(!parse_menu_pause(Some(" off ")));
        assert!(!parse_menu_pause(Some("FALSE")));
        assert!(parse_menu_pause(Some("1")));
        assert!(parse_menu_pause(Some(" on ")));
    }
}
