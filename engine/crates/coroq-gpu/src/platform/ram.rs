// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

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

static HELD_TO_ITS_RAM: AtomicBool = AtomicBool::new(false);

fn held_by_the_game() -> u64 {
    if HELD_TO_ITS_RAM.load(Relaxed) { in_ram_and_faults().0 } else { crate::memory::commit::private_and_peak()[0] }
}

pub(crate) fn seen_free(real: u64) -> u64 {
    match emulated() {
        Some(pc) => pc.free_mb(real >> 20, held_by_the_game() >> 20) << 20,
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
    if strict(std::env::var("COROQ_RAM_EMULATE_STRICT").ok().as_deref()) {
        let most = pc.total_mb.saturating_sub(pc.others_mb);
        tracing::warn!(
            held = held_to(most as usize * (1 << 20)),
            "memory simulation: SIMULATED, the game keeps {most} MB in RAM at most (COROQ_RAM_EMULATE_STRICT=1); what is \
             over leaves it, and comes back by a page fault from this PC's RAM where a PC of that size reads its disk; \
             what it has in RAM counts against the memory seen free, not all it has committed"
        );
    }
}

fn strict(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

fn held_to(most: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MAX_ENABLE,
        SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let (mut min, mut max, mut how) = (0, 0, 0);
    let held = unsafe {
        let this = GetCurrentProcess();
        GetProcessWorkingSetSizeEx(this, &mut min, &mut max, &mut how) != 0 && {
            let how = how & !QUOTA_LIMITS_HARDWS_MAX_DISABLE | QUOTA_LIMITS_HARDWS_MAX_ENABLE;
            SetProcessWorkingSetSizeEx(this, min.min(most / 2), most, how) != 0
        }
    };
    HELD_TO_ITS_RAM.store(held, Relaxed);
    held
}

pub(crate) fn in_ram_and_faults() -> (u64, u32) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (c.WorkingSetSize as u64, c.PageFaultCount)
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
    fn a_game_held_to_its_ram_keeps_no_more_of_it_and_loses_nothing() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const NAME: &str = "a_game_held_to_its_ram_keeps_no_more_of_it_and_loses_nothing";
        const MOST: usize = 96 << 20;
        const PAGE: usize = 4096;
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, false);
        }
        assert!(strict(Some(" 1 ")) && !strict(Some("0")) && !strict(None));
        let mut held = vec![0u8; 4 * MOST];
        assert!(held_by_the_game() >= 4 * MOST as u64, "all it has committed counts");
        assert!(held_to(MOST));
        assert!(held_by_the_game() <= (MOST + (4 << 20)) as u64, "what it has in RAM counts alone");
        for (n, page) in held.chunks_mut(PAGE).enumerate() {
            page.fill(n as u8);
        }
        let (in_ram, faults) = in_ram_and_faults();
        assert!(in_ram <= (MOST + (4 << 20)) as u64, "{in_ram} bytes in RAM");
        assert!(held.chunks(PAGE).enumerate().all(|(n, page)| page.iter().all(|&b| b == n as u8)));
        let more = in_ram_and_faults().1.wrapping_sub(faults) as usize;
        assert!(more >= MOST / PAGE, "{more} pages came back");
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
