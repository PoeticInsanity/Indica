// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::network::{ROUND, Scene, Work, card_of, queue};
use super::starts::{a_second, share, ticks};
use super::*;

const COPIED: u64 = 2560 * 1440 * 4;
const LOADS: usize = 12;
const COPIES: usize = 64;
const KEPT: usize = 16;
const LATE_MS: [f64; 5] = [1.0, 2.0, 5.0, 15.0, 30.0];
const LATE: Duration = Duration::from_micros(1500);
const WAYS: [&str; 4] = [
    "nothing",
    "a signal on its own queue",
    "a small list on another graphics queue of high priority",
    "a small list on a compute queue of high priority",
];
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
}

impl Case {
    fn waits(self) -> bool {
        matches!(self, Case::Behind | Case::Crossed | Case::Called)
    }

    fn woken(self) -> bool {
        matches!(self, Case::Woken | Case::Called)
    }
}

const CASES: [(Case, &str, &str); 7] = [
    (Case::Free, "a", "a copy that waits for nothing"),
    (Case::Behind, "b", "a copy behind the last signal of the loaded queue"),
    (Case::Memory, "c", "a copy that waits for nothing, a thread making memory and letting it go"),
    (Case::Crossed, "d", "a copy behind the last signal of the loaded queue, which waits for every second copy"),
    (Case::First, "e", "a copy that waits for nothing, and the loaded queue waits for each behind the work it has"),
    (Case::Woken, "f", "a copy that waits for nothing beside lists twice as long, and what is given once it is late"),
    (Case::Called, "g", "the same copy behind the last signal of the loaded queue"),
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
    count: u64,
}

impl Beside {
    const TURNS: u64 = WAYS.len() as u64;

    fn new(bench: &Bench, own: &ID3D12CommandQueue) -> Self {
        let lists = [D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COMPUTE].map(|kind| {
            let written = buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, 64 << 10);
            let side = bench.on(queue(bench, kind, D3D12_COMMAND_QUEUE_PRIORITY_HIGH), &|l| unsafe {
                l.SetComputeRootSignature(&bench.root);
                l.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
                l.SetComputeRootUnorderedAccessView(4, written.GetGPUVirtualAddress());
                l.SetPipelineState(&bench.groups);
                l.Dispatch(16, 1, 1);
            });
            (side, written)
        });
        let fence = unsafe { bench.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        Self { own: own.clone(), fence, lists, count: 0 }
    }

    fn give(&mut self) -> Option<(usize, i64)> {
        let (round, way) = (self.count / Self::TURNS, (self.count % Self::TURNS) as usize);
        let side = way.checked_sub(WAYS.len() - self.lists.len()).map(|i| &self.lists[i].0);
        if side.is_some_and(|side| unsafe { side.done.GetCompletedValue() } < round) {
            return None;
        }
        self.count += 1;
        let at = ticks();
        unsafe {
            if let Some(side) = side {
                side.queue.ExecuteCommandLists(&[Some(side.list.clone())]);
                side.queue.Signal(&side.done, round + 1).expect("signalled");
            } else if way == 1 {
                self.own.Signal(&self.fence, round + 1).expect("signalled");
            }
        }
        Some((way, at))
    }

    fn rest(&self) {
        for ((side, _), way) in self.lists.iter().zip(WAYS.len() as u64 - self.lists.len() as u64..) {
            let given = (self.count + Self::TURNS - 1 - way) / Self::TURNS;
            unsafe { side.done.SetEventOnCompletion(given, HANDLE::default()) }.expect("landed");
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

    fn late(&self, place: usize, after: (&Ring, u64)) -> bool {
        while unsafe { after.0.fence.GetCompletedValue() } < after.1 {
            std::hint::spin_loop();
        }
        let since = Instant::now();
        while unsafe { self.fence.GetCompletedValue() } <= place as u64 {
            if since.elapsed() >= LATE {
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
    given: [Vec<f64>; WAYS.len()],
    busy: f64,
}

fn turns(bench: &Bench, scene: &Scene, case: Case, seconds: f64, every_ms: f64, ahead: usize) -> Told {
    let (graphics, usual) = (D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_NORMAL);
    let _others = [graphics, D3D12_COMMAND_LIST_TYPE_COPY, D3D12_COMMAND_LIST_TYPE_COMPUTE].map(|kind| queue(bench, kind, usual));
    let high = queue(bench, graphics, D3D12_COMMAND_QUEUE_PRIORITY_HIGH);
    let [from, to] = [0, 1].map(|_| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, COPIED));
    let passes = if case.woken() { scene.work.passes } else { scene.work.passes.div_ceil(2) };
    let load = Ring::new(bench, &bench.queue, ahead, &|l| {
        scene.clear(l);
        (0..passes).for_each(|i| scene.pass(l, ROUND[i as usize % ROUND.len()], i));
    });
    let copy = Ring::new(bench, &high, COPIES, &|l| unsafe { l.CopyBufferRegion(&to, 0, &from, 0, COPIED) });
    let mut beside = case.woken().then(|| Beside::new(bench, &high));
    let (over, loaded) = (AtomicBool::new(false), AtomicU64::new(0));
    let count = (seconds * 1e3 / every_ms) as usize;
    let (loads, copies, sent) = std::thread::scope(|threads| {
        let loads = threads.spawn(|| {
            let mut told = Vec::new();
            for place in 0.. {
                if over.load(Ordering::Relaxed) {
                    load.rest(place, &mut told);
                    break;
                }
                load.told(place, &mut told);
                load.send(place);
                loaded.store(place as u64 + 1, Ordering::Release);
            }
            told
        });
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
        while loaded.load(Ordering::Acquire) < ahead as u64 {
            std::hint::spin_loop();
        }
        let (mut told, mut sent) = (Vec::new(), Vec::with_capacity(count));
        let (start, each) = (Instant::now(), Duration::from_secs_f64(every_ms / 1e3));
        for place in 0..count {
            copy.told(place, &mut told);
            std::thread::sleep((start + each * place as u32).saturating_duration_since(Instant::now()));
            let behind = if case.waits() { loaded.load(Ordering::Acquire) } else { 0 };
            if case.waits() {
                unsafe { high.Wait(&load.fence, behind) }.expect("held");
            }
            let at = ticks();
            copy.send(place);
            let called = ticks() - at;
            let given = beside.as_mut().and_then(|beside| copy.late(place, (&load, behind)).then(|| beside.give())?);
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
    Told {
        waited,
        called: sent.iter().map(|sent| here(sent.called)).collect(),
        passed,
        copied: copies.iter().map(|[begins, ends]| ends - begins).collect(),
        busy: 100.0 * loads.iter().map(|[begins, ends]| ends - begins).sum::<f64>() / whole,
        stood: loads.windows(2).map(|two| two[1][0] - two[0][1]).collect(),
        given,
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
        text += &format!("  {copies} copies, ms from the moment each could start to its start: {}\n", Self::row(&self.waited));
        text += &format!("  {late}{long}\n");
        for (way, all) in WAYS.iter().zip(&self.given).filter(|(_, all)| !all.is_empty()) {
            text += &format!("  {} copies late by {LATE:?} and given {way}, ms from there: {}\n", all.len(), Self::row(all));
        }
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
        let ahead = if case == Case::Called { 2 } else { LOADS };
        let told = turns(&bench, &scene, case, 1.0, 20.0, ahead);
        println!("{letter}. {name}\n{}", told.text());
        assert_eq!((told.waited.len(), told.copied.len()), (50, 50));
        assert!(told.waited.iter().chain(&told.copied).all(|ms| ms.is_finite() && *ms > -1.0), "{:?}", told.waited);
        assert!(case.woken() || told.given.iter().all(Vec::is_empty), "{:?}", told.given);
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
    let (case, letter, name) = CASES.into_iter().find(|(_, each, _)| *each == letter).expect("a to g");
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 15, warm: Duration::from_millis(150) });
    let mut scene = Scene::new(&bench, Work::small());
    scene.fit();
    println!("{}, {letter}. {name}; {ahead} lists sent ahead", card_of(&bench.device));
    let every_ms = if case == Case::Called { 3.6 * ahead as f64 } else { 4.5 };
    print!("{}", turns(&bench, &scene, case, seconds.parse().expect("seconds"), every_ms, ahead).text());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
