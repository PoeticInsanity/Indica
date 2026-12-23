// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::core::Interface;

use super::{make_version, nvapi};
use crate::diag::turns::Turns;

const PRESENTS: u32 = 1;

const SWITCH: &str = "COROQ_FG_REFLEX_MARKERS";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(crate) enum Edge {
    Start = 11,
    End = 12,
}

#[repr(C)]
struct QueueMarker {
    version: u32,
    frame: u64,
    kind: u32,
    present_frame: u64,
    vendor_internal: u8,
    reserved: [u8; 55],
}

const _: () = assert!(size_of::<QueueMarker>() == 88);

type Declare = unsafe extern "C" fn(*mut c_void, u32) -> i32;
type Mark = unsafe extern "C" fn(*mut c_void, *mut QueueMarker) -> i32;

static MARK: OnceLock<Option<Mark>> = OnceLock::new();
static TOLD: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1"))
}

pub(super) fn declared(queue: &ID3D12CommandQueue) -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && MARK.get_or_init(|| declare(queue)).is_some() && TURNS.on()
}

fn functions() -> Result<(Declare, Mark), String> {
    let query = nvapi::interface()?;
    let declare = nvapi::function(query, 0x03D6_E8CB, "NvAPI_D3D12_NotifyOutOfBandCommandQueue")?;
    let mark = nvapi::function(query, 0x13C9_8F73, "NvAPI_D3D12_SetAsyncFrameMarker")?;
    Ok(unsafe { (std::mem::transmute::<*mut c_void, Declare>(declare), std::mem::transmute::<*mut c_void, Mark>(mark)) })
}

fn declare(queue: &ID3D12CommandQueue) -> Option<Mark> {
    let declared = functions().and_then(|(declare, mark)| match unsafe { declare(queue.as_raw(), PRESENTS) } {
        0 => Ok(mark),
        status => Err(format!("NvAPI_D3D12_NotifyOutOfBandCommandQueue: status {status}")),
    });
    match declared {
        Ok(mark) => {
            tracing::info!(
                "Reflex: a frame counts as presented once it is handed to frame generation, and the presents of the \
                 thread that shows its pictures are told to the driver as out of band ({SWITCH})"
            );
            Some(mark)
        }
        Err(why) => {
            tracing::warn!("Reflex: frame generation's presents are not told to the driver ({SWITCH}): {why}");
            None
        }
    }
}

pub(crate) fn present(of: Option<(&ID3D12CommandQueue, u64)>, edge: Edge) {
    let Some((queue, frame)) = of else { return };
    let Some(&Some(mark)) = MARK.get() else { return };
    if tell(mark, queue.as_raw(), frame, edge) { &TOLD } else { &REFUSED }.fetch_add(1, Relaxed);
}

fn tell(mark: Mark, queue: *mut c_void, frame: u64, edge: Edge) -> bool {
    let mut marker = QueueMarker {
        version: make_version::<QueueMarker>(),
        frame,
        kind: edge as u32,
        present_frame: 0,
        vendor_internal: 0,
        reserved: [0; 55],
    };
    unsafe { mark(queue, &mut marker) == 0 }
}

pub(super) fn line() {
    let (told, refused) = (TOLD.swap(0, Relaxed), REFUSED.swap(0, Relaxed));
    if told + refused != 0 {
        tracing::info!(
            "Reflex: starts and ends of frame generation's presents told to the driver since the last line {told}, refused \
             {refused} ({SWITCH})"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static SEEN: RefCell<Vec<(usize, u32, u64, u32, bool)>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn note(queue: *mut c_void, marker: *mut QueueMarker) -> i32 {
        let m = unsafe { &*marker };
        let empty = m.present_frame == 0 && m.vendor_internal == 0 && m.reserved == [0; 55];
        SEEN.with_borrow_mut(|seen| seen.push((queue as usize, m.version, m.frame, m.kind, empty)));
        if m.frame == 9 { -1 } else { 0 }
    }

    #[test]
    fn a_present_is_told_with_its_queue_and_the_number_of_its_frame() {
        let queue = 0x40 as *mut c_void;
        assert!(tell(note, queue, 7, Edge::Start) && tell(note, queue, 7, Edge::End));
        assert!(!tell(note, queue, 9, Edge::Start));
        let version = 88 | 1 << 16;
        assert_eq!(
            SEEN.with_borrow(Vec::clone),
            [(0x40, version, 7, 11, true), (0x40, version, 7, 12, true), (0x40, version, 9, 11, true)]
        );
    }
}
