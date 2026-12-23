// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::network::{ROUND, Scene, Work, card_of, queue};
use super::starts::{a_second, share, ticks};
use super::*;

const COPIED: u64 = 2560 * 1440 * 4;
const LOADS: usize = 12;
const COPIES: usize = 64;
const KEPT: usize = 16;
const LATE_MS: [f64; 5] = [1.0, 2.0, 5.0, 15.0, 30.0];
const WAYS: [&str; 5] = [
    "nothing",
    "a signal on its own queue",
    "a small list on another graphics queue of high priority",
    "a small list on a compute queue of high priority",
    "a small list on each of these two queues",
];
const STEPS: [&str; 6] = [
    "begins",
    "waits for an old one to land",
    "sleeps until its time",
    "sends",
    "looks at the one it sent",
    "gives a small list",
];
const PATIENCE: [Duration; 2] = [Duration::from_millis(300), Duration::from_secs(10)];
const AGAIN: Duration = Duration::from_millis(150);
const GIVEN_AGAIN: Duration = Duration::from_millis(200);
const GIVEN_FOR: Duration = Duration::from_secs(1);
const SAID_EVERY: Duration = Duration::from_secs(10);
const STOOD: i32 = 9;
const CASE: &str = "COROQ_COST_TURNS";

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Free,
    Behind,
    Memory,
    Crossed,
    First,
    Woken,
    Called,
    Alone,
    Together,
    Later,
}

impl Case {
    fn waits(self) -> bool {
        matches!(self, Case::Behind | Case::Crossed) || self.long() && self != Case::Woken
    }

    fn long(self) -> bool {
        matches!(self, Case::Woken | Case::Called | Case::Alone) || self.as_in_the_game()
    }

    fn as_in_the_game(self) -> bool {
        matches!(self, Case::Together | Case::Later)
    }

    fn ways(self) -> &'static [usize] {
        match self {
            Case::Woken | Case::Called => &[0, 1, 2, 3],
            Case::Together | Case::Later => &[4],
            _ => &[],
        }
    }

    fn late(self) -> Duration {
        Duration::from_micros(match self {
            Case::Together => 2500,
            Case::Later => 5000,
            _ => 1500,
        })
    }
}

const CASES: [(Case, &str, &str); 10] = [
    (Case::Free, "a", "a copy that waits for nothing"),
    (Case::Behind, "b", "a copy behind the last signal of the loaded queue"),
    (Case::Memory, "c", "a copy that waits for nothing, a thread making memory and letting it go"),
    (Case::Crossed, "d", "a copy behind the last signal of the loaded queue, which waits for every second copy"),
    (Case::First, "e", "a copy that waits for nothing, and the loaded queue waits for each behind the work it has"),
    (Case::Woken, "f", "a copy that waits for nothing beside lists twice as long, and what is given once it is late"),
    (Case::Called, "g", "the same copy behind the last signal of the loaded queue"),
    (Case::Alone, "h", "as g, and nothing is ever given"),
    (Case::Together, "i", "as g, and a copy not done 2.5 ms after it is sent has a small list given to both queues, once"),
    (Case::Later, "j", "as i after 5 ms, then again every 200 ms while the copy stays, for a second at most"),
];

struct Ring {
    lists: Vec<Side>,
    _times: ID3D12QueryHeap,
    read: ID3D12Resource,
    fence: ID3D12Fence,
    from: [u64; 2],
}

struct Sent {
    at: i64,
    called: i64,
    behind: usize,
    given: Option<(usize, i64)>,
}

struct Beside {
    own: ID3D12CommandQueue,
    fence: ID3D12Fence,
    lists: [(Side, ID3D12Resource); 2],
    ways: &'static [usize],
    count: usize,
    given: [u64; 3],
}

fn small(bench: &Bench, queue: &ID3D12CommandQueue) -> (Side, ID3D12Resource) {
    let written = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, 64 << 10);
    let side = bench.on(queue.clone(), &|l| unsafe {
        l.SetComputeRootSignature(&bench.root);
        l.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
        l.SetComputeRootUnorderedAccessView(4, written.GetGPUVirtualAddress());
        l.SetPipelineState(&bench.groups);
        l.Dispatch(16, 1, 1);
    });
    (side, written)
}

fn send(side: &Side, turn: u64) {
    unsafe {
        side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
        side.queue.Signal(&side.done, turn).expect("signalled");
    }
}

impl Beside {
    fn new(bench: &Bench, own: &ID3D12CommandQueue, queues: &[ID3D12CommandQueue; 2], ways: &'static [usize]) -> Self {
        let lists = queues.each_ref().map(|queue| small(bench, queue));
        let fence = unsafe { bench.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        Self { own: own.clone(), fence, lists, ways, count: 0, given: [0; 3] }
    }

    fn give(&mut self, seen: &Seen) -> Option<(usize, i64)> {
        let way = self.ways[self.count % self.ways.len()];
        let taken = [way == 1, way == 2 || way == 4, way == 3 || way == 4];
        let busy = |i: usize| unsafe { self.lists[i].0.done.GetCompletedValue() } < self.given[i + 1];
        if (0..self.lists.len()).any(|i| taken[i + 1] && busy(i)) {
            return None;
        }
        self.count += 1;
        let at = ticks();
        for i in (0..taken.len()).filter(|&i| taken[i]) {
            self.given[i] += 1;
            if i == 0 {
                unsafe { self.own.Signal(&self.fence, self.given[0]) }.expect("signalled");
            } else {
                send(&self.lists[i - 1].0, self.given[i]);
                seen.works[i - 1].store(self.given[i], Ordering::Relaxed);
            }
        }
        Some((way, at))
    }

    fn rest(&self) {
        for ((side, _), given) in self.lists.iter().zip(&self.given[1..]) {
            unsafe { side.done.SetEventOnCompletion(*given, HANDLE::default()) }.expect("landed");
        }
    }
}

#[derive(Default)]
struct Seen {
    sent: [AtomicU64; 2],
    doing: [AtomicUsize; 2],
    behind: AtomicU64,
    works: [AtomicU64; 2],
}

impl Seen {
    fn does(&self, who: usize, step: usize) {
        self.doing[who].store(step, Ordering::Relaxed);
    }

    fn sends(&self, who: usize, all: u64) {
        self.sent[who].store(all, Ordering::Release);
    }
}

struct Watch<'a> {
    rings: [(&'a str, &'a Ring); 2],
    seen: &'a Seen,
    given: Vec<ID3D12Fence>,
    fence: ID3D12Fence,
    sides: Vec<(&'a str, Side, ID3D12Resource)>,
    asked: [AtomicU64; 5],
    patience: Duration,
    most: Duration,
}

impl<'a> Watch<'a> {
    fn state(&self) -> String {
        let at = |fence: &ID3D12Fence| unsafe { fence.GetCompletedValue() };
        let each: Vec<String> = (0..self.rings.len())
            .map(|i| {
                let ((name, ring), sent) = (self.rings[i], self.seen.sent[i].load(Ordering::Acquire));
                let step = STEPS[self.seen.doing[i].load(Ordering::Relaxed)];
                format!("{name} has done {} of {sent}, its thread {step}", at(&ring.fence))
            })
            .collect();
        let given: Vec<String> = ["graphics", "compute"]
            .iter()
            .zip(self.given.iter().zip(&self.seen.works))
            .map(|(name, (fence, works))| format!("{name} {} of {}", at(fence), works.load(Ordering::Relaxed)))
            .collect();
        let asked = self.sides.iter().zip(&self.asked);
        let asked: Vec<String> =
            asked.map(|((_, side, _), sent)| format!("{} of {}", at(&side.done), sent.load(Ordering::Relaxed))).collect();
        let given = if given.is_empty() { "none given".to_owned() } else { given.join(", ") };
        let card = match unsafe { self.device().GetDeviceRemovedReason() } {
            Ok(()) => "answers".to_owned(),
            Err(e) => format!("is lost ({e})"),
        };
        format!(
            "{}; the last copy waits for {} of the loaded queue; small lists done of those given: {given}; the watcher's own: \
             {}; the card {card}",
            each.join("; "),
            self.seen.behind.load(Ordering::Relaxed),
            asked.join(", "),
        )
    }

    fn device(&self) -> ID3D12Device {
        let mut device: Option<ID3D12Device> = None;
        unsafe { self.fence.GetDevice(&mut device) }.expect("the device");
        device.expect("the device")
    }

    fn goes_on(&self, ring: &Ring, at: u64) -> Option<f64> {
        let from = Instant::now();
        while from.elapsed() < AGAIN {
            if unsafe { ring.fence.GetCompletedValue() } != at {
                return Some(from.elapsed().as_secs_f64() * 1e3);
            }
            std::thread::sleep(Duration::from_micros(200));
        }
        None
    }

    fn stood(&self, which: usize, at: u64) -> String {
        let (name, ring) = self.rings[which];
        println!("  {name} stands for {:?}: {}", self.patience, self.state());
        if let Some(ms) = self.goes_on(ring, at) {
            return format!("it goes on by itself {ms:.1} ms later");
        }
        let both = if self.given.is_empty() { Vec::new() } else { vec![0, 1] };
        let both = ("a small list on each of the two queues of high priority".to_owned(), both);
        let mut ways = vec![both.clone(), both.clone(), ("a signal of its own".to_owned(), Vec::new())];
        ways.extend(self.sides.iter().enumerate().map(|(i, (name, ..))| ((*name).to_owned(), vec![i])));
        ways.push(both);
        for (turn, (way, sides)) in ways.into_iter().enumerate() {
            if sides.is_empty() && !way.starts_with("a signal") {
                continue;
            }
            if sides.is_empty() {
                unsafe { ring.queue().Signal(&self.fence, 1 + turn as u64) }.expect("signalled");
            }
            for i in sides {
                let (side, sent) = (&self.sides[i].1, &self.asked[i]);
                if unsafe { side.done.GetCompletedValue() } >= sent.load(Ordering::Relaxed) {
                    send(side, 1 + sent.fetch_add(1, Ordering::Relaxed));
                }
            }
            if let Some(ms) = self.goes_on(ring, at) {
                return format!("it goes on {ms:.2} ms after {way}, try {}", turn + 1);
            }
            println!("  not by {way}: {}", self.state());
        }
        let waited = self.rings[0].1;
        unsafe { waited.fence.Signal(waited.fence.GetCompletedValue()) }.expect("signalled");
        match self.goes_on(ring, at) {
            Some(ms) => format!("it goes on {ms:.2} ms after the processor signals again the value it waits for"),
            None => "nothing wakes it".to_owned(),
        }
    }

    fn keep(&self, over: &AtomicBool) {
        let start = Instant::now();
        let mut moved = self.rings.map(|_| (u64::MAX, start));
        let (mut longest, mut next) = ([Duration::ZERO; 2], Duration::from_secs(1));
        while !over.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(2));
            for (which, (_, ring)) in self.rings.iter().enumerate() {
                let (at, sent) = (unsafe { ring.fence.GetCompletedValue() }, self.seen.sent[which].load(Ordering::Acquire));
                if at != moved[which].0 || at >= sent {
                    moved[which] = (at, Instant::now());
                }
                let stood = moved[which].1.elapsed();
                longest[which] = longest[which].max(stood);
                if stood > self.patience {
                    let after = start.elapsed().as_secs_f64();
                    println!("  after {after:.1} s: {}; the program ends", self.stood(which, at));
                    std::process::exit(STOOD);
                }
            }
            if start.elapsed() > self.most {
                println!("  still at it after {:?}, the program ends: {}", self.most, self.state());
                std::process::exit(STOOD);
            }
            if start.elapsed() > next {
                next += SAID_EVERY;
                let [loaded, copied] = longest.map(|stood| stood.as_millis());
                let (at, state) = (start.elapsed().as_secs(), self.state());
                println!("  at {at} s, longest without a step, ms: the loaded queue {loaded}, the copies' {copied}; {state}");
            }
        }
    }
}

fn clocks(queue: &ID3D12CommandQueue) -> [u64; 2] {
    let mut both = [0; 2];
    let [card, here] = &mut both;
    unsafe { queue.GetClockCalibration(card, here) }.expect("both clocks");
    both
}

impl Ring {
    fn new(bench: &Bench, queue: &ID3D12CommandQueue, count: usize, record: &dyn Fn(&ID3D12GraphicsCommandList7)) -> Self {
        let kind = D3D12_QUERY_TYPE_TIMESTAMP;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2 * count as u32, NodeMask: 0 };
        let mut times: Option<ID3D12QueryHeap> = None;
        unsafe { bench.device.CreateQueryHeap(&desc, &mut times) }.expect("a query heap");
        let times = times.expect("a query heap");
        let read = buffer(&bench.device, D3D12_HEAP_TYPE_READBACK, 16 * count as u64);
        let one = |i: u32| {
            bench.on(queue.clone(), &|l| unsafe {
                l.EndQuery(&times, kind, 2 * i);
                record(l);
                record_global(l, EVERYTHING);
                l.EndQuery(&times, kind, 2 * i + 1);
                l.ResolveQueryData(&times, kind, 2 * i, 2, &read, 16 * u64::from(i));
            })
        };
        let lists = (0..count as u32).map(one).collect();
        let fence = unsafe { bench.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        Self { lists, read, fence, from: clocks(queue), _times: times }
    }

    fn queue(&self) -> &ID3D12CommandQueue {
        &self.lists[0].queue
    }

    fn send(&self, place: usize) {
        let side = &self.lists[place % self.lists.len()];
        unsafe {
            side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
            side.queue.Signal(&self.fence, place as u64 + 1).expect("signalled");
        }
    }

    fn late(&self, place: usize, after: (&Ring, u64), most: Duration) -> bool {
        while unsafe { after.0.fence.GetCompletedValue() } < after.1 {
            std::hint::spin_loop();
        }
        let since = Instant::now();
        while unsafe { self.fence.GetCompletedValue() } <= place as u64 {
            if since.elapsed() >= most {
                return true;
            }
            std::hint::spin_loop();
        }
        false
    }

    fn landed(&self, place: usize) -> [u64; 2] {
        let mut told = [0u64; 2];
        unsafe {
            self.fence.SetEventOnCompletion(place as u64 + 1, HANDLE::default()).expect("landed");
            let mut mapped = std::ptr::null_mut();
            self.read.Map(0, None, Some(&mut mapped)).expect("mapped");
            let at = mapped.cast::<u64>().add(2 * (place % self.lists.len()));
            std::ptr::copy_nonoverlapping(at, told.as_mut_ptr(), 2);
            self.read.Unmap(0, None);
        }
        told
    }

    fn told(&self, place: usize, all: &mut Vec<[u64; 2]>) {
        if place >= self.lists.len() {
            all.push(self.landed(place - self.lists.len()));
        }
    }

    fn rest(&self, sent: usize, all: &mut Vec<[u64; 2]>) {
        (all.len()..sent).for_each(|place| all.push(self.landed(place)));
    }

    fn here(&self, all: &[[u64; 2]]) -> Vec<[f64; 2]> {
        let ([card, here], [then, now]) = (self.from, clocks(self.queue()));
        let each = (now - here) as f64 / (then - card) as f64 * 1e3 / a_second() as f64;
        let ms = |at: u64| here as f64 * 1e3 / a_second() as f64 + (at as f64 - card as f64) * each;
        all.iter().map(|two| two.map(ms)).collect()
    }
}

struct Told {
    waited: Vec<f64>,
    called: Vec<f64>,
    passed: Vec<usize>,
    copied: Vec<f64>,
    loads: Vec<f64>,
    stood: Vec<f64>,
    gaps: Vec<(usize, f64, usize)>,
    given: [Vec<f64>; WAYS.len()],
    works: [u64; 2],
    late: Duration,
    busy: f64,
}

fn turns(bench: &Bench, scene: &Scene, case: Case, seconds: f64, (every_ms, patience): (f64, Duration), ahead: usize) -> Told {
    let (graphics, usual) = (D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_NORMAL);
    let others = [graphics, D3D12_COMMAND_LIST_TYPE_COMPUTE, D3D12_COMMAND_LIST_TYPE_COPY].map(|kind| queue(bench, kind, usual));
    let high = queue(bench, graphics, D3D12_COMMAND_QUEUE_PRIORITY_HIGH);
    let [from, to] = [0, 1].map(|_| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, COPIED));
    let passes = if case.long() { scene.work.passes } else { scene.work.passes.div_ceil(2) };
    let load = Ring::new(bench, &bench.queue, ahead, &|l| {
        scene.clear(l);
        (0..passes).for_each(|i| scene.pass(l, ROUND[i as usize % ROUND.len()], i));
    });
    let copy = Ring::new(bench, &high, COPIES, &|l| unsafe { l.CopyBufferRegion(&to, 0, &from, 0, COPIED) });
    let highs = [graphics, D3D12_COMMAND_LIST_TYPE_COMPUTE];
    let highs = (!case.ways().is_empty()).then(|| highs.map(|kind| queue(bench, kind, D3D12_COMMAND_QUEUE_PRIORITY_HIGH)));
    let mut beside = highs.as_ref().map(|queues| Beside::new(bench, &high, queues, case.ways()));
    let (over, seen) = (AtomicBool::new(false), Seen::default());
    let count = (seconds * 1e3 / every_ms) as usize;
    let named = ["a small list on a graphics queue of high priority", "a small list on a compute queue of high priority"];
    let usual = ["a small list on another graphics queue", "a small list on a compute queue", "a small list on the loaded queue"];
    let named = named.into_iter().zip(highs.iter().flatten());
    let usual = usual.into_iter().zip([&others[0], &others[1], &bench.queue]);
    let sides = named.chain(usual).map(|(name, queue)| {
        let (side, written) = small(bench, queue);
        (name, side, written)
    });
    let watch = Watch {
        rings: [("the loaded queue", &load), ("the copies' queue", &copy)],
        seen: &seen,
        given: beside.iter().flat_map(|beside| beside.lists.iter().map(|(side, _)| side.done.clone())).collect(),
        fence: unsafe { bench.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence"),
        sides: sides.collect(),
        asked: Default::default(),
        patience,
        most: Duration::from_secs_f64(2.0 * seconds) + 2 * patience,
    };
    let (loads, copies, sent) = std::thread::scope(|threads| {
        let loads = threads.spawn(|| {
            let mut told = Vec::new();
            for place in 0.. {
                if over.load(Ordering::Relaxed) {
                    load.rest(place, &mut told);
                    break;
                }
                seen.does(0, 1);
                load.told(place, &mut told);
                seen.does(0, 3);
                load.send(place);
                seen.sends(0, place as u64 + 1);
            }
            told
        });
        threads.spawn(|| watch.keep(&over));
        if case == Case::Memory {
            threads.spawn(|| {
                let mut kept = VecDeque::new();
                while !over.load(Ordering::Relaxed) {
                    let (format, state) = (DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_STATE_COMMON);
                    kept.push_back(texture(&bench.device, [2048, 2048, 1], format, D3D12_RESOURCE_FLAG_NONE, state));
                    if kept.len() > KEPT {
                        kept.pop_front();
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            });
        }
        while seen.sent[0].load(Ordering::Acquire) < ahead as u64 {
            std::hint::spin_loop();
        }
        let (mut told, mut sent) = (Vec::new(), Vec::with_capacity(count));
        let (start, each) = (Instant::now(), Duration::from_secs_f64(every_ms / 1e3));
        for place in 0..count {
            seen.does(1, 1);
            copy.told(place, &mut told);
            seen.does(1, 2);
            std::thread::sleep((start + each * place as u32).saturating_duration_since(Instant::now()));
            let behind = if case.waits() { seen.sent[0].load(Ordering::Acquire) } else { 0 };
            seen.behind.store(behind, Ordering::Relaxed);
            seen.does(1, 3);
            if case.waits() {
                unsafe { high.Wait(&load.fence, behind) }.expect("held");
            }
            let at = ticks();
            copy.send(place);
            seen.sends(1, place as u64 + 1);
            let called = ticks() - at;
            let given = beside.as_mut().and_then(|beside| {
                seen.does(1, 4);
                let after = if case.as_in_the_game() { 0 } else { behind };
                let late = copy.late(place, (&load, after), case.late());
                seen.does(1, 5);
                let given = late.then(|| beside.give(&seen))?;
                let since = Instant::now();
                while case == Case::Later && since.elapsed() < GIVEN_FOR && copy.late(place, (&load, 0), GIVEN_AGAIN) {
                    beside.give(&seen);
                }
                given
            });
            sent.push(Sent { at, called, behind: behind as usize, given });
            if case == Case::First || case == Case::Crossed && place % 2 == 1 {
                unsafe { bench.queue.Wait(&copy.fence, place as u64 + 1) }.expect("held");
            }
        }
        copy.rest(count, &mut told);
        beside.iter().for_each(Beside::rest);
        over.store(true, Ordering::Relaxed);
        (loads.join().expect("the loaded queue"), told, sent)
    });
    bench.still_there();
    let (loads, copies) = (load.here(&loads), copy.here(&copies));
    let here = |at: i64| at as f64 * 1e3 / a_second() as f64;
    let given = std::array::from_fn(|way| {
        let these = sent.iter().zip(&copies).filter_map(|(sent, [begins, _])| Some((sent.given?, begins)));
        these.filter(|(given, _)| given.0 == way).map(|(given, begins)| begins - here(given.1)).filter(|&ms| ms >= 0.0).collect()
    });
    let mut before = f64::NEG_INFINITY;
    let begun = |at: f64| loads.partition_point(|list| list[0] < at);
    let waited = sent.iter().zip(&copies).map(|(sent, [begins, ends])| {
        let free = if sent.behind == 0 { f64::NEG_INFINITY } else { loads[sent.behind - 1][1] };
        let from = free.max(here(sent.at)).max(std::mem::replace(&mut before, *ends));
        (begins - from, begun(*begins).saturating_sub(begun(from)))
    });
    let (waited, passed) = waited.unzip();
    let whole = loads[loads.len() - 1][1] - loads[0][0];
    let gaps = loads.windows(2).enumerate().filter(|(_, two)| two[1][0] - two[0][1] > LATE_MS[2]).map(|(i, two)| {
        let meanwhile = copies.iter().filter(|copy| copy[0] >= two[0][1] && copy[0] < two[1][0]).count();
        (i, two[1][0] - two[0][1], meanwhile)
    });
    Told {
        gaps: gaps.take(12).collect(),
        waited,
        called: sent.iter().map(|sent| here(sent.called)).collect(),
        passed,
        copied: copies.iter().map(|[begins, ends]| ends - begins).collect(),
        busy: 100.0 * loads.iter().map(|[begins, ends]| ends - begins).sum::<f64>() / whole,
        stood: loads.windows(2).map(|two| two[1][0] - two[0][1]).collect(),
        given,
        works: seen.works.map(AtomicU64::into_inner),
        late: case.late(),
        loads: loads.iter().map(|[begins, ends]| ends - begins).collect(),
    }
}

impl Told {
    fn row(all: &[f64]) -> String {
        let [half, most, nearly] = [0.5, 0.99, 0.999].map(|part| share(all.to_vec(), part));
        format!("{half:.3} in the middle, {most:.3} at 99 %, {nearly:.3} at 99.9 %, {:.3} at most", share(all.to_vec(), 1.0))
    }

    fn text(&self) -> String {
        let late = LATE_MS.map(|ms| format!("{} past {ms} ms", self.waited.iter().filter(|&&at| at > ms).count())).join(", ");
        let long = (0..self.waited.len()).filter(|&i| self.waited[i] > LATE_MS[2]).take(12);
        let long = long.map(|i| format!("{i}: {:.1} ({:.3}, {} lists)", self.waited[i], self.called[i], self.passed[i]));
        let long: Vec<String> = long.collect();
        let long = match long.join(", ") {
            none if none.is_empty() => none,
            all => format!("; by place, with its call and the lists begun meanwhile: {all}"),
        };
        let (loads, copies) = (self.loads.len(), self.waited.len());
        let each = Self::row(&self.loads);
        let mut text = format!("  the loaded queue at work {:.1} % of the time, {loads} lists, ms: {each}\n", self.busy);
        let each = self.stood.iter().sum::<f64>() / copies as f64;
        text += &format!("  between two of its lists, ms: {}; {each:.4} for each copy\n", Self::row(&self.stood));
        for (place, ms, copies) in &self.gaps {
            text += &format!("  after its list {place} it stood {ms:.1} ms, {copies} copies begun meanwhile\n");
        }
        text += &format!("  {copies} copies, ms from the moment each could start to its start: {}\n", Self::row(&self.waited));
        text += &format!("  {late}{long}\n");
        for (way, all) in WAYS.iter().zip(&self.given).filter(|(_, all)| !all.is_empty()) {
            let (copies, late, row) = (all.len(), self.late, Self::row(all));
            text += &format!("  {copies} copies late by {late:?} and given {way}, ms from there: {row}\n");
        }
        let [graphics, compute] = self.works;
        text += &format!("  small lists given in all: {graphics} graphics, {compute} compute\n");
        text += &format!("  the call that sends a copy, ms: {}\n", Self::row(&self.called));
        text + &format!("  a copy's own time, ms: {}\n", Self::row(&self.copied))
    }
}

#[test]
#[ignore = "loads the software card with every case for a second, run alone with --ignored --nocapture"]
fn every_copy_of_a_queue_of_high_priority_is_counted_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let scene = Scene::new(&bench, Work::small());
    for (case, letter, name) in CASES {
        let ahead = if case.long() && case.waits() { 2 } else { LOADS };
        let told = turns(&bench, &scene, case, 1.0, (20.0, PATIENCE[1]), ahead);
        println!("{letter}. {name}\n{}", told.text());
        assert_eq!((told.waited.len(), told.copied.len()), (50, 50));
        assert!(told.waited.iter().chain(&told.copied).all(|ms| ms.is_finite() && *ms > -1.0), "{:?}", told.waited);
        assert!(!case.ways().is_empty() || told.given.iter().all(Vec::is_empty), "{:?}", told.given);
        assert!(case != Case::Woken || told.given.iter().any(|all| !all.is_empty()), "{:?}", told.waited);
        let errors = errors(&messages);
        assert!(errors.is_empty(), "{letter}: {} errors: {:#?}", errors.len(), &errors[..errors.len().min(3)]);
    }
}

#[test]
#[ignore = "loads the card for the seconds asked, a process for each case, run alone with --ignored --nocapture"]
fn how_long_a_queue_of_high_priority_waits_for_its_turn() {
    let asked = std::env::var(CASE).unwrap_or_else(|_| "a:10".to_owned());
    let mut asked = asked.split(':');
    let [letter, seconds] = [asked.next(), asked.next()].map(|part| part.expect("a letter, seconds and lists sent ahead"));
    let ahead = asked.next().map_or(LOADS, |lists| lists.parse().expect("lists"));
    let (case, letter, name) = CASES.into_iter().find(|(_, each, _)| *each == letter).expect("a to j");
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 15, warm: Duration::from_millis(150) });
    let mut scene = Scene::new(&bench, Work::small());
    scene.fit();
    println!("{}, {letter}. {name}; {ahead} lists sent ahead", card_of(&bench.device));
    let every_ms = if case.long() && case.waits() { 3.6 * ahead as f64 } else { 4.5 };
    print!("{}", turns(&bench, &scene, case, seconds.parse().expect("seconds"), (every_ms, PATIENCE[0]), ahead).text());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
