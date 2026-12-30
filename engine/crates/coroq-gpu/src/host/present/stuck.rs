// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use super::behind;
use crate::diag::present_way;
use crate::host::present_queue::{PresentQueue, halfway, swap_chain_queue};
use crate::host::{fence_state, queue_trail};

const SWITCH: &str = "COROQ_IMAGE_STUCK_MS";
const AFTER_MS: u64 = 1_000;
const FOLLOWED: usize = 16;
const TOLD_MOST: u32 = 8;

static IMAGES: Mutex<Images> = Mutex::new(Images { given: 0, followed: VecDeque::new() });

fn after_by(value: Option<&str>) -> Option<u64> {
    let ms = value.and_then(|v| v.trim().parse().ok()).unwrap_or(AFTER_MS);
    (ms > 0).then_some(ms)
}

fn after_ms() -> Option<u64> {
    static AFTER: OnceLock<Option<u64>> = OnceLock::new();
    *AFTER.get_or_init(|| after_by(std::env::var(SWITCH).ok().as_deref()))
}

pub(in crate::host) fn on() -> bool {
    after_ms().is_some()
}

pub(super) type Work = (ID3D12Fence, u64);

fn over((fence, value): &Work) -> bool {
    unsafe { fence.GetCompletedValue() >= *value }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum At {
    Waits,
    Held,
    List,
    Call,
    Behind,
}

impl At {
    fn of(waits: bool, list: bool, returned: bool, behind: bool) -> Option<At> {
        match (waits, list, returned, behind) {
            (true, false, ..) => Some(At::Waits),
            (true, ..) => Some(At::Held),
            (_, false, ..) => Some(At::List),
            (_, _, false, _) => Some(At::Call),
            (.., false) => Some(At::Behind),
            _ => None,
        }
    }

    fn words(self) -> &'static str {
        match self {
            At::Waits => "our last list for it is not finished: the queue that shows it waits for other work of ours",
            At::Held => "our last list for it is finished, and the queue that shows it waits for other work of ours",
            At::List => "our last list for it is not finished, and no wait of ours is known to hold it",
            At::Call => "our last list for it is finished, and the call to Present or the signal behind it is not back",
            At::Behind => {
                "our last list for it is finished, and what comes behind it is not: another program's list, or the way \
                 to the screen"
            }
        }
    }
}

struct Image {
    number: u64,
    list: Option<Work>,
    waits: Vec<Work>,
    mark: Option<u64>,
}

impl Image {
    fn at(&self, reached: u64) -> Option<At> {
        let waits = self.waits.iter().any(|work| !over(work));
        let behind = self.mark.is_some_and(|mark| reached >= mark);
        At::of(waits, self.list.as_ref().is_none_or(over), self.mark.is_some(), behind)
    }
}

struct Images {
    given: u64,
    followed: VecDeque<Image>,
}

unsafe impl Send for Images {}

impl Images {
    fn oldest(&mut self, reached: u64) -> Option<Stuck> {
        loop {
            let first = self.followed.front()?;
            if let Some(at) = first.at(reached) {
                return Some(Stuck { number: first.number, at, returned: first.mark.is_some() });
            }
            self.followed.pop_front();
        }
    }

    fn holding(&self) -> String {
        let waits = self.followed.front().into_iter().flat_map(|image| &image.waits);
        let unmet = waits.filter(|work| !over(work)).map(|(fence, value)| {
            let gate = if halfway::holds_by(fence) { "the gate that holds an image until its time: " } else { "" };
            format!("{gate}{}", queue_trail::waited(fence, *value))
        });
        unmet.collect::<Vec<_>>().join("; ")
    }
}

fn images() -> MutexGuard<'static, Images> {
    IMAGES.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn presents(drawn: Option<(&ID3D12Fence, u64)>) -> Option<u64> {
    after_ms()?;
    let behind = behind::made()?;
    let (list, waits) = match swap_chain_queue() {
        Some(own) => (Some(own.last_list()), own.waits_now()),
        None => (drawn.map(|(fence, value)| (fence.clone(), value)), Vec::new()),
    };
    let reached = behind.reached();
    let mut images = images();
    images.given += 1;
    let number = images.given;
    images.oldest(reached);
    if images.followed.len() < FOLLOWED {
        images.followed.push_back(Image { number, list, waits, mark: None });
    }
    Some(number)
}

pub(super) fn waits_too(number: u64) {
    let waits = swap_chain_queue().map(PresentQueue::waits_now).unwrap_or_default();
    if let Some(image) = images().followed.iter_mut().rfind(|image| image.number == number) {
        image.waits = waits;
    }
}

pub(super) fn presented(number: u64, mark: Option<u64>) {
    let followed = &mut images().followed;
    if let Some(at) = followed.iter().rposition(|image| image.number == number) {
        match mark {
            Some(mark) => followed[at].mark = Some(mark),
            None => drop(followed.remove(at)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Stuck {
    number: u64,
    at: At,
    returned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Turn {
    Stuck(u64, Stuck),
    GoesOn(u64),
}

pub(crate) struct Watch {
    seen: Option<Stuck>,
    since_ms: u64,
    said: bool,
    told: u32,
}

impl Watch {
    pub(crate) const fn new() -> Watch {
        Watch { seen: None, since_ms: 0, said: false, told: 0 }
    }

    pub(crate) fn awake(&mut self, now_ms: u64) {
        self.since_ms = now_ms;
    }

    pub(crate) fn look(&mut self, now_ms: u64) {
        let Some(line) = self.line(now_ms) else { return };
        tracing::warn!(target: "coroq_gpu::host", "{line}");
        coroq_base::logging::flush();
    }

    fn line(&mut self, now_ms: u64) -> Option<String> {
        let after = after_ms()?;
        let reached = behind::known()?.reached();
        if reached == u64::MAX || fence_state::lost() {
            return None;
        }
        let stuck = images().oldest(reached);
        match self.pass(now_ms, stuck, after)? {
            Turn::Stuck(ms, stuck) => Some(told(ms, stuck, &Around::now())),
            Turn::GoesOn(ms) => Some(format!("the image that was stuck went on after {}", seconds(ms))),
        }
    }

    fn pass(&mut self, now_ms: u64, stuck: Option<Stuck>, after: u64) -> Option<Turn> {
        let stood = now_ms.saturating_sub(self.since_ms);
        let number = |stuck: Option<Stuck>| stuck.map(|stuck| stuck.number);
        if stuck.is_none() || number(stuck) != number(self.seen) {
            (self.seen, self.since_ms) = (stuck, now_ms);
            return std::mem::take(&mut self.said).then_some(Turn::GoesOn(stood));
        }
        if self.said || stood < after || self.told >= TOLD_MOST {
            return None;
        }
        (self.said, self.told) = (true, self.told + 1);
        stuck.map(|stuck| Turn::Stuck(stood, stuck))
    }
}

struct Around {
    waits: String,
    queue: String,
    counter: bool,
    generation: String,
    taker: String,
}

impl Around {
    fn now() -> Around {
        let own = swap_chain_queue().is_some();
        let shows = if own { "the present queue: " } else { "no queue of its own shows the images: " };
        let own = if own { crate::host::present_queue::stood() } else { "the graphics queue does".to_owned() };
        let graphics = queue_trail::reached(queue_trail::Queue::Graphics).unwrap_or_default();
        Around {
            waits: images().holding(),
            queue: format!("{shows}{own}{graphics}"),
            counter: crate::overlay::corner_shown(),
            generation: crate::presentation::framegen::stood(),
            taker: present_way::told(),
        }
    }
}

pub(super) fn held_by() -> Option<(String, Work)> {
    let reached = behind::known()?.reached();
    let mut images = images();
    images.oldest(reached)?;
    let held = images.holding();
    let image = images.followed.front()?;
    let work = image.waits.iter().chain(&image.list).find(|work| !over(work))?;
    Some((held, work.clone()))
}

#[cfg(test)]
pub(super) fn held_for_test() -> Option<String> {
    let reached = behind::known()?.reached();
    let mut images = images();
    images.oldest(reached)?;
    Some(images.holding())
}

fn seconds(ms: u64) -> String {
    format!("{:.1} s", ms as f64 / 1000.0)
}

fn told(ms: u64, stuck: Stuck, around: &Around) -> String {
    let Around { waits, queue, counter, generation, taker } = around;
    let waits = if matches!(stuck.at, At::Waits | At::Held) { format!(" ({waits})") } else { String::new() };
    format!(
        "an image has been stuck for {}: {}{waits}; Present {} back; {queue}; F9 {}; frame generation: {generation}; the \
         program that takes the images before Windows: {taker} ({SWITCH}: said after so many ms, 0 never)",
        seconds(ms),
        stuck.at.words(),
        if stuck.returned { "is" } else { "is not seen" },
        if *counter { "shown" } else { "closed" },
    )
}

impl PresentQueue {
    fn last_list(&self) -> Work {
        (self.fence.clone(), self.last_sent())
    }
}

#[cfg(test)]
mod tests;
