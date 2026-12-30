// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use coroq_hle::settings::levels::FUR;

use super::title_has;

const LAYERS: usize = 0x14B_5E80;
const CALLED: [(usize, [u8; 5]); 2] =
    [(0x14B_5B66, [0xE8, 0x15, 0x03, 0x00, 0x00]), (0x175_DFE3, [0xE8, 0x98, 0x7E, 0xD5, 0xFF])];
const FEWEST: i32 = 2;
const MOST: i32 = 255;
const LOW: usize = 0;
const ULTRA: usize = 3;

type Shape = extern "system" fn(usize, usize, *mut [i32; 2], u32) -> u64;

static TITLE: AtomicUsize = AtomicUsize::new(0);

fn times(level: Option<usize>) -> Option<(i32, i32)> {
    match level? {
        LOW => Some((1, 2)),
        ULTRA => Some((3, 2)),
        _ => None,
    }
}

fn layers(own: [i32; 2], level: Option<usize>) -> [i32; 2] {
    let Some((times, over)) = times(level) else { return own };
    own.map(|own| (own * times / over).clamp(own.min(FEWEST), own.max(MOST)))
}

extern "system" fn shaped(model: usize, look: usize, shape: *mut [i32; 2], pass: u32) -> u64 {
    let title: Shape = unsafe { std::mem::transmute(TITLE.load(Relaxed)) };
    let result = title(model, look, shape, pass);
    unsafe { shape.write(layers(shape.read(), FUR.level())) };
    result
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &CALLED.each_ref().map(|(at, call)| (*at, &call[..]))) }?;
    TITLE.store(base + LAYERS, Relaxed);
    for (at, call) in &CALLED {
        unsafe { coroq_loader::call_site(base + at, call, shaped as *const () as usize) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    #[test]
    fn low_draws_fewer_layers_than_medium_and_ultra_more_than_high() {
        let own = [12, 41];
        assert_eq!([None, Some(0), Some(1), Some(2), Some(3)].map(|level| layers(own, level)), [own, [6, 20], own, own, [18, 61]]);
        for (own, level, made) in [([2, 3], 0, [2, 2]), ([0, 1], 0, [0, 1]), ([200, 255], 3, [255, 255]), ([1, 300], 3, [1, 300])] {
            assert_eq!(layers(own, Some(level)), made, "{own:?}");
        }
    }

    #[test]
    fn both_places_that_ask_for_the_layers_get_the_same() {
        title_image::assert_aims(&CALLED.each_ref().map(|(at, _)| (LAYERS, at + 1, 0)));
        let Some(base) = title_image::with_code(&CALLED.each_ref().map(|(at, call)| (*at, call.len())), &[LAYERS]) else { return };
        let (enter, leave) = ([0x48, 0x83, 0xEC, 0x28], [0x48, 0x83, 0xC4, 0x28, 0xC3]);
        for (at, call) in &CALLED {
            title_image::write(base + at - enter.len(), &enter);
            title_image::write(base + at + call.len(), &leave);
        }
        let title = [0x41, 0xC7, 0x00, 20, 0, 0, 0, 0x41, 0xC7, 0x40, 0x04, 60, 0, 0, 0, 0x4A, 0x8D, 0x04, 0x09, 0xC3];
        title_image::write(base + LAYERS, &title);
        let asked = || {
            CALLED.each_ref().map(|(at, _)| {
                let ask: Shape = unsafe { std::mem::transmute(base + at - enter.len()) };
                let mut shape = [0; 2];
                (ask(5, 6, &mut shape, 7), shape)
            })
        };
        let title = asked();
        assert_eq!(title, [(12, [20, 60]); 2]);
        unsafe { place(base) }.expect("the title's own code");
        assert_eq!(asked(), title, "nothing chosen");
        FUR.take(Some(0.0));
        assert_eq!(asked(), [(12, [10, 30]); 2]);
        FUR.take(None);
        assert_eq!(asked(), title, "and back");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }
}
