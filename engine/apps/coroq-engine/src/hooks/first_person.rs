// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_loader::callhook::{self, Regs};
use std::sync::atomic::{AtomicUsize, Ordering};

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const SELECT: usize = 0x0083_17a0;
const SELECT_ENTRY: &[u8] = &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53];
const VIEW_STATE: usize = 0x0507_3c20;
const VIEW_MODE: usize = 0x98;

const PUBLISH_CALL: usize = 0x00c6_cb20;
const PUBLISH: usize = 0x00f5_1cb0;
const STACK_FRAME: usize = 0x1d0;
const FOV: usize = 0x50;
const VIEW_VTABLE: usize = 0x065b_7d70;
const GAMEPLAY_VTABLE: usize = 0x065b_6020;
const GAMEPLAY: usize = 0x099f_ece8;
const DIRECTOR: usize = 0x098c_14e8;
const DIRECTORS: usize = 0x098c_14f4;
const CAMERA: usize = 0x098c_1580;
const CAMERA_CLASS: usize = 0x098c_1590;
const CAMERAS: usize = 0x098c_15b4;

static BASE: AtomicUsize = AtomicUsize::new(0);
static SELECT_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static VIEW_STATE_AT: AtomicUsize = AtomicUsize::new(0);

extern "C" fn selecting() {
    let state = unsafe { std::mem::transmute::<usize, extern "C" fn() -> usize>(VIEW_STATE_AT.load(Ordering::Acquire)) }();
    if state != 0 {
        unsafe { coroq_hle::first_person::selecting((state + VIEW_MODE) as *mut u32) };
    }
}

#[unsafe(naked)]
extern "C" fn select() {
    core::arch::naked_asm!(
        "pushfq",
        "push rax",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "sub rsp, 0x88",
        "movups [rsp + 0x20], xmm0",
        "movups [rsp + 0x30], xmm1",
        "movups [rsp + 0x40], xmm2",
        "movups [rsp + 0x50], xmm3",
        "movups [rsp + 0x60], xmm4",
        "movups [rsp + 0x70], xmm5",
        "call {selecting}",
        "movups xmm0, [rsp + 0x20]",
        "movups xmm1, [rsp + 0x30]",
        "movups xmm2, [rsp + 0x40]",
        "movups xmm3, [rsp + 0x50]",
        "movups xmm4, [rsp + 0x60]",
        "movups xmm5, [rsp + 0x70]",
        "add rsp, 0x88",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "popfq",
        "jmp qword ptr [rip + {original}]",
        selecting = sym selecting,
        original = sym SELECT_ORIGINAL,
    )
}

fn adjusted(native: f32, horizontal: f32) -> Option<f32> {
    if !(70.0..=120.0).contains(&horizontal) || !(1.0..=130.0).contains(&native) {
        return None;
    }
    let half_tan = |degrees: f32| (f64::from(degrees).to_radians() * 0.5).tan();
    let scale = half_tan(horizontal) * (9.0 / 16.0) / half_tan(54.0);
    let vertical = (2.0 * (half_tan(native) * scale).atan()).to_degrees() as f32;
    (1.0..=130.0).contains(&vertical).then_some(vertical)
}

#[derive(Clone, Copy)]
struct Selection {
    gameplay: usize,
    director: usize,
    directors: u32,
    camera: usize,
    cameras: u32,
    class: u32,
}

impl Selection {
    fn gameplay_only(self) -> bool {
        self.directors == 1
            && self.gameplay != 0
            && self.director == self.gameplay
            && self.cameras == 1
            && self.camera != 0
            && matches!(self.class, 0x1f13_c983 | 0xa2e9_2989)
    }

    unsafe fn lens(self, base: usize, view: usize) -> Option<f32> {
        let director = self.director;
        unsafe {
            if (director as *const usize).read() != base + GAMEPLAY_VTABLE
                || ((director + 0x258) as *const u32).read() != 1
                || ((director + 0x25e) as *const u8).read() != 0
                || ((director + 0x238) as *const usize).read() != self.camera
                || ((director + 0x910) as *const usize).read() != self.camera
            {
                return None;
            }
        }
        unsafe {
            if view == 0 || (view as *const usize).read() != base + VIEW_VTABLE || ((view + VIEW_MODE) as *const u32).read() != 2 {
                return None;
            }
            Some(((director + 0x180 + FOV) as *const f32).read())
        }
    }
}

unsafe fn gameplay_lens(base: usize) -> Option<f32> {
    let selected = unsafe {
        Selection {
            gameplay: ((base + GAMEPLAY) as *const usize).read(),
            director: ((base + DIRECTOR) as *const usize).read(),
            directors: ((base + DIRECTORS) as *const u32).read(),
            camera: ((base + CAMERA) as *const usize).read(),
            cameras: ((base + CAMERAS) as *const u32).read(),
            class: ((base + CAMERA_CLASS) as *const u32).read(),
        }
    };
    if !selected.gameplay_only() {
        return None;
    }
    let view_state = unsafe { std::mem::transmute::<usize, extern "C" fn() -> usize>(base + VIEW_STATE) };
    unsafe { selected.lens(base, view_state()) }
}

fn apply(lens: &mut f32, native: f32, horizontal: f32) {
    if lens.to_bits() == native.to_bits()
        && let Some(value) = adjusted(native, horizontal)
    {
        *lens = value;
    }
}

unsafe extern "C" fn before_publish(regs: *mut Regs) {
    let Some(horizontal) = coroq_hle::first_person::fov() else { return };
    if !coroq_hle::first_person::on() {
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    let regs = unsafe { &*regs };
    let caller_sp = std::ptr::addr_of!(regs.ret) as usize + size_of::<u64>();
    if base == 0 || regs.ret as usize != base + PUBLISH_CALL + 5 || regs.rcx as usize != caller_sp + STACK_FRAME {
        return;
    }
    if let Some(native) = unsafe { gameplay_lens(base) } {
        let lens = unsafe { &mut *((regs.rcx as usize + FOV) as *mut f32) };
        apply(lens, native, horizontal);
    }
}

unsafe fn install_fov(base: usize) {
    const CHECKS: &[(usize, &[u8])] = &[
        (PUBLISH_CALL - 8, &[0x48, 0x8d, 0x8c, 0x24, 0xd0, 1, 0, 0]),
        (0x00f5_202a, &[0xe8, 0x81, 0xd8, 0x45, 0x04]),
        (0x053a_fac5, &[0xc5, 0xfa, 0x11, 0x41, 0x50]),
        (VIEW_STATE, &[0x48, 0x83, 0xec, 0x28, 0xe8, 0xa7, 0, 0, 0]),
    ];
    for &(rva, expected) in CHECKS {
        if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) } != expected {
            tracing::warn!("first-person view: unexpected code at title+{rva:#x}; its field of view stays the game's");
            return;
        }
    }
    match unsafe { callhook::redirect_call(base + PUBLISH_CALL, base + PUBLISH, before_publish) } {
        Ok(()) => {
            BASE.store(base, Ordering::Release);
            tracing::debug!("first-person view: its field of view at the camera handoff, title+{PUBLISH_CALL:#x}");
        }
        Err(e) => tracing::warn!("first-person view: its field of view stays the game's: {e}"),
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) -> bool {
    if base == 0 || !blake3_hex.eq_ignore_ascii_case(BUILD) {
        tracing::info!("first-person view: no hook for this build; the option does nothing");
        return false;
    }
    VIEW_STATE_AT.store(base + VIEW_STATE, Ordering::Release);
    match unsafe { coroq_loader::detour(base + SELECT, SELECT_ENTRY, &[], select as *const () as usize, &SELECT_ORIGINAL) } {
        Ok(()) => {
            tracing::debug!("first-person view: the camera selector at title+{SELECT:#x}");
            unsafe { install_fov(base) };
            true
        }
        Err(e) => {
            tracing::warn!("first-person view: the camera selector at title+{SELECT:#x} not hooked: {e}; the option does nothing");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: Selection = Selection { gameplay: 1, director: 1, directors: 1, camera: 2, cameras: 1, class: 0x1f13_c983 };

    #[test]
    fn only_the_single_gameplay_camera_qualifies() {
        assert!(GAME.gameplay_only());
        assert!(Selection { class: 0xa2e9_2989, ..GAME }.gameplay_only());
        for other in [
            Selection { director: 3, ..GAME },
            Selection { gameplay: 0, director: 0, ..GAME },
            Selection { directors: 2, ..GAME },
            Selection { camera: 0, ..GAME },
            Selection { cameras: 2, ..GAME },
            Selection { class: 0, ..GAME },
        ] {
            assert!(!other.gameplay_only());
        }
    }

    #[test]
    fn requires_a_current_first_person_view_and_matching_child() {
        let mut director = [0usize; 0x918 / 8];
        let mut view = [0usize; 0x100 / 8];
        director[0] = GAMEPLAY_VTABLE;
        director[0x258 / 8] = 1;
        director[0x238 / 8] = GAME.camera;
        director[0x910 / 8] = GAME.camera;
        director[(0x180 + FOV) / 8] = 54.0f32.to_bits() as usize;
        view[0] = VIEW_VTABLE;
        let read = |director: &[usize], view: &[usize]| {
            let address = director.as_ptr() as usize;
            let selected = Selection { director: address, gameplay: address, ..GAME };
            unsafe { selected.lens(0, view.as_ptr() as usize) }
        };
        for mode in [0, 1, 3] {
            view[VIEW_MODE / 8] = mode;
            assert_eq!(read(&director, &view), None);
        }
        view[VIEW_MODE / 8] = 2;
        assert_eq!(read(&director, &view), Some(54.0));
        for offset in [0, 0x238, 0x258, 0x910] {
            let mut other = director;
            other[offset / 8] = 0;
            assert_eq!(read(&other, &view), None);
        }
        view[0] = 0;
        assert_eq!(read(&director, &view), None);
    }

    #[test]
    fn the_horizontal_angle_and_the_zoom_ratio_are_kept() {
        for degrees in 70..=120 {
            let requested = degrees as f32;
            let normal = adjusted(54.0, requested).unwrap();
            let zoom = adjusted(27.0, requested).unwrap();
            let tangent = |v: f32| (v.to_radians() * 0.5).tan();
            let horizontal = (2.0 * (tangent(normal) * (16.0 / 9.0)).atan()).to_degrees();
            assert!((horizontal - requested).abs() < 0.0001);
            assert!((tangent(zoom) / tangent(normal) - tangent(27.0) / tangent(54.0)).abs() < 0.00001);
        }
    }

    #[test]
    fn a_frame_is_scaled_once_and_an_override_left_alone() {
        let mut frame = 54.0;
        let expected = adjusted(54.0, 110.0).unwrap();
        for _ in 0..100 {
            apply(&mut frame, 54.0, 110.0);
            assert_eq!(frame, expected);
        }
        let mut other = 24.0;
        apply(&mut other, 54.0, 110.0);
        assert_eq!(other, 24.0);
    }

    #[test]
    fn invalid_angles_are_untouched() {
        for native in [0.0, -1.0, 131.0, f32::NAN, f32::INFINITY] {
            assert_eq!(adjusted(native, 90.0), None);
        }
        for target in [0.0, 69.0, 121.0, f32::NAN, f32::INFINITY] {
            assert_eq!(adjusted(54.0, target), None);
        }
        assert_eq!(adjusted(130.0, 120.0), None);
    }
}
