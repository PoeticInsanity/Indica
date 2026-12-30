// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use coroq_hle::diag::turns::Turns;

#[cfg(test)]
mod tests;

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_FOLLOWERS_AHEAD";
const AT_ONCE: usize = 12;

const ENDS: usize = 0x4E5_3C30;
const ENDS_CALLS: [(usize, [u8; 5]); 2] =
    [(0x6_3F23, [0xE8, 0x08, 0xFD, 0xDE, 0x04]), (0x6_AF98, [0xE8, 0x93, 0x8C, 0xDE, 0x04])];

mod task {
    pub(super) const OWNER: usize = 0x80;
    pub(super) const FOLLOWERS: usize = 0x90;
    pub(super) const COUNT: usize = 0x98;
    pub(super) const LEFT: usize = 0xCB;
}

type At = *mut u8;
type Ends = unsafe extern "win64" fn(At, At, u32);

static BASE: AtomicUsize = AtomicUsize::new(0);
static TURNS: Turns = Turns::of(SWITCH);
static ENDED: AtomicU64 = AtomicU64::new(0);

unsafe fn followers<'a>(ended: At) -> &'a [At] {
    unsafe {
        match ended.add(task::COUNT).cast::<u16>().read() {
            0 => &[],
            count => {
                std::slice::from_raw_parts(ended.add(task::FOLLOWERS).cast::<*const At>().read(), usize::from(count))
            }
        }
    }
}

fn fetch(follower: At) {
    #[cfg(test)]
    tests::asked_for(follower);
    use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
    let (left, owner) = (follower.wrapping_add(task::LEFT), follower.wrapping_add(task::OWNER));
    unsafe {
        std::arch::asm!("prefetchw [{}]", in(reg) left, options(nostack, preserves_flags, readonly));
        _mm_prefetch::<_MM_HINT_T0>(owner.cast());
    }
}

unsafe extern "win64" fn ends(ended: At, state: At, with_its_own: u32) {
    if TURNS.on() {
        unsafe { followers(ended) }.iter().take(AT_ONCE).for_each(|&follower| fetch(follower));
        tell(ENDED.fetch_add(1, Relaxed) + 1);
    }
    let title: Ends = unsafe { std::mem::transmute(BASE.load(Acquire) + ENDS) };
    unsafe { title(ended, state, with_its_own) }
}

fn tell(ended: u64) {
    if ended.is_power_of_two() && ended.trailing_zeros() % 4 == 0 {
        tracing::info!("update: {ended} ended tasks had those that follow them fetched ahead ({SWITCH})");
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &ENDS_CALLS.each_ref().map(|(rva, bytes)| (*rva, &bytes[..])))?;
        BASE.store(base, Release);
        for (rva, bytes) in ENDS_CALLS {
            super::fence_wait::title_code_patched(rva, bytes.len());
            coroq_loader::call_site(base + rva, &bytes, ends as *const () as usize).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str =
        "the tasks that follow one that ends are read once its thread holds the lock, as the title has it";
    if !asked(std::env::var(SWITCH).ok().as_deref()) || !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("update: {AS_BEFORE} ({SWITCH}=1: fetched before)");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!("update: the tasks that follow one that ends are fetched before the lock ({SWITCH})"),
        Err(e) => tracing::warn!("update: nothing fetched ahead: {e}; {AS_BEFORE}"),
    }
}
