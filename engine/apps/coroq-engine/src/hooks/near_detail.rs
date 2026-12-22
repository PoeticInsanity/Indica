// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const CORNER: usize = 0x55C_A220;
const CORNER_BYTES: [u8; 104] = [
    0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x6C, 0x24, 0x70, 0xC5, 0x78, 0x29, 0x64, 0x24, 0x60, 0xC5,
    0x78, 0x29, 0x5C, 0x24, 0x50, 0xC5, 0x78, 0x29, 0x54, 0x24, 0x40, 0xC5, 0x78, 0x29, 0x4C, 0x24, 0x30, 0xC5, 0x78, 0x29,
    0x44, 0x24, 0x20, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x10, 0xC5, 0xF8, 0x29, 0x34, 0x24, 0xC5, 0xF8, 0x28, 0xA9, 0x90, 0x00,
    0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x41, 0x44, 0xC5, 0x78, 0x28, 0x81, 0xB0, 0x00, 0x00, 0x00, 0xC4, 0x62, 0x79, 0x18,
    0x49, 0x4C, 0xC5, 0xF8, 0x28, 0xB1, 0x80, 0x00, 0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x59, 0x40, 0xC5, 0xF8, 0x28, 0xB9,
    0xA0, 0x00, 0x00, 0x00,
];
const CALLS: [usize; 8] = [0xA1_C6C9, 0xA1_C6E6, 0xA1_C703, 0xA1_C720, 0xA1_C8AB, 0xA1_C8CD, 0xA1_C8EF, 0xA1_C914];

const CAMERA: usize = 0x40;
const PROJECTION: usize = 0x80;
const VIEWPORT: usize = 0x200;

type Corner = unsafe extern "system" fn(*const u8, f32, f32, *mut [f32; 4], *mut [f32; 4]);

static TITLE: AtomicUsize = AtomicUsize::new(0);

type Matrix = [[f64; 4]; 4];

unsafe fn matrix(view: *const u8, at: usize) -> Matrix {
    unsafe { view.add(at).cast::<[[f32; 4]; 4]>().read_unaligned() }.map(|row| row.map(f64::from))
}

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    a.map(|row| std::array::from_fn(|c| (0..4).map(|k| row[k] * b[k][c]).sum()))
}

fn seen_at(to_screen: &Matrix, screen: [f64; 4]) -> Option<[f32; 4]> {
    let mut rows: [[f64; 5]; 4] = std::array::from_fn(|r| std::array::from_fn(|c| if c < 4 { to_screen[c][r] } else { screen[r] }));
    for k in 0..4 {
        let pivot = (k..4).max_by(|&a, &b| rows[a][k].abs().total_cmp(&rows[b][k].abs()))?;
        rows.swap(k, pivot);
        let lead = rows[k];
        if lead[k] == 0.0 {
            return None;
        }
        for row in &mut rows[k + 1..] {
            let share = row[k] / lead[k];
            row.iter_mut().zip(lead).for_each(|(v, l)| *v -= share * l);
        }
    }
    let mut point = [0.0; 4];
    for r in (0..4).rev() {
        let known: f64 = (r + 1..4).map(|c| rows[r][c] * point[c]).sum();
        point[r] = (rows[r][4] - known) / rows[r][r];
    }
    let point = point.map(|v| (v / point[3]) as f32);
    point.iter().all(|v| v.is_finite()).then_some(point)
}

unsafe extern "system" fn corner(view: *const u8, x: f32, y: f32, near: *mut [f32; 4], far: *mut [f32; 4]) {
    let title: Corner = unsafe { std::mem::transmute(TITLE.load(Ordering::Acquire)) };
    unsafe { title(view, x, y, near, far) };
    let to_screen =
        unsafe { times(&times(&matrix(view, CAMERA), &matrix(view, PROJECTION)), &matrix(view, VIEWPORT)) };
    if let Some(point) = seen_at(&to_screen, [f64::from(x), f64::from(y), 1.0, 1.0]) {
        unsafe { far.write_unaligned(point) };
    }
}

const fn call(at: usize) -> [u8; 5] {
    let to = ((CORNER - at - 5) as u32).to_le_bytes();
    [0xE8, to[0], to[1], to[2], to[3]]
}

unsafe fn redirect(base: usize) -> Result<(), String> {
    let read = |rva: usize, len: usize| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, len) };
    if read(CORNER, CORNER_BYTES.len()) != CORNER_BYTES {
        return Err(format!("title+{CORNER:#x} is not the code read for this fix"));
    }
    if let Some(at) = CALLS.iter().find(|&&at| read(at, 5) != call(at)) {
        return Err(format!("title+{at:#x} is not the call read for this fix"));
    }
    TITLE.store(base + CORNER, Ordering::Release);
    for at in CALLS {
        unsafe { coroq_loader::call_site(base + at, &call(at), corner as *const () as usize) }
            .map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "small objects near the player can vanish for a picture";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("near detail: no site for this build: {WITHOUT}");
        return;
    }
    match unsafe { redirect(base) } {
        Ok(()) => tracing::info!("near detail: the far corners of the title's area of full detail in double precision (title+{:#x})", CALLS[0]),
        Err(why) => tracing::warn!("near detail: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f64; 2] = [416.0, 240.0];
    const EYE: [f64; 3] = [-3805.496, -6096.476, 2592.557];

    fn view(turn: f64, jitter: f64) -> ([Matrix; 3], [f64; 4]) {
        let (sin, cos) = turn.sin_cos();
        let axes = [[cos, sin, 0.0], [0.0, 0.0, 1.0], [sin, -cos, 0.0]];
        let mut camera: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| if r < 3 && c < 3 { axes[c][r] } else { 0.0 }));
        for c in 0..3 {
            camera[3][c] = -(0..3).map(|k| EYE[k] * axes[c][k]).sum::<f64>();
        }
        camera[3][3] = 1.0;
        let lens = [1.21875, 2.166667, -1.000005, -0.05000025];
        let projection =
            [[lens[0], 0.0, 0.0, 0.0], [0.0, lens[1], 0.0, 0.0], [jitter, jitter, lens[2], -1.0], [0.0, 0.0, lens[3], 0.0]];
        let [w, h] = SIZE.map(|v| v / 2.0);
        let viewport = [[w, 0.0, 0.0, 0.0], [0.0, -h, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [w, h, 0.0, 1.0]];
        let single = |m: Matrix| m.map(|row| row.map(|v| f64::from(v as f32)));
        ([single(camera), single(projection), single(viewport)], lens)
    }

    #[test]
    fn the_far_corners_are_where_the_lens_puts_them() {
        let (matrices, lens) = view(0.7, 0.0);
        let to_screen = times(&times(&matrices[0], &matrices[1]), &matrices[2]);
        let depth = f64::from(lens[3] as f32) / (1.0 + f64::from(lens[2] as f32));
        for (x, y) in [(0.0, 0.0), (SIZE[0], 0.0), (SIZE[0], SIZE[1]), (0.0, SIZE[1])] {
            let point = seen_at(&to_screen, [x, y, 1.0, 1.0]).unwrap();
            assert_eq!(point[3], 1.0);
            let seen = times(&[[point[0], point[1], point[2], 1.0].map(f64::from); 4], &matrices[0])[0];
            let side = [2.0 * x / SIZE[0] - 1.0, 1.0 - 2.0 * y / SIZE[1]];
            for axis in 0..2 {
                let expected = side[axis] * depth.abs() / lens[axis];
                assert!((seen[axis] - expected).abs() < 0.02, "{x} {y}: {} and not {expected}", seen[axis]);
            }
            assert!((seen[2].abs() - depth.abs()).abs() < 0.02, "{x} {y}: {} and not {depth}", seen[2]);
        }
    }

    #[test]
    fn the_far_corners_hold_still_with_the_camera() {
        let corners = |jitter: f64| {
            let ([camera, projection, viewport], _) = view(0.7, jitter);
            seen_at(&times(&times(&camera, &projection), &viewport), [0.0, 0.0, 1.0, 1.0]).unwrap()
        };
        let still = corners(0.0);
        for jitter in [1e-7, 5e-7, 1e-6] {
            let moved = corners(jitter);
            assert!((0..3).all(|k| (moved[k] - still[k]).abs() < 0.1), "{moved:?} and not {still:?}");
        }
    }

    #[test]
    fn a_view_without_an_inverse_keeps_the_title_s_point() {
        let (matrices, _) = view(0.0, 0.0);
        let flat = times(&times(&matrices[0], &[[0.0; 4]; 4]), &matrices[2]);
        assert_eq!(seen_at(&flat, [0.0, 0.0, 1.0, 1.0]), None);
    }

    #[test]
    fn the_bytes_are_those_of_the_title_image_on_this_machine() {
        let Some(title) = crate::hooks::title_image::record(IMAGE) else { return };
        assert_eq!(title.at(CORNER, CORNER_BYTES.len()), Some(&CORNER_BYTES[..]));
        for at in CALLS {
            assert_eq!(title.at(at, 5), Some(&call(at)[..]), "title+{at:#x}");
        }
    }
}
