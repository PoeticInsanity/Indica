// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod mix;

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::FieldRead;

use super::haptics::in_use::PAD_IN_USE;
use super::haptics::ring::TITLE;
use super::haptics::{self, Feel, Switch};
use super::playstation::{self, Mode};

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
    if unsafe { mix::code_at(base + strength.rva, strength.bytes) } {
        STRENGTH_AT.store(strength.at, Ordering::Release);
    } else {
        tracing::warn!(
            "PS5 haptics: the code at title+{:#x} is not the code expected: they play even with the title's own vibration \
             setting at 0",
            strength.rva
        );
    }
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
    match unsafe { mix::place(base, feel.mix) } {
        Ok(()) => {
            TITLE.place();
            unsafe { follow_strength(base, &feel.strength) };
            tracing::info!(
                output = format_args!("title+{:#x}", feel.mix.output.rva),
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
mod tests {
    use super::*;

    const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    fn in_file(image: &[u8], rva: usize, len: usize) -> Option<&[u8]> {
        let u16_at = |o: usize| Some(u16::from_le_bytes(image.get(o..o + 2)?.try_into().ok()?));
        let u32_at = |o: usize| Some(u32::from_le_bytes(image.get(o..o + 4)?.try_into().ok()?));
        let pe = u32_at(0x3C)? as usize;
        let sections = usize::from(u16_at(pe + 6)?);
        let optional = usize::from(u16_at(pe + 20)?);
        (0..sections).find_map(|k| {
            let at = pe + 24 + optional + 40 * k;
            let [size, va, raw] = [8, 12, 20].map(|field| u32_at(at + field));
            let (size, va, raw) = (size? as usize, va? as usize, raw? as usize);
            let from = raw + rva.checked_sub(va).filter(|&into| into < size)?;
            image.get(from..from + len)
        })
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else {
            return;
        };
        let local = std::path::Path::new(&local);
        let Some(path) = coroq_base::names::cached_image(local, "series-x", &IMAGE[..16]) else {
            return;
        };
        let Ok(image) = std::fs::read(&path) else {
            return;
        };
        let feel = coroq_game::hooks::find_build_hooks(IMAGE)
            .unwrap()
            .pad_feel
            .unwrap();
        let output = feel.mix.output;
        let pins = feel.mix.pins.iter().map(|pin| (pin.rva, pin.bytes));
        for (rva, bytes) in pins.chain([
            (output.rva, output.entry),
            (feel.strength.rva, feel.strength.bytes),
        ]) {
            assert_eq!(
                in_file(&image, rva, bytes.len()),
                Some(bytes),
                "title+{rva:#x}"
            );
        }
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
