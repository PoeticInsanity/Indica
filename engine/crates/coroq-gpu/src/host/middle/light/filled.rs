// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::super::carried::Tally;
use super::super::lock;
use crate::diag::turns::Turns;
use crate::memory::host_pools::Pool;

pub(super) const TALLY: u64 = 6;
const WORD: u64 = 4;
const MOST_IMAGES: u32 = 1 << 16;
const MOST_POINTS: u64 = 1 << 26;
const SWITCH: &str = "COROQ_MIDDLE_IMAGE_LIGHT_BESIDE";

pub(super) type Counts = [u32; TALLY as usize];

struct Told {
    onto: ID3D12Resource,
    at: usize,
    last: Mutex<Counts>,
}

unsafe impl Send for Told {}
unsafe impl Sync for Told {}

impl Told {
    fn new() -> Option<Told> {
        let onto = crate::host::host()?.read_back_buffer(Pool::ReadBack, TALLY * WORD)?;
        let mut at = std::ptr::null_mut();
        unsafe { onto.Map(0, None, Some(&mut at)) }.ok()?;
        let told = Told { onto, at: at as usize, last: Mutex::new([0; TALLY as usize]) };
        *lock(&told.last) = told.now();
        Some(told)
    }

    fn now(&self) -> Counts {
        unsafe { (self.at as *const Counts).read_volatile() }
    }

    fn since(&self) -> Counts {
        let now = self.now();
        let last = std::mem::replace(&mut *lock(&self.last), now);
        std::array::from_fn(|n| now[n].wrapping_sub(last[n]))
    }
}

static TOLD: OnceLock<Option<Told>> = OnceLock::new();

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = !std::env::var(SWITCH).is_ok_and(|said| matches!(said.trim(), "0" | "off" | "false"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: what comes into view from behind something nearer is lit as the same surface is beside it, \
             and no longer as what hid it ({SWITCH}: on unless 0)"
        );
        on
    });
    on && TURNS.on()
}

pub(super) fn told() -> bool {
    cfg!(test) || crate::diag::card_time::profile_on()
}

pub(super) fn tally(from: u64) -> Option<Tally> {
    let told = TOLD.get_or_init(Told::new).as_ref()?;
    Some(Tally { onto: told.onto.clone(), from: from * WORD, bytes: TALLY * WORD })
}

pub(super) fn said(counts: Counts) -> String {
    let [images, all @ ..] = counts;
    let most = u64::from(images) * MOST_POINTS;
    if images == 0 || images > MOST_IMAGES || all.iter().any(|&some| u64::from(some) > most) {
        return String::new();
    }
    let [lit, not_lit, mirror, do_not, squares] = all.map(|some| some.div_ceil(images));
    format!(
        " ({lit} points an image that come into view lit as what is beside them, {not_lit} with nothing to go by; {mirror} mirror what \
         is mirrored beside them, {do_not} nothing; {squares} squares of 64 points look beside what goes with the camera)"
    )
}

pub(super) fn taken() -> String {
    TOLD.get().and_then(Option::as_ref).map_or_else(String::new, |told| said(told.since()))
}
