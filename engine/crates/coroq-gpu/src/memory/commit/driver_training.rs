// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BACKGROUND_PROCESSING_MODE_ALLOW_INTRUSIVE_MEASUREMENTS, D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED,
    D3D12_MEASUREMENTS_ACTION_COMMIT_RESULTS, D3D12_MEASUREMENTS_ACTION_DISCARD_PREVIOUS, D3D12_MEASUREMENTS_ACTION_KEEP_ALL,
    ID3D12Device6,
};
use windows::core::BOOL;

use super::driver_work;
use super::room::Room;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_DRIVER_TRAINING";
const LOOK: Duration = Duration::from_secs(2);
const FORGET: Duration = Duration::from_secs(1);
const SETTLE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Training {
    Driver,
    Asked,
    OutOfWorld,
    Kept,
    Forgotten,
    Settled,
}

pub(super) fn training() -> Training {
    static TRAINING: OnceLock<Training> = OnceLock::new();
    *TRAINING.get_or_init(|| training_of(std::env::var(SWITCH).ok().as_deref()))
}

fn training_now() -> Training {
    static TURNS: Turns = Turns::of(SWITCH);
    if TURNS.on() { training() } else { Training::Asked }
}

fn training_of(value: Option<&str>) -> Training {
    match value.map(str::trim) {
        Some("1") => Training::Kept,
        Some(v) if v.eq_ignore_ascii_case("ask") => Training::Asked,
        Some(v) if v.eq_ignore_ascii_case("menus") => Training::OutOfWorld,
        Some(v) if v.eq_ignore_ascii_case("forget") => Training::Forgotten,
        Some(v) if v.eq_ignore_ascii_case("settle") => Training::Settled,
        _ => Training::Driver,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Allowed,
    Intrusive,
    Forgetful,
    Settled,
}

impl Mode {
    fn every(self) -> Duration {
        match self {
            Mode::Forgetful => FORGET,
            Mode::Settled => SETTLE,
            Mode::Allowed | Mode::Intrusive => LOOK,
        }
    }
}

fn mode_for(training: Training, pressed: bool, world: bool) -> Option<Mode> {
    let kept = match training {
        Training::Driver => return None,
        Training::Forgotten => return Some(if world { Mode::Forgetful } else { Mode::Allowed }),
        Training::Settled => return Some(if world { Mode::Settled } else { Mode::Allowed }),
        Training::Asked => false,
        Training::OutOfWorld => !world,
        Training::Kept => true,
    };
    Some(if kept && !pressed { Mode::Intrusive } else { Mode::Allowed })
}

fn ask(device: &ID3D12Device6, mode: Mode) -> windows::core::Result<bool> {
    let (mode, action) = match mode {
        Mode::Allowed => (D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED, D3D12_MEASUREMENTS_ACTION_KEEP_ALL),
        Mode::Intrusive => {
            (D3D12_BACKGROUND_PROCESSING_MODE_ALLOW_INTRUSIVE_MEASUREMENTS, D3D12_MEASUREMENTS_ACTION_KEEP_ALL)
        }
        Mode::Forgetful => (D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED, D3D12_MEASUREMENTS_ACTION_DISCARD_PREVIOUS),
        Mode::Settled => (D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED, D3D12_MEASUREMENTS_ACTION_COMMIT_RESULTS),
    };
    let mut more = BOOL(0);
    let asked = Instant::now();
    driver_work::tell(device, mode, action, Some(&mut more))?;
    LONGEST_US.fetch_max(asked.elapsed().as_micros() as u64, Relaxed);
    Ok(more.as_bool())
}

static LOOKS: AtomicU64 = AtomicU64::new(0);
static WANTING: AtomicU64 = AtomicU64::new(0);
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

pub(super) fn report_words() -> Option<String> {
    words(training(), WANTING.load(Relaxed), LOOKS.load(Relaxed), LONGEST_US.load(Relaxed))
}

fn words(training: Training, wanting: u64, looks: u64, longest_us: u64) -> Option<String> {
    let way = match training {
        Training::Driver => return None,
        Training::Asked => "left to the driver",
        Training::OutOfWorld => "kept on out of the world",
        Training::Kept => "kept on",
        Training::Forgotten => "forgotten while the world is drawn",
        Training::Settled => "settled with what it has measured while the world is drawn",
    };
    Some(format!(
        "its tuning of the shaders in use {way}, it wanted more frames at {wanting} of {looks} looks, the longest look \
         {:.2} ms",
        longest_us as f64 / 1e3
    ))
}

#[derive(Default)]
pub(super) struct Watch {
    looked: Option<Instant>,
    mode: Option<Mode>,
    pressed: bool,
    wants: Option<(bool, Instant)>,
    over: bool,
}

impl Watch {
    pub(super) fn look(&mut self, room: &Room) {
        if self.over || training() == Training::Driver || driver_work::state().0 {
            return;
        }
        let now = Instant::now();
        self.pressed = driver_work::held(room, self.pressed);
        let due = |mode: &Mode| self.is_due(*mode, now);
        let mode = mode_for(training_now(), self.pressed, driver_work::world_now()).filter(due);
        let (Some(mode), Ok(device)) = (mode, driver_work::device6()) else {
            return;
        };
        self.looked = Some(now);
        match ask(&device, mode) {
            Ok(more) => self.answered(mode, more, now),
            Err(e) => {
                self.over = true;
                tracing::warn!(
                    "driver tuning: the device refuses the question ({}): its later compiles of the shaders in use stay \
                     its own business (COROQ_DRIVER_TRAINING)",
                    driver_work::answer_name(e.code().0)
                );
            }
        }
    }

    fn is_due(&self, mode: Mode, now: Instant) -> bool {
        let every = if self.mode == Some(mode) { mode.every() } else { LOOK };
        self.looked.is_none_or(|at| now.saturating_duration_since(at) >= every)
    }

    fn answered(&mut self, mode: Mode, more: bool, now: Instant) {
        LOOKS.fetch_add(1, Relaxed);
        WANTING.fetch_add(u64::from(more), Relaxed);
        if self.mode != Some(mode) {
            self.mode = Some(mode);
            tracing::info!(
                "driver tuning: the driver {}; asked every {} s whether it wants more frames for it \
                 (COROQ_DRIVER_TRAINING)",
                match mode {
                    Mode::Allowed => "tunes the shaders in use when it chooses to",
                    Mode::Intrusive => "keeps tuning the shaders in use, even where the frame rate would make it stop",
                    Mode::Forgetful => "is told each time to forget what it measured of the shaders in use",
                    Mode::Settled => "is told each time that it has seen all there is to measure of the shaders in use",
                },
                mode.every().as_secs()
            );
        }
        if let Some(line) = self.turned(more, now) {
            tracing::info!("{line}");
        }
    }

    fn turned(&mut self, more: bool, now: Instant) -> Option<String> {
        let before = self.wants;
        if before.is_some_and(|(was, _)| was == more) {
            return None;
        }
        self.wants = Some((more, now));
        let said = if more { "wants more frames" } else { "wants no more frames" };
        Some(match before {
            None => format!("driver tuning: the driver {said}"),
            Some((_, since)) => {
                format!("driver tuning: the driver {said}, after {:.0} s", now.saturating_duration_since(since).as_secs_f64())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{FORGET, LOOK, Mode, SETTLE, Training, Watch, ask, mode_for, training_of, words};
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D12::ID3D12Device6;
    use windows::core::Interface;

    #[test]
    fn the_driver_is_left_alone_unless_asked() {
        assert_eq!(training_of(None), Training::Driver);
        assert_eq!(training_of(Some("0")), Training::Driver);
        assert_eq!(training_of(Some("")), Training::Driver);
        assert_eq!(training_of(Some(" 1 ")), Training::Kept);
        assert_eq!(training_of(Some("Ask")), Training::Asked);
        assert_eq!(training_of(Some("menus")), Training::OutOfWorld);
        assert_eq!(training_of(Some(" Forget ")), Training::Forgotten);
        assert_eq!(training_of(Some("settle")), Training::Settled);
        assert_eq!(mode_for(Training::Driver, false, false), None);
        assert!(words(Training::Driver, 0, 0, 0).is_none());
    }

    #[test]
    fn the_driver_forgets_only_while_the_world_is_drawn() {
        for pressed in [false, true] {
            assert_eq!(mode_for(Training::Forgotten, pressed, true), Some(Mode::Forgetful));
            assert_eq!(mode_for(Training::Forgotten, pressed, false), Some(Mode::Allowed));
        }
        assert_eq!(Mode::Forgetful.every(), FORGET);
        assert_eq!([Mode::Allowed.every(), Mode::Intrusive.every()], [LOOK, LOOK]);
        assert!(FORGET < LOOK);
        assert_eq!(
            words(Training::Forgotten, 3, 40, 1_250).as_deref(),
            Some(
                "its tuning of the shaders in use forgotten while the world is drawn, it wanted more frames at 3 of 40 \
                 looks, the longest look 1.25 ms"
            )
        );
    }

    #[test]
    fn the_driver_settles_with_what_it_measured_only_while_the_world_is_drawn() {
        for pressed in [false, true] {
            assert_eq!(mode_for(Training::Settled, pressed, true), Some(Mode::Settled));
            assert_eq!(mode_for(Training::Settled, pressed, false), Some(Mode::Allowed));
        }
        assert_eq!(Mode::Settled.every(), SETTLE);
        assert!(SETTLE > LOOK, "it has the time to compile between two");
        assert_eq!(
            words(Training::Settled, 1, 20, 400).as_deref(),
            Some(
                "its tuning of the shaders in use settled with what it has measured while the world is drawn, it wanted more \
                 frames at 1 of 20 looks, the longest look 0.40 ms"
            )
        );
    }

    #[test]
    fn a_short_commit_margin_gives_the_choice_back_to_the_driver() {
        for world in [false, true] {
            assert_eq!(mode_for(Training::Kept, false, world), Some(Mode::Intrusive));
            assert_eq!(mode_for(Training::Kept, true, world), Some(Mode::Allowed));
            assert_eq!(mode_for(Training::OutOfWorld, true, world), Some(Mode::Allowed));
            assert_eq!(mode_for(Training::Asked, false, world), Some(Mode::Allowed));
        }
    }

    #[test]
    fn the_world_keeps_the_driver_s_own_choice_when_only_the_menus_are_asked() {
        assert_eq!(mode_for(Training::OutOfWorld, false, true), Some(Mode::Allowed));
        assert_eq!(mode_for(Training::OutOfWorld, false, false), Some(Mode::Intrusive));
    }

    #[test]
    fn another_mode_does_not_wait_for_the_one_before() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let never = Watch::default();
        assert!([Mode::Allowed, Mode::Settled].into_iter().all(|mode| never.is_due(mode, at(0))));
        let settled = Watch { looked: Some(at(0)), mode: Some(Mode::Settled), ..Watch::default() };
        assert_eq!([2, 9, 10].map(|s| settled.is_due(Mode::Settled, at(s))), [false, false, true]);
        assert_eq!([1, 2, 9].map(|s| settled.is_due(Mode::Allowed, at(s))), [false, true, true]);
    }

    #[test]
    fn only_a_change_of_the_answer_is_told() {
        let mut watch = Watch::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        assert_eq!(watch.turned(true, at(0)).as_deref(), Some("driver tuning: the driver wants more frames"));
        assert_eq!(watch.turned(true, at(2)), None);
        assert_eq!(
            watch.turned(false, at(30)).as_deref(),
            Some("driver tuning: the driver wants no more frames, after 30 s")
        );
        assert_eq!(watch.turned(false, at(32)), None);
        assert_eq!(
            watch.turned(true, at(34)).as_deref(),
            Some("driver tuning: the driver wants more frames, after 4 s")
        );
    }

    #[test]
    fn the_software_card_takes_every_question() {
        let _alone = crate::host::software_device_alone();
        let host = crate::host::host().expect("the software card");
        let device = host.device.cast::<ID3D12Device6>().expect("ID3D12Device6");
        let answers = [Mode::Allowed, Mode::Intrusive, Mode::Forgetful, Mode::Forgetful, Mode::Settled, Mode::Settled, Mode::Allowed]
            .map(|mode| ask(&device, mode).map_err(|e| e.code().0));
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    }
}
