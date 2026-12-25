// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

use coroq_hle::platform::processors::apart;
use coroq_hle::platform::processors::rest::rest;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, SetEvent, SetThreadAffinityMask,
    SetThreadPriority, WaitForSingleObject, WaitOnAddress, WakeByAddressAll, WakeByAddressSingle,
};

use super::{door, wait_for_a_job, wake_workers, worker_events};

const RING: usize = 2048;
const WHOLE_WORKER: u32 = 16;
const MAIN: usize = 2;
const WORKERS: [u32; 3] = [8, 5, 1];
const RECORDERS: usize = 8;
const OTHERS: usize = 4;
const ALONE_NS: u64 = 1_200_000;

#[repr(C)]
struct Queue {
    enqueue: AtomicU32,
    dequeue: AtomicU32,
    seqs: [AtomicU32; RING],
    items: [AtomicU64; RING],
}

#[repr(C, align(64))]
struct Pool {
    slots: AtomicUsize,
    queue: AtomicUsize,
    number: u32,
    workers: u32,
    top: i32,
    weight: AtomicU32,
    _lives: u64,
    surplus: AtomicUsize,
    linked: AtomicUsize,
}

#[repr(C, align(64))]
struct Slot {
    _head: u64,
    pool: AtomicUsize,
    awake: AtomicU32,
    _index: u32,
    _event: u64,
}

#[derive(Clone, Default)]
pub(super) struct Job {
    pool: usize,
    ns: u64,
    asks: Vec<(u64, Vec<u32>)>,
}

#[derive(Clone, Copy)]
enum Beat {
    Root(u32),
    Beside(usize, u64),
}

#[derive(Default)]
pub(super) struct Image {
    jobs: Vec<Job>,
    beats: Vec<(u64, Beat)>,
    last: u32,
    ready_us: f64,
}

#[derive(Clone, Copy)]
pub(super) struct Way {
    name: &'static str,
    door: Option<door::Rule>,
    five_on: usize,
    render: Option<i32>,
}

#[derive(Clone, Copy)]
pub(super) struct Seats {
    update: i32,
    here: usize,
    beats_on: usize,
}

struct Beside {
    owed: AtomicU64,
    bell: AtomicU32,
}

struct Render {
    owed: AtomicU64,
    event: usize,
    done_ns: AtomicU64,
    opened: AtomicU32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Took {
    ready_us: f64,
    beside_us: f64,
    alone_us: f64,
    calls: u64,
}

struct Town {
    pools: [Pool; 3],
    queues: Vec<Box<Queue>>,
    slots: Vec<Slot>,
    beside: Vec<Beside>,
    render: Render,
    image: AtomicUsize,
    way: AtomicUsize,
    left: AtomicUsize,
    runs: Vec<AtomicU32>,
    ready_ns: AtomicU64,
    beside_left: AtomicUsize,
    beside_ns: AtomicU64,
    calls: AtomicU64,
    lives: AtomicBool,
    began: Instant,
    from_ns: AtomicU64,
}

struct Hand {
    table: Box<[u64]>,
    at: u64,
    steps_a_us: f64,
}

impl Queue {
    fn new() -> Box<Queue> {
        let mut queue: Box<Queue> = unsafe { Box::new_zeroed().assume_init() };
        queue.seqs.iter_mut().enumerate().for_each(|(at, seq)| *seq.get_mut() = at as u32);
        queue
    }

    fn push(&self, job: u32) {
        let mut at = self.enqueue.load(Relaxed);
        loop {
            let seq = self.seqs[at as usize % RING].load(Acquire);
            if seq == at {
                match self.enqueue.compare_exchange(at, at.wrapping_add(1), SeqCst, Relaxed) {
                    Ok(_) => break,
                    Err(now) => at = now,
                }
            } else {
                std::hint::spin_loop();
                at = self.enqueue.load(Relaxed);
            }
        }
        self.items[at as usize % RING].store(u64::from(job) + 1, Relaxed);
        self.seqs[at as usize % RING].store(at.wrapping_add(1), Release);
    }

    fn pop(&self) -> Option<u32> {
        let mut at = self.dequeue.load(Relaxed);
        loop {
            let ahead = self.seqs[at as usize % RING].load(Acquire).wrapping_sub(at.wrapping_add(1)) as i32;
            if ahead < 0 {
                return None;
            }
            if ahead == 0 && self.dequeue.compare_exchange(at, at.wrapping_add(1), AcqRel, Relaxed).is_ok() {
                let job = self.items[at as usize % RING].load(Relaxed);
                self.seqs[at as usize % RING].store(at.wrapping_add(RING as u32), Release);
                return Some(job as u32 - 1);
            }
            at = self.dequeue.load(Relaxed);
        }
    }
}

impl Pool {
    fn new(number: u32) -> Pool {
        Pool {
            slots: AtomicUsize::new(0),
            queue: AtomicUsize::new(0),
            number,
            workers: WORKERS[number as usize],
            top: 0,
            weight: AtomicU32::new(0),
            _lives: 1,
            surplus: AtomicUsize::new(0),
            linked: AtomicUsize::new(0),
        }
    }

    fn at(&self) -> usize {
        &raw const *self as usize
    }

    fn pop(&self) -> Option<u32> {
        unsafe { &*(self.queue.load(Relaxed) as *const Queue) }.pop()
    }

    fn wake(&self, weight: u32) -> u64 {
        let wanted = weight.div_ceil(WHOLE_WORKER);
        let mut calls = unsafe { wake_workers(self.at(), wanted as i32) };
        let surplus = self.surplus.load(Relaxed);
        if wanted > self.workers && surplus != 0 {
            calls += unsafe { wake_workers(surplus, (wanted - self.workers) as i32) };
        }
        calls
    }
}

impl Hand {
    fn new() -> Hand {
        let table = (0..64 << 10).map(|n: u64| n.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ n >> 3).collect();
        Hand { table, at: 1, steps_a_us: 1.0 }
    }

    fn steps(&mut self, steps: u64) {
        let mask = self.table.len() as u64 - 1;
        let mut at = self.at;
        for step in 0..steps {
            at = self.table[(at & mask) as usize] ^ at.rotate_left(17).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            if at & 7 == 0 {
                self.table[(at >> 8 & mask) as usize] = step;
            }
        }
        self.at = std::hint::black_box(at);
    }

    fn pace(percent: f64) -> f64 {
        let mut hand = Hand::new();
        let steps = 200_000;
        let fastest = (0..20)
            .map(|_| {
                let began = Instant::now();
                hand.steps(steps);
                began.elapsed()
            })
            .min()
            .unwrap();
        steps as f64 / fastest.as_secs_f64() / 1e6 * percent / 100.0
    }

    fn work(&mut self, ns: u64) {
        self.steps((ns as f64 / 1e3 * self.steps_a_us) as u64);
    }
}

impl Drop for Render {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.event as HANDLE) };
    }
}

impl Render {
    fn new() -> Render {
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        assert!(!event.is_null());
        Render { owed: AtomicU64::new(0), event: event as usize, done_ns: AtomicU64::new(0), opened: AtomicU32::new(1) }
    }

    fn call(&self, ns: u64) {
        self.owed.store(ns, Release);
        assert_ne!(unsafe { SetEvent(self.event as HANDLE) }, 0);
    }

    fn wait_for_the_wave(&self) {
        while self.opened.load(Acquire) == 0 {
            let shut = 0u32;
            unsafe { WaitOnAddress(self.opened.as_ptr().cast(), (&raw const shut).cast(), 4, 20) };
        }
    }
}

impl Town {
    fn new(jobs: usize) -> Town {
        let queues: Vec<_> = (0..3).map(|_| Queue::new()).collect();
        Town {
            pools: [0, 1, 2].map(Pool::new),
            queues,
            slots: (0..WORKERS.iter().sum())
                .map(|index| Slot {
                    _head: 0,
                    pool: AtomicUsize::new(0),
                    awake: AtomicU32::new(1),
                    _index: index,
                    _event: 0,
                })
                .collect(),
            beside: (0..RECORDERS + OTHERS)
                .map(|_| Beside { owed: AtomicU64::new(0), bell: AtomicU32::new(0) })
                .collect(),
            render: Render::new(),
            image: AtomicUsize::new(0),
            way: AtomicUsize::new(0),
            left: AtomicUsize::new(0),
            runs: (0..jobs).map(|_| AtomicU32::new(0)).collect(),
            ready_ns: AtomicU64::new(0),
            beside_left: AtomicUsize::new(0),
            beside_ns: AtomicU64::new(0),
            calls: AtomicU64::new(0),
            lives: AtomicBool::new(true),
            began: Instant::now(),
            from_ns: AtomicU64::new(0),
        }
    }

    fn settle(&self) {
        let mut slot = 0;
        for (pool, queue) in self.pools.iter().zip(&self.queues) {
            pool.slots.store(&raw const self.slots[slot] as usize, Relaxed);
            pool.queue.store(&raw const **queue as usize, Relaxed);
            for _ in 0..pool.workers {
                self.slots[slot].pool.store(pool.at(), Relaxed);
                slot += 1;
            }
        }
        self.pools[0].surplus.store(self.pools[1].at(), Relaxed);
        self.pools[1].linked.store(self.pools[0].at(), Release);
    }

    fn now(&self) -> u64 {
        self.began.elapsed().as_nanos() as u64
    }

    fn push(&self, image: &Image, jobs: &[u32]) {
        for (number, pool) in self.pools.iter().enumerate() {
            let mut weight = 0;
            for &job in jobs.iter().filter(|&&job| image.jobs[job as usize].pool == number) {
                self.queues[number].push(job);
                weight += WHOLE_WORKER;
            }
            if weight > 0 {
                let whole = pool.weight.fetch_add(weight, SeqCst) + weight;
                self.calls.fetch_add(pool.wake(whole), Relaxed);
            }
        }
    }

    fn run(&self, images: &[Image], job: u32, hand: &mut Hand) {
        let number = self.image.load(Relaxed);
        let image = &images[number];
        let Job { pool, ns, asks } = &image.jobs[job as usize];
        self.runs[job as usize].fetch_add(1, Relaxed);
        let mut done = 0;
        for (at, jobs) in asks {
            hand.work(at.saturating_sub(done));
            done = done.max(*at);
            self.push(image, jobs);
        }
        hand.work(ns.saturating_sub(done));
        self.pools[*pool].weight.fetch_sub(WHOLE_WORKER, SeqCst);
        if job == image.last {
            self.ready_ns.store(self.now(), Relaxed);
        }
        self.left.fetch_sub(1, AcqRel);
    }

    fn worker(&self, images: &[Image], ways: &[Way], slot: &Slot, mut hand: Hand) {
        let pool = unsafe { &*(slot.pool.load(Acquire) as *const Pool) };
        let linked = pool.linked.load(Acquire) as *const Pool;
        while self.lives.load(Acquire) {
            let job = pool.pop().or_else(|| unsafe { linked.as_ref() }.and_then(Pool::pop)).or_else(|| {
                slot.awake.swap(0, SeqCst);
                let job = pool.pop();
                match job {
                    Some(_) => slot.awake.store(1, SeqCst),
                    None => {
                        let way = &ways[self.way.load(Relaxed)];
                        if pool.number == 1 {
                            apart::settle_on(way.five_on);
                        }
                        unsafe { wait_for_a_job(&raw const *slot as usize, 0, way.door) }
                    }
                }
                job
            });
            if let Some(job) = job {
                self.run(images, job, &mut hand);
            }
        }
    }

    fn beside(&self, at: usize, mut hand: Hand) {
        let Beside { owed, bell } = &self.beside[at];
        while self.lives.load(Acquire) {
            let seen = bell.load(Acquire);
            match owed.swap(0, AcqRel) {
                0 => unsafe {
                    WaitOnAddress(bell.as_ptr().cast(), (&raw const seen).cast(), 4, 20);
                },
                ns => {
                    if at < RECORDERS {
                        self.render.wait_for_the_wave();
                    }
                    hand.work(ns);
                    self.beside_ns.fetch_max(self.now(), Relaxed);
                    self.beside_left.fetch_sub(1, AcqRel);
                }
            }
        }
    }

    fn render(&self, ways: &[Way], mut hand: Hand) {
        let Render { owed, event, done_ns, opened } = &self.render;
        let mut seated = None;
        while self.lives.load(Acquire) {
            unsafe { WaitForSingleObject(*event as HANDLE, 20) };
            let seat = ways[self.way.load(Relaxed)].render;
            if seat != seated {
                sit(0, seat.unwrap_or(1));
                seated = seat;
            }
            let ns = owed.swap(0, AcqRel);
            if ns != 0 {
                hand.work(ns);
                done_ns.store(self.now(), Relaxed);
                opened.store(1, Release);
                unsafe { WakeByAddressAll(opened.as_ptr().cast()) };
            }
        }
    }

    fn wait_until(&self, at_ns: u64) {
        let still = AtomicU32::new(0);
        while self.now() < at_ns {
            rest().while_it_is(&still, 0, 4_000);
        }
    }

    fn image(&self, images: &[Image], number: usize, ways: &[Way], way: usize) -> Took {
        let image = &images[number];
        let alone = ways[way].render.is_some();
        self.image.store(number, Relaxed);
        self.way.store(way, Relaxed);
        self.render.opened.store(u32::from(!alone), Relaxed);
        self.render.call(0);
        self.runs.iter().for_each(|runs| runs.store(0, Relaxed));
        self.calls.store(0, Relaxed);
        self.beside_left
            .store(image.beats.iter().filter(|(_, beat)| matches!(beat, Beat::Beside(..))).count(), Relaxed);
        self.left.store(image.jobs.len(), Release);
        let from = self.now() + 200_000;
        self.from_ns.store(from, Relaxed);
        self.beside_ns.store(from, Relaxed);
        self.render.done_ns.store(from, Relaxed);
        self.wait_until(from);
        if alone {
            self.render.call(ALONE_NS);
        }
        for &(at, beat) in &image.beats {
            self.wait_until(from + at);
            match beat {
                Beat::Root(job) => self.push(image, &[job]),
                Beat::Beside(at, ns) => {
                    let Beside { owed, bell } = &self.beside[at];
                    if owed.fetch_add(ns, AcqRel) != 0 {
                        self.beside_left.fetch_sub(1, AcqRel);
                    }
                    bell.fetch_add(1, Release);
                    unsafe { WakeByAddressSingle(bell.as_ptr().cast()) };
                }
            }
        }
        let until = Instant::now() + Duration::from_secs(20);
        while self.left.load(Acquire) > 0 || self.beside_left.load(Acquire) > 0 {
            assert!(Instant::now() < until, "{} jobs are left", self.left.load(Relaxed));
            std::thread::sleep(Duration::from_micros(200));
        }
        assert!(self.runs[..image.jobs.len()].iter().all(|runs| runs.load(Relaxed) == 1));
        Took {
            ready_us: (self.ready_ns.load(Relaxed) - from) as f64 / 1e3,
            beside_us: (self.beside_ns.load(Relaxed) - from) as f64 / 1e3,
            alone_us: (self.render.done_ns.load(Relaxed) - from) as f64 / 1e3,
            calls: self.calls.load(Relaxed),
        }
    }
}

fn sit(processors: usize, priority: i32) {
    unsafe {
        assert!(processors == 0 || SetThreadAffinityMask(GetCurrentThread(), processors) != 0);
        assert_ne!(SetThreadPriority(GetCurrentThread(), priority), 0);
    }
}

fn everywhere() -> usize {
    let (mut process, mut system) = (0, 0);
    assert_ne!(unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) }, 0);
    process
}

pub(super) fn play(
    images: &[Image],
    ways: &[Way],
    rounds: usize,
    pace: f64,
    Seats { update, here, beats_on }: Seats,
    mut told: impl FnMut(usize, usize, Took),
) {
    worker_events::init(true);
    sit(if beats_on == 0 { here } else { beats_on }, 1);
    let town = Town::new(images.iter().map(|image| image.jobs.len()).max().unwrap());
    town.settle();
    let hand = || Hand { steps_a_us: pace, ..Hand::new() };
    std::thread::scope(|threads| {
        struct End<'a>(&'a AtomicBool);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                self.0.store(false, Release);
            }
        }
        let _end = End(&town.lives);
        for slot in &town.slots {
            let (town, hand) = (&town, hand());
            threads.spawn(move || {
                sit(here, update);
                town.worker(images, ways, slot, hand)
            });
        }
        for at in 0..town.beside.len() {
            let (town, hand) = (&town, hand());
            threads.spawn(move || {
                sit(here, if at < RECORDERS { 2 } else { 1 });
                town.beside(at, hand)
            });
        }
        let (render, hand) = (&town, hand());
        threads.spawn(move || {
            sit(here, 1);
            render.render(ways, hand)
        });
        std::thread::sleep(Duration::from_millis(100));
        for round in 0..rounds {
            for number in 0..images.len() {
                for turn in 0..ways.len() {
                    let way = (turn + round + number) % ways.len();
                    told(number, way, town.image(images, number, ways, way));
                }
            }
        }
    });
}

fn read(text: &str, most: usize) -> Vec<Image> {
    let mut images: Vec<Image> = Vec::new();
    for line in text.lines() {
        let mut words = line.split(' ');
        let kind = words.next().unwrap();
        let mut number = || words.next().unwrap().parse::<f64>().unwrap();
        if kind == "image" {
            if images.len() == most {
                break;
            }
            images.push(Image { ready_us: number(), ..Image::default() });
            continue;
        }
        let image = images.last_mut().unwrap();
        match kind {
            "job" => {
                assert_eq!(number() as usize, image.jobs.len());
                let (pool, ns) = (number() as usize, number() as u64);
                let asks = words
                    .filter(|ask| !ask.is_empty())
                    .map(|ask| {
                        let (at, jobs) = ask.split_once(':').unwrap();
                        (at.parse().unwrap(), jobs.split('+').map(|job| job.parse().unwrap()).collect())
                    })
                    .collect();
                image.jobs.push(Job { pool, ns, asks });
            }
            "root" => {
                let job = number() as u32;
                image.beats.push((number() as u64, Beat::Root(job)));
            }
            "last" => image.last = number() as u32,
            "beside" => {
                let (at, from, ns) = (number() as usize, number() as u64, number() as u64);
                image.beats.push((from, Beat::Beside(at, ns)));
            }
            _ => unreachable!("{line}"),
        }
    }
    for image in &mut images {
        for piece in 0..8 * OTHERS as u64 {
            let at = RECORDERS + (piece % OTHERS as u64) as usize;
            image.beats.push((piece * 520_000, Beat::Beside(at, 1_000_000)));
        }
        image.beats.sort_by_key(|&(at, _)| at);
    }
    images
}

fn made_up(jobs: u32, seed: u64) -> Image {
    let state = Cell::new(seed);
    let roll = |below: u64| {
        state.set(state.get().wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f));
        (state.get() >> 33) % below
    };
    let mut image = Image { jobs: vec![Job::default(); jobs as usize], last: jobs - 1, ..Image::default() };
    for job in 0..jobs {
        let pool = if job == jobs - 1 { MAIN } else { usize::from(roll(5) == 0) };
        let ns = if roll(4) == 0 { 0 } else { roll(30_000) };
        image.jobs[job as usize] = Job { pool, ns, asks: Vec::new() };
    }
    image.beats.push((0, Beat::Root(0)));
    for job in 1..jobs {
        let near = (job - 1).min(12);
        let by = &mut image.jobs[(job - 1 - roll(u64::from(near) + 1) as u32) as usize];
        let at = by.asks.last().map_or(0, |ask| ask.0);
        let at = at + roll(by.ns - at + 1);
        match by.asks.last_mut() {
            Some(ask) if roll(2) == 0 => ask.1.push(job),
            _ => by.asks.push((at, vec![job])),
        }
    }
    image.beats.push((100_000, Beat::Beside(0, 300_000)));
    image
}

fn stay_up(workers: u32, us: u64) -> Option<door::Rule> {
    door::rule_of(&format!("{workers}:{us}"))
}

#[test]
fn every_job_is_done_once_whoever_waits_at_the_door() {
    let images: Vec<_> = (1..=4).map(|seed| made_up(300, seed)).collect();
    let ways = [(None, None), (stay_up(1, 20), Some(1)), (stay_up(2, 50), Some(2)), (stay_up(8, 1000), Some(15))]
        .map(|(door, render)| Way { name: "", door, five_on: 0, render });
    let mut seen = [0; 4];
    play(&images, &ways, 5, 10.0, Seats { update: 0, here: 0, beats_on: 0 }, |_, way, took| {
        assert!(took.ready_us > 0.0);
        assert_eq!(took.alone_us > 0.0, ways[way].render.is_some());
        assert!(took.beside_us > took.alone_us, "the recording waits for the render thread");
        seen[way] += 1;
    });
    assert_eq!(seen, [20; 4]);
}

fn mask_of(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|mask| usize::from_str_radix(&mask, 16).ok())
}

fn number_of(name: &str, usual: f64) -> f64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual)
}

fn compare(ways: impl FnOnce(usize, usize) -> Vec<Way>) {
    let text = std::fs::read_to_string(std::env::var("COROQ_TEST_UPDATE_SHAPE").unwrap()).unwrap();
    let images = read(&text, number_of("COROQ_TEST_UPDATE_IMAGES", 24.0) as usize);
    let percent = number_of("COROQ_TEST_UPDATE_PERCENT", 70.0);
    let everywhere = everywhere();
    let here = mask_of("COROQ_TEST_UPDATE_ON").unwrap_or(everywhere);
    let other = everywhere & !here;
    let seats = Seats { update: number_of("COROQ_TEST_UPDATE_PRIORITY", 0.0) as i32, here, beats_on: other };
    sit(here, 0);
    let pace = Hand::pace(percent);
    let ways = ways(here, other);
    let mut took = vec![vec![Vec::<Took>::new(); ways.len()]; images.len()];
    let rounds = number_of("COROQ_TEST_UPDATE_ROUNDS", 20.0) as usize;
    play(&images, &ways, rounds, pace, seats, |image, way, one| took[image][way].push(one));
    let recorded = images.iter().map(|image| image.ready_us).sum::<f64>() / images.len() as f64;
    println!(
        "{} images, {rounds} rounds, work at {percent} %, the update at {:+} on {here:#x}, {:?}; in the game {recorded:.0} us",
        images.len(),
        seats.update,
        rest()
    );
    let middle = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        all[all.len() / 2]
    };
    for (way, Way { name, render, .. }) in ways.iter().enumerate() {
        let mean = |of: fn(&Took) -> f64| {
            took.iter().map(|ways| middle(ways[way].iter().map(of).collect())).sum::<f64>() / images.len() as f64
        };
        let sooner = |of: fn(&Took) -> f64| {
            let gains: Vec<f64> = took
                .iter()
                .flat_map(|ways| ways[0].iter().zip(&ways[way]).map(|(before, now)| of(before) - of(now)))
                .collect();
            let gain = gains.iter().sum::<f64>() / gains.len() as f64;
            let spread = gains.iter().map(|one| (one - gain).powi(2)).sum::<f64>() / (gains.len() - 1) as f64;
            format!(
                "{gain:5.0} +- {:3.0} sooner (middle {:5.0})",
                2.0 * (spread / gains.len() as f64).sqrt(),
                middle(gains)
            )
        };
        println!(
            "{name:>20}: ready {:6.0} us, {}; the threads beside done at {:6.0}, {}; {:4.0} calls{}",
            mean(|took| took.ready_us),
            sooner(|took| took.ready_us),
            mean(|took| took.beside_us),
            sooner(|took| took.beside_us),
            mean(|took| took.calls as f64),
            render.map_or_else(String::new, |_| format!(
                "; the render thread alone for {:5.0} us, {}",
                mean(|took| took.alone_us),
                sooner(|took| took.alone_us)
            ))
        );
    }
}

#[test]
#[ignore = "measures this PC's processors for a minute, run alone with --ignored --nocapture and COROQ_TEST_UPDATE_SHAPE=<file>"]
fn what_each_way_to_wait_gives_the_update() {
    compare(|here, other| {
        let mut ways = vec![
            ("as it is", None, 0),
            ("1 up, 50 us", stay_up(1, 50), 0),
            ("2 up, 50 us", stay_up(2, 50), 0),
            ("4 up, 50 us", stay_up(4, 50), 0),
        ];
        if other != 0 {
            ways.extend([
                ("five apart", None, other),
                ("five anywhere", None, here | other),
                ("2 up, five apart", stay_up(2, 50), other),
            ]);
        }
        ways.into_iter().map(|(name, door, five_on)| Way { name, door, five_on, render: None }).collect()
    });
}

#[test]
#[ignore = "measures this PC's processors for a minute, run alone with --ignored --nocapture and COROQ_TEST_UPDATE_SHAPE=<file>"]
fn what_the_render_thread_gains_by_going_first() {
    compare(|_, _| {
        let door = stay_up(number_of("COROQ_TEST_UPDATE_DOOR", 0.0) as u32, 50);
        [("above normal", 1), ("as the update", 2), ("before all", 15)]
            .map(|(name, render)| Way { name, door, five_on: 0, render: Some(render) })
            .into()
    });
}
