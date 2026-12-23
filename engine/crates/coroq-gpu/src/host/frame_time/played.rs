// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::wait::{Call, measure};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardTime {
    pub busy: Duration,
    pub span: Duration,
}

fn told(calls: &mut Vec<Call>, frequency: u64) -> Option<CardTime> {
    if calls.iter().any(|call| call.start == 0 || call.end < call.start) {
        return None;
    }
    let found = measure(calls, None)?;
    let time = |ticks: u64| Duration::from_secs_f64(ticks as f64 / frequency.max(1) as f64);
    Some(CardTime { busy: time(found.busy), span: time(found.span) })
}

pub(crate) fn since_the_last() -> Option<CardTime> {
    let host = crate::host::host()?;
    let mut held = lock(host.frame_time()?);
    let state = &mut *held;
    state.frame += 1;
    let (mut calls, mut whole) = (Vec::new(), true);
    for queue in 0..2 {
        let Some(stamped) = state.queues[queue].as_mut() else { continue };
        let Some(closed) = state.rings[queue].close() else { continue };
        let Closed::Read { frame, place, count, whole: all } = closed else {
            whole = false;
            continue;
        };
        let turn = (queue == crate::submission::queue::host_queues::GRAPHICS).then(super::super::queue_lock::graphics::Turn::begin);
        let (resolved, fence) = stamped.resolve(&host.queues[queue], place, count);
        drop(turn);
        let ended = fence.is_some_and(|value| unsafe { stamped.fence.SetEventOnCompletion(value, HANDLE::default()) }.is_ok());
        whole &= all && resolved && ended;
        state.rings[queue].sent(place, frame, fence, count, all && resolved);
        let read = &mut state.read;
        state.rings[queue].landed(fence.unwrap_or(0), |place, sent| {
            stamped.read(place, sent.count, read);
            calls.extend(read.as_chunks::<2>().0.iter().map(|&[start, end]| Call { start, end, ..Call::default() }));
        });
    }
    if whole { told(&mut calls, state.frequency) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_that_overlap_count_once() {
        let calls = |times: &[(u64, u64)]| times.iter().map(|&(start, end)| Call { start, end, ..Call::default() }).collect::<Vec<_>>();
        let found = told(&mut calls(&[(3000, 5000), (1000, 2000), (4000, 6000)]), 1_000_000);
        let [busy, span] = [4, 5].map(Duration::from_millis);
        assert_eq!(found, Some(CardTime { busy, span }));
        assert_eq!(told(&mut calls(&[(0, 5)]), 1000), None);
        assert_eq!(told(&mut calls(&[(7, 5)]), 1000), None);
        assert_eq!(told(&mut Vec::new(), 1000), None);
    }
}
