// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coroq_game::hooks::LevelFeel;

use super::super::haptics::in_use::PAD_IN_USE;
use super::super::haptics::ring::Ring;
use super::super::pins;

pub(super) const SWITCH: &str = "COROQ_DS_PS5_LEVELS";

const MOST: f32 = 16.0;

type Settings = unsafe extern "system" fn(u32) -> usize;
type Number = unsafe extern "system" fn(u32, *mut f32) -> u8;

struct Data {
    engine: Settings,
    engines: [u32; 5],
    number: Number,
    gains: [u32; 2],
    learnt: AtomicBool,
}

static DATA: OnceLock<Data> = OnceLock::new();
static OWN: AtomicUsize = AtomicUsize::new(0);

pub(super) unsafe fn place(base: usize, feel: LevelFeel) -> Result<(), String> {
    let LevelFeel { by_class, rest, engine, number, .. } = feel;
    let code = [(by_class.rva, by_class.entry), (rest.rva, rest.code), (engine.rva, engine.code), (number.rva, number.code)];
    let hook = settings_of_class as *const () as usize;
    unsafe {
        pins::there(base, code)?;
        coroq_loader::detour(base + by_class.rva, by_class.entry, by_class.rip_relative, hook, &OWN)
            .map_err(|e| format!("title+{:#x}: {e}", by_class.rva))?;
        let _ = DATA.set(Data::of(base, feel));
    }
    Ok(())
}

pub(super) fn learn(ring: &Ring) {
    if let Some(data) = DATA.get() {
        unsafe { data.learn(ring) };
    }
}

impl Data {
    unsafe fn of(base: usize, feel: LevelFeel) -> Data {
        Data {
            engine: unsafe { std::mem::transmute::<usize, Settings>(base + feel.engine.rva) },
            engines: feel.engines,
            number: unsafe { std::mem::transmute::<usize, Number>(base + feel.number.rva) },
            gains: feel.gains,
            learnt: AtomicBool::new(false),
        }
    }

    unsafe fn engine(&self, class: u32) -> Option<usize> {
        let index = class.checked_sub(1)? as usize;
        let name = self.engines.get(index).copied().filter(|&name| name != 0)?;
        let settings = unsafe { (self.engine)(name) };
        (settings != 0).then_some(settings)
    }

    unsafe fn number(&self, name: u32) -> Option<f32> {
        let mut number = 0.0f32;
        (unsafe { (self.number)(name, &mut number) } != 0).then_some(number)
    }

    unsafe fn learn(&self, ring: &Ring) {
        if self.learnt.load(Ordering::Relaxed) || self.learnt.swap(true, Ordering::Relaxed) {
            return;
        }
        let [this_builds, ps5s] = self.gains.map(|name| unsafe { self.number(name) });
        let found = gain(this_builds, ps5s);
        if let Some(gain) = found {
            ring.amplify(gain);
        }
        let engines = (1..=5).filter(|&class| unsafe { self.engine(class) }.is_some()).count();
        tracing::info!(
            ?this_builds,
            ?ps5s,
            engines,
            "PS5 haptics: the title's mix plays {:.1} dB louder ({}); its data has the PS5's settings for {engines} of the 4 \
             kinds of engine that have some there ({SWITCH})",
            20.0 * ring.gain().log10(),
            if found.is_some() { "the PS5's own gain, from its data" } else { "its data does not tell the PS5's own gain" },
        );
    }
}

unsafe extern "system" fn settings_of_class(class: u32) -> usize {
    if PAD_IN_USE.felt()
        && let Some(settings) = DATA.get().and_then(|data| unsafe { data.engine(class) })
    {
        return settings;
    }
    let own: Settings = unsafe { std::mem::transmute(OWN.load(Ordering::Acquire)) };
    unsafe { own(class) }
}

fn gain(this_builds: Option<f32>, ps5s: Option<f32>) -> Option<f32> {
    let (here, there) = (this_builds.unwrap_or(1.0), ps5s?);
    let gain = if here == 1.0 {
        there
    } else if here == 0.0 {
        10f32.powf(there / 20.0)
    } else {
        return None;
    };
    (1.0..=MOST).contains(&gain).then_some(gain)
}

#[cfg(test)]
mod tests {
    use coroq_game::hooks::{GuestFunction, Lookup};

    use super::super::super::haptics::ring::EIGHT_DECIBELS;
    use super::super::one_pad_at_a_time;
    use super::pins::page::Page;
    use super::*;

    #[test]
    fn the_ps5s_gain_is_told_in_decibels_or_as_a_factor() {
        for (this_builds, ps5s, told) in [
            (Some(0.0), Some(20.0), Some(10.0)),
            (Some(0.0), Some(0.0), Some(1.0)),
            (Some(1.0), Some(10.0), Some(10.0)),
            (None, Some(10.0), Some(10.0)),
            (Some(0.0), Some(-6.0), None),
            (Some(0.0), Some(30.0), None),
            (Some(1.0), Some(20.0), None),
            (Some(1.0), Some(f32::NAN), None),
            (Some(0.5), Some(10.0), None),
            (Some(f32::NAN), Some(10.0), None),
            (Some(0.0), None, None),
            (None, None, None),
        ] {
            let gain = gain(this_builds, ps5s);
            assert_eq!(gain.is_some(), told.is_some(), "{this_builds:?} {ps5s:?}");
            assert!((gain.unwrap_or(1.0) - told.unwrap_or(1.0)).abs() < 1e-5, "{gain:?}");
        }
    }

    const PAD: u64 = 40;
    const REST: usize = 5;
    const ENGINE: usize = 0x40;
    const NUMBER: usize = 0x60;
    const CLASS_AND_99: [u8; 6] = [0x77, 0x1B, 0x8D, 0x41, 0x64, 0xC3];
    const NO_CLASS: [u8; 3] = [0x31, 0xC0, 0xC3];
    const JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
    const MISSING: u32 = 0x95E6_2057;

    unsafe extern "system" fn all_engines_but_one(name: u32) -> usize {
        if name == MISSING { 0 } else { name as usize }
    }

    unsafe extern "system" fn both_gains(name: u32, number: *mut f32) -> u8 {
        let [this_builds, ps5s] = super::super::recorded().levels.gains;
        assert!([this_builds, ps5s].contains(&name));
        unsafe { number.write(if name == ps5s { 20.0 } else { 0.0 }) };
        1
    }

    #[test]
    fn only_a_pad_that_feels_the_titles_mix_gets_the_ps5s_engines_and_the_mix_its_gain() {
        const OWN: [usize; 7] = [0, 100, 101, 102, 103, 104, 0];
        const PS5: [usize; 7] = [0, 0xB021_20B1, 101, 0x9FEE_C5BD, 103, 0x8097_C4C8, 0];
        let _turn = one_pad_at_a_time();
        let recorded = super::super::recorded().levels;
        let feel = LevelFeel {
            by_class: GuestFunction { rva: 0, ..recorded.by_class },
            rest: Lookup { rva: REST, code: &CLASS_AND_99 },
            engine: Lookup { rva: ENGINE, code: &JUMP },
            number: Lookup { rva: NUMBER, code: &JUMP },
            ..recorded
        };
        let engine = all_engines_but_one as *const () as usize;
        let number = both_gains as *const () as usize;
        let page = Page::new(&[
            (0, recorded.by_class.entry),
            (REST, &CLASS_AND_99),
            (REST + 2 + 0x1B, &NO_CLASS),
            (ENGINE, &JUMP),
            (ENGINE + 6, &engine.to_le_bytes()),
            (NUMBER, &JUMP),
            (NUMBER + 6, &number.to_le_bytes()),
        ]);
        let base = page.base();
        let settings: Settings = unsafe { std::mem::transmute(base) };
        let all = || -> [usize; 7] { std::array::from_fn(|class| unsafe { settings(class as u32) }) };
        PAD_IN_USE.used(Some(PAD));
        PAD_IN_USE.feels(PAD, true);
        assert_eq!(all(), OWN);
        for (refused, at) in [
            (LevelFeel { rest: Lookup { rva: REST, code: &[0x77, 0x1C] }, ..feel }, "title+0x5 "),
            (LevelFeel { number: Lookup { rva: 0x90, code: &JUMP }, ..feel }, "title+0x90 "),
        ] {
            let why = unsafe { place(base, refused) }.unwrap_err();
            assert!(why.contains(at), "{why}");
        }
        assert_eq!(all(), OWN);

        unsafe { place(base, feel) }.unwrap();
        assert_eq!(all(), PS5);
        PAD_IN_USE.feels(PAD, false);
        assert_eq!(all(), OWN);
        let (ring, after) = (Ring::new(), Ring::new());
        for ring in [&ring, &after] {
            learn(ring);
        }
        assert!((ring.gain() - 10.0).abs() < 1e-5);
        assert_eq!(after.gain(), EIGHT_DECIBELS, "the title is asked once");
        PAD_IN_USE.used(None);
    }
}
