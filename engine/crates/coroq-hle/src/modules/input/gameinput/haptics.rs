// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg_attr(not(windows), allow(dead_code))]

pub mod in_use;
mod loud;
mod low_pass;
mod opus;
pub mod radio;
pub mod ring;
mod voice;
mod wave;

#[cfg(windows)]
mod endpoint;
#[cfg(windows)]
mod player;

#[cfg(windows)]
pub(super) use player::Player;

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::dualsense::{Haptics, Sony};
use radio::Radio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Off,
    Emulation,
    Audio,
}

impl Switch {
    pub fn of(value: Option<&str>) -> Switch {
        match value.map(str::trim) {
            Some(v) if v == "0" || v.eq_ignore_ascii_case("off") => Switch::Off,
            Some(v) if v.eq_ignore_ascii_case("hid") => Switch::Emulation,
            _ => Switch::Audio,
        }
    }
}

pub fn switch() -> Switch {
    static SWITCH: LazyLock<Switch> = LazyLock::new(|| {
        let switch = Switch::of(std::env::var("COROQ_DUALSENSE_HAPTICS").ok().as_deref());
        tracing::info!(?switch, "DualSense vibration (COROQ_DUALSENSE_HAPTICS)");
        switch
    });
    *SWITCH
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    Off,
    Auto,
    On,
}

impl Feel {
    pub fn of(value: Option<&str>) -> Feel {
        match value.map(str::trim) {
            Some(v) if v == "1" || v.eq_ignore_ascii_case("on") => Feel::On,
            Some(v) if v.eq_ignore_ascii_case("auto") => Feel::Auto,
            _ => Feel::Off,
        }
    }
}

pub fn feel() -> Feel {
    static FEEL: LazyLock<Feel> = LazyLock::new(|| {
        let feel = Feel::of(std::env::var("COROQ_DS_PS5_FEEL").ok().as_deref());
        tracing::info!(
            ?feel,
            "PS5 haptics on a DualSense, and its vibration on the actuators over Bluetooth (COROQ_DS_PS5_FEEL)"
        );
        feel
    });
    *FEEL
}

pub const STALL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub heavy: u16,
    pub light: u16,
    pub title: u8,
}

impl Levels {
    fn packed(self) -> u64 {
        u64::from(self.title) << 32 | u64::from(self.heavy) << 16 | u64::from(self.light)
    }

    fn of(packed: u64) -> Levels {
        Levels {
            heavy: (packed >> 16) as u16,
            light: packed as u16,
            title: (packed >> 32) as u8,
        }
    }

    pub fn motors(self) -> [f32; 2] {
        [self.heavy, self.light].map(|level| f32::from(level) / 65535.0)
    }
}

static TARGET: AtomicU64 = AtomicU64::new(0);
static LEVELS: AtomicU64 = AtomicU64::new(0);
static FED_AT: AtomicU64 = AtomicU64::new(0);
static SILENT: AtomicBool = AtomicBool::new(false);

fn epoch() -> Instant {
    static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
    *EPOCH
}

fn now_ms() -> u64 {
    epoch().elapsed().as_millis() as u64 + 1
}

pub fn live(fed: u64, now: u64) -> bool {
    fed != 0 && now.saturating_sub(fed) < STALL.as_millis() as u64
}

pub fn audio_for(id: u64) -> bool {
    TARGET.load(Ordering::Acquire) == id + 1 && live(FED_AT.load(Ordering::Acquire), now_ms())
}

pub fn levels() -> Levels {
    if SILENT.load(Ordering::Acquire) || TARGET.load(Ordering::Acquire) == 0 {
        return Levels::default();
    }
    Levels::of(LEVELS.load(Ordering::Acquire))
}

fn fed() {
    FED_AT.store(now_ms(), Ordering::Release);
}

fn aim(id: Option<u64>) {
    LEVELS.store(0, Ordering::Release);
    FED_AT.store(0, Ordering::Release);
    TARGET.store(id.map_or(0, |id| id + 1), Ordering::Release);
}

pub fn gone(id: u64) {
    if TARGET
        .compare_exchange(id + 1, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        LEVELS.store(0, Ordering::Release);
    }
}

pub fn silence() {
    SILENT.store(true, Ordering::Release);
    LEVELS.store(0, Ordering::Release);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub on: bool,
    pub percent: u8,
}

pub fn share(level: u16, percent: u8) -> u16 {
    (u32::from(level) * u32::from(percent.min(100)) / 100) as u16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub kind: Sony,
    pub emulation: Haptics,
    pub motors: (u16, u16),
    pub title: bool,
    pub releasing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Audio {
    pub aimed: bool,
    pub playing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub haptics: Haptics,
    pub motors: (u8, u8),
    pub audio: Option<Levels>,
}

impl Plan {
    pub fn plays_title(self) -> bool {
        self.haptics == Haptics::Audio && self.audio.is_some_and(|levels| levels.title > 0)
    }
}

pub fn plan(asked: Asked, switch: Switch, choice: Choice, audio: Audio) -> Plan {
    let bytes = |(low, high): (u16, u16)| ((low >> 8) as u8, (high >> 8) as u8);
    if asked.kind != Sony::DualSense || switch == Switch::Off {
        let motors = if asked.releasing {
            (0, 0)
        } else {
            bytes(asked.motors)
        };
        return Plan {
            haptics: Haptics::Classic,
            motors,
            audio: None,
        };
    }
    let fallback = if choice.on {
        asked.emulation
    } else {
        Haptics::Classic
    };
    if asked.releasing {
        return Plan {
            haptics: fallback,
            motors: (0, 0),
            audio: audio.aimed.then(Levels::default),
        };
    }
    let shared = (
        share(asked.motors.0, choice.percent),
        share(asked.motors.1, choice.percent),
    );
    let levels = (audio.aimed && choice.on && switch == Switch::Audio).then_some(Levels {
        heavy: shared.0,
        light: shared.1,
        title: if asked.title {
            choice.percent.min(100)
        } else {
            0
        },
    });
    if levels.is_some() && audio.playing {
        return Plan {
            haptics: Haptics::Audio,
            motors: (0, 0),
            audio: levels,
        };
    }
    Plan {
        haptics: fallback,
        motors: bytes(shared),
        audio: levels,
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Carrier<'a> {
    Endpoint { pad: u64 },
    Radio { radio: &'a Radio, seated: bool },
}

impl Carrier<'_> {
    fn audio(self) -> Audio {
        match self {
            Carrier::Endpoint { pad } => Audio {
                aimed: TARGET.load(Ordering::Acquire) == pad + 1,
                playing: audio_for(pad),
            },
            Carrier::Radio { radio, seated } => {
                let open = seated && radio.carries_motors();
                Audio {
                    aimed: open,
                    playing: open,
                }
            }
        }
    }

    fn play(self, levels: Levels) {
        match self {
            Carrier::Endpoint { .. } => LEVELS.store(levels.packed(), Ordering::Release),
            Carrier::Radio { radio, .. } => radio.play(levels),
        }
    }
}

pub fn plan_for(carrier: Carrier, asked: Asked, choice: Choice) -> Plan {
    let audio = carrier.audio();
    let plan = plan(asked, switch(), choice, audio);
    if audio.aimed {
        carrier.play(plan.audio.unwrap_or_default());
    }
    plan
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Switch,
    Player,
    NoPad,
    Pads,
    NotSeated,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Switch => "COROQ_DUALSENSE_HAPTICS keeps the pad's emulation",
            Why::Player => "the player turned the native vibration off",
            Why::NoPad => "no DualSense on USB",
            Why::Pads => "more than one DualSense on USB: the pad's emulation plays for each",
            Why::NotSeated => "the DualSense on USB is not in a slot the title reads",
        }
    }
}

pub fn motors_by_audio(switch: Switch, choice: Choice) -> Result<(), Why> {
    if switch != Switch::Audio {
        Err(Why::Switch)
    } else if !choice.on {
        Err(Why::Player)
    } else {
        Ok(())
    }
}

pub fn audio_pad(motors: Result<(), Why>, speaker: bool, usb: &[(u64, bool)]) -> Result<u64, Why> {
    if usb.is_empty() {
        return Err(Why::NoPad);
    }
    if !speaker {
        motors?;
    }
    match usb {
        [(id, true)] => Ok(*id),
        [_] => Err(Why::NotSeated),
        _ => Err(Why::Pads),
    }
}

pub fn named_dualsense(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("dualsense") || name.contains("wireless controller")
}

pub fn pick(devices: &[(u32, String, i32)]) -> Option<u32> {
    let mut found = devices
        .iter()
        .filter(|(_, name, channels)| *channels == 4 && named_dualsense(name));
    match (found.next(), found.next()) {
        (Some((id, ..)), None) => Some(*id),
        _ => None,
    }
}

pub const QUIET: f32 = 0.01;

pub fn heard(muted: bool, master: f32, actuators: [f32; 2]) -> bool {
    !muted && master * actuators[0].max(actuators[1]) >= QUIET
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Choice = Choice {
        on: true,
        percent: 50,
    };
    const HALF: Levels = Levels {
        heavy: 0x7FFF,
        light: 0x4000,
        title: 50,
    };

    fn asked(kind: Sony, emulation: Haptics) -> Asked {
        Asked {
            kind,
            emulation,
            motors: (0xFFFF, 0x8000),
            title: true,
            releasing: false,
        }
    }

    fn by_radio(radio: &Radio, seated: bool, asked: Asked, switch: Switch, choice: Choice) -> Plan {
        plan(
            asked,
            switch,
            choice,
            Carrier::Radio { radio, seated }.audio(),
        )
    }

    #[test]
    fn the_switches_read_the_usual_words() {
        for (value, feel) in [
            (None, Feel::Off),
            (Some(""), Feel::Off),
            (Some(" Auto "), Feel::Auto),
            (Some("maybe"), Feel::Off),
            (Some("0"), Feel::Off),
            (Some(" OFF "), Feel::Off),
            (Some("1"), Feel::On),
            (Some("On"), Feel::On),
        ] {
            assert_eq!(Feel::of(value), feel, "{value:?}");
        }
        for (value, switch) in [
            (None, Switch::Audio),
            (Some("1"), Switch::Audio),
            (Some("hid"), Switch::Emulation),
            (Some("0"), Switch::Off),
        ] {
            assert_eq!(Switch::of(value), switch, "{value:?}");
        }
    }

    #[test]
    fn a_bluetooth_dualsense_gives_its_motors_to_the_samples_only_while_they_can_play() {
        let radio = Radio::default();
        let pad = asked(Sony::DualSense, Haptics::Improved);
        let emulated = Plan {
            haptics: Haptics::Improved,
            motors: (0x7F, 0x40),
            audio: None,
        };
        assert_eq!(by_radio(&radio, true, pad, Switch::Audio, ON), emulated);
        radio.ready();
        assert_eq!(
            by_radio(&radio, true, pad, Switch::Audio, ON),
            Plan {
                haptics: Haptics::Audio,
                motors: (0, 0),
                audio: Some(HALF),
            }
        );
        assert_eq!(by_radio(&radio, false, pad, Switch::Audio, ON), emulated);
        assert_eq!(by_radio(&radio, true, pad, Switch::Emulation, ON), emulated);
        let off = Choice { on: false, ..ON };
        for (switch, choice) in [(Switch::Audio, off), (Switch::Off, ON)] {
            let plan = by_radio(&radio, true, pad, switch, choice);
            assert_eq!((plan.haptics, plan.audio), (Haptics::Classic, None));
            assert_ne!(plan.motors, (0, 0));
        }
        let leaving = Asked {
            releasing: true,
            ..pad
        };
        assert_eq!(
            by_radio(&radio, true, leaving, Switch::Audio, ON),
            Plan {
                haptics: Haptics::Improved,
                motors: (0, 0),
                audio: Some(Levels::default()),
            }
        );
        radio.close();
        assert_eq!(by_radio(&radio, true, pad, Switch::Audio, ON), emulated);
        let radio = Radio::for_speaker_only();
        radio.ready();
        assert_eq!(by_radio(&radio, true, pad, Switch::Audio, ON), emulated, "the link is open for the speaker alone");
    }

    #[test]
    fn the_other_pads_keep_their_vibration() {
        let nowhere = Carrier::Endpoint { pad: u64::MAX - 1 }.audio();
        assert!(!nowhere.aimed && !nowhere.playing);
        for switch in [Switch::Off, Switch::Emulation, Switch::Audio] {
            assert_eq!(
                plan(
                    asked(Sony::DualShock4, Haptics::Classic),
                    switch,
                    ON,
                    nowhere
                ),
                Plan {
                    haptics: Haptics::Classic,
                    motors: (0xFF, 0x80),
                    audio: None,
                }
            );
        }
        let usb = plan(
            asked(Sony::DualSense, Haptics::Improved),
            Switch::Audio,
            ON,
            nowhere,
        );
        assert_eq!((usb.haptics, usb.motors), (Haptics::Improved, (0x7F, 0x40)));
        let wired = Audio {
            aimed: true,
            playing: true,
        };
        let usb = plan(
            asked(Sony::DualSense, Haptics::Improved),
            Switch::Audio,
            ON,
            wired,
        );
        assert_eq!((usb.haptics, usb.audio), (Haptics::Audio, Some(HALF)));
    }

    #[test]
    fn a_pad_that_does_not_play_the_titles_mix_keeps_its_motors() {
        let playing = Audio {
            aimed: true,
            playing: true,
        };
        for title in [false, true] {
            let pad = Asked {
                title,
                ..asked(Sony::DualSense, Haptics::Improved)
            };
            let plan = plan(pad, Switch::Audio, ON, playing);
            assert_eq!(plan.plays_title(), title);
            let title = if title { 50 } else { 0 };
            assert_eq!(plan.audio, Some(Levels { title, ..HALF }));
        }
    }

    #[test]
    fn the_titles_mix_plays_only_by_samples_and_at_a_strength_above_zero() {
        let pad = asked(Sony::DualSense, Haptics::Improved);
        let audio = |aimed, playing| Audio { aimed, playing };
        let (none, off) = (Choice { percent: 0, ..ON }, Choice { on: false, ..ON });
        for (switch, choice, audio, plays) in [
            (Switch::Audio, ON, audio(true, true), true),
            (Switch::Audio, ON, audio(true, false), false),
            (Switch::Audio, ON, audio(false, false), false),
            (Switch::Audio, none, audio(true, true), false),
            (Switch::Audio, off, audio(true, true), false),
            (Switch::Emulation, ON, audio(true, true), false),
            (Switch::Off, ON, audio(true, true), false),
        ] {
            assert_eq!(plan(pad, switch, choice, audio).plays_title(), plays, "{switch:?} {choice:?} {audio:?}");
        }
        let leaving = Asked { releasing: true, ..pad };
        assert!(!plan(leaving, Switch::Audio, ON, audio(true, true)).plays_title());
    }

    #[test]
    fn levels_travel_in_one_word() {
        for levels in [
            Levels::default(),
            HALF,
            Levels {
                heavy: 1,
                light: 0xFFFF,
                title: 100,
            },
        ] {
            assert_eq!(Levels::of(levels.packed()), levels);
        }
        assert_eq!(HALF.motors(), [32767.0 / 65535.0, 16384.0 / 65535.0]);
    }

    #[test]
    fn the_pads_audio_opens_for_its_motors_or_for_its_speaker() {
        let one = [(4, true)];
        for switch in [Switch::Off, Switch::Emulation, Switch::Audio] {
            for on in [false, true] {
                let motors = motors_by_audio(switch, Choice { on, ..ON });
                let refused = match (switch, on) {
                    (Switch::Audio, true) => Ok(()),
                    (Switch::Audio, false) => Err(Why::Player),
                    _ => Err(Why::Switch),
                };
                assert_eq!(motors, refused);
                assert_eq!(audio_pad(motors, false, &one), refused.map(|()| 4));
                assert_eq!(audio_pad(motors, true, &one), Ok(4));
                for speaker in [false, true] {
                    assert_eq!(audio_pad(motors, speaker, &[]), Err(Why::NoPad));
                }
                assert_eq!(audio_pad(motors, true, &[(4, false)]), Err(Why::NotSeated));
                assert_eq!(audio_pad(motors, true, &[(4, true), (5, true)]), Err(Why::Pads));
            }
        }
    }

    #[test]
    fn motors_the_plan_leaves_to_the_emulation_stop_on_the_actuators() {
        let radio = Radio::default();
        radio.ready();
        let carrier = Carrier::Radio {
            radio: &radio,
            seated: true,
        };
        let pad = asked(Sony::DualSense, Haptics::Improved);
        carrier.play(HALF);
        let plan = plan_for(carrier, pad, Choice { on: false, ..ON });
        assert_eq!((plan.haptics, plan.audio), (Haptics::Classic, None));
        assert_eq!(radio.levels(), Levels::default());
    }

    #[test]
    fn levels_go_to_the_carrier_that_plays_them() {
        let radio = Radio::default();
        let before = LEVELS.load(Ordering::Acquire);
        Carrier::Radio {
            radio: &radio,
            seated: true,
        }
        .play(HALF);
        assert_eq!(radio.levels(), HALF);
        assert_eq!(LEVELS.load(Ordering::Acquire), before);
    }
}
