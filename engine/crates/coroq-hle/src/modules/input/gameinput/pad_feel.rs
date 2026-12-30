// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod levels;
mod shakes;

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::FieldRead;

use super::haptics::in_use::PAD_IN_USE;
use super::haptics::ring::TITLE;
use super::haptics::{self, Feel, Switch};
use super::playstation::{self, Mode};
use super::{pins, title_mix};

fn wanted(
    feel: Feel,
    switch: Switch,
    pads: Mode,
    there: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if feel == Feel::Off {
        Err("COROQ_DS_PS5_FEEL is off")
    } else if switch != Switch::Audio {
        Err("COROQ_DUALSENSE_HAPTICS keeps the pad's emulation")
    } else if pads == Mode::Off {
        Err("COROQ_PS_PADS=0")
    } else if feel == Feel::Auto && !there() {
        Err("no DualSense at the start")
    } else {
        Ok(())
    }
}

static STRENGTH_AT: AtomicUsize = AtomicUsize::new(0);

pub(crate) unsafe fn applying(settings: *const u8) {
    let at = STRENGTH_AT.load(Ordering::Acquire);
    if at != 0 {
        let strength = unsafe { settings.add(at).cast::<u32>().read_unaligned() };
        PAD_IN_USE.title_strength(strength);
    }
}

unsafe fn follow_strength(base: usize, strength: &FieldRead) {
    if unsafe { pins::code_at(base + strength.rva, strength.bytes) } {
        STRENGTH_AT.store(strength.at, Ordering::Release);
    } else {
        tracing::warn!(
            "PS5 haptics: the code at title+{:#x} is not the code expected: they play even with the title's own vibration \
             setting at 0",
            strength.rva
        );
    }
}

fn kept_off(value: Option<&str>) -> bool {
    value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

fn unless_kept(switch: &str, kept: &str, place: impl FnOnce() -> Result<(), String>) -> bool {
    if kept_off(std::env::var(switch).ok().as_deref()) {
        tracing::info!("PS5 haptics: {kept} ({switch}=0)");
        return false;
    }
    let placed = place();
    if let Err(why) = &placed {
        tracing::warn!("PS5 haptics: {kept} ({why})");
    }
    placed.is_ok()
}

pub(super) fn the_mix_sounds() {
    levels::learn(&TITLE);
}

pub fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "a DualSense's actuators play the title's motors only";
    if let Err(why) = wanted(
        haptics::feel(),
        haptics::switch(),
        playstation::mode(),
        playstation::dualsense_there,
    ) {
        tracing::info!("PS5 haptics: no hook in the title ({why}): {WITHOUT}");
        return;
    }
    let Some(feel) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.pad_feel)
    else {
        tracing::info!("PS5 haptics: none for this build: {WITHOUT}");
        return;
    };
    match unsafe { title_mix::place(base, feel.mix) } {
        Ok(()) => {
            TITLE.place();
            unsafe { follow_strength(base, &feel.strength) };
            let ps5_shakes = unless_kept(shakes::SWITCH, "the title's shakes keep this build's strength", || unsafe {
                shakes::place(base, feel.shakes)
            });
            let ps5_levels = unless_kept(levels::SWITCH, "the engines and the mix keep this build's levels", || unsafe {
                levels::place(base, feel.levels)
            });
            tracing::info!(
                output = format_args!("title+{:#x}", feel.mix.output.rva),
                ps5_shakes,
                ps5_levels,
                "PS5 haptics: the title's own haptics mix, which this build plays nowhere, goes to the actuators of the \
                 DualSense used last, with its motors (COROQ_DS_PS5_FEEL)"
            );
        }
        Err(why) => tracing::warn!("PS5 haptics: the title's mix is not read ({why}): {WITHOUT}"),
    }
}

pub(super) fn report() {
    let (peak, played) = TITLE.since_last();
    if peak > 0.0 {
        tracing::info!(
            "PS5 haptics since the last line: the title's mix reached {:.1} dB; {} ms of it went to a DualSense",
            20.0 * peak.log10(),
            played / 48
        );
    }
}

#[cfg(test)]
fn recorded() -> coroq_game::hooks::PadFeel {
    coroq_game::hooks::find_build_hooks(pins::file::TITLE).unwrap().pad_feel.unwrap()
}

#[cfg(test)]
pub(super) fn one_pad_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use coroq_game::hooks::PadFeel;

    use super::*;

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(file) = pins::file::here() else {
            return;
        };
        let PadFeel { mix, strength, shakes, levels } = recorded();
        file.holds(mix.pins.iter().chain(shakes.pins).map(|pin| (pin.rva, pin.bytes)));
        file.holds([mix.output, shakes.shake, shakes.tracks, shakes.curve, levels.by_class].map(|site| (site.rva, site.entry)));
        file.holds([levels.rest, levels.engine, levels.number].map(|lookup| (lookup.rva, lookup.code)));
        file.holds([
            (strength.rva, strength.bytes),
            (
                0x65F_C344,
                &[
                    0xC1, 0x24, 0x02, 0x4E, 0x7D, 0x9C, 0x85, 0xE5, 0x39, 0xC9, 0xF0, 0x27, 0xC1, 0x24, 0x02, 0x4E, 0xE2, 0xA8,
                    0xD1, 0xFC,
                ],
            ),
            (shakes.shake.rva + 0x1A, &[0x89, 0xCA]),
            (shakes.curve.rva + 0x5A, &[0xC5, 0xFA, 0x11, 0x49, 0x14]),
            (shakes.curve.rva + 0x7C, &[0xC5, 0xFA, 0x11, 0x51, 0x10, 0xC3]),
            (0x4E5_97E3, &[0x0F, 0xB7, 0x40, 0x18, 0x39, 0x41, 0x14]),
            (0x4E5_97EC, &[0x48, 0x8B, 0x49, 0x18]),
            (0x4E5_97F5, &[0x48, 0x69, 0xC0, 0x20, 0x08, 0x00, 0x00]),
            (0x4E5_9981, &[0x8B, 0x81, 0xD0, 0x07, 0x00, 0x00]),
            (0x4E5_99AA, &[0x48, 0x8D, 0x91, 0x70, 0x06, 0x00, 0x00]),
        ]);
        assert_eq!((mix.count_at, mix.groups_at, mix.group_size), (0x14, 0x18, 0x820));
        assert_eq!((mix.channels_at, mix.buffers_at), (0x7D0, 0x670));
    }

    #[test]
    fn the_gains_are_known_by_their_names() {
        use super::super::native::names::hash;
        assert_eq!(recorded().levels.gains, ["Haptics_Xbox_Gain", "Haptics_PS5_Gain"].map(hash));
    }

    #[test]
    fn only_zero_and_off_keep_this_builds_haptics() {
        assert!(["0", " off ", "OFF"].iter().all(|value| kept_off(Some(value))));
        assert!([None, Some(""), Some("1"), Some("on")].iter().all(|value| !kept_off(*value)));
    }

    #[test]
    fn the_titles_slider_is_read_only_where_its_code_reads_it() {
        const CODE: [u8; 6] = [0x8B, 0x82, 0x08, 0x00, 0x00, 0x00];
        let read = FieldRead {
            rva: 0,
            bytes: &CODE,
            at: 8,
        };
        let mutes = |strength: u32| {
            unsafe { applying([7, 7, strength, 7].as_ptr().cast()) };
            PAD_IN_USE.muted()
        };
        unsafe { follow_strength([0x8Bu8; 6].as_ptr().addr(), &read) };
        assert!(!mutes(0), "the code is not the one expected");
        unsafe { follow_strength(CODE.as_ptr().addr(), &read) };
        assert!(mutes(0) && !mutes(1) && mutes(0) && !mutes(10));
    }

    #[test]
    fn the_title_is_hooked_only_for_a_dualsense_that_can_play_it() {
        for feel in [Feel::Off, Feel::Auto, Feel::On] {
            for switch in [Switch::Off, Switch::Emulation, Switch::Audio] {
                for pads in [Mode::Off, Mode::Auto, Mode::Both] {
                    for there in [false, true] {
                        let asked = std::cell::Cell::new(false);
                        let look = || {
                            asked.set(true);
                            there
                        };
                        let open = switch == Switch::Audio && pads != Mode::Off;
                        assert_eq!(
                            wanted(feel, switch, pads, look).is_ok(),
                            open && (feel == Feel::On || feel == Feel::Auto && there),
                            "{feel:?} {switch:?} {pads:?} there={there}"
                        );
                        assert_eq!(asked.get(), open && feel == Feel::Auto);
                    }
                }
            }
        }
    }
}
