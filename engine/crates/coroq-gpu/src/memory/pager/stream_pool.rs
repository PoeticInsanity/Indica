// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Acquire, Ordering::Release};

use super::{CATEGORIES, Title};

pub const MIP_JOB_FREE_PAGES_MAX: i32 = 0x7FFF;

const STREAM_POOL_12G_DEFAULT: u64 = 12 << 30;
const STREAM_POOL_UNLOCK_MAX: u64 = 16 << 30;
const STREAM_POOL_MIN_VRAM: u64 = 14 << 30;
const STREAM_POOL_16G_CAP: u64 = 8 << 30;
const LARGE_CARD_VRAM: u64 = 19_968 << 20;
const STREAM_POOL_12G_MIN_RAM: u64 = 24 << 30;

static MIP_JOB_CLAMP_INSTALLED: AtomicBool = AtomicBool::new(false);
static STREAM_POOL_UNLOCK_APPLIED: AtomicBool = AtomicBool::new(false);

fn parse_switch(raw: Option<&str>) -> bool {
    raw.map(str::trim)
        .is_none_or(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}

pub fn stream_pool_12g_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_switch(std::env::var("COROQ_STREAM_POOL_12G").ok().as_deref());
        tracing::info!(
            "streamed memory: {} (COROQ_STREAM_POOL_12G{})",
            if on {
                "the title's streaming pool is raised to up to 12 GiB on cards of 14 GiB or more with 24 GiB of \
                 system memory or more, with the title's free pages clamped to 0x7FFF; never on the Series S profile"
            } else {
                "the title's streaming pool stays the console's"
            },
            if on { ": on unless 0" } else { "=0" }
        );
        on
    })
}

pub fn stream_pool_unlock_allowed() -> bool {
    stream_pool_12g_enabled()
        && crate::device::console::current() != crate::device::console::Console::SeriesS
}

pub fn set_mip_job_clamp_installed(installed: bool) {
    MIP_JOB_CLAMP_INSTALLED.store(installed, Release);
}

#[inline]
pub fn stream_pool_unlock_applied() -> bool {
    STREAM_POOL_UNLOCK_APPLIED.load(Acquire)
}

#[inline]
pub fn clamp_mip_job_free_bytes(free_bytes: i64) -> u64 {
    if free_bytes <= 0 {
        free_bytes as u64
    } else {
        (((free_bytes as u64) >> 16).min(MIP_JOB_FREE_PAGES_MAX as u64)) << 16
    }
}

fn stream_pool_16g_cap_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAM_POOL_16G_CAP").ok().as_deref().map(str::trim) != Some("0");
        tracing::info!(
            on,
            "streamed memory: the raised streaming pool {} under {} MB of dedicated memory \
             (COROQ_STREAM_POOL_16G_CAP{})",
            if on { "at most 8 GiB" } else { "not capped at 8 GiB" },
            LARGE_CARD_VRAM >> 20,
            if on { ": on unless 0" } else { "=0" }
        );
        on
    })
}

fn ram_allowed(total_ram: u64) -> bool {
    total_ram == 0 || total_ram >= STREAM_POOL_12G_MIN_RAM
}

fn total_physical_ram() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 { mem.ullTotalPhys } else { 0 }
}

fn resolve_unlocked_stream_budget(asked: u64, own: u64, reserved_arena: usize, physical: u64, cap_16g: bool) -> Option<u64> {
    if own == 0 || physical < STREAM_POOL_MIN_VRAM {
        return None;
    }
    let vram_cap = (physical * 3 / 5) & !0xFFFF;
    let mut target = if asked > own {
        asked.min(STREAM_POOL_UNLOCK_MAX).min((physical * 3 / 4) & !0xFFFF)
    } else {
        STREAM_POOL_12G_DEFAULT.min(vram_cap)
    };
    if cap_16g && physical < LARGE_CARD_VRAM {
        target = target.min(STREAM_POOL_16G_CAP);
    }
    if reserved_arena > 0 {
        let arena_cap = ((reserved_arena as u64) * 3 / 4) & !0xFFFF;
        target = target.min(arena_cap);
    }
    target &= !0xFFFF;
    (target > own).then_some(target)
}

pub(super) fn unlock(t: &Title, asked: u64, lowered: bool, reserved: usize) -> bool {
    if !stream_pool_12g_enabled() {
        return false;
    }
    if crate::device::console::current() == crate::device::console::Console::SeriesS {
        tracing::info!("streamed memory: the streaming pool stays the title's on the Series S profile (COROQ_STREAM_POOL_12G)");
        return false;
    }
    let physical = crate::memory::ballast::effective_size();
    if physical < STREAM_POOL_MIN_VRAM {
        return false;
    }
    let own = unsafe { (t.budget as *const u64).read_volatile() };
    if lowered || (asked != 0 && asked <= own) {
        return false;
    }
    let total_ram = total_physical_ram();
    if !ram_allowed(total_ram) {
        tracing::info!(
            total_ram_mib = total_ram >> 20,
            title_budget_mib = own >> 20,
            "streamed memory: the title's streaming pool stays under 24 GiB of system memory, against paging to disk \
             (COROQ_STREAM_POOL_12G)"
        );
        return false;
    }
    if !MIP_JOB_CLAMP_INSTALLED.load(Acquire) {
        tracing::error!(
            "streamed memory: the streaming pool is not raised: the title's free-page clamp is not placed; the \
             title's budget ({} MB) stays (COROQ_STREAM_POOL_12G)",
            own >> 20
        );
        return false;
    }
    let Some(target) = resolve_unlocked_stream_budget(asked, own, reserved, physical, stream_pool_16g_cap_enabled()) else {
        tracing::info!(
            own_mb = own >> 20,
            reserved_mb = reserved >> 20,
            physical_mb = physical >> 20,
            "streamed memory: the raised streaming pool would not exceed the title's budget, which stays \
             (COROQ_STREAM_POOL_12G)"
        );
        return false;
    };
    STREAM_POOL_UNLOCK_APPLIED.store(true, Release);
    let mut categories = [[0u64; 2]; CATEGORIES];
    for (i, c) in categories.iter_mut().enumerate() {
        let at = (t.categories + i * 8) as *mut u64;
        unsafe {
            c[0] = at.read_volatile();
            c[1] = ((u128::from(c[0]) * u128::from(target) / u128::from(own)) as u64) & !0xFFFF;
            at.write_volatile(c[1]);
        }
    }
    unsafe { (t.budget as *mut u64).write_volatile(target) };
    let mb = |i: usize| categories.iter().map(|c| format!("{:.1}", c[i] as f64 / 1048576.0)).collect::<Vec<_>>().join(", ");
    tracing::info!(
        "streamed memory: the title's streaming pool raised from {} MB to {} MB, its category budgets from [{}] MB to \
         [{}] MB, the title's free pages clamped to 0x7FFF (COROQ_STREAM_POOL_12G)",
        own >> 20,
        target >> 20,
        mb(0),
        mb(1)
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;
    const OWN: u64 = 6_240 << 20;

    #[test]
    fn the_switch_is_on_unless_set_to_something_else() {
        assert!(parse_switch(None));
        for on in ["1", "true", "ON", " yes "] {
            assert!(parse_switch(Some(on)), "{on}");
        }
        for off in ["0", "off", "no", ""] {
            assert!(!parse_switch(Some(off)), "{off}");
        }
    }

    #[test]
    fn the_raise_needs_at_least_24_gib_of_system_memory() {
        assert!(!ram_allowed(16 * GIB));
        assert!(!ram_allowed(24 * GIB - 1));
        assert!(ram_allowed(24 * GIB));
        assert!(ram_allowed(32 * GIB));
        assert!(ram_allowed(0));
    }

    #[test]
    fn free_bytes_are_clamped_to_0x7fff_pages() {
        assert_eq!(clamp_mip_job_free_bytes(0), 0);
        assert_eq!(clamp_mip_job_free_bytes(-65_536), (-65_536i64) as u64);
        assert_eq!(clamp_mip_job_free_bytes(1 << 30), 1 << 30);
        assert_eq!(clamp_mip_job_free_bytes((0x7FFF << 16) + 0xFFFF), 0x7FFF << 16);
        assert_eq!(clamp_mip_job_free_bytes(4 << 30), 0x7FFF << 16);
        assert!((clamp_mip_job_free_bytes(i64::MAX) >> 16) as i64 <= i64::from(MIP_JOB_FREE_PAGES_MAX));
        assert!(((clamp_mip_job_free_bytes(i64::MAX) >> 16) as i32).wrapping_shl(16) > 0);
    }

    #[test]
    fn the_raised_pool_follows_the_card_and_the_arena() {
        let arena = 16 * GIB as usize;
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, arena, 12 * GIB, true), None);
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, arena, 16 * GIB, true), Some(8 * GIB));
        assert_eq!(
            resolve_unlocked_stream_budget(0, OWN, arena, 16 * GIB, false),
            Some((16 * GIB * 3 / 5) & !0xFFFF)
        );
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, arena, 24 * GIB, true), Some(12 * GIB));
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, arena, 32 * GIB, true), Some(12 * GIB));
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, 8 * GIB as usize, 24 * GIB, true), None);
        assert_eq!(resolve_unlocked_stream_budget(0, OWN, 12 * GIB as usize, 24 * GIB, true), Some(9 * GIB));
        assert_eq!(resolve_unlocked_stream_budget(0, 0, arena, 24 * GIB, true), None);
    }

    #[test]
    fn a_larger_budget_asked_at_launch_is_bounded_by_the_card() {
        let arena = 32 * GIB as usize;
        assert_eq!(resolve_unlocked_stream_budget(10 * GIB, OWN, arena, 24 * GIB, true), Some(10 * GIB));
        assert_eq!(resolve_unlocked_stream_budget(20 * GIB, OWN, arena, 32 * GIB, true), Some(16 * GIB));
        assert_eq!(resolve_unlocked_stream_budget(20 * GIB, OWN, arena, 16 * GIB, true), Some(8 * GIB));
    }
}
