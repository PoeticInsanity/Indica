// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod tap;
mod title;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{LazyLock, Once};

use super::haptics::in_use::PAD_IN_USE;
use super::haptics::ring::Ring;
use super::playstation::{self, Mode};
use super::{pad_effects, prompts};
use crate::settings::profile_text::{PadEffectSettings, Speaker};

pub(super) use tap::hear;

pub(crate) const SWITCH: &str = "COROQ_DS_SPEAKER";
const BLUETOOTH: &str = "COROQ_DS_SPEAKER_BT";

pub(super) static SOUND: Ring = Ring::new();

const PHONE: u32 = 1;
const RADIO: u32 = 1 << 1;
const ALONE: u32 = 1 << 2;
const WIRELESS: u64 = 1 << 3;

static CHOICE: AtomicU32 = AtomicU32::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static REFUSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Live {
    pub pad: u64,
    pub phone: bool,
    pub radio: bool,
    pub alone: bool,
    pub wireless: bool,
}

impl Live {
    fn packed(pad: u64, choice: u32, wireless: bool) -> u64 {
        let link = if wireless { WIRELESS } else { 0 };
        (pad + 1) << 8 | u64::from(choice & (PHONE | RADIO | ALONE)) | link
    }

    fn of(packed: u64) -> Option<Live> {
        let pad = (packed >> 8).checked_sub(1)?;
        let on = |bit: u32| packed & u64::from(bit) != 0;
        Some(Live { pad, phone: on(PHONE), radio: on(RADIO), alone: on(ALONE), wireless: packed & WIRELESS != 0 })
    }
}

fn word(value: &str) -> Option<Speaker> {
    match value.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(Speaker::Off),
        "controller" => Some(Speaker::Controller),
        "1" | "on" | "both" => Some(Speaker::Both),
        _ => None,
    }
}

pub(crate) fn forced() -> Option<Speaker> {
    static FORCED: LazyLock<Option<Speaker>> = LazyLock::new(|| {
        let speaker = word(&std::env::var(SWITCH).ok()?)?;
        tracing::info!(?speaker, "the phone and the police radio on a DualSense's speaker ({SWITCH})");
        Some(speaker)
    });
    *FORCED
}

fn kept_off(value: Option<&str>) -> bool {
    value.is_some_and(|value| word(value) == Some(Speaker::Off))
}

pub(super) fn over_bluetooth() -> bool {
    static ALLOWED: LazyLock<bool> = LazyLock::new(|| {
        let off = kept_off(std::env::var(BLUETOOTH).ok().as_deref());
        if off {
            tracing::info!("DualSense speaker: over USB only ({BLUETOOTH}=0)");
        }
        !off
    });
    *ALLOWED
}

pub(crate) fn asked(settings: &PadEffectSettings) -> Speaker {
    forced().unwrap_or(settings.speaker)
}

fn volume_byte(percent: u8) -> u32 {
    const LEAST: u32 = 0x3D;
    const MOST: u32 = 0x64;
    LEAST + ((MOST - LEAST) * u32::from(percent.min(100)) + 50) / 100
}

fn choice_of(settings: &PadEffectSettings, speaker: Speaker) -> u32 {
    let bit = |on: bool, bit: u32| if on { bit } else { 0 };
    let sounds = bit(settings.speaker_phone, PHONE) | bit(settings.speaker_radio, RADIO);
    if speaker == Speaker::Off || sounds == 0 {
        return 0;
    }
    sounds | bit(speaker == Speaker::Controller, ALONE) | volume_byte(settings.speaker_volume) << 8
}

pub(super) fn choose(settings: &PadEffectSettings) {
    CHOICE.store(choice_of(settings, asked(settings)), Ordering::Relaxed);
}

pub(crate) fn placed() -> bool {
    HOOKED.load(Ordering::Acquire)
}

pub(crate) fn refused() -> bool {
    REFUSED.load(Ordering::Acquire)
}

pub(crate) fn waits(settings: &PadEffectSettings) -> bool {
    asked(settings) != Speaker::Off && !placed() && !refused()
}

pub(super) fn wanted() -> bool {
    placed() && CHOICE.load(Ordering::Relaxed) != 0
}

pub(super) fn volume(pad: u64, headset: Option<bool>) -> Option<u8> {
    let plays = wanted() && headset == Some(false) && PAD_IN_USE.in_hand(pad, prompts::hands());
    plays.then(|| (CHOICE.load(Ordering::Relaxed) >> 8) as u8)
}

pub(super) fn take(pad: u64, wireless: bool) {
    let live = Live::packed(pad, CHOICE.load(Ordering::Relaxed), wireless);
    if LIVE.swap(live, Ordering::Relaxed) != live {
        said(Live::of(live));
    }
}

pub(super) fn leave(pad: u64) {
    let live = LIVE.load(Ordering::Relaxed);
    if live >> 8 == pad + 1 && LIVE.compare_exchange(live, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        said(None);
    }
}

pub(super) fn playing() -> Option<Live> {
    Live::of(LIVE.load(Ordering::Relaxed))
}

fn said(live: Option<Live>) {
    static FIRST: Once = Once::new();
    let mut now = pad_effects::logged();
    if live.is_some() {
        FIRST.call_once(|| now = true);
    }
    if !now {
        return;
    }
    match live {
        Some(Live { phone, radio, alone, wireless, .. }) => tracing::info!(
            phone,
            radio,
            alone,
            wireless,
            "DualSense speaker: it plays the title's phone and police radio (alone: the PC does not play them too)"
        ),
        None => tracing::info!("DualSense speaker: silent, the PC plays everything"),
    }
}

pub fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "a DualSense's speaker stays silent";
    let settings = crate::settings::profile::current().dualsense;
    if asked(&settings) == Speaker::Off || playstation::mode() == Mode::Off {
        tracing::info!("DualSense speaker: no hook in the title (off at the start): {WITHOUT}");
        return;
    }
    let hooks = coroq_game::hooks::find_build_hooks(blake3_hex);
    let Some((sites, mix)) = hooks.and_then(|h| Some((h.pad_speaker?, h.pad_feel?.mix))) else {
        REFUSED.store(true, Ordering::Release);
        tracing::info!("DualSense speaker: none for this build: {WITHOUT}");
        return;
    };
    match unsafe { title::place(base, sites, mix) } {
        Ok(()) => {
            choose(&settings);
            HOOKED.store(true, Ordering::Release);
            tracing::info!(
                route = format_args!("title+{:#x}", sites.route.call.rva),
                "DualSense speaker: the phone's sounds and voices and the police radio are taken from the title's mix for \
                 the DualSense in use ({SWITCH})"
            );
        }
        Err(why) => {
            REFUSED.store(true, Ordering::Release);
            tracing::warn!("DualSense speaker: not placed ({why}): {WITHOUT}");
        }
    }
}

pub(super) fn report() {
    let (peak, played) = SOUND.since_last();
    if peak > 0.0 {
        tracing::info!(
            "DualSense speaker since the last line: the title's sounds for it reached {:.1} dB; {} ms of them went to it",
            20.0 * peak.log10(),
            played / 48
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(phone: bool, radio: bool, volume: u8) -> PadEffectSettings {
        PadEffectSettings {
            speaker_phone: phone,
            speaker_radio: radio,
            speaker_volume: volume,
            ..PadEffectSettings::default()
        }
    }

    #[test]
    fn the_speaker_is_off_until_the_player_wants_it() {
        let own = PadEffectSettings::default();
        assert_eq!((own.speaker, choice_of(&own, own.speaker)), (Speaker::Off, 0));
        for speaker in Speaker::ALL {
            assert_eq!(choice_of(&settings(false, false, 100), speaker), 0, "nothing to play");
            assert_eq!(choice_of(&own, speaker) != 0, speaker != Speaker::Off);
        }
    }

    #[test]
    fn the_choice_says_what_plays_where_and_how_loud() {
        let live = |settings, speaker| Live::of(Live::packed(3, choice_of(&settings, speaker), false)).unwrap();
        let all = Live { pad: 3, phone: true, radio: true, alone: false, wireless: false };
        assert_eq!(live(settings(true, true, 100), Speaker::Both), all);
        assert_eq!(live(settings(true, true, 25), Speaker::Controller), Live { alone: true, ..all });
        assert_eq!(live(settings(false, true, 50), Speaker::Both), Live { phone: false, ..all });
        assert_eq!(live(settings(true, false, 50), Speaker::Both), Live { radio: false, ..all });
        let loud = |percent| choice_of(&settings(true, true, percent), Speaker::Both) >> 8;
        assert_eq!([25, 50, 75, 100].map(loud), [0x47, 0x51, 0x5A, 0x64]);
        assert_eq!([0, 200].map(volume_byte), [0x3D, 0x64]);
        assert_eq!(Live::of(0), None);
        let first = Live { pad: 0, phone: false, radio: false, alone: false, wireless: true };
        assert_eq!(Live::of(Live::packed(0, 0, true)), Some(first));
    }

    #[test]
    fn only_the_pad_that_took_the_sound_gives_it_back() {
        const FIRST: u64 = 1 << 40;
        let pad = || playing().map(|live| live.pad);
        assert_eq!(pad(), None);
        take(FIRST, false);
        assert_eq!(pad(), Some(FIRST));
        leave(FIRST + 1);
        assert_eq!(pad(), Some(FIRST));
        take(FIRST + 1, true);
        leave(FIRST);
        assert_eq!(pad(), Some(FIRST + 1));
        leave(FIRST + 1);
        assert_eq!(pad(), None);
    }

    #[test]
    fn a_pad_plays_nothing_before_the_title_is_hooked() {
        assert!(!wanted() && volume(0, Some(false)).is_none());
        let on = PadEffectSettings { speaker: Speaker::Both, ..PadEffectSettings::default() };
        assert!(waits(&on) && !waits(&PadEffectSettings::default()), "the next start brings it");
    }

    #[test]
    fn the_switch_takes_its_words_and_leaves_the_rest_to_the_setting() {
        assert_eq!([" 1 ", "ON", "both"].map(word), [Some(Speaker::Both); 3]);
        assert_eq!(["0", " Off"].map(word), [Some(Speaker::Off); 2]);
        assert_eq!(word("Controller"), Some(Speaker::Controller));
        assert_eq!(["", "2", "speaker"].map(word), [None; 3]);
        assert!(kept_off(Some("0")) && kept_off(Some("Off")));
        assert!([None, Some(""), Some("1"), Some("on")].iter().all(|value| !kept_off(*value)));
    }
}
