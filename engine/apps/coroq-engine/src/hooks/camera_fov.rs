// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_loader::callhook::{self, Regs};

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const VIEWPORT_CALL_SITE: usize = 0x04a2_4896;
const VIEWPORT_FROM_FRAME: usize = 0x0087_4e80;
const FRAME_FOV: usize = 0x50;

const GAMEPLAY_DIRECTOR: usize = 0x099f_ece8;
const CINEMATIC_DIRECTOR: usize = 0x098c_1470;
const CINEMATIC_ALT_DIRECTOR: usize = 0x098c_1478;
const DOMINANT_DIRECTOR: usize = 0x098c_14e8;
const DIRECTOR_RENDER_STATE: u64 = 0x258;
const DIRECTOR_PAUSED: u64 = 0x25e;

static BASE: AtomicUsize = AtomicUsize::new(0);

fn pointer_ok(p: u64) -> bool {
    p >= 0x1_0000 && p >> 47 == 0 && p & 7 == 0
}

unsafe fn director_rendering(dir: u64, dominant: u64) -> bool {
    if !pointer_ok(dir) {
        return false;
    }
    if dir == dominant {
        return true;
    }
    unsafe {
        let state = ((dir + DIRECTOR_RENDER_STATE) as *const u32).read_unaligned();
        let paused = ((dir + DIRECTOR_PAUSED) as *const u8).read();
        paused == 0 && state < 3
    }
}

unsafe fn cinematic(base: usize) -> bool {
    unsafe {
        let read = |rva: usize| ((base + rva) as *const u64).read_unaligned();
        let dominant = read(DOMINANT_DIRECTOR);
        let gameplay = read(GAMEPLAY_DIRECTOR);
        director_rendering(read(CINEMATIC_DIRECTOR), dominant)
            || director_rendering(read(CINEMATIC_ALT_DIRECTOR), dominant)
            || (pointer_ok(dominant) && pointer_ok(gameplay) && dominant != gameplay)
    }
}

unsafe extern "C" fn making_viewport(regs: *mut Regs) {
    let frame = unsafe { (*regs).rdx } as usize;
    let base = BASE.load(Ordering::Acquire);
    if frame == 0 || base == 0 {
        return;
    }
    let at = (frame + FRAME_FOV) as *mut f32;
    let fov = unsafe { at.read_unaligned() };
    let made = std::panic::catch_unwind(|| coroq_hle::camera_fov::adjusted(fov, unsafe { cinematic(base) }));
    if let Ok(made) = made
        && made != fov
    {
        unsafe { at.write_unaligned(made) };
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) -> bool {
    if base == 0 || !blake3_hex.eq_ignore_ascii_case(BUILD) {
        tracing::info!("camera field of view: no viewport hook for this build; the option does nothing");
        return false;
    }
    BASE.store(base, Ordering::Release);
    match unsafe { callhook::redirect_call(base + VIEWPORT_CALL_SITE, base + VIEWPORT_FROM_FRAME, making_viewport) } {
        Ok(()) => {
            tracing::debug!("camera field of view: the main viewport at title+{VIEWPORT_CALL_SITE:#x}");
            true
        }
        Err(e) => {
            BASE.store(0, Ordering::Release);
            tracing::warn!("camera field of view: the option does nothing: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_director_renders_when_it_is_the_dominant_one_or_shows_unpaused() {
        let mut arena = vec![0u64; 0x60];
        let dir = arena.as_mut_ptr() as u64;
        unsafe {
            assert!(director_rendering(dir, dir));
            ((dir + DIRECTOR_RENDER_STATE) as *mut u32).write_unaligned(1);
            assert!(director_rendering(dir, 0x1000_0000));
            (dir as *mut u8).add(DIRECTOR_PAUSED as usize).write(1);
            assert!(!director_rendering(dir, 0x1000_0000));
            assert!(!director_rendering(0, 0));
        }
    }
}
