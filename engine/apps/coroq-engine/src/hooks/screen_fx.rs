// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_hle::screen_fx::{self, Fx};
use coroq_loader::callhook::{self, Regs};

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const BUILD_CALL_SITE: usize = 0x0162_dda4;
const BUILDER: usize = 0x0162_ddb0;
const VALUES: usize = 0x0ab4_8d40;
const NEUTRAL: [(usize, f32); 2] = [(0x28f, 0.0), (0x33c, 0.0)];

static BASE: AtomicUsize = AtomicUsize::new(0);
static RETURN_STUB: AtomicUsize = AtomicUsize::new(0);

struct UnderWay {
    back: u64,
    values: Vec<(usize, f32)>,
}

thread_local! {
    static UNDER_WAY: RefCell<UnderWay> = const { RefCell::new(UnderWay { back: 0, values: Vec::new() }) };
}

unsafe fn neutralise(values: *mut f32, off: [bool; 2], saved: &mut Vec<(usize, f32)>) {
    for (&(index, to), _) in NEUTRAL.iter().zip(off).filter(|(_, off)| *off) {
        unsafe {
            saved.push((index, values.add(index).read()));
            values.add(index).write(to);
        }
    }
}

unsafe fn put_back(values: *mut f32, saved: &mut Vec<(usize, f32)>) {
    while let Some((index, was)) = saved.pop() {
        unsafe { values.add(index).write(was) };
    }
}

unsafe extern "C" fn building(regs: *mut Regs) {
    let off = Fx::ALL.map(screen_fx::is_off);
    let stub = RETURN_STUB.load(Ordering::Acquire);
    if off == [false; 2] || stub == 0 {
        return;
    }
    let values = (BASE.load(Ordering::Acquire) + VALUES) as *mut f32;
    UNDER_WAY.with_borrow_mut(|under_way| {
        unsafe {
            neutralise(values, off, &mut under_way.values);
            under_way.back = (*regs).ret;
            (*regs).ret = stub as u64;
        }
    });
}

unsafe extern "C" fn built(_rax: u64, back_to: *mut u64) {
    UNDER_WAY.with_borrow_mut(|under_way| {
        unsafe {
            put_back((BASE.load(Ordering::Acquire) + VALUES) as *mut f32, &mut under_way.values);
            *back_to = under_way.back;
        }
    });
}

pub(crate) fn install(blake3_hex: &str, base: usize) -> bool {
    if base == 0 || !blake3_hex.eq_ignore_ascii_case(BUILD) {
        tracing::info!("screen effects: no post-processing hook for this build; film grain and lens flares stay the game's");
        return false;
    }
    let stub = match callhook::after_stub(built) {
        Ok(stub) => stub,
        Err(e) => {
            tracing::warn!("screen effects: no return stub; film grain and lens flares stay the game's: {e}");
            return false;
        }
    };
    BASE.store(base, Ordering::Release);
    RETURN_STUB.store(stub, Ordering::Release);
    match unsafe { callhook::redirect_call(base + BUILD_CALL_SITE, base + BUILDER, building) } {
        Ok(()) => {
            tracing::debug!("screen effects: the post-processing values at title+{BUILD_CALL_SITE:#x}");
            true
        }
        Err(e) => {
            RETURN_STUB.store(0, Ordering::Release);
            tracing::warn!("screen effects: film grain and lens flares stay the game's: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Vec<f32> {
        (0..0x400).map(|i| i as f32 * 0.25 + 3.0).collect()
    }

    #[test]
    fn each_effect_zeroes_its_own_variable_and_all_come_back() {
        let before = values();
        for off in [[true, false], [false, true], [true, true]] {
            let mut now = before.clone();
            let mut saved = Vec::new();
            unsafe { neutralise(now.as_mut_ptr(), off, &mut saved) };
            assert_eq!(now[0x28f] == 0.0, off[0]);
            assert_eq!(now[0x33c] == 0.0, off[1]);
            assert_eq!(before.iter().zip(&now).filter(|(a, b)| a != b).count(), off.iter().filter(|o| **o).count());
            unsafe { put_back(now.as_mut_ptr(), &mut saved) };
            assert_eq!(now, before);
        }
    }

    #[test]
    fn nothing_changes_with_every_effect_drawn() {
        let before = values();
        let mut now = before.clone();
        let mut saved = Vec::new();
        unsafe { neutralise(now.as_mut_ptr(), [false; 2], &mut saved) };
        assert!(saved.is_empty());
        assert_eq!(now, before);
    }
}
