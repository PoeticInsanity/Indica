// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

use super::*;

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
    begun: AtomicUsize,
}

static GATES: Mutex<BTreeMap<u64, Arc<Gate>>> = Mutex::new(BTreeMap::new());

const LASTS: u64 = 1 << 63;

pub(super) fn at_work(tag: u64) {
    if tag & LASTS != 0 {
        return std::thread::sleep(Duration::from_micros(tag & !LASTS));
    }
    let gate = GATES.lock().unwrap().get(&tag).cloned();
    if let Some(gate) = gate.filter(|_| tag != 0) {
        gate.begun.fetch_add(1, Ordering::Relaxed);
        let mut open = gate.open.lock().unwrap();
        while !*open {
            open = gate.opened.wait(open).unwrap();
        }
    }
}

fn read(options: u64, tag: u64) -> Command {
    Command::Read(QueuedRead::fixture(Request {
        options,
        destination: std::ptr::null_mut(),
        _page_offset: 0,
        destination_size: 1024,
        source: std::ptr::null(),
        offset: 0,
        source_size: 512,
        intermediate_size: 0,
        tag,
        name: std::ptr::null(),
    }))
}

fn status() -> [Status; 2] {
    let statuses = StatusArray::new(1, true);
    assert!(statuses.begin(0));
    let array: Array = Instance::create(Object::new("dstorage status array", &STATUS_ARRAY_METHODS), statuses).cast();
    add_object_ref(array);
    [(); 2].map(|()| Status { array, index: 0, submitted: SubmitTime::now(), at: Instant::now() })
}

fn is_served(status: &Status) -> bool {
    status.entry().load(Ordering::Acquire) != E_PENDING
}

fn until(most: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() && start.elapsed() < most {
        std::thread::sleep(Duration::from_micros(200));
    }
    done()
}

fn lanes(limit: DecodeLimit, primaries: usize, bursts: usize, hold_ends: bool) -> Lanes {
    let mut lanes = Lanes::new(true);
    (lanes.limit, lanes.primary_workers, lanes.hold_ends) = (limit, primaries, hold_ends);
    lanes.burst_threshold = (bursts > 0).then_some((2 * primaries).max(4));
    lanes.frame = Some(None);
    lanes
}

fn pool(lanes: Lanes) -> &'static WorkerPool {
    Box::leak(Box::new(WorkerPool {
        lanes: Mutex::new(lanes),
        work: Condvar::new(),
        burst_work: Condvar::new(),
        finished: Condvar::new(),
    }))
}

fn hire(pool: &'static WorkerPool, burst: bool, count: usize) {
    let pace = Pace { base: 0, overflow: burst, adaptive: false, many_threads: false, guard: false };
    for _ in 0..count {
        std::thread::spawn(move || work(pool, pace, false, false));
    }
}

fn send(pool: &'static WorkerPool, id: u64, commands: impl IntoIterator<Item = Command>) -> Status {
    let [told, kept] = status();
    let mut lanes = pool.lock();
    for command in commands.into_iter().chain([Command::Status(told)]) {
        lanes.lanes[&id].hold(command);
    }
    let added = lanes.submit(id);
    let wake = lanes.wakes_for(added);
    drop(lanes);
    pool.wake_reads(wake);
    kept
}

struct Scene {
    pool: &'static WorkerPool,
    gate: Arc<Gate>,
    asked: Status,
}

impl Scene {
    fn begins(limit: DecodeLimit, hold_ends: bool) -> Scene {
        for _ in 0..50 {
            let scene = Scene::with_two_reads_running(limit, hold_ends);
            hire(scene.pool, false, 1);
            let began = || scene.gate.begun.load(Ordering::Relaxed) > 2;
            assert!(until(SURELY, || began() || scene.pool.lock().deferred == Some(0)), "the third is held back");
            if !began() {
                return scene;
            }
            scene.all_end();
        }
        panic!("the third always began: its delay was over before a primary worker came");
    }

    fn with_two_reads_running(limit: DecodeLimit, hold_ends: bool) -> Scene {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let tag = NEXT.fetch_add(1, Ordering::Relaxed);
        let gate = Arc::new(Gate::default());
        GATES.lock().unwrap().insert(tag, gate.clone());
        let mut lanes = lanes(limit, 1, 2, hold_ends);
        lanes.frame = Some(Some(0));
        lanes.lanes.insert(1, Lane::new(0, 64, true));
        let pool = pool(lanes);
        hire(pool, true, 2);
        let asked = send(pool, 1, (0..5).map(|_| read(OPT_ZLIB, tag)));
        let scene = Scene { pool, gate, asked };
        assert!(scene.begin_within(2, SURELY), "two reads begin");
        scene
    }

    fn begin_within(&self, reads: usize, most: Duration) -> bool {
        until(most, || self.gate.begun.load(Ordering::Relaxed) >= reads)
    }

    fn all_end(&self) {
        *self.gate.open.lock().unwrap() = true;
        self.gate.opened.notify_all();
    }

    fn is_served_within(&self, most: Duration) -> bool {
        until(most, || is_served(&self.asked))
    }

    fn left(&self) -> (usize, usize, usize, usize) {
        let lanes = self.pool.lock();
        (lanes.lanes[&1].reads.len(), lanes.lanes[&1].running.len(), lanes.busy_primaries, lanes.inflating)
    }
}

const SURELY: Duration = Duration::from_secs(20);
const LONG: Duration = Duration::from_millis(400);

#[test]
fn reads_held_back_are_taken_when_burst_workers_end_last_in_a_frame_that_never_ends() {
    for limit in [DecodeLimit::Ramp(2), DecodeLimit::PerQueue(2), DecodeLimit::Across(2)] {
        let stays = || {
            let scene = Scene::begins(limit, false);
            scene.all_end();
            !scene.is_served_within(LONG) && scene.left() == (3, 0, 0, 0)
        };
        assert!((0..20).any(|_| stays()), "{limit:?}: as before, three reads stay and nobody comes back to them");
        for _ in 0..8 {
            let scene = Scene::begins(limit, true);
            scene.all_end();
            assert!(scene.is_served_within(SURELY), "{limit:?}: {:?}", scene.left());
            assert_eq!(scene.left(), (0, 0, 0, 0), "{limit:?}");
        }
    }
}

#[test]
fn a_read_held_back_begins_after_its_delay_though_no_read_and_no_frame_ends() {
    for limit in [DecodeLimit::Ramp(2), DecodeLimit::PerQueue(2)] {
        let stays = || {
            let scene = Scene::begins(limit, false);
            let stays = !scene.begin_within(3, LONG);
            scene.all_end();
            stays
        };
        assert!((0..20).any(|_| stays()), "{limit:?}: as before, nobody looks at the end of the delay");
        let scene = Scene::begins(limit, true);
        assert!(scene.begin_within(3, SURELY), "{limit:?}: {:?}", scene.left());
        scene.all_end();
        assert!(scene.is_served_within(SURELY), "{limit:?}: {:?}", scene.left());
    }
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % most
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    fn limit(&mut self) -> DecodeLimit {
        let width = 2 + self.below(2) as usize;
        match self.below(6) {
            0 => DecodeLimit::PerQueue(width),
            1 => DecodeLimit::Across(width),
            2 => DecodeLimit::Off,
            _ => DecodeLimit::Ramp(width),
        }
    }
}

fn a_title_at_play(seed: u64) {
    let mut dice = Dice(seed);
    let (limit, primaries, bursts) = (dice.limit(), 1 + dice.below(2) as usize, dice.below(5) as usize);
    let mut lanes = lanes(limit, primaries, bursts, true);
    lanes.staging = 2048;
    let queues: Vec<(u64, i8)> = (1..=3).map(|id| (id, dice.below(4) as i8 - 1)).collect();
    for &(id, priority) in &queues {
        lanes.lanes.insert(id, Lane::new(priority, 256, true));
    }
    let pool = pool(lanes);
    hire(pool, false, primaries);
    hire(pool, true, bursts);
    let mut asked: Vec<(u64, Status)> = Vec::new();
    for frame in 0..10 {
        pool.lock().frame = Some(Some(frame));
        for _ in 0..1 + dice.below(3) {
            let (id, _) = queues[dice.below(3) as usize];
            let mut batch = Vec::new();
            for _ in 0..1 + dice.below(12) {
                let options = if dice.one_in(5) { 0 } else { OPT_ZLIB };
                let lasts = if dice.one_in(20) { 12_000 } else { dice.below(1500) };
                batch.push(read(options, LASTS | lasts));
            }
            asked.push((id, send(pool, id, batch)));
        }
        if dice.one_in(3) {
            let served = until(Duration::from_secs(20), || asked.iter().all(|(_, status)| is_served(status)));
            assert!(served, "seed {seed}: the title waits in its frame {frame} for reads that never end");
        }
        if dice.one_in(12) {
            let (id, priority) = queues[dice.below(3) as usize];
            pool.close_lane(id);
            asked.retain(|&(of, _)| of != id);
            pool.lock().lanes.insert(id, Lane::new(priority, 256, true));
        }
        let mut lanes = pool.lock();
        lanes.frame = Some(None);
        let held = lanes.deferred.is_some();
        drop(lanes);
        if held && !dice.one_in(4) {
            pool.work.notify_one();
        }
        std::thread::sleep(Duration::from_micros(dice.below(1500)));
    }
    let served = until(Duration::from_secs(20), || asked.iter().all(|(_, status)| is_served(status)));
    assert!(served, "seed {seed}: reads are left behind");
    let lanes = pool.lock();
    assert!(lanes.lanes.values().all(|lane| lane.reads.is_empty() && lane.statuses.is_empty()), "seed {seed}");
    assert_eq!((lanes.busy_primaries, lanes.inflating, lanes.staged), (0, 0, 0), "seed {seed}");
}

#[test]
fn real_workers_serve_every_read_whatever_ends_last() {
    std::thread::scope(|scope| {
        for first in 0..4 {
            scope.spawn(move || (0..12).for_each(|n| a_title_at_play(1 + first + 4 * n)));
        }
    });
}

struct Crew {
    lanes: Lanes,
    at: u64,
    frame: Option<u64>,
    running: Vec<(u64, Job)>,
    resting: Vec<(bool, Option<u64>)>,
    looking: VecDeque<bool>,
    looks: usize,
    dice: Dice,
}

const LOOKS_AT_ONCE_MOST: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Served,
    Left,
    Storm,
    Idle,
}

impl Crew {
    fn wake(&mut self, burst: bool, most: usize) {
        for _ in 0..most {
            let Some(i) = self.resting.iter().position(|r| r.0 == burst) else { return };
            self.resting.remove(i);
            self.looking.push_back(burst);
        }
    }

    fn wake_all(&mut self) {
        self.wake(false, usize::MAX);
        self.wake(true, usize::MAX);
    }

    fn look(&mut self) {
        while let Some(burst) = self.looking.pop_front() {
            self.looks += 1;
            if self.looks > LOOKS_AT_ONCE_MOST {
                return self.looking.clear();
            }
            let (at, frame) = (self.at, self.frame);
            if self.lanes.resume(frame, || at) {
                self.wake_all();
            }
            let Some(job) = self.lanes.start_at(burst, frame, || at) else {
                if burst && self.lanes.leaves_a_read(frame, || at) {
                    self.wake(false, 1);
                }
                let again = self.lanes.looks_again_in(burst, || at).map(|left| at + left.as_micros() as u64);
                self.resting.push((burst, again));
                continue;
            };
            if !burst && self.lanes.burst_wake() {
                self.wake(true, usize::MAX);
            }
            if self.lanes.leaves_a_read(frame, || at) {
                self.wake(false, 1);
            }
            let long = self.dice.one_in(40);
            let lasts = if long { 20_000 + self.dice.below(60_000) } else { 50 + self.dice.below(3_000) };
            self.running.push((at + lasts, job));
        }
    }

    fn send(&mut self) {
        self.looks = 0;
        let id = 1 + self.dice.below(3);
        for _ in 0..1 + self.dice.below(14) {
            let options = if self.dice.one_in(6) { 0 } else { OPT_ZLIB };
            self.lanes.lanes[&id].hold(read(options, 0));
        }
        let added = self.lanes.submit(id);
        match self.lanes.wakes_for(added) {
            Wake::All => self.wake_all(),
            Wake::Reads { primary, burst } => {
                self.wake(false, primary);
                self.wake(true, burst);
            }
        }
        self.look();
    }

    fn frame_ends(&mut self) {
        (self.frame, self.looks) = (None, 0);
        if self.lanes.deferred.is_some() {
            self.wake(false, 1);
        }
        self.look();
    }

    fn next(&self) -> Option<u64> {
        let ends = self.running.iter().map(|r| r.0);
        ends.chain(self.resting.iter().filter_map(|r| r.1)).min()
    }

    fn goes_on_until(&mut self, end: Option<u64>) -> Option<End> {
        while self.looks <= LOOKS_AT_ONCE_MOST {
            let Some(next) = self.next().filter(|&next| end.is_none_or(|end| next <= end)) else {
                self.at = end.map_or(self.at, |end| self.at.max(end));
                return None;
            };
            if next > self.at {
                (self.at, self.looks) = (next, 0);
            }
            if let Some(i) = self.running.iter().position(|r| r.0 <= self.at) {
                let (_, job) = self.running.swap_remove(i);
                self.lanes.finish_as(job.burst, job.lane, job.seq, job.staging, job.compressed, Ok(()));
                if std::mem::take(&mut self.lanes.starved) {
                    self.wake_all();
                }
                self.looking.push_back(job.burst);
            } else if let Some(i) = self.resting.iter().position(|r| r.1.is_some_and(|again| again <= self.at)) {
                let (burst, _) = self.resting.remove(i);
                self.looking.push_back(burst);
            }
            self.look();
        }
        Some(End::Storm)
    }

    fn goes_on_to_the_end(&mut self) -> End {
        let storm = self.goes_on_until(None);
        let served = self.lanes.lanes.values().all(|lane| lane.reads.is_empty());
        storm.unwrap_or(if served { End::Served } else { End::Left })
    }

    fn rests_beside_a_read(&mut self) -> bool {
        let (at, frame) = (self.at, self.frame);
        self.next().is_none_or(|next| next > at)
            && self.resting.iter().any(|r| !r.0)
            && self.lanes.start_at(false, frame, || at).is_some()
    }
}

fn play(seed: u64, hold_ends: bool) -> End {
    let mut dice = Dice(seed);
    let (limit, primaries, bursts) = (dice.limit(), 1 + dice.below(3) as usize, dice.below(5) as usize);
    let mut lanes = lanes(limit, primaries, bursts, hold_ends);
    lanes.allow_bypass = dice.one_in(2);
    lanes.staging = 512 * (1 + dice.below(8));
    for id in 1..=3 {
        lanes.lanes.insert(id, Lane::new(dice.below(4) as i8 - 1, 4096, true));
    }
    let resting = std::iter::repeat_n((false, None), primaries).chain(std::iter::repeat_n((true, None), bursts));
    let mut crew = Crew {
        lanes,
        at: 0,
        frame: None,
        running: Vec::new(),
        resting: resting.collect(),
        looking: VecDeque::new(),
        looks: 0,
        dice,
    };
    for frame in 0..30 {
        crew.frame = Some(frame);
        for _ in 0..crew.dice.below(4) {
            crew.send();
            let later = crew.at + crew.dice.below(4_000);
            if let Some(storm) = crew.goes_on_until(Some(later)) {
                return storm;
            }
            if crew.dice.one_in(100) && crew.rests_beside_a_read() {
                return End::Idle;
            }
        }
        if crew.dice.one_in(4) {
            let end = crew.goes_on_to_the_end();
            if end != End::Served {
                return end;
            }
        }
        crew.frame_ends();
        let next = crew.at + crew.dice.below(12_000);
        if let Some(storm) = crew.goes_on_until(Some(next)) {
            return storm;
        }
    }
    crew.frame = Some(30);
    let end = crew.goes_on_to_the_end();
    assert!(end != End::Served || crew.resting.len() == primaries + bursts, "seed {seed}");
    end
}

#[test]
fn no_read_stays_behind_in_thousands_of_plays() {
    let ends = |hold_ends| {
        let ends: Vec<(u64, End)> = (1..=20_000).map(|seed| (seed, play(seed, hold_ends))).collect();
        let counts = [End::Left, End::Storm, End::Idle].map(|end| ends.iter().filter(|e| e.1 == end).count());
        println!("hold_ends={hold_ends}: {counts:?} of 20000 end with reads left, calls without end, an idle worker");
        (counts, ends.into_iter().find(|e| e.1 != End::Served))
    };
    let ([left, storms, idle], _) = ends(false);
    assert!(left > 100 && storms > 0 && idle > 0, "{left} {storms} {idle}");
    assert_eq!(ends(true), ([0; 3], None));
}

#[test]
fn a_worker_looks_again_when_the_first_hold_is_over() {
    let mut lanes = lanes(DecodeLimit::Ramp(2), 2, 2, true);
    let queue = |lanes: &mut Lanes, id| {
        lanes.lanes.insert(id, Lane::new(0, 64, true));
        (0..4).for_each(|_| lanes.lanes[&id].hold(read(OPT_ZLIB, 0)));
        lanes.submit(id);
    };
    queue(&mut lanes, 1);
    assert_eq!(lanes.looks_again_in(false, || unreachable!()), None, "nothing is held back");
    let jobs = [(); 2].map(|()| lanes.start_at(false, Some(0), || 10).unwrap());
    assert!(lanes.start_at(false, Some(0), || 1_000).is_none());
    let left = |lanes: &Lanes, now| lanes.looks_again_in(false, || now).map(|left| left.as_micros() as u64);
    assert_eq!(left(&lanes, 1_000), Some(LIMITED_MOST_US));
    assert_eq!(left(&lanes, 31_000), Some(LIMITED_MOST_US - 30_000));
    assert_eq!(lanes.looks_again_in(true, || unreachable!()), None, "a burst worker is called when it is wanted");
    queue(&mut lanes, 2);
    assert!(lanes.start_at(false, Some(0), || 21_000).is_none());
    assert_eq!(left(&lanes, 31_000), Some(LIMITED_MOST_US - 30_000), "the first of the two");
    assert_eq!(left(&lanes, 1_000 + LIMITED_MOST_US), Some(20_000), "then the second");
    assert_eq!(left(&lanes, 21_000 + LIMITED_MOST_US), Some(LIMITED_MOST_US), "never at once, without a rest");
    lanes.hold_ends = false;
    assert_eq!(lanes.looks_again_in(false, || unreachable!()), None);
    lanes.hold_ends = true;
    for job in jobs {
        lanes.finish_as(false, job.lane, job.seq, job.staging, job.compressed, Ok(()));
    }
    assert!(lanes.resume(Some(0), || 1_000 + LIMITED_MOST_US));
    assert_eq!(lanes.looks_again_in(false, || unreachable!()), None, "the hold is over");
}
