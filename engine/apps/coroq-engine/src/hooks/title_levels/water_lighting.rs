// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use coroq_hle::settings::levels::WATER_LIGHTING;

use super::title_has;

type Side = extern "system" fn(usize) -> i32;

const TEXTURES: usize = 5;
const HEIGHT: (usize, [usize; TEXTURES]) = (0x7B_4D80, [0x587_5D03, 0x587_5E56, 0x587_6013, 0x587_63AC, 0x587_646E]);
const WIDTH: (usize, [usize; TEXTURES]) = (0x7B_4DC0, [0x587_5D0F, 0x587_5E62, 0x587_601F, 0x587_63B8, 0x587_647A]);

const LOW: u32 = 0;
const TITLE: u32 = 1;
const HIGH: u32 = 2;
const NOT_MADE: u32 = u32::MAX;

static BASE: AtomicUsize = AtomicUsize::new(0);
static WANTED: AtomicU32 = AtomicU32::new(TITLE);
static MADE: AtomicU32 = AtomicU32::new(NOT_MADE);

const fn call(at: usize, to: usize) -> [u8; 5] {
    let [a, b, c, d] = (to.wrapping_sub(at + 5) as u32).to_le_bytes();
    [0xE8, a, b, c, d]
}

fn before_the_title_halves_it(side: usize, picture: usize) -> i32 {
    let title: Side = unsafe { std::mem::transmute(BASE.load(Relaxed) + side) };
    let points = title(picture);
    match MADE.load(Relaxed) {
        LOW => points / 2,
        HIGH => points * 2,
        _ => points,
    }
}

extern "system" fn first_height(picture: usize) -> i32 {
    MADE.store(WANTED.load(Relaxed), Relaxed);
    height(picture)
}

extern "system" fn height(picture: usize) -> i32 {
    before_the_title_halves_it(HEIGHT.0, picture)
}

extern "system" fn width(picture: usize) -> i32 {
    before_the_title_halves_it(WIDTH.0, picture)
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    let [mut heights, widths] = [(HEIGHT, height as Side), (WIDTH, width as Side)]
        .map(|((side, sites), ours)| sites.map(|at| (at, call(at, side), ours)));
    heights[0].2 = first_height;
    let calls = [heights, widths].concat();
    let known: Vec<_> = calls.iter().map(|(at, bytes, _)| (*at, bytes.as_slice())).collect();
    unsafe {
        title_has(base, &known)?;
        BASE.store(base, Relaxed);
        for (at, bytes, ours) in &calls {
            coroq_loader::call_site(base + at, bytes, *ours as *const () as usize).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn made_otherwise() -> bool {
    ![NOT_MADE, WANTED.load(Relaxed)].contains(&MADE.load(Relaxed))
}

pub(super) fn applied(_: usize) {
    WANTED.store(WATER_LIGHTING.level().map_or(TITLE, |level| level as u32), Relaxed);
    if made_otherwise() {
        coroq_hle::dlss::ask_reset();
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image;
    use super::*;

    const HALVED: [usize; TEXTURES] = [0x587_5D16, 0x587_5E6E, 0x587_602B, 0x587_63BF, 0x587_6481];

    fn sides(base: usize, texture: usize) -> extern "system" fn(&[i32; 2]) -> u64 {
        const KEPT_AT: usize = 6;
        let (from, to) = (base + HEIGHT.1[texture], base + HALVED[texture]);
        let height = unsafe { *((from + KEPT_AT) as *const u8) } & 7;
        let both = [0x48, 0xC1, 0xE0 | height, 32, 0x48, 0x09, 0xC0 | height << 3];
        let left = [0x48, 0x83, 0xC4, 0x20, 0x5D, 0x5B, 0x5E, 0xC3];
        title_image::write(to, &[&both[..], &left].concat());
        let entered = [0x56, 0x53, 0x55, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
        let at = title_image::runnable(&[&entered[..], &[0; 12]].concat());
        title_image::jump(at + entered.len(), from);
        unsafe { std::mem::transmute(at) }
    }

    #[test]
    fn a_level_sizes_all_the_textures_of_the_light_when_the_title_makes_them() {
        let code: Vec<_> = (0..TEXTURES).map(|i| (HEIGHT.1[i], HALVED[i] - HEIGHT.1[i])).collect();
        let Some(base) = title_image::with_code(&code, &[HEIGHT.0]) else { return };
        title_image::write(base + WIDTH.0, &[0x8B, 0x01, 0xC3]);
        title_image::write(base + HEIGHT.0, &[0x8B, 0x41, 0x04, 0xC3]);
        let textures: [_; TEXTURES] = std::array::from_fn(|texture| sides(base, texture));
        let made = |texture: usize| {
            let both = textures[texture](&[1712, 960]);
            [both as u32, (both >> 32) as u32]
        };
        let chosen = |level| {
            WATER_LIGHTING.take(level);
            applied(base);
        };
        let all = || std::array::from_fn::<_, TEXTURES, _>(made);
        let (quarter, half, whole) = ([428, 240], [856, 480], [1712, 960]);
        assert_eq!(all(), [half; TEXTURES], "the title's own");
        unsafe { place(base) }.expect("the title's own code");
        chosen(Some(2.0));
        assert!(!made_otherwise(), "nothing to make again before the title made them once");
        chosen(None);
        assert_eq!(all(), [half; TEXTURES], "nothing chosen");
        for (level, size) in [(Some(2.0), whole), (Some(0.0), quarter), (Some(1.0), half), (Some(2.0), whole), (None, half)] {
            chosen(level);
            assert!(made_otherwise(), "{level:?}");
            assert_eq!(all(), [size; TEXTURES], "{level:?}");
            assert!(!made_otherwise(), "{level:?}");
        }
        assert_eq!(made(0), half);
        chosen(Some(2.0));
        assert_eq!([1, 2, 3, 4].map(made), [half; 4], "those of one making are alike");
        assert_eq!(all(), [whole; TEXTURES], "until the next");
        assert!(unsafe { place(base) }.is_err(), "placed once");
        chosen(None);
    }
}
