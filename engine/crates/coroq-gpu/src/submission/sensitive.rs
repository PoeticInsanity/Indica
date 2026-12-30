use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::diag::turns::Turns;
use crate::presentation::framegen::dlssfg;
use crate::presentation::upscale::{dlss, nr};

pub(crate) const KEEP: u64 = 8;
const PRUNE: usize = 64;

struct Noted {
    presents: u64,
    at: Vec<(usize, u64)>,
}

impl Noted {
    const fn new() -> Self {
        Self { presents: 0, at: Vec::new() }
    }

    fn note(&mut self, raw: usize) {
        let now = self.presents;
        if let Some(entry) = self.at.iter_mut().find(|(r, _)| *r == raw) {
            entry.1 = now;
            return;
        }
        if self.at.len() >= PRUNE {
            self.at.retain(|&(_, at)| now - at < KEEP);
        }
        self.at.push((raw, now));
    }

    fn current(&self, raw: usize) -> bool {
        self.at.iter().any(|&(r, at)| r == raw && at == self.presents)
    }

    fn holds(&self, raw: usize) -> bool {
        self.at.iter().any(|&(r, at)| r == raw && self.presents - at < KEEP)
    }
}

static NOTED: RwLock<Noted> = RwLock::new(Noted::new());

fn read() -> RwLockReadGuard<'static, Noted> {
    NOTED.read().unwrap_or_else(|e| e.into_inner())
}

fn write() -> RwLockWriteGuard<'static, Noted> {
    NOTED.write().unwrap_or_else(|e| e.into_inner())
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DEFERRED_SENSITIVE").map_or(true, |v| v.trim() != "0"))
}

const SHOWN: &str = "COROQ_DEFERRED_SHOWN";

#[cfg(test)]
thread_local! {
    pub(crate) static ASKED_AND_UPSCALED_FORCED: std::cell::Cell<Option<(bool, bool)>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Because {
    NoRule,
    NotAsked,
    AnotherTurn,
    Upscaler,
    NoUpscaler,
}

impl Because {
    fn of(rule: bool, asked: bool, in_turn: bool, upscaled: impl FnOnce() -> bool) -> Because {
        match (rule, asked) {
            (false, _) => Because::NoRule,
            (_, false) => Because::NotAsked,
            _ if upscaled() => Because::Upscaler,
            _ if in_turn => Because::NoUpscaler,
            _ => Because::AnotherTurn,
        }
    }

    fn finished_by_who_records(self) -> bool {
        !matches!(self, Because::NoRule | Because::NoUpscaler)
    }

    fn said(self) -> &'static str {
        match self {
            Because::NoRule => "COROQ_DEFERRED_SENSITIVE=0 lets every list go with them",
            Because::NotAsked => "COROQ_DEFERRED_SHOWN=1 would let them go with the others while no upscaler, generated image nor DLSS 5 is asked for",
            Because::AnotherTurn => "this turn goes without COROQ_DEFERRED_SHOWN, as COROQ_TURNS asks",
            Because::Upscaler => "an upscaler, generated images or DLSS 5 are asked for or still there, and COROQ_DEFERRED_SHOWN=1 is not for them",
            Because::NoUpscaler => "COROQ_DEFERRED_SHOWN=1 asks for it, and no upscaler, generated image nor DLSS 5 is asked for or there",
        }
    }

    fn say_once(self) {
        static SAID: AtomicU8 = AtomicU8::new(0);
        let this = 1 << self as u8;
        if SAID.load(Relaxed) & this != 0 || SAID.fetch_or(this, Relaxed) & this != 0 {
            return;
        }
        tracing::info!(
            target: "coroq_gpu::host",
            "deferred list recording: the lists that write the picture the title shows are {}: {}",
            if self.finished_by_who_records() {
                "finished by the thread that records them"
            } else {
                "written to their end by the stream workers, like the others"
            },
            self.said()
        );
    }
}

fn because() -> Because {
    #[cfg(test)]
    if let Some((asked, upscaled)) = ASKED_AND_UPSCALED_FORCED.get() {
        return Because::of(true, asked, true, || upscaled);
    }
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SHOWN);
    let asked = *ASKED.get_or_init(|| asked_by(std::env::var(SHOWN).ok().as_deref()));
    let upscaled =
        || !dlss::own_asked() || dlssfg::requested() || dlss::on() || dlss::context_upscale().is_some() || nr::wanted();
    Because::of(on(), asked, asked && TURNS.on(), upscaled)
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn finished_by_who_records() -> bool {
    let because = because();
    because.say_once();
    because.finished_by_who_records()
}

pub(crate) fn presented<'a>(pictures: impl IntoIterator<Item = &'a ID3D12Resource>) {
    if !crate::submission::record_workers::enabled() {
        return;
    }
    let mut noted = write();
    noted.presents += 1;
    for picture in pictures {
        noted.note(picture.as_raw() as usize);
    }
}

pub(crate) fn upscaler_output(output: &ID3D12Resource) {
    if !crate::submission::record_workers::enabled() {
        return;
    }
    let raw = output.as_raw() as usize;
    if read().current(raw) {
        return;
    }
    write().note(raw);
}

pub(crate) fn any(written: impl IntoIterator<Item = *mut c_void>) -> bool {
    let noted = read();
    !noted.at.is_empty() && written.into_iter().any(|r| !r.is_null() && noted.holds(r as usize))
}

pub(crate) fn writes_state(state: D3D12_RESOURCE_STATES) -> bool {
    const WRITES: [D3D12_RESOURCE_STATES; 9] = [
        D3D12_RESOURCE_STATE_RENDER_TARGET,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_DEPTH_WRITE,
        D3D12_RESOURCE_STATE_STREAM_OUT,
        D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_STATE_RESOLVE_DEST,
        D3D12_RESOURCE_STATE_VIDEO_DECODE_WRITE,
        D3D12_RESOURCE_STATE_VIDEO_PROCESS_WRITE,
        D3D12_RESOURCE_STATE_VIDEO_ENCODE_WRITE,
    ];
    WRITES.iter().any(|w| state.0 & w.0 != 0)
}

pub(crate) fn writes_layout(layout: u32, access: u32) -> bool {
    const LAYOUTS: [D3D12_BARRIER_LAYOUT; 12] = [
        D3D12_BARRIER_LAYOUT_RENDER_TARGET,
        D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
        D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
        D3D12_BARRIER_LAYOUT_COPY_DEST,
        D3D12_BARRIER_LAYOUT_RESOLVE_DEST,
        D3D12_BARRIER_LAYOUT_VIDEO_DECODE_WRITE,
        D3D12_BARRIER_LAYOUT_VIDEO_PROCESS_WRITE,
        D3D12_BARRIER_LAYOUT_VIDEO_ENCODE_WRITE,
        D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_UNORDERED_ACCESS,
        D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_COPY_DEST,
        D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_UNORDERED_ACCESS,
        D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_COPY_DEST,
    ];
    const ACCESSES: [D3D12_BARRIER_ACCESS; 10] = [
        D3D12_BARRIER_ACCESS_RENDER_TARGET,
        D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE,
        D3D12_BARRIER_ACCESS_STREAM_OUTPUT,
        D3D12_BARRIER_ACCESS_COPY_DEST,
        D3D12_BARRIER_ACCESS_RESOLVE_DEST,
        D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_WRITE,
        D3D12_BARRIER_ACCESS_VIDEO_DECODE_WRITE,
        D3D12_BARRIER_ACCESS_VIDEO_PROCESS_WRITE,
        D3D12_BARRIER_ACCESS_VIDEO_ENCODE_WRITE,
    ];
    let no_access = access == D3D12_BARRIER_ACCESS_NO_ACCESS.0 as u32;
    !no_access && (LAYOUTS.iter().any(|l| l.0 as u32 == layout) || ACCESSES.iter().any(|a| access & a.0 as u32 != 0))
}

#[cfg(test)]
mod tests {
    use super::{Because, asked_by};

    #[test]
    fn a_list_of_the_shown_picture_goes_with_the_others_only_if_asked_and_without_an_upscaler() {
        assert_eq!([None, Some("0"), Some(""), Some("on"), Some(" 1 ")].map(asked_by), [false, false, false, false, true]);
        let because = |rule, asked, in_turn| [false, true].map(|upscaled| Because::of(rule, asked, in_turn, || upscaled));
        assert_eq!(because(true, false, false), [Because::NotAsked; 2], "as before");
        assert_eq!(because(true, true, true), [Because::NoUpscaler, Because::Upscaler]);
        assert_eq!(because(true, true, false), [Because::AnotherTurn, Because::Upscaler]);
        assert_eq!(because(false, true, true), [Because::NoRule; 2]);
        let every = [Because::NoRule, Because::NotAsked, Because::AnotherTurn, Because::Upscaler, Because::NoUpscaler];
        assert_eq!(every.map(Because::finished_by_who_records), [false, true, true, true, false]);
        let said: std::collections::BTreeSet<&str> = every.into_iter().map(Because::said).collect();
        assert_eq!(said.len(), every.len(), "each for its own reason");
    }
}
