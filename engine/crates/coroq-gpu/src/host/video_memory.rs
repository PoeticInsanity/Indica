// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(crate) fn available_physical_ram() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) } != 0;
    ok.then_some(m.ullAvailPhys)
}

pub(crate) fn ram_idle_ms(avail_phys: Option<u64>) -> u64 {
    const SHARED_PRESSED_MS: u64 = 5_000;
    let ms = ram_idle_ms_for(avail_phys, memory_saver());
    if crate::memory::card_budget::shared_pressed() { ms.min(SHARED_PRESSED_MS) } else { ms }
}

const SAVER_RAM_MOST: u64 = 24 << 30;

fn memory_saver() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("COROQ_MEMORY_SAVER").ok();
        let total = total_physical_ram();
        let on = saver_for(asked.as_deref(), total);
        tracing::info!(
            on,
            total_mb = total >> 20,
            "memory saver: idle host copies of graphics memory {} (COROQ_MEMORY_SAVER: auto, on with 24 GB of RAM or \
             less; 1 on; 0 off)",
            if on { "go after 5 s, 3 s under 4 GB of free RAM" } else { "go after 10 s, 5 s under 4 GB of free RAM" }
        );
        on
    })
}

fn saver_for(asked: Option<&str>, total: u64) -> bool {
    match asked.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("0" | "off" | "false" | "no") => false,
        _ => total != 0 && total <= SAVER_RAM_MOST,
    }
}

fn total_physical_ram() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { m.ullTotalPhys } else { 0 }
}

fn ram_idle_ms_for(avail_phys: Option<u64>, saver: bool) -> u64 {
    const GIB: u64 = 1024 * 1024 * 1024;
    let (normal_ms, moderate_ms) = if saver { (5_000, 3_000) } else { (10_000, 5_000) };
    const HIGH_MS: u64 = 2_000;
    let Some(avail) = avail_phys else {
        return normal_ms;
    };
    if avail < 2 * GIB {
        HIGH_MS
    } else if avail < 4 * GIB {
        moderate_ms
    } else {
        normal_ms
    }
}

#[cfg(test)]
#[test]
fn the_memory_saver_shortens_idle_copies_on_small_pcs_only() {
    const GIB: u64 = 1 << 30;
    assert!(saver_for(None, 16 * GIB) && saver_for(Some("auto"), 24 * GIB));
    assert!(!saver_for(None, 32 * GIB) && !saver_for(None, 0));
    assert!(saver_for(Some("1"), 64 * GIB) && !saver_for(Some(" off "), 16 * GIB));
    assert_eq!(ram_idle_ms_for(Some(8 * GIB), true), 5_000);
    assert_eq!(ram_idle_ms_for(Some(3 * GIB), true), 3_000);
    assert_eq!(ram_idle_ms_for(Some(GIB), true), 2_000);
    assert_eq!(ram_idle_ms_for(Some(8 * GIB), false), 10_000);
    assert_eq!(ram_idle_ms_for(None, false), 10_000);
}

#[cfg(feature = "diagnostics")]
pub(crate) fn private_bytes() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    c.PagefileUsage as u64
}

pub(crate) fn private_resident() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        _page_faults: u32,
        _before: [usize; 6],
        pagefile: usize,
        _between: [usize; 2],
        private_working_set: usize,
        _shared_commit: u64,
    }
    let mut c = Counters { cb: size_of::<Counters>() as u32, ..Default::default() };
    let filled = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) } != 0;
    if filled && c.private_working_set != 0 {
        return c.private_working_set as u64;
    }
    c = Counters { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) };
    c.pagefile as u64
}

struct KnownBudget(std::sync::atomic::AtomicU64);

static CARD_BUDGET: KnownBudget = KnownBudget(std::sync::atomic::AtomicU64::new(0));

pub(crate) fn card_budget_answered() -> bool {
    CARD_BUDGET.0.load(Ordering::Relaxed) != 0
}

impl KnownBudget {
    fn of(&self, answered: u64, card: impl FnOnce() -> u64) -> u64 {
        if answered != 0 {
            self.0.store(answered, Ordering::Relaxed);
            return answered;
        }
        match self.0.load(Ordering::Relaxed) {
            0 => card(),
            last => last,
        }
    }
}

#[cfg(test)]
#[test]
fn a_budget_answered_as_zero_is_not_known_rather_than_a_full_card() {
    const GIB: u64 = 1 << 30;
    let known = KnownBudget(std::sync::atomic::AtomicU64::new(0));
    let size = || panic!("the card's size asked for with an answer known");
    assert_eq!(known.of(0, || 16 * GIB), 16 * GIB);
    assert_eq!(known.of(0, || 0), 0);
    for answer in [15 * GIB, 9 * GIB] {
        assert_eq!(known.of(answer, size), answer);
        assert_eq!([known.of(0, size), known.of(0, size)], [answer; 2]);
    }
}

fn shared_counts(own: u64, shared: u64) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_CARD_SHARED_MEMORY").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            own_mb = own >> 20,
            shared_mb = shared >> 20,
            "card memory: an integrated chip's size {} (COROQ_CARD_SHARED_MEMORY)",
            if on { "counts the PC's memory it shares" } else { "is its own part alone" }
        );
        on
    })
}

pub(crate) fn whole_memory() -> u64 {
    let Some([own, shared]) = made().map(Host::own_and_shared) else { return 0 };
    if shared == 0 || !shared_counts(own, shared) { own } else { own + shared }
}

impl Host {
    fn card_budget(&self, answered: u64) -> u64 {
        let budget = CARD_BUDGET.of(answered, || self.card_size());
        if answered == 0 {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    budget_mb = budget >> 20,
                    "card memory: the system answers a budget of 0 for the card, taken for not known rather than for a \
                     full card: its last answer, or the card's size when there was none, stands in for it (said once)"
                );
            });
        }
        budget
    }

    fn own_and_shared(&self) -> [u64; 2] {
        let Some(desc) = self.adapter.as_ref().and_then(|a| unsafe { a.GetDesc1() }.ok()) else { return [0; 2] };
        let shared = if self.uma() == Some(true) { desc.SharedSystemMemory as u64 } else { 0 };
        [desc.DedicatedVideoMemory as u64, shared]
    }

    fn card_size(&self) -> u64 {
        self.own_and_shared().iter().sum()
    }

    pub(crate) fn video_memory(&self) -> Option<[u64; 4]> {
        let adapter = self.adapter.as_ref()?;
        let mut own = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        let mut shared = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe {
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut own)
                .ok()?;
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut shared)
                .ok()?;
        }
        static LAST: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];
        let now = [own.Budget, own.CurrentUsage, shared.CurrentUsage];
        let last = [0, 1, 2].map(|i| LAST[i].swap(now[i], Ordering::Relaxed));
        if last[0] != 0 && last[0].abs_diff(own.Budget) >= (256u64 << 20) {
            tracing::debug!(
                target: "coroq_gpu::host",
                "card memory: the system changed its budget from {} MB to {} MB (frame {}); at the last look {} MB of \
                 the card's and {} MB of the PC's shared memory were in use",
                last[0] >> 20,
                own.Budget >> 20,
                crate::submission::frame::current(),
                last[1] >> 20,
                last[2] >> 20
            );
            self.log_video_memory("right after that change");
        }
        Some([self.card_budget(own.Budget), own.CurrentUsage, shared.Budget, shared.CurrentUsage])
    }

    pub(crate) fn budget_event(&self) -> Option<usize> {
        static EVENT: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        *EVENT.get_or_init(|| {
            let adapter = self.adapter.as_ref()?;
            let registered = unsafe {
                CreateEventW(None, false, false, None).and_then(|event| {
                    adapter.RegisterVideoMemoryBudgetChangeNotificationEvent(event).map(|_cookie| event)
                })
            };
            match registered {
                Ok(event) => {
                    tracing::info!("card memory: the system's changes of the budget are followed as they come (its event)");
                    Some(event.0 as usize)
                }
                Err(e) => {
                    tracing::info!(
                        error = %e,
                        "card memory: no event for the system's changes of the budget; looked at once a second"
                    );
                    None
                }
            }
        })
    }

    pub(crate) fn video_memory_groups(&self) -> Option<[[u64; 4]; 2]> {
        let adapter = self.adapter.as_ref()?;
        let mut own = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        let mut shared = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        unsafe {
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut own)
                .ok()?;
            adapter
                .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut shared)
                .ok()?;
        }
        own.Budget = self.card_budget(own.Budget);
        let all = |m: &DXGI_QUERY_VIDEO_MEMORY_INFO| {
            [m.Budget, m.CurrentUsage, m.AvailableForReservation, m.CurrentReservation]
        };
        Some([all(&own), all(&shared)])
    }

    pub(crate) fn reserve_video_memory(&self, bytes: u64) -> windows::core::Result<()> {
        let Some(adapter) = self.adapter.as_ref() else {
            return Err(windows::Win32::Foundation::E_NOINTERFACE.into());
        };
        unsafe { adapter.SetVideoMemoryReservation(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, bytes) }
    }

    pub(crate) fn uma(&self) -> Option<bool> {
        let mut architecture = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
        unsafe {
            self.device.CheckFeatureSupport(
                D3D12_FEATURE_ARCHITECTURE1,
                (&raw mut architecture).cast(),
                size_of::<D3D12_FEATURE_DATA_ARCHITECTURE1>() as u32,
            )
        }
        .ok()?;
        Some(architecture.UMA.as_bool())
    }

    pub(crate) fn log_video_memory(&self, when: &str) {
        let Some([own, shared]) = self.video_memory_groups() else {
            return;
        };
        tracing::debug!(
            target: "coroq_gpu::host",
            "video memory as the system counts it, {}: the card's own: budget {} MB, in use {} MB, {} MB could still be \
             reserved, {} MB reserved; the PC's shared with the card: budget {} MB, in use {} MB, {} MB could still be \
             reserved, {} MB reserved",
            when,
            own[0] >> 20,
            own[1] >> 20,
            own[2] >> 20,
            own[3] >> 20,
            shared[0] >> 20,
            shared[1] >> 20,
            shared[2] >> 20,
            shared[3] >> 20
        );
    }
}
