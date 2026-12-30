// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::JitterSteps;
use coroq_hle::dlss::steps;

use super::title_has;

const STEP: usize = size_of::<f32>();
const DISTANCE: usize = size_of::<i32>();

pub(super) fn distance(field: usize, to: usize) -> Result<[u8; DISTANCE], String> {
    i32::try_from(to as i64 - (field + DISTANCE) as i64)
        .map(i32::to_le_bytes)
        .map_err(|_| format!("{to:#x} is out of the reach of {field:#x}"))
}

unsafe fn place(base: usize, jitter: &JitterSteps) -> Result<usize, String> {
    let steps = jitter.steps.map(u32::to_le_bytes).concat();
    let [x, y] = jitter.reads;
    unsafe { title_has(base, &[(jitter.at, &steps), x, y]) }?;
    let ours = coroq_loader::near_data(base + x.0, steps.len()).map_err(|e| e.to_string())?;
    unsafe { std::ptr::copy_nonoverlapping(steps.as_ptr(), ours as *mut u8, steps.len()) };
    let aimed = |k: usize| -> Result<_, String> {
        let (rva, head) = jitter.reads[k];
        let field = base + rva + head.len();
        Ok((field, distance(field, base + jitter.at + k * STEP)?, distance(field, ours + k * STEP)?))
    };
    let (x, y) = (aimed(0)?, aimed(1)?);
    unsafe { coroq_loader::patch_all(&[(x.0, &x.1, &x.2), (y.0, &y.1, &y.2)]) }.map_err(|e| e.to_string())?;
    Ok(ours)
}

pub(super) fn install(base: usize, jitter: &JitterSteps) {
    if !steps::wanted() {
        tracing::info!(
            "upscaler: the image moves by the title's steps ({}=1: by {:?} of a point, so that reflections traced for one \
             point in four see all of it)",
            steps::SWITCH,
            steps::SPREAD
        );
        return;
    }
    match unsafe { place(base, jitter) } {
        Ok(at) => {
            unsafe { steps::placed(at as *mut _) };
            tracing::info!(
                "upscaler: from one image to the next the title moves its view by {:?} of a point instead of {:?}, so that \
                 reflections traced for one point in four see all of it ({}=0: the title's steps)",
                steps::SPREAD,
                steps::TITLE,
                steps::SWITCH
            );
        }
        Err(why) => tracing::warn!("upscaler: the image moves by the title's steps: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::super::title_image;
    use super::*;

    const MOVES: usize = 0x28E_F586;
    const MOVED: usize = 0x28E_F5D9;
    const HALF: usize = 0x5FC_6EDC;
    const BACK: usize = 0x5FC_6F08;

    fn table() -> JitterSteps {
        let hooks = coroq_game::hooks::find_build_hooks(title_image::BUILD);
        hooks.and_then(|h| h.upscaler_mode).expect("the upscaler's table").jitter
    }

    fn page(rva: usize) -> std::ops::Range<usize> {
        rva & !0xFFF..(rva & !0xFFF) + 0x1000
    }

    fn moves(steps: [f32; 2], image: u32) -> [f32; 2] {
        steps.map(|step| step.mul_add(image as f32, 0.5).fract() - 0.5)
    }

    #[test]
    fn the_title_moves_its_view_by_the_steps_it_is_given() {
        let Some(title) = title_image::record(title_image::BUILD) else { return };
        let jitter = table();
        let base = title_image::with_pages(page(jitter.at).end, &[page(HALF), page(MOVES), page(jitter.at)]);
        let copied = [(MOVES, MOVED - MOVES), (HALF, STEP), (BACK, STEP), (jitter.at, 2 * STEP)];
        for (rva, len) in copied {
            title_image::write(base + rva, title.at(rva, len).expect("in the title's image"));
        }
        let entry = [0x48, 0x83, 0xEC, 0x58, 0x89, 0xC8];
        let end = [0xC5, 0xFA, 0x11, 0x02, 0xC5, 0xFA, 0x11, 0x4A, 0x04, 0x48, 0x83, 0xC4, 0x58, 0xC3];
        title_image::write(base + MOVES - entry.len(), &entry);
        title_image::write(base + MOVED, &end);
        let run: extern "system" fn(u32, *mut [f32; 2]) = unsafe { std::mem::transmute(base + MOVES - entry.len()) };
        let moved = |image: u32| {
            let mut by = [0.0; 2];
            run(image, &mut by);
            by
        };
        let all = |steps: [f32; 2]| (0..256).all(|image| moved(image) == moves(steps, image));
        assert!(all(steps::TITLE));
        let ours = unsafe { place(base, &jitter) }.expect("placed");
        assert!(all(steps::TITLE), "nothing changes before the steps do");
        unsafe { steps::placed(ours as *mut AtomicU64) };
        assert!(all(steps::SPREAD));
        let title_s = u64::from_le_bytes(jitter.steps.map(u32::to_le_bytes).concat().try_into().unwrap());
        unsafe { &*(ours as *const AtomicU64) }.store(title_s, Relaxed);
        assert!(all(steps::TITLE), "and they change at any time");
        assert!(unsafe { place(base, &jitter) }.is_err(), "placed once");
    }

    #[test]
    fn code_that_differs_is_left_alone() {
        let jitter = table();
        assert_eq!(jitter.steps, steps::TITLE.map(f32::to_bits));
        let (first, steps) = (jitter.reads[0].0, jitter.steps.map(u32::to_le_bytes).concat());
        let base = title_image::with_pages(page(jitter.at).end, &[page(first), page(jitter.at)]);
        title_image::write(base + jitter.at, &steps);
        for (k, (rva, head)) in jitter.reads.into_iter().enumerate() {
            let field = base + rva + head.len();
            title_image::write(base + rva, head);
            title_image::write(field, &distance(field, base + jitter.at + k * STEP).unwrap());
        }
        let code = || unsafe { std::slice::from_raw_parts((base + first) as *const u8, 0x40) }.to_vec();
        let last = jitter.reads[1].0 + jitter.reads[1].1.len();
        for rva in [first, first + 4, jitter.reads[1].0 + 1, last + 2, jitter.at + 5] {
            let at = base + rva;
            let was = unsafe { (at as *const u8).read() };
            title_image::write(at, &[was ^ 1]);
            let before = code();
            assert!(unsafe { place(base, &jitter) }.is_err(), "title+{rva:#x}");
            assert_eq!(code(), before, "title+{rva:#x}");
            title_image::write(at, &[was]);
        }
        assert!(unsafe { place(base, &jitter) }.is_ok());
    }
}
