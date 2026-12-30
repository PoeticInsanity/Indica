// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};

use super::title_has;

const SHADOWS: usize = 0x5AD_0B50;
const CALLED: [(usize, [u8; 5]); 2] =
    [(0x15E_B1CF, [0xE8, 0x7C, 0x59, 0x4E, 0x04]), (0x5AD_0A6E, [0xE8, 0xDD, 0x00, 0x00, 0x00])];
const KINDS: usize = 0x84D_E6B8;
const KIND: usize = 0x2C;
const COUNT: usize = 4;
const LENGTH: usize = 0x0C;
const OPACITY: usize = 0x18;
const HOW: usize = 0x84D_E780;
const SURFACES_APART: u32 = 1 << 2;
const OFF: f32 = -1.0;

type Set = extern "system" fn(f32);

static TITLE: AtomicUsize = AtomicUsize::new(0);
static TAKEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rays {
    length: f32,
    opacity: f32,
}

fn rays(own: Rays, level: f32) -> Rays {
    if level >= 0.0 || level.is_nan() {
        own
    } else if level > OFF {
        Rays { length: own.length / 2.0, ..own }
    } else {
        Rays { opacity: 0.0, ..own }
    }
}

extern "system" fn set(level: f32) {
    let title = TITLE.load(Relaxed);
    let own: Set = unsafe { std::mem::transmute(title) };
    own(level);
    for kind in 0..COUNT {
        let at = title - SHADOWS + KINDS + kind * KIND;
        let [length, opacity] = [LENGTH, OPACITY].map(|field| (at + field) as *mut f32);
        unsafe {
            let own = Rays { length: length.read(), opacity: opacity.read() };
            let made = rays(own, level);
            if made != own {
                length.write(made.length);
                opacity.write(made.opacity);
            }
        }
    }
    surfaces_apart(unsafe { AtomicU32::from_ptr((title - SHADOWS + HOW) as *mut u32) }, &TAKEN, level > OFF || level.is_nan());
}

fn surfaces_apart(how: &AtomicU32, taken: &AtomicBool, wanted: bool) {
    if !wanted {
        if how.fetch_and(!SURFACES_APART, Relaxed) & SURFACES_APART != 0 {
            taken.store(true, Relaxed);
        }
    } else if taken.swap(false, Relaxed) {
        how.fetch_or(SURFACES_APART, Relaxed);
    }
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &CALLED.each_ref().map(|(at, call)| (*at, &call[..]))) }?;
    TITLE.store(base + SHADOWS, Relaxed);
    for (at, call) in &CALLED {
        unsafe { coroq_loader::call_site(base + at, call, set as *const () as usize) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const TITLES: [Rays; COUNT] = [
        Rays { length: 0.1, opacity: 0.25 },
        Rays { length: 0.075, opacity: 0.65 },
        Rays { length: 0.075, opacity: 0.9 },
        Rays { length: 0.035, opacity: 0.5 },
    ];
    const LONGER_ON_PEOPLE: f32 = 0.17;
    const LEN: usize = 0x1BE;
    const ONE: usize = 0x5FC_6ED8;
    const TITLES_HOW: u32 = 0x18D6;
    const HOW_AT_START: [(usize, [u8; 10]); 2] = [
        (0x5C4_2BDB, [0xC7, 0x05, 0x9B, 0xBB, 0x89, 0x02, 0xD6, 0x18, 0x00, 0x00]),
        (0x5C4_2DCD, [0xC7, 0x05, 0xA9, 0xB9, 0x89, 0x02, 0xD6, 0x18, 0x00, 0x00]),
    ];

    #[test]
    fn low_goes_half_the_way_and_off_draws_nothing() {
        for own in TITLES {
            assert_eq!([0.0, 0.5, 1.0, f32::NAN].map(|level| rays(own, level)), [own; 4]);
            let low = rays(own, -0.5);
            assert_eq!((low.length * 2.0, low.opacity), (own.length, own.opacity));
            assert_eq!([-1.0, -2.0].map(|level| rays(own, level)), [Rays { opacity: 0.0, ..own }; 2]);
        }
    }

    #[test]
    fn both_places_that_set_these_shadows_give_the_titles_own_from_medium_up() {
        title_image::assert_aims(&CALLED.each_ref().map(|(at, _)| (SHADOWS, at + 1, 0)));
        title_image::assert_aims(&[(ONE, SHADOWS + 4, 0), (KINDS, SHADOWS + 0x3C, 0)]);
        title_image::assert_holds(ONE, &1.0f32.to_le_bytes());
        title_image::assert_holds(SHADOWS + LEN - 1, &[0xC3]);
        for (at, code) in &HOW_AT_START {
            title_image::assert_holds(*at, code);
            title_image::assert_aims(&[(HOW, at + 2, 4)]);
        }
        let mut code = CALLED.map(|(at, call)| (at, call.len())).to_vec();
        code.push((SHADOWS, LEN));
        let Some(base) = title_image::with_code(&code, &[KINDS, KINDS + COUNT * KIND, ONE, HOW]) else { return };
        let (enter, leave) = ([0x48, 0x83, 0xEC, 0x28], [0x48, 0x83, 0xC4, 0x28, 0xC3]);
        for (at, call) in &CALLED {
            title_image::write(base + at - enter.len(), &enter);
            title_image::write(base + at + call.len(), &leave);
        }
        title_image::write(base + ONE, &1.0f32.to_le_bytes());
        title_image::write(base + HOW, &TITLES_HOW.to_le_bytes());
        for (kind, own) in TITLES.iter().enumerate() {
            let longest = if kind == COUNT - 1 { LONGER_ON_PEOPLE } else { own.length };
            for (field, least, most) in [(LENGTH, own.length, longest), (OPACITY, own.opacity, own.opacity)] {
                let at = base + KINDS + kind * KIND + field;
                title_image::write(at + 4, &least.to_le_bytes());
                title_image::write(at + 8, &most.to_le_bytes());
            }
        }
        let how = || unsafe { ((base + HOW) as *const u32).read_volatile() };
        let given = |level: f32| {
            CALLED.each_ref().map(|(at, _)| {
                let ask: Set = unsafe { std::mem::transmute(base + at - enter.len()) };
                ask(level);
                std::array::from_fn::<Rays, COUNT, _>(|kind| {
                    let read = |field: usize| unsafe { ((base + KINDS + kind * KIND + field) as *const f32).read_volatile() };
                    Rays { length: read(LENGTH), opacity: read(OPACITY) }
                })
            })
        };
        const LEVELS: [f32; 6] = [-1.0, -0.5, 0.0, 1.0, 2.0, 3.0];
        let title = LEVELS.map(|level| (given(level), how()));
        let longer = TITLES.map(|own| if own == TITLES[COUNT - 1] { Rays { length: LONGER_ON_PEOPLE, ..own } } else { own });
        assert_eq!(title, [[TITLES; 2], [TITLES; 2], [TITLES; 2], [longer; 2], [longer; 2], [longer; 2]].map(|rays| (rays, TITLES_HOW)));
        unsafe { place(base) }.expect("the title's own code");
        let ours = LEVELS.map(|level| (given(level), how()));
        assert_eq!(ours[2..], title[2..], "to the bit");
        assert_eq!(ours[..2], [-1.0, -0.5].map(|level| [TITLES.map(|own| rays(own, level)); 2]).into_iter().zip([TITLES_HOW & !4, TITLES_HOW]).collect::<Vec<_>>()[..]);
        assert_eq!((given(0.0), how()), title[2], "and back");
        assert_eq!([-1.0, -1.0, f32::NAN].map(|level| (given(level), how()).1), [TITLES_HOW & !4, TITLES_HOW & !4, TITLES_HOW], "twice off");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }

    #[test]
    fn what_the_title_never_asked_for_is_not_given_back() {
        let (how, taken) = (AtomicU32::new(0x18D2), AtomicBool::new(false));
        for wanted in [true, false, true] {
            surfaces_apart(&how, &taken, wanted);
            assert_eq!(how.load(Relaxed), 0x18D2);
        }
    }
}
