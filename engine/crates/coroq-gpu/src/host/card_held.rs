// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) mod beside;

use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::ID3D12Fence;

use super::Host;
use super::queue_trail::{Fence, QUEUES, Queue};
use crate::diag::hitch::lately;

const SWITCH: &str = "COROQ_CARD_HELD";
const EVERY: Duration = Duration::from_millis(4);
const EVERY_WHILE_HELD: Duration = Duration::from_millis(1);
const MOST_WAITS: usize = 64;
const MOST_SAID: usize = 4;

fn after_us() -> Option<u64> {
    static AFTER: OnceLock<Option<u64>> = OnceLock::new();
    *AFTER.get_or_init(|| after_by(std::env::var(SWITCH).ok().as_deref()))
}

fn after_by(value: Option<&str>) -> Option<u64> {
    value?.trim().parse::<u64>().ok().filter(|&ms| ms > 0).map(|ms| ms * 1000)
}

pub(super) fn on() -> bool {
    after_us().is_some()
}

struct Told {
    name: Fence,
    fence: ID3D12Fence,
    value: u64,
    at: u64,
}

unsafe impl Send for Told {}

impl Told {
    fn reached(&self) -> u64 {
        unsafe { self.fence.GetCompletedValue() }
    }

    fn met(&self) -> bool {
        self.reached() >= self.value
    }
}

struct Given {
    sent: u64,
    waits: VecDeque<Told>,
    pictures: Option<Pictures>,
}

#[derive(Clone, Copy)]
struct Pictures {
    waited: u64,
    read_at: u64,
}

static GIVEN: Mutex<[Given; QUEUES]> =
    Mutex::new([const { Given { sent: 0, waits: VecDeque::new(), pictures: None } }; QUEUES]);

fn given() -> MutexGuard<'static, [Given; QUEUES]> {
    GIVEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn signalled(queue: Queue, name: Fence, value: u64) {
    if queue.own_fence() == Some(name) {
        given()[queue as usize].sent = value;
    }
}

pub(super) fn told_to_wait(queue: Queue, name: Fence, fence: &ID3D12Fence, value: u64) {
    let told = Told { name, fence: fence.clone(), value, at: super::now_us() };
    let waits = &mut given()[queue as usize].waits;
    while waits.front().is_some_and(Told::met) {
        waits.pop_front();
    }
    if waits.len() < MOST_WAITS {
        waits.push_back(told);
    }
}

pub(super) fn writes_over_pictures(waited: u64, read_at: u64) {
    if on() {
        given()[Queue::Graphics as usize].pictures = Some(Pictures { waited, read_at });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Unmet {
    name: Fence,
    value: u64,
    reached: u64,
    ago_us: u64,
    pictures_read_at: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Seen {
    queue: Queue,
    sent: u64,
    done: u64,
    unmet: Vec<Unmet>,
}

fn look(host: &Host, now: u64) -> Vec<Seen> {
    let given = given();
    Queue::ALL
        .into_iter()
        .filter_map(|queue| {
            let Given { sent, waits, pictures } = &given[queue as usize];
            let read_at = |told: &Told| pictures.filter(|p| told.name == Fence::Present && told.value == p.waited).map(|p| p.read_at);
            let done = queue.done(host)?;
            let unmet = waits
                .iter()
                .map(|told| Unmet {
                    name: told.name,
                    value: told.value,
                    reached: told.reached(),
                    ago_us: now.saturating_sub(told.at),
                    pictures_read_at: read_at(told),
                })
                .filter(|unmet| unmet.reached < unmet.value)
                .collect();
            Some(Seen { queue, sent: *sent, done, unmet })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Change {
    Held(u64),
    GoesOn(u64),
}

#[derive(Clone, Copy, Default)]
struct Step {
    done: Option<u64>,
    since: u64,
    held: bool,
}

impl Step {
    fn pass(&mut self, now: u64, done: u64, sent: u64, after: u64) -> Option<Change> {
        if done >= sent || Some(done) != self.done {
            let before = std::mem::replace(self, Step { done: Some(done), since: now, held: false });
            return before.held.then(|| Change::GoesOn(now.saturating_sub(before.since)));
        }
        let still = now.saturating_sub(self.since);
        if self.held || still < after {
            return None;
        }
        self.held = true;
        Some(Change::Held(still))
    }
}

#[derive(Default)]
struct Watch([Step; QUEUES]);

impl Watch {
    fn pass(&mut self, now: u64, seen: &[Seen], after: u64) -> Vec<String> {
        seen.iter()
            .filter_map(|s| Some((s.queue, self.0[s.queue as usize].pass(now, s.done, s.sent, after)?)))
            .map(|(queue, change)| match change {
                Change::Held(us) => {
                    format!("card held: {} has not moved for {:.1} ms; {}", queue.name(), ms(us), state(seen))
                }
                Change::GoesOn(us) => format!("card held: {} goes on after {:.1} ms", queue.name(), ms(us)),
            })
            .collect()
    }

    fn any(&self) -> bool {
        self.0.iter().any(|step| step.held)
    }

    fn stopped(&self, queue: Queue) -> Option<u64> {
        let step = self.0[queue as usize];
        step.held.then_some(step.since)
    }
}

fn ms(us: u64) -> f64 {
    us as f64 / 1000.0
}

fn state(seen: &[Seen]) -> String {
    let mut text = String::new();
    for (i, s) in seen.iter().enumerate() {
        let _ = write!(text, "{}{}", if i == 0 { "" } else { "; " }, s.queue.name());
        if s.done >= s.sent {
            text.push_str(": nothing left to do");
            continue;
        }
        let _ = write!(text, ": at {} of {}", s.done, s.sent);
        if s.unmet.is_empty() {
            text.push_str(", waits for no fence");
        }
        for (i, unmet) in s.unmet.iter().take(MOST_SAID).enumerate() {
            let _ = write!(
                text,
                "{} {} at {}, now at {} (told {:.1} ms ago)",
                if i == 0 { ", waits for" } else { " and" },
                unmet.name.name(),
                unmet.value,
                unmet.reached,
                ms(unmet.ago_us)
            );
            if let Some(at) = unmet.pictures_read_at {
                let _ = write!(text, ", to write over pictures last read at {at}");
            }
        }
        if s.unmet.len() > MOST_SAID {
            let _ = write!(text, " and {} more", s.unmet.len() - MOST_SAID);
        }
    }
    text
}

pub(super) fn start() {
    let Some(after) = after_us() else { return };
    static START: OnceLock<()> = OnceLock::new();
    START.get_or_init(|| {
        tracing::info!(
            target: "coroq_gpu::host",
            after_ms = after / 1000,
            "card held: a line says what the card waits for when a queue does not move, and when it goes on ({SWITCH}, in milliseconds; off by default)"
        );
        lately::keep();
        let watched = std::thread::Builder::new().name("coroq-card-held".into()).spawn(move || {
            let mut watch = Watch::default();
            let mut beside = None;
            loop {
                let mut busy = watch.any();
                if let Some(host) = super::made() {
                    let beside = beside.get_or_insert_with(|| beside::Beside::new(&host.device));
                    let (now, stopped) = (super::now_us(), watch.stopped(Queue::Present));
                    let mut lines = watch.pass(now, &look(host, now), after);
                    if let Some(at) = watch.stopped(Queue::Present).filter(|_| stopped.is_none()) {
                        lines.push(format!("card held: {}", lately::around(at)));
                        if let Ok(beside) = beside {
                            beside.send(now);
                        }
                    }
                    if let Ok(beside) = beside {
                        lines.extend(beside.pass(now));
                        busy = beside.any();
                    }
                    for line in lines {
                        tracing::info!(target: "coroq_gpu::host", "{line}");
                    }
                }
                std::thread::sleep(if busy || watch.any() { EVERY_WHILE_HELD } else { EVERY });
            }
        });
        if let Err(error) = watched {
            tracing::warn!(target: "coroq_gpu::host", %error, "card held: the thread that watches the queues could not start");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::submission::queue::host_queues::GRAPHICS;

    #[test]
    fn a_queue_is_held_once_it_has_work_and_does_not_move() {
        let mut step = Step::default();
        let mut pass = |now, done, sent| step.pass(now, done, sent, 30_000);
        assert_eq!(pass(900_000, 5, 6), None, "the count starts at the first look");
        assert_eq!(pass(929_999, 5, 6), None);
        assert_eq!(pass(930_000, 5, 6), Some(Change::Held(30_000)));
        let mut step = Step::default();
        let mut pass = |now, done, sent| step.pass(now, done, sent, 30_000);
        assert_eq!(pass(1_000, 5, 5), None);
        assert_eq!(pass(90_000, 5, 5), None, "an idle queue is not held, however long");
        assert_eq!(pass(94_000, 5, 6), None);
        assert_eq!(pass(119_999, 5, 7), None);
        assert_eq!(pass(120_000, 5, 7), Some(Change::Held(30_000)));
        assert_eq!(pass(130_000, 5, 8), None, "said once");
        assert_eq!(pass(145_500, 6, 8), Some(Change::GoesOn(55_500)));
        assert_eq!(pass(170_000, 6, 8), None);
        assert_eq!(pass(174_000, 7, 8), None, "a step in time starts the count again");
        assert_eq!(pass(203_999, 7, 8), None);
        assert_eq!(pass(204_000, 7, 8), Some(Change::Held(30_000)));
        assert_eq!(pass(210_000, u64::MAX, 8), Some(Change::GoesOn(36_000)), "a lost card holds nothing");
        assert_eq!([None, Some("0"), Some("x"), Some(" 30 ")].map(after_by), [None, None, None, Some(30_000)]);
    }

    #[test]
    fn the_line_says_what_each_queue_waits_for() {
        let unmet = |name, value, reached, ago_us| Unmet { name, value, reached, ago_us, pictures_read_at: None };
        let seen = [
            Seen {
                queue: Queue::Graphics,
                sent: 41,
                done: 34,
                unmet: vec![unmet(Fence::Present, 9, 7, 38_200), unmet(Fence::Other, 3, 2, 1_000)],
            },
            Seen { queue: Queue::Copy, sent: 12, done: 12, unmet: Vec::new() },
            Seen { queue: Queue::Present, sent: 10, done: 7, unmet: Vec::new() },
        ];
        assert_eq!(
            state(&seen),
            "the graphics queue: at 34 of 41, waits for the present queue's fence at 9, now at 7 (told 38.2 ms ago) and another fence at 3, \
             now at 2 (told 1.0 ms ago); the copy queue: nothing left to do; the present queue: at 7 of 10, waits for no fence"
        );
        let over = Unmet { pictures_read_at: Some(6), ..unmet(Fence::Present, 9, 7, 38_200) };
        assert_eq!(
            state(&[Seen { queue: Queue::Graphics, sent: 41, done: 34, unmet: vec![over] }]),
            "the graphics queue: at 34 of 41, waits for the present queue's fence at 9, now at 7 (told 38.2 ms ago), to write over \
             pictures last read at 6"
        );
        let many = [Seen { queue: Queue::Graphics, sent: 2, done: 1, unmet: vec![unmet(Fence::Copy, 5, 4, 0); 6] }];
        assert!(state(&many).ends_with(" and 2 more"), "{}", state(&many));
    }

    #[test]
    fn a_queue_told_to_wait_is_seen_held_until_the_fence_is_reached() {
        if !is_the_child() {
            in_a_process_of_its_own(
                module_path!(),
                "a_queue_told_to_wait_is_seen_held_until_the_fence_is_reached",
                true,
            );
            return;
        }
        unsafe { std::env::set_var(SWITCH, "600000") };
        crate::host::install_warp();
        let host = crate::host::host().expect("the host");
        let gate: ID3D12Fence =
            unsafe { host.device.CreateFence(0, windows::Win32::Graphics::Direct3D12::D3D12_FENCE_FLAG_NONE) }
                .expect("a gate");
        let on = &host.queues[GRAPHICS];
        let own = &host.fences[GRAPHICS];
        let first = unsafe { own.GetCompletedValue() } + 1;
        host.hold_queue(GRAPHICS, &gate, 1);
        crate::host::issue::signal(on, own, first, "the test's signal").expect("a signal");
        crate::host::issue::drain(crate::host::issue::Why::Present);
        let mut watch = Watch::default();
        assert_eq!(watch.pass(1_000, &look(host, 1_000), 30_000), Vec::<String>::new());
        let held = watch.pass(31_000, &look(host, 31_000), 30_000);
        let [line] = held.as_slice() else { panic!("{held:?}") };
        let wanted = format!(
            "card held: the graphics queue has not moved for 30.0 ms; the graphics queue: at {} of {first}, waits for another fence at 1, now at 0 (told ",
            first - 1
        );
        assert!(line.starts_with(&wanted), "{line}");
        assert!(watch.any());
        unsafe { gate.Signal(1) }.expect("the gate opens");
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while unsafe { own.GetCompletedValue() } < first {
            assert!(std::time::Instant::now() < until, "the queue goes on");
            std::thread::sleep(Duration::from_micros(200));
        }
        assert_eq!(
            watch.pass(40_000, &look(host, 40_000), 30_000),
            ["card held: the graphics queue goes on after 39.0 ms"]
        );
        assert!(!watch.any());
        assert!(look(host, 41_000).iter().all(|seen| seen.unmet.is_empty()), "no wait is left");
    }
}
