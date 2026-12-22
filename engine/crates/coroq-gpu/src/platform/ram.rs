// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const OTHERS_MB: u64 = 3584;
const LEAST_FREE_MB: u64 = 984;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Emulated {
    pub(crate) total_mb: u64,
    pub(crate) others_mb: u64,
    pub(crate) least_free_mb: u64,
}

impl Emulated {
    fn of(total: Option<&str>, others: Option<&str>, least_free: Option<&str>) -> Option<Self> {
        let mb = |value: Option<&str>| value?.trim().parse::<u64>().ok();
        mb(total).filter(|&total_mb| total_mb > 0).map(|total_mb| Self {
            total_mb,
            others_mb: mb(others).unwrap_or(OTHERS_MB),
            least_free_mb: mb(least_free).unwrap_or(LEAST_FREE_MB),
        })
    }

    pub(crate) fn free_mb(self, real_mb: u64, held_mb: u64) -> u64 {
        let left = self.total_mb.saturating_sub(self.others_mb).saturating_sub(held_mb);
        real_mb.min(left.max(self.least_free_mb))
    }
}

pub(crate) fn emulated() -> Option<Emulated> {
    static PC: OnceLock<Option<Emulated>> = OnceLock::new();
    *PC.get_or_init(|| {
        let asked = |name: &str| std::env::var(name).ok();
        Emulated::of(
            asked("COROQ_RAM_EMULATE_MB").as_deref(),
            asked("COROQ_RAM_EMULATE_OTHERS_MB").as_deref(),
            asked("COROQ_RAM_EMULATE_FREE_MB").as_deref(),
        )
    })
}

pub(crate) fn emulated_mb() -> Option<u64> {
    emulated().map(|pc| pc.total_mb)
}

fn status() -> Option<MEMORYSTATUSEX> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m)
}

pub(crate) fn seen_total(real: u64) -> u64 {
    emulated_mb().map_or(real, |mb| mb << 20)
}

pub(crate) fn seen_free(real: u64) -> u64 {
    match emulated() {
        Some(pc) => pc.free_mb(real >> 20, crate::memory::commit::private_and_peak()[0] >> 20) << 20,
        None => real,
    }
}

pub fn total_bytes() -> Option<u64> {
    status().map(|m| seen_total(m.ullTotalPhys))
}

pub(crate) fn free_bytes() -> Option<u64> {
    status().map(|m| seen_free(m.ullAvailPhys))
}

pub(crate) fn headroom() -> Option<(u64, u64)> {
    status().map(|m| (m.ullAvailPageFile, seen_free(m.ullAvailPhys)))
}

pub fn report() {
    let Some(pc) = emulated() else { return };
    let real = status().map_or(0, |m| m.ullTotalPhys >> 20);
    tracing::warn!("{}", line(pc, real));
}

fn line(pc: Emulated, real_mb: u64) -> String {
    format!(
        "memory simulation: SIMULATED, this PC counts as one of {} MB in place of {real_mb} (COROQ_RAM_EMULATE_MB, a \
         test's switch, unset by default): {} MB of it held by other programs (COROQ_RAM_EMULATE_OTHERS_MB), and never \
         under {} MB seen free (COROQ_RAM_EMULATE_FREE_MB), as on a healthy PC of 16 GB in the world; Windows gives the \
         game this PC's memory, so nothing goes to the page file, and the commit limit stays this PC's",
        pc.total_mb, pc.others_mb, pc.least_free_mb
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALTHY: Emulated = Emulated { total_mb: 16_384, others_mb: OTHERS_MB, least_free_mb: LEAST_FREE_MB };

    #[test]
    fn an_emulated_pc_needs_a_size_and_takes_the_rest_from_its_defaults() {
        assert_eq!(Emulated::of(Some(" 16384 "), None, None), Some(HEALTHY));
        assert_eq!(
            Emulated::of(Some("8192"), Some("2048"), Some("0")),
            Some(Emulated { total_mb: 8_192, others_mb: 2_048, least_free_mb: 0 })
        );
        for none in [None, Some(""), Some("0"), Some("16 GB")] {
            assert_eq!(Emulated::of(none, Some("2048"), None), None);
        }
    }

    #[test]
    fn windows_keeps_some_memory_free_on_a_healthy_pc() {
        for (held_mb, free_mb) in [(0, 12_800), (10_713, 2_087), (12_000, 984), (22_000, 984)] {
            assert_eq!(HEALTHY.free_mb(30_000, held_mb), free_mb, "{held_mb} MB held");
        }
        assert_eq!(HEALTHY.free_mb(700, 22_000), 700);
        assert_eq!(Emulated { least_free_mb: 0, ..HEALTHY }.free_mb(30_000, 22_000), 0);
    }

    #[test]
    fn without_the_switch_the_pc_is_the_real_one() {
        if emulated().is_some() {
            return;
        }
        let real = status().expect("Windows tells its memory");
        assert_eq!(total_bytes(), Some(real.ullTotalPhys));
        let (commit, free) = headroom().expect("Windows tells its memory");
        assert!(commit > 0 && free > 0 && free <= real.ullTotalPhys);
    }
}
