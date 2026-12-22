// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg_attr(not(windows), allow(dead_code))]

pub mod radio;
pub mod wave;

#[cfg(windows)]
mod endpoint;
#[cfg(windows)]
mod player;

#[cfg(windows)]
pub(super) use player::Player;

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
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
            Some(v) if v == "0" || v.eq_ignore_ascii_case("off") => Feel::Off,
            Some(v) if v == "1" || v.eq_ignore_ascii_case("on") => Feel::On,
            _ => Feel::Auto,
        }
    }
}

pub fn feel() -> Feel {
    static FEEL: LazyLock<Feel> = LazyLock::new(|| {
        let feel = Feel::of(std::env::var("COROQ_DS_PS5_FEEL").ok().as_deref());
        tracing::info!(
            ?feel,
            "DualSense vibration over Bluetooth on the pad's actuators (COROQ_DS_PS5_FEEL)"
        );
        feel
    });
    *FEEL
}

pub const STALL: Duration = Duration::from_millis(250);

static TARGET: AtomicU64 = AtomicU64::new(0);
static LEVELS: AtomicU32 = AtomicU32::new(0);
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

pub fn levels() -> [f32; 2] {
    if SILENT.load(Ordering::Acquire) || TARGET.load(Ordering::Acquire) == 0 {
        return [0.0; 2];
    }
    shares(LEVELS.load(Ordering::Acquire))
}

fn shares(both: u32) -> [f32; 2] {
    [
        (both >> 16) as f32 / 65535.0,
        (both & 0xFFFF) as f32 / 65535.0,
    ]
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
    pub audio: Option<(u16, u16)>,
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
            audio: audio.aimed.then_some((0, 0)),
        };
    }
    let shared = (
        share(asked.motors.0, choice.percent),
        share(asked.motors.1, choice.percent),
    );
    let levels = (audio.aimed && choice.on && switch == Switch::Audio).then_some(shared);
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
                let open = seated && radio.open();
                Audio {
                    aimed: open,
                    playing: open,
                }
            }
        }
    }

    fn play(self, (heavy, light): (u16, u16)) {
        let levels = u32::from(heavy) << 16 | u32::from(light);
        match self {
            Carrier::Endpoint { .. } => LEVELS.store(levels, Ordering::Release),
            Carrier::Radio { radio, .. } => radio.play(levels),
        }
    }
}

pub fn plan_for(carrier: Carrier, asked: Asked, choice: Choice) -> Plan {
    let audio = carrier.audio();
    let plan = plan(asked, switch(), choice, audio);
    if let Some(levels) = plan.audio
        && audio.aimed
    {
        carrier.play(levels);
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

pub fn audio_pad(switch: Switch, choice: Choice, usb: &[(u64, bool)]) -> Result<u64, Why> {
    if usb.is_empty() {
        return Err(Why::NoPad);
    }
    if switch != Switch::Audio {
        return Err(Why::Switch);
    }
    if !choice.on {
        return Err(Why::Player);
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

    fn asked(kind: Sony, emulation: Haptics) -> Asked {
        Asked {
            kind,
            emulation,
            motors: (0xFFFF, 0x8000),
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
            (None, Feel::Auto),
            (Some(""), Feel::Auto),
            (Some("auto"), Feel::Auto),
            (Some("maybe"), Feel::Auto),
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
                audio: Some((0x7FFF, 0x4000)),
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
                audio: Some((0, 0)),
            }
        );
        radio.close();
        assert_eq!(by_radio(&radio, true, pad, Switch::Audio, ON), emulated);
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
        assert_eq!(
            (usb.haptics, usb.audio),
            (Haptics::Audio, Some((0x7FFF, 0x4000)))
        );
    }

    #[test]
    fn levels_go_to_the_carrier_that_plays_them() {
        let radio = Radio::default();
        let before = LEVELS.load(Ordering::Acquire);
        Carrier::Radio {
            radio: &radio,
            seated: true,
        }
        .play((0xFFFF, 0x8000));
        assert_eq!(radio.levels(), [1.0, 32768.0 / 65535.0]);
        assert_eq!(LEVELS.load(Ordering::Acquire), before);
    }
}
