// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod faults;

use std::collections::{HashMap, VecDeque};
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FENCE_FLAG_NONE, ID3D12CommandList, ID3D12CommandQueue, ID3D12Device, ID3D12Fence,
};
use windows::core::Interface;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

pub(crate) const SWITCH: &str = "COROQ_SENDS_ALONE_MS";
const PATIENCE: Duration = Duration::from_secs(20);
const OWN: &str = "a list of the layer's own";
const REMEMBERED: usize = 6;
const LOOKED_AT_EVERY: Duration = Duration::from_micros(500);
const SETTLED_AFTER: Duration = Duration::from_micros(500);
const SAID_AFTER: Duration = Duration::from_secs(10);
const JUDGED_AFTER: Duration = Duration::from_secs(5);
const TOLD_WITHIN: Duration = Duration::from_secs(30);
const STANDS_LOOKED_AT_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sends {
    pub lists: u64,
    pub time: Duration,
    pub longest: Duration,
    pub of: String,
}

impl Sends {
    fn add(&mut self, took: Duration, of: &str) {
        self.lists += 1;
        self.time += took;
        if took > self.longest {
            self.longest = took;
            of.clone_into(&mut self.of);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    TooLong = 40,
    Lost = 41,
    Endless = 42,
}

const INCOMPLETE: u32 = 43;

#[derive(Clone)]
struct Known {
    of: String,
    marker: u32,
    notes: String,
}

struct One {
    number: u64,
    alike: u64,
    of: String,
    began: Instant,
    took: Option<Duration>,
}

#[derive(Default)]
struct Trail {
    last: VecDeque<One>,
    by_name: HashMap<String, u64>,
    sent: u64,
}

impl Trail {
    fn begun(&mut self, of: &str, began: Instant) {
        self.sent += 1;
        let alike = self.by_name.entry(of.to_owned()).or_default();
        *alike += 1;
        if self.last.len() == REMEMBERED {
            self.last.pop_front();
        }
        self.last.push_back(One { number: self.sent, alike: *alike, of: of.to_owned(), began, took: None });
    }

    fn ended(&mut self, took: Duration) {
        if let Some(one) = self.last.back_mut() {
            one.took = Some(took);
        }
    }

    fn stands(&self, most: Duration, now: Instant) -> Option<&One> {
        self.last.back().filter(|one| one.took.is_none() && now.saturating_duration_since(one.began) > most)
    }

    fn told(&self, now: Instant) -> String {
        let mut text = String::new();
        let ms = |time: Duration| time.as_secs_f64() * 1e3;
        for one in self.last.iter().rev() {
            let since = now.saturating_duration_since(one.began);
            let state = one.took.map_or_else(
                || format!("running for {:.2} ms", ms(since)),
                |took| format!("ran {:.2} ms, ended {:.2} ms before", ms(took), ms(since.saturating_sub(took))),
            );
            let _ = write!(text, "; list {} ({state}), number {} of {}", one.number, one.alike, one.of);
        }
        text
    }
}

struct Gate {
    queue: usize,
    device: ID3D12Device,
    fence: ID3D12Fence,
    value: Mutex<u64>,
    trail: Mutex<Trail>,
}

unsafe impl Send for Gate {}
unsafe impl Sync for Gate {}

static GATES: Mutex<Vec<&'static Gate>> = Mutex::new(Vec::new());
static NAMES: Mutex<Option<HashMap<usize, Known>>> = Mutex::new(None);
static SENDS: Mutex<Option<Sends>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn limit_of(value: Option<&str>) -> Option<Duration> {
    value?.trim().parse().ok().filter(|&ms| ms > 0).map(Duration::from_millis)
}

fn limit() -> Option<Duration> {
    static LIMIT: OnceLock<Option<Duration>> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = limit_of(std::env::var(SWITCH).ok().as_deref());
        if let Some(limit) = limit {
            tracing::info!(
                target: "coroq_gpu::host",
                limit_ms = limit.as_millis() as u64,
                "sends alone, for tests: each list goes to the card by itself and is waited for; one that runs longer \
                 than this ends the program before the next is sent ({SWITCH})"
            );
        }
        limit
    })
}

pub(super) fn on() -> bool {
    limit().is_some()
}

fn patience(limit: Duration) -> Duration {
    PATIENCE.max(limit * 2)
}

fn judged(
    done: u64,
    value: u64,
    took: Duration,
    limit: Duration,
    lost: impl FnOnce() -> bool,
) -> Option<Result<(), Fault>> {
    match done {
        u64::MAX => Some(Err(Fault::Lost)),
        _ if done >= value && lost() => Some(Err(Fault::Lost)),
        _ if done >= value => Some(if took > limit { Err(Fault::TooLong) } else { Ok(()) }),
        _ if took > patience(limit) => Some(Err(Fault::Endless)),
        _ => None,
    }
}

fn gate_of(queue: &ID3D12CommandQueue) -> windows::core::Result<&'static Gate> {
    let mut gates = lock(&GATES);
    let name = queue.as_raw() as usize;
    if let Some(gate) = gates.iter().find(|gate| gate.queue == name) {
        return Ok(gate);
    }
    let mut device: Option<ID3D12Device> = None;
    unsafe { queue.GetDevice(&mut device)? };
    let device = device.ok_or_else(windows::core::Error::from_thread)?;
    let fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE)? };
    let gate: &'static Gate =
        Box::leak(Box::new(Gate { queue: name, device, fence, value: Mutex::new(0), trail: Mutex::default() }));
    gates.push(gate);
    watched(gate);
    Ok(gate)
}

impl Gate {
    fn lost(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

fn last_sends() -> String {
    let now = Instant::now();
    let mut text = String::new();
    for (i, gate) in lock(&GATES).iter().enumerate() {
        let _ = write!(text, ". Queue {i}, newest first{}", lock(&gate.trail).told(now));
    }
    text
}

fn watched(gate: &'static Gate) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if software() {
            faults::watch();
        }
        let watch = move || {
            let (mut looked, mut before) = (Instant::now(), None);
            while !gate.lost() {
                std::thread::sleep(LOOKED_AT_EVERY);
                if looked.elapsed() > STANDS_LOOKED_AT_EVERY {
                    ends_what_stands(&mut before);
                    looked = Instant::now();
                }
            }
            while STOPPED.load(Ordering::Acquire) {
                std::thread::sleep(PATIENCE);
            }
            ended_lost("the card was lost")
        };
        if let Err(error) = std::thread::Builder::new().name("coroq-sends-alone".into()).spawn(watch) {
            tracing::warn!(target: "coroq_gpu::host", %error, "sends alone: a card lost between two lists goes unseen");
        }
    });
}

type Standing = (usize, u64);

fn still_stands(before: &mut Option<Standing>, now: Option<Standing>) -> bool {
    std::mem::replace(before, now) == now && now.is_some()
}

fn ends_what_stands(before: &mut Option<Standing>) {
    let Some(most) = limit().map(|limit| patience(limit) + JUDGED_AFTER) else { return };
    let now = Instant::now();
    let gates = lock(&GATES).clone();
    let stands = gates.iter().find_map(|gate| {
        let trail = lock(&gate.trail);
        trail.stands(most, now).map(|one| ((gate.queue, one.number), one.began, one.of.clone()))
    });
    if !still_stands(before, stands.as_ref().map(|(at, ..)| *at)) {
        return;
    }
    if let Some((_, began, of)) = stands {
        ends_within(TOLD_WITHIN, Fault::Endless as u32);
        let since = now.saturating_duration_since(began).as_secs_f64();
        let what = format!("a list was neither sent nor ended after {since:.1} s: a thread waits for another");
        ended(Fault::Endless as u32, &format!("sends alone: {what}; nothing more is sent. The list: {of}{}", last_sends()))
    }
}

fn ends_within(most: Duration, code: u32) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let ends = move || {
            std::thread::sleep(most);
            unsafe { TerminateProcess(GetCurrentProcess(), code) };
        };
        if std::thread::Builder::new().name("coroq-sends-alone-end".into()).spawn(ends).is_err() {
            unsafe { TerminateProcess(GetCurrentProcess(), code) };
        }
    });
}

fn ran(queue: &ID3D12CommandQueue, limit: Duration, of: &str, send: impl FnOnce()) -> (Duration, Result<(), Fault>) {
    let Ok(gate) = gate_of(queue) else { return (Duration::ZERO, Err(Fault::Lost)) };
    let mut value = lock(&gate.value);
    *value += 1;
    let began = Instant::now();
    lock(&gate.trail).begun(of, began);
    send();
    if unsafe { queue.Signal(&gate.fence, *value) }.is_err() {
        return (began.elapsed(), Err(Fault::Lost));
    }
    loop {
        let done = unsafe { gate.fence.GetCompletedValue() };
        let took = began.elapsed();
        if let Some(end) = judged(done, *value, took, limit, || settled_lost(gate)) {
            lock(&gate.trail).ended(took);
            return (took, end);
        }
        std::thread::yield_now();
    }
}

fn settled_lost(gate: &Gate) -> bool {
    let reached = Instant::now();
    while software() && reached.elapsed() < SETTLED_AFTER {
        std::thread::yield_now();
    }
    gate.lost()
}

fn ended(code: u32, said: &str) -> ! {
    ends_within(TOLD_WITHIN, code);
    static ENDING: AtomicBool = AtomicBool::new(false);
    while ENDING.swap(true, Ordering::AcqRel) {
        std::thread::sleep(PATIENCE);
    }
    tracing::error!(target: "coroq_gpu::host", "{said}");
    coroq_base::logging::flush();
    eprintln!("{said}");
    if software() {
        crate::pipeline::save_pipeline_cache();
    }
    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    std::process::abort()
}

fn ended_lost(what: &str) -> ! {
    ends_within(TOLD_WITHIN, Fault::Lost as u32);
    let sends = last_sends();
    let found = crate::host::made()
        .map_or_else(String::new, |host| host.removal_data(&[], super::mesh_trail::Scope::Flights(&[])));
    let faults = faults::told();
    ended(Fault::Lost as u32, &format!("sends alone: {what}; nothing more is sent{sends}{found}{faults}"))
}

static STOPPED: AtomicBool = AtomicBool::new(false);

fn ended_stopped(queue: &ID3D12CommandQueue, what: &str, notes: &str) -> ! {
    STOPPED.store(true, Ordering::Release);
    let began = Instant::now();
    while gate_of(queue).is_ok_and(|gate| !gate.lost()) && began.elapsed() < SAID_AFTER {
        std::thread::sleep(LOOKED_AT_EVERY);
    }
    let pass = crate::diag::gpu_markers::lost_pass().unwrap_or_default();
    ended_lost(&format!("{what} and signalled its end all the same. {pass}. The list's notes: {notes}"))
}

fn ended_alone(fault: Fault, took: Duration, limit: Duration, of: &str) -> ! {
    let took = took.as_secs_f64() * 1e3;
    let what = match fault {
        Fault::TooLong => format!("a list ran {took:.1} ms on the card, over the {} ms allowed", limit.as_millis()),
        Fault::Lost => ended_lost(&format!("the card was lost {took:.1} ms after a list was sent")),
        Fault::Endless => format!("a list did not end in {took:.1} ms"),
    };
    ended(fault as u32, &format!("sends alone: {what}; nothing more is sent. The list: {of}"))
}

pub(crate) fn software() -> bool {
    let adapter = crate::host::made().and_then(|host| host.adapter.as_ref());
    let desc = adapter.and_then(|adapter| unsafe { adapter.GetDesc1() }.ok());
    desc.is_some_and(|desc| super::adapter::software(&desc))
}

fn may_hang(without: u64, software: impl FnOnce() -> bool) -> bool {
    without > 0 && !software()
}

fn whole() {
    let without = crate::tape::without_their_program();
    if may_hang(without, software) {
        ended(
            INCOMPLETE,
            &format!(
                "frame replay: {without} draws or dispatches went without their program, refused or not made in time; \
                 what they should have written stays as it was, a dispatch that reads it can run without end, and so \
                 nothing more is sent to the card"
            ),
        );
    }
}

pub(super) fn sent(
    queue: &ID3D12CommandQueue,
    lists: &[Option<ID3D12CommandList>],
    mut send: impl FnMut(&[Option<ID3D12CommandList>]),
) {
    if crate::tape::nothing_sent() {
        return;
    }
    whole();
    let Some(limit) = limit() else { return send(lists) };
    for one in lists.chunks(1) {
        let known = one[0].as_ref().and_then(|list| lock(&NAMES).as_ref()?.get(&(list.as_raw() as usize)).cloned());
        let Known { of, marker, notes } =
            known.unwrap_or_else(|| Known { of: OWN.to_owned(), marker: 0, notes: String::new() });
        let (took, end) = ran(queue, limit, &of, || send(one));
        if took > limit / 8 {
            tracing::info!(target: "coroq_gpu::host", ms = took.as_millis() as u64, of, "sends alone: a long one");
        }
        lock(&SENDS).get_or_insert_default().add(took, &of);
        if let Err(fault) = end {
            ended_alone(fault, took, limit, &of);
        }
        if let Some(what) = crate::diag::gpu_markers::unfinished(marker) {
            ended_stopped(queue, what, &notes);
        }
    }
}

pub(super) fn named(list: &ID3D12CommandList, of: &super::HostList) {
    if limit().is_some() {
        let known = Known {
            of: super::removal::pipelines(of),
            marker: of.markers.list.load(Ordering::Relaxed),
            notes: super::removal::notes(of),
        };
        lock(&NAMES).get_or_insert_default().insert(list.as_raw() as usize, known);
    }
}

pub(crate) fn sends() -> Option<Sends> {
    limit()?;
    lock(&NAMES).take();
    Some(lock(&SENDS).take().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_a_number_of_milliseconds() {
        assert_eq!(limit_of(None), None);
        assert_eq!(limit_of(Some("0")), None);
        assert_eq!(limit_of(Some("long")), None);
        assert_eq!(limit_of(Some(" 500 ")), Some(Duration::from_millis(500)));
    }

    #[test]
    fn a_list_is_judged_by_its_end() {
        let (limit, short, long) = (Duration::from_millis(500), Duration::from_millis(499), Duration::from_millis(501));
        let judged = |done, took, limit| judged(done, 7, took, limit, || false);
        assert_eq!(judged(6, short, limit), None);
        assert_eq!(judged(6, long, limit), None, "still running: its end is waited for");
        assert_eq!(judged(7, short, limit), Some(Ok(())));
        assert_eq!(judged(7, long, limit), Some(Err(Fault::TooLong)));
        assert_eq!(judged(u64::MAX, short, limit), Some(Err(Fault::Lost)));
        assert_eq!(judged(6, PATIENCE + short, limit), Some(Err(Fault::Endless)));
        assert_eq!(judged(6, PATIENCE + short, PATIENCE), None, "a longer limit gives more time");
        assert_eq!(super::judged(7, 7, short, limit, || true), Some(Err(Fault::Lost)), "its fence may be reached all the same");
    }

    #[test]
    fn a_list_that_stands_is_the_last_one_begun_seen_twice() {
        let (mut trail, began) = (Trail::default(), Instant::now());
        let (most, later) = (Duration::from_secs(25), began + Duration::from_secs(30));
        let stands = |trail: &Trail, now| trail.stands(most, now).map(|one| (7, one.number));
        assert_eq!(stands(&trail, later), None);
        trail.begun("a", began);
        assert_eq!((stands(&trail, began + most), stands(&trail, later)), (None, Some((7, 1))));
        let mut before = None;
        assert!(!still_stands(&mut before, stands(&trail, later)), "the program may just have been let go on after a rest");
        trail.ended(Duration::from_millis(1));
        assert!(!still_stands(&mut before, stands(&trail, later)));
        trail.begun("b", began);
        assert!(!still_stands(&mut before, stands(&trail, later)));
        trail.ended(Duration::from_millis(1));
        trail.begun("c", began);
        assert!(!still_stands(&mut before, stands(&trail, later)), "another list than the one seen before");
        assert!(still_stands(&mut before, stands(&trail, later)));
    }

    #[test]
    fn the_program_ends_by_itself_when_a_send_waits_for_a_lock_for_ever() {
        use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

        if !is_the_child() {
            let name = "the_program_ends_by_itself_when_a_send_waits_for_a_lock_for_ever";
            let output = a_process_for(module_path!(), name, true).env(SWITCH, "1000").output().expect("a process of its own");
            let said = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(Fault::Endless as i32), "{said}");
            assert!(said.contains("neither sent nor ended after") && said.contains("a thread waits for another"), "{said}");
            return;
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a card");
        let list = host.new_list().expect("a list");
        list.close();
        host.execute(&[&list]);
        let gate = lock(&GATES)[0];
        std::thread::spawn(move || {
            let queue = host.graphics().0;
            drop(ran(queue, Duration::from_secs(1), "the one that stands", || loop {
                std::thread::park();
            }));
        });
        std::thread::sleep(patience(Duration::from_secs(1)) + JUDGED_AFTER * 4);
        panic!("the program still runs: {}", lock(&gate.trail).told(Instant::now()));
    }

    #[test]
    fn a_list_of_the_title_and_one_of_ours_sent_together_do_not_wait_for_each_other() {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        use windows::Win32::Graphics::Direct3D12::*;

        const NAME: &str = "a_list_of_the_title_and_one_of_ours_sent_together_do_not_wait_for_each_other";
        const TIMES: u64 = 400;
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, true, &[(SWITCH, "10000")]);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a card");
        let (the_title, ended) = std::sync::mpsc::channel();
        let ours = the_title.clone();
        std::thread::spawn(move || {
            for _ in 0..TIMES {
                let list = host.new_list().expect("a list");
                list.close();
                host.execute(&[&list]);
            }
            the_title.send(()).expect("heard");
        });
        std::thread::spawn(move || unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.Close().expect("closed");
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            for value in 1..=TIMES {
                host.run_own(&list, &fence, value).expect("sent");
                fence.SetEventOnCompletion(value, Default::default()).expect("it ends");
            }
            ours.send(()).expect("heard");
        });
        for _ in 0..2 {
            ended.recv_timeout(PATIENCE * 2).expect("one thread holds the queue's turn, the other the lever's");
        }
        assert!(sends().expect("the lever is on").lists >= 2 * TIMES);
    }

    #[test]
    fn a_replay_that_leaves_a_draw_out_stops_before_a_true_card() {
        assert!(may_hang(1, || false));
        assert!(!may_hang(1, || true), "the software card is ended by its program alone");
        assert!(!may_hang(0, || panic!("the card is asked what it is at every send")));
    }

    #[test]
    fn the_last_lists_of_a_queue_are_told_newest_first() {
        let (mut trail, began) = (Trail::default(), Instant::now());
        for of in ["a", "b", "a", "c", "d", "e", "f", "a"] {
            trail.begun(of, began);
            trail.ended(Duration::from_millis(1));
        }
        trail.begun("b", began);
        let told = trail.told(began + Duration::from_millis(3));
        assert!(told.starts_with("; list 9 (running for 3.00 ms), number 2 of b; list 8 (ran 1.00 ms, ended 2.00 ms before), number 3 of a"));
        assert!(told.ends_with("number 1 of c") && told.matches("; list ").count() == REMEMBERED);
    }

    #[test]
    fn the_longest_list_keeps_its_name() {
        let mut sends = Sends::default();
        for (ms, of) in [(2, "a"), (9, "b"), (4, "c"), (9, "d")] {
            sends.add(Duration::from_millis(ms), of);
        }
        assert_eq!((sends.lists, sends.time.as_millis(), sends.longest.as_millis(), sends.of.as_str()), (4, 24, 9, "b"));
    }
}
