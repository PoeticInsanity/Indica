// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE, D3D12_COMMAND_LIST_TYPE_DIRECT, ID3D12CommandAllocator, ID3D12Fence, ID3D12GraphicsCommandList,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::cadence::{self, Cadence};
use super::{
    DROPPED, GenerationNames, LATE, Marks, OwnList, PRESENTING, Pictures, Presenting, Shown, Turn, WAITING,
    frame_hold, held,
};
use crate::diag::long_present;
use crate::diag::turns::Turns;
use crate::host::{Host, Place, PresentQueue};
use crate::overlay::latency;
use crate::presentation::reflex::flip_config;

pub(super) mod copies_ahead;

use copies_ahead::Copied;

pub(super) const WAIT_SWITCH: &str = "COROQ_FG_WAIT_BY_PICTURES";

pub(super) struct Card<'queue> {
    pub(super) queue: &'queue PresentQueue,
    lists: Vec<OwnList>,
    pub(super) sent: u64,
    pub(super) shown_at: u64,
    retiring: Vec<(u64, u64, Box<dyn std::any::Any + Send>)>,
    pub(super) waiting: VecDeque<Pending>,
    pub(super) spare: VecDeque<Arc<Pictures>>,
    pub(super) frame: u64,
    pub(super) reflex_frame: u64,
    start: Option<Start>,
    pub(super) spaced: Option<u64>,
}

pub(super) struct Pending {
    pub(super) due: Due,
    pub(super) shown: Shown,
    pub(super) pictures: Arc<Pictures>,
    pub(super) hold: Option<Arc<GenerationNames>>,
    pub(super) written: u64,
    pub(super) frame: u64,
    reflex_frame: u64,
    place: Option<Place>,
    copied: Copied,
    pub(super) nth: u32,
    pub(super) last: u32,
    pub(super) step: Duration,
    pub(super) by: Instant,
}

#[derive(Clone, Copy)]
pub(super) enum Due {
    First,
    Step { after: Duration, at: Instant },
}

#[derive(Clone, Copy)]
struct Start {
    frame: u64,
    value: u64,
    at: Option<Instant>,
}

impl<'queue> Card<'queue> {
    pub(super) fn new(queue: &'queue PresentQueue) -> Self {
        Card {
            queue,
            lists: Vec::new(),
            sent: 0,
            shown_at: 0,
            retiring: Vec::new(),
            waiting: VecDeque::new(),
            spare: VecDeque::new(),
            frame: 0,
            reflex_frame: 0,
            start: None,
            spaced: None,
        }
    }

    pub(super) fn retire(&mut self, graphics: u64, thing: Box<dyn std::any::Any + Send>) {
        self.retiring.push((graphics, self.sent, thing));
    }

    pub(super) fn passed(&mut self, graphics: u64) {
        let here = self.queue.completed();
        self.retiring.retain(|(on_graphics, on_queue, _)| *on_graphics > graphics || *on_queue > here);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn queue_frame(
        &mut self,
        pictures: &Arc<Pictures>,
        written: u64,
        each: u32,
        step: Duration,
        interval: Duration,
        now: Instant,
        hold: Option<Arc<GenerationNames>>,
    ) {
        let (frame, reflex_frame) = (self.frame, self.reflex_frame);
        let by = cadence::reuse_by(now, interval, step);
        let first = self.queue.expects(each + 1);
        let pending = |due: Due, shown: Shown, nth: u32| Pending {
            due,
            shown,
            pictures: pictures.clone(),
            hold: hold.clone(),
            written,
            frame,
            reflex_frame,
            place: first.map(|first| first.of(nth)),
            copied: Copied::NotYet,
            nth,
            last: each,
            step,
            by,
        };
        self.waiting.push_back(pending(Due::First, Shown::Generated(0), 0));
        for k in 1..each {
            self.waiting.push_back(pending(Due::Step { after: step * k, at: now + step * k }, Shown::Generated(k as usize), k));
        }
        self.waiting.push_back(pending(Due::Step { after: step * each, at: now + step * each }, Shown::Kept, each));
    }

    pub(super) fn take_late(&mut self, before: u64) -> Option<Pending> {
        while self.waiting.front().is_some_and(|p| p.frame < before) {
            let next = self.waiting.pop_front()?;
            if next.shown == Shown::Kept {
                return Some(next);
            }
            DROPPED.fetch_add(1, Relaxed);
        }
        None
    }

    pub(super) fn forget(&mut self) {
        DROPPED.fetch_add(self.waiting.len() as u64, Relaxed);
        self.waiting.clear();
        self.queue.expects_nothing_more();
        self.start = None;
    }
}

fn waits_by_pictures() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(WAIT_SWITCH).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: the title's next image waits for the last list that showed {} ({WAIT_SWITCH}, off by default)",
            if on { "the pictures it writes over" } else { "a picture, whichever it is" }
        );
        on
    })
}

impl Card<'_> {
    pub(super) fn read_until(&self, pictures: &Pictures, turned_late: bool) -> u64 {
        static TURNS: Turns = Turns::of(WAIT_SWITCH);
        let by_pictures = waits_by_pictures() && !turned_late && TURNS.on();
        let read_at = pictures.uses.read_at.load(Relaxed);
        if by_pictures { read_at } else { self.shown_at.max(read_at) }
    }

    pub(super) fn before_drawing(&self, pictures: &Pictures, turned_late: bool) -> windows::core::Result<()> {
        self.queue.graphics_after_pictures(self.read_until(pictures, turned_late), pictures.uses.read_at.load(Relaxed))
    }
}

impl OwnList {
    pub(super) fn new(host: &Host, kind: D3D12_COMMAND_LIST_TYPE) -> windows::core::Result<OwnList> {
        unsafe {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None)?;
            list.Close()?;
            Ok(OwnList { allocator, list, sent: 0 })
        }
    }
}

impl Presenting {
    pub(super) fn run_on_own_queue(&mut self, host: &Host, written: u64, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Option<Turn> {
        let card = self.card.as_mut()?;
        card.passed(unsafe { self.fence.GetCompletedValue() });
        let finished = card.queue.completed();
        let index = match card.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None => match OwnList::new(host, D3D12_COMMAND_LIST_TYPE_DIRECT) {
                Ok(list) => {
                    card.lists.push(list);
                    card.lists.len() - 1
                }
                Err(e) => {
                    tracing::warn!(error = %e, "frame generation: no host list");
                    return None;
                }
            },
        };
        let queue = card.queue;
        let own = &mut card.lists[index];
        let ran = unsafe {
            (|| -> windows::core::Result<(u64, Turn)> {
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                record(&own.list);
                own.list.Close()?;
                let turn = Turn::for_own_queue();
                let sent = queue.run_generated(&[(&self.fence, written)], &own.list, None)?;
                Ok((sent, turn))
            })()
        };
        match ran {
            Ok((value, turn)) => {
                own.sent = value;
                card.sent = value;
                Some(turn)
            }
            Err(e) => {
                tracing::warn!(error = %e, "frame generation: a list of ours did not run on the swap chain's own queue");
                None
            }
        }
    }

    pub(super) fn catch_up_card(&mut self, host: &Host, frame: u64) {
        while let Some(next) = self.card.as_mut().and_then(|card| card.take_late(frame)) {
            LATE.fetch_add(1, Relaxed);
            if cadence::on() {
                cadence::hold_until(cadence::forced_at(self.cadence, Instant::now()));
            }
            self.show_pending(host, next, true);
            if cadence::on() {
                self.cadence = Cadence::now();
            }
        }
    }

    fn card_due(&mut self, now: Instant) -> Option<Next> {
        let card = self.card.as_ref()?;
        let front = card.waiting.front()?;
        let (written, nth, last, step, by) = (front.written, front.nth, front.last, front.step, front.by);
        let at_once = shown_at_once(card.spaced, front.frame, nth, flip_config::wanted);
        if cadence::on() {
            let made = match self.made {
                Some((value, at)) if value == written => at,
                _ => {
                    if unsafe { self.fence.GetCompletedValue() } < written {
                        return Some(Next::Written(self.fence.clone(), written));
                    }
                    self.made = Some((written, now));
                    now
                }
            };
            let begins = self.middle.series_begins(made, front.pictures.uses.middle.load(Relaxed), step * (last + 1));
            let at = if at_once { made } else { cadence::due_from(self.cadence, [begins, made], nth, last, step, by) };
            return Some(if at > now && self.copies_ahead(front) { Next::Copy } else { Next::At(at) });
        }
        let generated = unsafe { self.fence.GetCompletedValue() };
        Some(match front.due {
            Due::First if generated >= written => Next::At(now),
            Due::First => Next::Written(self.fence.clone(), written),
            Due::Step { after, at } => match card.start {
                Some(start) if start.frame == front.frame => match start.at {
                    Some(began) => Next::At(began + after),
                    None => Next::Start(start.value),
                },
                _ => Next::At(at),
            },
        })
    }

    fn asks_the_card_to_space(&self, pending: &Pending) -> bool {
        cadence::on() && pending.nth == 0 && self.warp_for(&pending.pictures).is_none() && flip_config::wanted()
    }

    fn show_pending(&mut self, host: &Host, pending: Pending, catch_up: bool) {
        let asks = !catch_up && self.asks_the_card_to_space(&pending);
        if asks {
            let pictures = pending.last + 1;
            flip_config::starts(flip_config::Series { pictures, lasts: pending.step * pictures });
        }
        let probe = frame_hold::Probe::new(&pending, catch_up);
        let expected = self.card.as_ref().map(|card| card.queue).zip(pending.place);
        if let Some((queue, place)) = expected {
            queue.sending(place);
        }
        let marks = Marks::Apart(pending.reflex_frame);
        let shown = if self.stands_ready(&pending) {
            let presented = self.present(pending.pictures.kind(pending.shown), false, probe, None, marks);
            Self::seen(&pending.pictures, pending.shown, presented)
        } else {
            self.show_from(host, &pending.pictures, pending.written, pending.shown, false, probe, marks)
        };
        if let Some((queue, place)) = expected {
            queue.gone(place);
        }
        if pending.nth == 0
            && let Some(card) = self.card.as_mut()
        {
            card.spaced = (asks && shown && flip_config::spaced()).then_some(pending.frame);
        }
        if shown
            && matches!(pending.due, Due::First)
            && let Some(card) = self.card.as_mut()
        {
            card.start = Some(Start { frame: pending.frame, value: card.shown_at, at: None });
        }
    }
}

fn shown_at_once(spaced: Option<u64>, frame: u64, nth: u32, wanted: impl FnOnce() -> bool) -> bool {
    match spaced {
        None => false,
        Some(_) if nth == 0 => wanted(),
        Some(of) => of == frame,
    }
}

const CARD_WAIT_MS: u32 = 50;

pub(super) enum Next {
    At(Instant),
    Copy,
    Written(ID3D12Fence, u64),
    Start(u64),
}

pub(super) fn pacer(host: &Host, queue: &PresentQueue) {
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    }
    let event = unsafe { CreateEventW(None, false, false, None) }.ok();
    let timer = super::pacer_timer::PacerTimer::new();
    let mut presenting = held(&PRESENTING);
    while crate::host::swap_chain_queue().is_some() {
        let now = Instant::now();
        let next = presenting.as_mut().and_then(|p| p.card_due(now));
        presenting = match next {
            None => WAITING.wait(presenting).unwrap_or_else(|e| e.into_inner()),
            Some(Next::Copy) => {
                if let Some(p) = presenting.as_mut() {
                    p.copy_ahead(host);
                }
                presenting
            }
            Some(Next::At(at)) if at > now => super::pacer_timer::wait_until(timer.as_ref(), presenting, at),
            Some(Next::At(at)) => {
                if let Some(p) = presenting.as_mut()
                    && let Some(next) = p.card.as_mut().and_then(|card| card.waiting.pop_front())
                {
                    let _zone = coroq_telemetry::zone!("frame generation: show a waiting picture");
                    let (frame, on_screen) = (next.frame, at + next.step * next.nth);
                    let began = if next.shown == Shown::Kept { *held(&next.pictures.uses.began) } else { None };
                    super::pacer_timer::shown(now - at);
                    {
                        let _whole = long_present::begin(long_present::Who::Pacer, frame);
                        p.show_pending(host, next, false);
                    }
                    let spaced = p.card.as_ref().is_some_and(|card| card.spaced == Some(frame));
                    latency::planned(began.filter(|_| spaced), on_screen);
                    if cadence::on() {
                        p.cadence = if spaced { Cadence::shown_at(on_screen, on_screen) } else { Cadence::shown_at(at, Instant::now()) };
                    }
                }
                presenting
            }
            Some(Next::Written(fence, value)) => {
                drop(presenting);
                reached(&fence, value, event);
                held(&PRESENTING)
            }
            Some(Next::Start(value)) => {
                drop(presenting);
                let ran = reached(&queue.fence, value, event);
                let seen = Instant::now();
                let mut presenting = held(&PRESENTING);
                if ran
                    && let Some(start) = presenting.as_mut().and_then(|p| p.card.as_mut()).and_then(|card| card.start.as_mut())
                    && start.value == value
                    && start.at.is_none()
                {
                    start.at = Some(seen);
                }
                presenting
            }
        };
    }
}

pub(in crate::presentation::framegen) fn reached(fence: &ID3D12Fence, value: u64, event: Option<HANDLE>) -> bool {
    unsafe {
        if fence.GetCompletedValue() >= value {
            return true;
        }
        match event {
            Some(event) if fence.SetEventOnCompletion(value, event).is_ok() => {
                WaitForSingleObject(event, CARD_WAIT_MS);
            }
            _ => std::thread::sleep(Duration::from_micros(500)),
        }
        fence.GetCompletedValue() >= value
    }
}

#[cfg(test)]
mod spaced_tests {
    use super::shown_at_once;

    #[test]
    fn only_the_series_the_card_spaces_is_handed_over_at_once() {
        let first = |spaced, wanted| shown_at_once(spaced, 7, 0, || wanted);
        assert!(first(Some(6), true), "the series before was spaced by the card, and this one is to be");
        assert!(!first(Some(6), false), "a turn without it");
        assert!(!first(None, true), "nothing said yet: the engine's own time for the first picture");
        let next = |spaced| shown_at_once(spaced, 7, 1, || panic!("the series has its answer already"));
        assert!(next(Some(7)));
        assert!(!next(Some(6)) && !next(None));
    }
}
