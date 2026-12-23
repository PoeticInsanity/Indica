// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::Ordering::Acquire;

use super::*;
use crate::submission::queue::host_queues::GRAPHICS;

const PICTURES: u64 = 8;
const FRAMES: usize = 4;
const GONE_IN: Duration = Duration::from_millis(1);
const RESTS_FOR: u32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Place {
    mark: u64,
    base: u64,
}

impl Place {
    pub(crate) fn of(self, nth: u32) -> Place {
        Place { mark: self.mark + u64::from(nth), ..self }
    }
}

fn nth(mark: u64) -> usize {
    ((mark - 1) % PICTURES) as usize
}

#[derive(Clone, Copy, Default)]
struct Learned {
    behind: [u64; FRAMES],
    next: usize,
    rests: u32,
}

impl Learned {
    fn note(&mut self, behind: u64) {
        self.behind[self.next] = behind;
        self.next = (self.next + 1) % FRAMES;
    }

    fn behind(&mut self) -> Option<u64> {
        if self.rests > 0 {
            self.rests -= 1;
            return None;
        }
        self.behind.into_iter().max().filter(|&behind| behind > 0)
    }
}

#[derive(Default)]
pub(super) struct Plan {
    frames: u64,
    coming: VecDeque<(u64, u64)>,
    learned: [Learned; PICTURES as usize],
}

impl Plan {
    fn frame(&mut self, base: u64, pictures: u32) -> Place {
        let first = Place { mark: self.frames * PICTURES + 1, base };
        self.frames += 1;
        self.coming.clear();
        for n in 0..pictures {
            let mark = first.of(n).mark;
            if let Some(behind) = self.learned[nth(mark)].behind() {
                self.coming.push_back((mark, base + behind));
            }
        }
        first
    }

    fn due(&mut self, value: u64) -> Option<u64> {
        let mut due = None;
        while let Some(&(mark, behind)) = self.coming.front()
            && behind <= value
        {
            due = Some(mark);
            self.coming.pop_front();
        }
        due
    }

    fn learn(&mut self, place: Place, done: u64) {
        self.learned[nth(place.mark)].note(done.saturating_sub(place.base) + 1);
    }

    fn rest(&mut self, mark: u64) {
        self.learned[nth(mark)].rests = RESTS_FOR;
    }

    fn last(&self) -> u64 {
        self.frames * PICTURES
    }
}

static EXPECTED: AtomicU64 = AtomicU64::new(0);
static AHEAD: AtomicU64 = AtomicU64::new(0);
static GONE: AtomicU64 = AtomicU64::new(0);
static LATE: AtomicU64 = AtomicU64::new(0);
static TOO_SOON: AtomicU64 = AtomicU64::new(0);

impl First {
    fn plan(&self) -> std::sync::MutexGuard<'_, Plan> {
        self.ahead.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn just_sent(&self) -> std::sync::MutexGuard<'_, VecDeque<(Place, Instant)>> {
        self.just_sent.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn watch_ahead(&self) -> windows::core::Result<()> {
        highest();
        let Some(host) = crate::host::made() else { return Ok(()) };
        let mut seen = 0;
        loop {
            let next = self.just_sent().front().map(|(_, at)| (*at + GONE_IN).saturating_duration_since(Instant::now()));
            let most = next.map_or(INFINITE, |left| left.as_micros().div_ceil(1000) as u32);
            unsafe { WaitForMultipleObjects(&[self.marked, self.stands], false, most) };
            let reached = unsafe { self.reached.GetCompletedValue() };
            if reached == u64::MAX {
                return Ok(());
            }
            if reached > seen {
                seen = reached;
                TOO_SOON.fetch_add(u64::from(self.sent.load(Acquire) < reached), Relaxed);
                if !self.stand(reached)? {
                    self.plan().rest(reached);
                }
            }
            while let Some(place) = self.sent_a_while_ago() {
                self.plan().learn(place, unsafe { host.fences[GRAPHICS].GetCompletedValue() });
                if self.passed() < place.mark && self.put.fetch_max(place.mark, Relaxed) < place.mark {
                    LATE.fetch_add(1, Relaxed);
                    self.wait_behind(place.mark)?;
                }
            }
        }
    }

    fn sent_a_while_ago(&self) -> Option<Place> {
        let mut just_sent = self.just_sent();
        let (_, at) = just_sent.front()?;
        if at.elapsed() < GONE_IN {
            return None;
        }
        just_sent.pop_front().map(|(place, _)| place)
    }
}

impl PresentQueue {
    fn ahead(&self) -> Option<&First> {
        match self.first.get_or_init(|| First::start(self, MOST)) {
            Ok(first) => Some(first),
            Err(e) => {
                not_first(e);
                None
            }
        }
    }

    pub(crate) fn expects(&self, pictures: u32) -> Option<Place> {
        if !on(Asked::Ahead) || u64::from(pictures) > PICTURES {
            return None;
        }
        let base = crate::host::made()?.signalled[GRAPHICS].load(Acquire);
        let first = self.ahead()?;
        EXPECTED.fetch_add(u64::from(pictures), Relaxed);
        Some(first.plan().frame(base, pictures))
    }

    pub(crate) fn sending(&self, place: Place) {
        let Some(first) = self.ahead() else { return };
        first.sent.fetch_max(place.mark, std::sync::atomic::Ordering::Release);
        first.just_sent().push_back((place, Instant::now()));
    }

    pub(crate) fn gone(&self, place: Place) {
        let Some(first) = self.ahead() else { return };
        if let Err(e) = self.signal(&first.passed, place.mark).and_then(|()| unsafe { SetEvent(first.marked) }) {
            not_first(&e);
        }
    }

    pub(crate) fn expects_nothing_more(&self) {
        if asked() != Asked::Ahead {
            return;
        }
        let Some(Ok(first)) = self.first.get() else { return };
        let last = {
            let mut plan = first.plan();
            plan.coming.clear();
            plan.last()
        };
        if first.passed() < last
            && let Err(e) = unsafe { first.passed.Signal(last) }
        {
            not_first(&e);
        }
    }

    fn wait_here(&self, host: &Host, value: u64) {
        let Some(Ok(first)) = self.first.get() else { return };
        let Some(mark) = first.plan().due(value) else { return };
        if first.passed() >= mark || first.put.fetch_max(mark, Relaxed) >= mark {
            GONE.fetch_add(1, Relaxed);
            return;
        }
        AHEAD.fetch_add(1, Relaxed);
        let told = unsafe { first.reached.SetEventOnCompletion(mark, first.stands) }
            .and_then(|()| crate::host::issue::signal(&self.graphics, &first.reached, mark, "the wait for a picture could not be marked"));
        match told {
            Ok(()) => crate::host::issue::wait(host, &self.graphics, &first.passed, mark, "the graphics queue could not wait for a picture"),
            Err(e) => not_first(&e),
        }
    }
}

pub(in crate::host) fn sent(host: &Host, queue: usize, value: u64) {
    if asked() == Asked::Ahead
        && queue == GRAPHICS
        && let Some(own) = swap_chain_queue()
    {
        own.wait_here(host, value);
    }
}

pub(super) fn line() {
    let [expected, ahead, gone, late, too_soon, stood, stood_ns, longest_ns, let_go] =
        [&EXPECTED, &AHEAD, &GONE, &LATE, &TOO_SOON, &STOOD, &STOOD_NS, &LONGEST_NS, &LET_GO].map(|n| n.swap(0, Relaxed));
    if expected + stood == 0 {
        return;
    }
    tracing::info!(
        target: "coroq_gpu::host",
        "present queue, first ({SWITCH}=2): {expected} pictures to come, {ahead} waits of the graphics queue put ahead of them, \
         {gone} not put as the picture had gone, {late} put behind for a picture that had not; the graphics queue stood for \
         {stood} of them, {:.2} ms on average, {:.2} at most, {too_soon} times before the picture was sent; {let_go} times it \
         went on without the picture after {} ms",
        stood_ns as f64 / 1e6 / stood.max(1) as f64,
        longest_ns as f64 / 1e6,
        MOST.as_millis()
    );
}

#[cfg(test)]
mod tests;
