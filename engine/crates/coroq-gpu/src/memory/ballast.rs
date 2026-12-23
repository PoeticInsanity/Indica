// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

const PIECE: u64 = 256 << 20;

const GONE: &str = "COROQ_CARD_BALLAST_MB";

pub fn refuse_gone() -> Result<(), String> {
    match std::env::var_os(GONE) {
        Some(_) => Err(format!("{GONE} is gone: use COROQ_CARD_EMULATE_MB (a card of that many MB, its ballast sized from the card's free memory)")),
        None => Ok(()),
    }
}

fn asked() -> u64 {
    static ASKED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::var("COROQ_CARD_EMULATE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0) << 20
    })
}

pub(crate) fn emulated() -> u64 {
    match asked() {
        0 => crate::host::card_as::room(),
        size => size,
    }
}

pub(crate) fn capped(physical: u64) -> u64 {
    match asked() {
        0 => physical,
        cap => physical.min(cap),
    }
}

pub(crate) fn effective_size() -> u64 {
    capped(crate::host::whole_memory())
}

pub(crate) fn own_size() -> u64 {
    capped(crate::host::dedicated_memory())
}

pub(crate) fn small_card() -> bool {
    static SMALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::host::made().is_some()
        && *SMALL.get_or_init(|| (1..super::card_budget::CAP_UNDER).contains(&effective_size()))
}

const FORMER: u64 = 512 << 20;
const KEPT: u64 = 768 << 20;

fn kept_of(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse::<u64>().ok()).map_or(KEPT, |mb| mb << 20)
}

fn kept() -> u64 {
    static ASKED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| kept_of(std::env::var("COROQ_CARD_EMULATE_KEPT_MB").ok().as_deref()))
}

fn room_of(total: u64, others: u64, kept: u64) -> u64 {
    total.saturating_sub(others).saturating_sub(kept)
}

fn pieces_for(bytes: u64, kept: u64) -> u64 {
    if kept == FORMER { bytes.div_ceil(PIECE) } else { (bytes + PIECE / 2) / PIECE }
}

pub(crate) fn card_memory() -> Option<(u64, u64)> {
    crate::host::card_as::nvidia_tools().then(told_by_nvidia).flatten()
}

fn told_by_nvidia() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type Proc = unsafe extern "system" fn() -> isize;
    type Init = unsafe extern "C" fn() -> i32;
    type ByIndex = unsafe extern "C" fn(u32, *mut *mut std::ffi::c_void) -> i32;
    type Memory = unsafe extern "C" fn(*mut std::ffi::c_void, *mut [u64; 3]) -> i32;
    static NVML: std::sync::OnceLock<Option<(usize, Memory)>> = std::sync::OnceLock::new();
    let &(device, memory) = NVML
        .get_or_init(|| {
            let name: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            unsafe {
                let module = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                if module.is_null() {
                    return None;
                }
                let init = std::mem::transmute::<Proc, Init>(GetProcAddress(module, c"nvmlInit_v2".as_ptr().cast())?);
                let by_index =
                    std::mem::transmute::<Proc, ByIndex>(GetProcAddress(module, c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast())?);
                let memory = std::mem::transmute::<Proc, Memory>(GetProcAddress(module, c"nvmlDeviceGetMemoryInfo".as_ptr().cast())?);
                if init() != 0 {
                    return None;
                }
                let mut device = std::ptr::null_mut();
                if by_index(0, &mut device) != 0 {
                    return None;
                }
                Some((device as usize, memory))
            }
        })
        .as_ref()?;
    let mut m = [0u64; 3];
    (unsafe { memory(device as *mut std::ffi::c_void, &mut m) } == 0).then_some((m[0], m[2]))
}

fn filled_but_for() -> u64 {
    Some(emulated()).filter(|&n| n > 0 && !crate::host::alone::software()).unwrap_or(0)
}

fn wanted(host: &crate::host::Host) -> u64 {
    let n = filled_but_for();
    if n == 0 {
        return 0;
    }
    let [budget, ours, ..] = host.video_memory().unwrap_or_default();
    let card = told_by_nvidia();
    let kept = kept();
    let room = card.map_or(budget, |(total, used)| room_of(total, used.saturating_sub(ours), kept));
    let ballast = room.saturating_sub(n);
    tracing::info!(
        emulated_mb = n >> 20,
        room_mb = room >> 20,
        ours_mb = ours >> 20,
        ballast_mb = ballast >> 20,
        kept_mb = kept >> 20,
        nvml = card.is_some(),
        "card ballast: sized for a card that gives the title the emulated size (COROQ_CARD_EMULATE_MB), past what the \
         other programs hold and what the system keeps of any card (COROQ_CARD_EMULATE_KEPT_MB: 512 as up to 1.4.1)"
    );
    pieces_for(ballast, kept)
}

static MADE: AtomicU64 = AtomicU64::new(0);

const STEP_MOST: u64 = 4;

pub(crate) fn second() {
    static FOLLOW: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("COROQ_CARD_EMULATE_FOLLOW").as_deref().map(str::trim) == Ok("1"));
    let n = filled_but_for();
    if n == 0 || !*FOLLOW {
        return;
    }
    let Some(host) = crate::host::host() else { return };
    let now = BUFFERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|b| b.len() as u64 * PIECE);
    let Some(now) = now else { return };
    let (Some((total, used)), Some([_, ours, ..])) = (told_by_nvidia(), host.video_memory()) else { return };
    let others = used.saturating_sub(ours);
    let want = room_of(total, others, kept()).saturating_sub(n);
    let free = room_of(total, used, kept());
    let grow = if want >= now + PIECE { ((want - now) / PIECE).min(free / PIECE).min(STEP_MOST) } else { 0 };
    let more = if grow > 0 { pieces(host, grow) } else { Vec::new() };
    let mut buffers = BUFFERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(made) = buffers.as_mut() else { return };
    let change = if !more.is_empty() {
        let grew = more.len() as i64;
        made.extend(more);
        grew
    } else if want + PIECE <= now {
        let fewer = (((now - want) / PIECE).min(STEP_MOST) as usize).min(made.len());
        made.truncate(made.len() - fewer);
        -(fewer as i64)
    } else {
        0
    };
    if change == 0 {
        return;
    }
    let bytes = made.len() as u64 * PIECE;
    MADE.store(bytes, Relaxed);
    tracing::info!(
        "card ballast: {} MB now ({:+} pieces of {} MB): the other programs hold {} MB of the card, {} MB free past the \
         reserve, the emulated card stays {} MB (COROQ_CARD_EMULATE_MB)",
        bytes >> 20,
        change,
        PIECE >> 20,
        others >> 20,
        free >> 20,
        n >> 20
    );
}

static BUFFERS: Mutex<Option<Vec<ID3D12Resource>>> = Mutex::new(None);

pub(crate) fn bytes() -> u64 {
    if emulated() == 0 {
        return 0;
    }
    let mut buffers = BUFFERS.lock().unwrap_or_else(|e| e.into_inner());
    if buffers.is_none() {
        let Some(host) = crate::host::host() else {
            return 0;
        };
        *buffers = Some(make(host));
    }
    MADE.load(Relaxed)
}

fn pieces(host: &crate::host::Host, count: u64) -> Vec<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: PIECE,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made = Vec::new();
    for _ in 0..count {
        let mut buffer: Option<ID3D12Resource> = None;
        let ok = unsafe {
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
        };
        match (ok, buffer) {
            (Ok(()), Some(b)) => made.push(b),
            (r, _) => {
                tracing::warn!(error = ?r.err(), pieces = made.len(), "card ballast: a buffer could not be made; the ballast stops there");
                break;
            }
        }
    }
    if let Some(device) = crate::memory::host_pools::device1() {
        let objects: Vec<Option<ID3D12Pageable>> =
            made.iter().filter_map(|b| windows::core::Interface::cast(b).ok()).map(Some).collect();
        let priorities = vec![D3D12_RESIDENCY_PRIORITY_MAXIMUM; objects.len()];
        if !objects.is_empty()
            && let Err(e) = unsafe { device.SetResidencyPriority(objects.len() as u32, objects.as_ptr(), priorities.as_ptr()) }
        {
            tracing::warn!(error = %e, "card ballast: its maximum residency priority was refused");
        }
    }
    made
}

fn make(host: &crate::host::Host) -> Vec<ID3D12Resource> {
    let began = std::time::Instant::now();
    let made = pieces(host, wanted(host));
    let bytes = made.len() as u64 * PIECE;
    MADE.store(bytes, Relaxed);
    tracing::info!(
        "card ballast: {} MB held on the card for the run, never used (COROQ_CARD_EMULATE_MB; a test of a smaller card), made in {} ms; \
         the card budget's figures leave it out",
        bytes >> 20,
        began.elapsed().as_millis()
    );
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn the_title_has_the_emulated_size_past_the_others_and_what_the_system_keeps() {
        let (total, others) = (16_303 * MB, 2_749 * MB);
        for n in [4_520, 5_187, 7_209, 8_192].map(|mb| mb * MB) {
            let ballast = |kept: u64| pieces_for(room_of(total, others, kept) - n, kept) * PIECE;
            assert!((others + ballast(kept_of(None)) + n).abs_diff(total - 768 * MB) <= PIECE / 2, "{} MB", n / MB);
            assert_eq!(ballast(kept_of(Some("512"))), (total - others - 512 * MB - n).div_ceil(PIECE) * PIECE, "as up to 1.4.1");
        }
        assert_eq!([None, Some("x"), Some(" 104 ")].map(kept_of), [768 * MB, 768 * MB, 104 * MB]);
    }
}
