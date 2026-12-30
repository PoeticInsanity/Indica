// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::ID3D12Fence;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{IUnknown, Interface};

use super::abi;

const SWITCH: &str = "COROQ_SL_INPUTS_FENCE";
pub(super) const LATE_SWITCH: &str = "COROQ_SL_LATE_READS";
pub(super) const AT_MOST: Duration = Duration::from_millis(100);
const NO_READ_LASTS: Duration = Duration::from_secs(10);

pub(super) type Given = Arc<dyn Any + Send + Sync>;

fn waited_for_by(value: Option<&str>) -> bool {
    value.is_none_or(|value| value.trim() != "0")
}

fn waited_for() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = waited_for_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "frame generation through Streamline: before it goes off, the card's last reads of what it was given {} ({SWITCH})",
            if on { "are waited for, 100 ms at most" } else { "are not waited for" }
        );
        on
    })
}

fn kept_while_read() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = waited_for_by(std::env::var(LATE_SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "frame generation through Streamline: what the card still reads after that wait {} ({LATE_SWITCH})",
            if on { "is kept until it has ended, 10 s at most" } else { "is let go all the same" }
        );
        on
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ended {
    NothingRead,
    After(Duration),
    NotIn(Duration),
}

impl Ended {
    pub(super) fn said(self) -> String {
        match self {
            Ended::NothingRead => "nothing it was given is still read".to_owned(),
            Ended::After(took) => format!("its last reads were over after {:.1} ms ({SWITCH})", took.as_secs_f64() * 1e3),
            Ended::NotIn(took) => format!("its last reads were not over after {} ms: no longer waited for ({SWITCH})", took.as_millis()),
        }
    }
}

struct Late {
    fence: ID3D12Fence,
    until: u64,
    since: Instant,
    given: Vec<Given>,
}

impl Late {
    fn over(&self) -> bool {
        let reached = unsafe { self.fence.GetCompletedValue() };
        reached >= self.until || self.since.elapsed() >= NO_READ_LASTS
    }

    fn let_go(self) {
        static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 32 {
            tracing::info!(
                frames = self.given.len(),
                "frame generation through Streamline: its last reads were over {:.0} ms after it went off, what they were of is let go",
                self.since.elapsed().as_secs_f64() * 1e3
            );
        }
        self.given.into_iter().for_each(crate::host::retire);
    }
}

pub(super) struct Reads {
    last: Option<(ID3D12Fence, u64)>,
    late: Vec<Late>,
}

unsafe impl Send for Reads {}

impl Reads {
    pub(super) const NONE: Reads = Reads { last: None, late: Vec::new() };

    pub(super) fn go_on_until(&mut self, state: &abi::DlssgState) {
        match &mut self.last {
            Some((fence, value)) if fence.as_raw() == state.inputs_fence => *value = state.inputs_fence_value,
            last => {
                let fence = unsafe { IUnknown::from_raw_borrowed(&state.inputs_fence) };
                *last = fence.and_then(|fence| fence.cast().ok()).map(|fence| (fence, state.inputs_fence_value));
            }
        }
    }

    pub(super) fn end(&mut self, given: &VecDeque<Given>) -> Ended {
        if !waited_for() {
            self.last = None;
            return Ended::NothingRead;
        }
        self.end_within(AT_MOST, given, kept_while_read())
    }

    fn end_within(&mut self, most: Duration, given: &VecDeque<Given>, keeps: bool) -> Ended {
        let Some((fence, until)) = self.last.take() else { return Ended::NothingRead };
        let since = Instant::now();
        if reaches(&fence, until, most) {
            return Ended::After(since.elapsed());
        }
        if keeps {
            self.late.push(Late { fence, until, since, given: given.iter().cloned().collect() });
        }
        Ended::NotIn(since.elapsed())
    }

    pub(super) fn still_go_on(&mut self) -> bool {
        self.late.extract_if(.., |late| late.over()).for_each(Late::let_go);
        !self.late.is_empty()
    }
}

fn reaches(fence: &ID3D12Fence, value: u64, most: Duration) -> bool {
    let there = || unsafe { fence.GetCompletedValue() } >= value;
    if there() {
        return true;
    }
    let Ok(event) = (unsafe { CreateEventW(None, false, false, None) }) else { return false };
    let told = unsafe { fence.SetEventOnCompletion(value, event) }.is_ok()
        && unsafe { WaitForSingleObject(event, most.as_millis() as u32) } == WAIT_OBJECT_0;
    let _ = unsafe { CloseHandle(event) };
    told || there()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use windows::Win32::Graphics::Direct3D12::D3D12_FENCE_FLAG_NONE;

    fn state(fence: &ID3D12Fence, value: u64) -> abi::DlssgState {
        let mut state = abi::DlssgState::new();
        (state.inputs_fence, state.inputs_fence_value) = (fence.as_raw(), value);
        state
    }

    #[test]
    fn waited_for_unless_0() {
        assert_eq!([None, Some(""), Some("1"), Some(" 0 ")].map(waited_for_by), [true, true, true, false]);
    }

    #[test]
    fn what_was_read_last_is_waited_for_once_and_not_for_ever() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "what_was_read_last_is_waited_for_once_and_not_for_ever", true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let fence = |at| unsafe { host.device.CreateFence::<ID3D12Fence>(at, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let (first, second) = (fence(3), fence(0));
        let mut reads = Reads::NONE;
        let end = |reads: &mut Reads, most| reads.end_within(most, &VecDeque::new(), true);
        assert_eq!(end(&mut reads, AT_MOST), Ended::NothingRead, "nothing was given");
        reads.go_on_until(&abi::DlssgState::new());
        assert_eq!(end(&mut reads, AT_MOST), Ended::NothingRead, "a runtime that gives no fence");
        reads.go_on_until(&state(&first, 9));
        reads.go_on_until(&state(&first, 3));
        assert!(matches!(end(&mut reads, AT_MOST), Ended::After(_)), "the last value counts");
        assert_eq!(end(&mut reads, AT_MOST), Ended::NothingRead, "waited for once");
        assert!(!reads.still_go_on(), "over in time: nothing is kept");
        reads.go_on_until(&state(&first, 3));
        reads.go_on_until(&state(&second, 1));
        assert!(matches!(end(&mut reads, Duration::from_millis(20)), Ended::NotIn(after) if after >= Duration::from_millis(15)));
        assert!(reads.still_go_on());
        reads.late[0].since -= NO_READ_LASTS;
        assert!(!reads.still_go_on(), "a fence that never comes keeps nothing for ever");
    }
}
