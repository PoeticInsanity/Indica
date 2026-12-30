// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::ShakeFeel;

use super::super::haptics::in_use::PAD_IN_USE;
use super::super::pins;

pub(super) const SWITCH: &str = "COROQ_DS_PS5_SHAKES";

type Shake = unsafe extern "system" fn(i32, f32, i32) -> usize;
type Tracks = unsafe extern "system" fn(i32, f32) -> usize;
type Curve = unsafe extern "system" fn(*mut u8, f32);
type Submit = unsafe extern "system" fn(usize, i32, i32, i32, i32, i32) -> usize;

struct Motors {
    submit: Submit,
    controls: usize,
}

static MOTORS: OnceLock<Motors> = OnceLock::new();
static OWN_SHAKE: AtomicUsize = AtomicUsize::new(0);
static OWN_TRACKS: AtomicUsize = AtomicUsize::new(0);
static OWN_CURVE: AtomicUsize = AtomicUsize::new(0);

const LIGHT_AT: usize = 0x10;
const HEAVY_AT: usize = 0x14;

pub(super) unsafe fn place(base: usize, feel: ShakeFeel) -> Result<(), String> {
    let hooks = [
        (feel.shake, shake as *const () as usize, &OWN_SHAKE),
        (feel.tracks, tracks as *const () as usize, &OWN_TRACKS),
        (feel.curve, curve as *const () as usize, &OWN_CURVE),
    ];
    unsafe {
        pins::held(base, feel.pins)?;
        pins::there(base, hooks.map(|(site, ..)| (site.rva, site.entry)))?;
    }
    for (site, hook, own) in hooks {
        unsafe { coroq_loader::detour(base + site.rva, site.entry, site.rip_relative, hook, own) }
            .map_err(|e| format!("title+{:#x}: {e}", site.rva))?;
    }
    let submit = unsafe { std::mem::transmute::<usize, Submit>(base + feel.submit) };
    let _ = MOTORS.set(Motors { submit, controls: base + feel.controls });
    Ok(())
}

fn as_on_the_ps5() -> Option<&'static Motors> {
    MOTORS.get().filter(|_| PAD_IN_USE.felt())
}

fn ps5_level(intensity: f32) -> i32 {
    if intensity > 0.0 { (intensity.min(1.0) * 254.0 + 1.0) as i32 } else { 0 }
}

fn ps5_motors(strength: f32) -> [f32; 2] {
    const LIGHT_ALONE: f32 = 0.1;
    const LIGHT_AGAIN: f32 = 0.9;
    let from = |least: f32, along: f32| least + (1.0 - least) * along;
    if strength <= 0.0 || strength.is_nan() {
        [0.0; 2]
    } else if strength < LIGHT_ALONE {
        [from(5.0 / 12.0, strength / LIGHT_ALONE), 0.0]
    } else {
        [if strength < LIGHT_AGAIN { 0.0 } else { 1.0 }, from(0.075, strength.min(1.0))]
    }
}

unsafe extern "system" fn curve(shake: *mut u8, strength: f32) {
    if as_on_the_ps5().is_some() {
        let [light, heavy] = ps5_motors(strength);
        unsafe {
            shake.add(LIGHT_AT).cast::<f32>().write_unaligned(light);
            shake.add(HEAVY_AT).cast::<f32>().write_unaligned(heavy);
        }
        return;
    }
    let own: Curve = unsafe { std::mem::transmute(OWN_CURVE.load(Ordering::Acquire)) };
    unsafe { own(shake, strength) }
}

unsafe extern "system" fn shake(duration: i32, intensity: f32, delay: i32) -> usize {
    if let Some(motors) = as_on_the_ps5() {
        let level = ps5_level(intensity);
        return unsafe { (motors.submit)(motors.controls, duration, level, duration, level, delay) };
    }
    let own: Shake = unsafe { std::mem::transmute(OWN_SHAKE.load(Ordering::Acquire)) };
    unsafe { own(duration, intensity, delay) }
}

unsafe extern "system" fn tracks(duration: i32, intensity: f32) -> usize {
    if as_on_the_ps5().is_some() {
        return 0;
    }
    let own: Tracks = unsafe { std::mem::transmute(OWN_TRACKS.load(Ordering::Acquire)) };
    unsafe { own(duration, intensity) }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use coroq_game::hooks::GuestFunction;
    use coroq_game::weather::Pin;

    use super::pins::page::Page;
    use super::*;

    #[test]
    fn the_ps5s_shake_clamps_and_nothing_stays_nothing() {
        for (intensity, level) in [
            (0.02, 6),
            (0.5, 128),
            (1.0, 255),
            (2.0, 255),
            (f32::INFINITY, 255),
            (0.0, 0),
            (-1.0, 0),
            (f32::NAN, 0),
        ] {
            assert_eq!(ps5_level(intensity), level, "{intensity}");
        }
    }

    #[test]
    fn a_small_shake_of_a_script_is_felt_and_a_strong_one_moves_both_motors() {
        for (strength, light, heavy) in [
            (0.0, 0.0, 0.0),
            (-0.5, 0.0, 0.0),
            (f32::NAN, 0.0, 0.0),
            (2.0 / 256.0, 0.4622, 0.0),
            (0.05, 0.7083, 0.0),
            (0.1, 0.0, 0.1675),
            (0.5, 0.0, 0.5375),
            (0.9, 1.0, 0.9075),
            (1.0, 1.0, 1.0),
            (3.0, 1.0, 1.0),
        ] {
            let motors = ps5_motors(strength);
            let off = |at: usize, wanted: f32| (motors[at] - wanted).abs();
            assert!(off(0, light) < 1e-4 && off(1, heavy) < 1e-4, "{strength}: {motors:?}");
        }
    }

    static SUBMITTED: Mutex<Vec<(usize, [i32; 5])>> = Mutex::new(Vec::new());

    unsafe extern "system" fn submitted(
        controls: usize,
        duration: i32,
        heavy: i32,
        again: i32,
        light: i32,
        delay: i32,
    ) -> usize {
        SUBMITTED.lock().unwrap().push((controls, [duration, heavy, again, light, delay]));
        7
    }

    const PAD: u64 = 40;
    const SHAKE: usize = 0x80;
    const TRACKS: usize = 0xC0;
    const SUBMIT: usize = 0x100;
    const SCALES: usize = 0x140;
    const CONTROLS: usize = 0x180;
    const CURVE: usize = 0x1C0;
    const SHAKE_ENTRY: [u8; 12] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF2, 0x59, 0x05, 0xB4, 0x00, 0x00, 0x00];
    const TRACKS_ENTRY: [u8; 12] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF2, 0x59, 0x05, 0x78, 0x00, 0x00, 0x00];
    const SCALED: [u8; 9] = [0xC5, 0xF9, 0x7E, 0xC0, 0x48, 0x83, 0xC4, 0x38, 0xC3];
    const CURVE_ENTRY: [u8; 12] = [0xC5, 0xFA, 0x10, 0x05, 0x80, 0xFF, 0xFF, 0xFF, 0xC5, 0xE8, 0x57, 0xD2];
    const CURVED: [u8; 11] = [0xC5, 0xFA, 0x11, 0x49, 0x10, 0xC5, 0xFA, 0x11, 0x41, 0x14, 0xC3];

    fn page() -> Page {
        let to_submitted =
            [&[0xFF, 0x25, 0, 0, 0, 0][..], &(submitted as *const () as usize).to_le_bytes()].concat();
        Page::new(&[
            (SHAKE, &SHAKE_ENTRY),
            (SHAKE + 12, &SCALED),
            (TRACKS, &TRACKS_ENTRY),
            (TRACKS + 12, &SCALED),
            (CURVE, &CURVE_ENTRY),
            (CURVE + 12, &CURVED),
            (SUBMIT, &to_submitted),
            (SCALES, &0.5f32.to_le_bytes()),
            (SCALES + 4, &0.25f32.to_le_bytes()),
            (SCALES + 8, &0.75f32.to_le_bytes()),
        ])
    }

    #[test]
    fn only_a_pad_that_feels_the_titles_mix_shakes_as_on_the_ps5() {
        const OTHER_CODE: &[Pin] = &[Pin { rva: 0x300, bytes: &[0xE8, 0x20], disp_at: 1, names: SUBMIT }];
        let _turn = super::super::one_pad_at_a_time();
        let recorded = super::super::recorded().shakes;
        let feel = ShakeFeel {
            shake: GuestFunction { rva: SHAKE, entry: &SHAKE_ENTRY, ..recorded.shake },
            tracks: GuestFunction { rva: TRACKS, entry: &TRACKS_ENTRY, ..recorded.tracks },
            curve: GuestFunction { rva: CURVE, entry: &CURVE_ENTRY, ..recorded.curve },
            submit: SUBMIT,
            controls: CONTROLS,
            pins: &[],
        };
        let page = page();
        let base = page.base();
        let shake: Shake = unsafe { std::mem::transmute(base + SHAKE) };
        let tracks: Tracks = unsafe { std::mem::transmute(base + TRACKS) };
        let curve: Curve = unsafe { std::mem::transmute(base + CURVE) };
        let curved = |strength: f32| {
            let mut record = [9.0f32; 7];
            unsafe { curve(record.as_mut_ptr().cast(), strength) };
            let [.., light, heavy, after] = record;
            assert_eq!((&record[..4], after), (&[9.0; 4][..], 9.0), "the rest of the record is left as it is");
            [light, heavy]
        };
        let titles_own = || {
            assert_eq!(unsafe { shake(200, 0.8, 30) }, 0.4f32.to_bits() as usize);
            assert_eq!(unsafe { tracks(200, 0.8) }, 0.2f32.to_bits() as usize);
            assert_eq!(curved(0.02), [0.02, 0.75]);
            assert!(SUBMITTED.lock().unwrap().is_empty());
        };
        PAD_IN_USE.used(Some(PAD));
        PAD_IN_USE.feels(PAD, true);
        titles_own();
        let unproven = ShakeFeel { pins: OTHER_CODE, ..feel };
        let other_tracks = ShakeFeel { tracks: GuestFunction { rva: TRACKS, ..recorded.tracks }, ..feel };
        let other_curve = ShakeFeel { curve: GuestFunction { rva: CURVE, ..recorded.curve }, ..feel };
        for (refused, at) in [(unproven, "title+0x300,"), (other_tracks, "title+0xc0 "), (other_curve, "title+0x1c0 ")] {
            let why = unsafe { place(base, refused) }.unwrap_err();
            assert!(why.contains(at), "{why}");
        }
        titles_own();

        unsafe { place(base, feel) }.unwrap();
        assert_eq!(unsafe { [shake(200, 0.5, 30), shake(90, 0.0, 0), tracks(200, 0.8)] }, [7, 7, 0]);
        assert_eq!([0.02, 0.5].map(curved), [0.02, 0.5].map(ps5_motors));
        assert_eq!(
            std::mem::take(&mut *SUBMITTED.lock().unwrap()),
            [(base + CONTROLS, [200, 128, 200, 128, 30]), (base + CONTROLS, [90, 0, 90, 0, 0])]
        );
        PAD_IN_USE.feels(PAD, false);
        titles_own();
        PAD_IN_USE.feels(PAD, true);
        assert_eq!(unsafe { tracks(200, 0.8) }, 0);
        PAD_IN_USE.used(None);
        titles_own();
    }
}
