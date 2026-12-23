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
const CASE: &str = "COROQ_COST_TURNS";

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Free,
    Behind,
    Memory,
    Crossed,
}

const CASES: [(Case, &str, &str); 4] = [
    (Case::Free, "a", "a copy that waits for nothing"),
    (Case::Behind, "b", "a copy behind the last signal of the loaded queue"),
    (Case::Memory, "c", "a copy that waits for nothing, a thread making memory and letting it go"),
    (Case::Crossed, "d", "a copy behind the last signal of the loaded queue, which waits for every second copy"),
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
    behind: usize,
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
    copied: Vec<f64>,
    loads: Vec<f64>,
    busy: f64,
}

fn turns(bench: &Bench, scene: &Scene, case: Case, seconds: f64, every_ms: f64) -> Told {
    let (graphics, usual) = (D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_NORMAL);
    let _others = [graphics, D3D12_COMMAND_LIST_TYPE_COPY, D3D12_COMMAND_LIST_TYPE_COMPUTE].map(|kind| queue(bench, kind, usual));
    let high = queue(bench, graphics, D3D12_COMMAND_QUEUE_PRIORITY_HIGH);
    let [from, to] = [0, 1].map(|_| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, COPIED));
    let load = Ring::new(bench, &bench.queue, LOADS, &|l| {
        scene.clear(l);
        (0..scene.work.passes.div_ceil(2)).for_each(|i| scene.pass(l, ROUND[i as usize % ROUND.len()], i));
    });
    let copy = Ring::new(bench, &high, COPIES, &|l| unsafe { l.CopyBufferRegion(&to, 0, &from, 0, COPIED) });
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
        while loaded.load(Ordering::Acquire) < LOADS as u64 {
            std::hint::spin_loop();
        }
        let (mut told, mut sent) = (Vec::new(), Vec::with_capacity(count));
        let (start, each) = (Instant::now(), Duration::from_secs_f64(every_ms / 1e3));
        for place in 0..count {
            copy.told(place, &mut told);
            std::thread::sleep((start + each * place as u32).saturating_duration_since(Instant::now()));
            let waits = matches!(case, Case::Behind | Case::Crossed);
            let behind = if waits { loaded.load(Ordering::Acquire) } else { 0 };
            if waits {
                unsafe { high.Wait(&load.fence, behind) }.expect("held");
            }
            sent.push(Sent { at: ticks(), behind: behind as usize });
            copy.send(place);
            if case == Case::Crossed && place % 2 == 1 {
                unsafe { bench.queue.Wait(&copy.fence, place as u64 + 1) }.expect("held");
            }
        }
        copy.rest(count, &mut told);
        over.store(true, Ordering::Relaxed);
        (loads.join().expect("the loaded queue"), told, sent)
    });
    bench.still_there();
    let (loads, copies) = (load.here(&loads), copy.here(&copies));
    let mut before = f64::NEG_INFINITY;
    let waited = sent.iter().zip(&copies).map(|(sent, [begins, ends])| {
        let free = if sent.behind == 0 { f64::NEG_INFINITY } else { loads[sent.behind - 1][1] };
        begins - free.max(sent.at as f64 * 1e3 / a_second() as f64).max(std::mem::replace(&mut before, *ends))
    });
    let whole = loads[loads.len() - 1][1] - loads[0][0];
    Told {
        waited: waited.collect(),
        copied: copies.iter().map(|[begins, ends]| ends - begins).collect(),
        busy: 100.0 * loads.iter().map(|[begins, ends]| ends - begins).sum::<f64>() / whole,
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
        let long: Vec<String> = long.map(|i| format!("{i}: {:.1}", self.waited[i])).collect();
        let long = if long.is_empty() { String::new() } else { format!("; by place: {}", long.join(", ")) };
        let (loads, copies) = (self.loads.len(), self.waited.len());
        let each = Self::row(&self.loads);
        let mut text = format!("  the loaded queue at work {:.1} % of the time, {loads} lists, ms: {each}\n", self.busy);
        text += &format!("  {copies} copies, ms from the moment each could start to its start: {}\n", Self::row(&self.waited));
        text += &format!("  {late}{long}\n");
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
        let told = turns(&bench, &scene, case, 1.0, 20.0);
        println!("{letter}. {name}\n{}", told.text());
        assert_eq!((told.waited.len(), told.copied.len()), (50, 50));
        assert!(told.waited.iter().chain(&told.copied).all(|ms| ms.is_finite() && *ms > -1.0), "{:?}", told.waited);
    }
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
}

#[test]
#[ignore = "loads the card for the seconds asked, a process for each case, run alone with --ignored --nocapture"]
fn how_long_a_queue_of_high_priority_waits_for_its_turn() {
    let asked = std::env::var(CASE).unwrap_or_else(|_| "a:10".to_owned());
    let (letter, seconds) = asked.split_once(':').expect("a letter and seconds");
    let (case, letter, name) = CASES.into_iter().find(|(_, each, _)| *each == letter).expect("a to d");
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 15, warm: Duration::from_millis(150) });
    let mut scene = Scene::new(&bench, Work::small());
    scene.fit();
    println!("{}, {letter}. {name}", card_of(&bench.device));
    print!("{}", turns(&bench, &scene, case, seconds.parse().expect("seconds"), 4.5).text());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
