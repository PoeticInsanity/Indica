// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::Duration;

use super::super::*;
use super::load::{Ask, Load, Wanted};
use super::machine::{Disk, Drive, Processor, Processors, Taken};

thread_local! {
    pub(in super::super) static NOW: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

const LOOKS_US: f64 = 3.0;
const ASKS_THE_DISK_US: f64 = 5.0;
const MAIN_PRIORITY: i32 = 7;
const LONGEST_US: u64 = 600_000_000;

#[derive(Clone, Copy, Debug)]
pub(super) struct Crew {
    pub(super) primary: usize,
    pub(super) burst: usize,
    pub(super) helpers: usize,
}

impl Crew {
    pub(super) fn of(processor: Processor, ram_gib: u64, helped: bool) -> Crew {
        let [(primary, alone), (_, burst)] = [false, helped].map(|h| crew_for(Some(ram_gib), processor.threads, 0, h));
        Crew { primary, burst, helpers: burst - alone }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Frames {
    pub(super) alone_us: f64,
    pub(super) shared_us: f64,
    pub(super) piece_us: f64,
    pub(super) rounds: usize,
    pub(super) simulated: usize,
    pub(super) least_us: u64,
    pub(super) raised: usize,
    pub(super) helpers: usize,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pc {
    pub(super) name: &'static str,
    pub(super) processor: Processor,
    pub(super) ram_gib: u64,
    pub(super) disk: Disk,
    pub(super) frames: Frames,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Progress {
    pub(super) sent: Option<u64>,
    pub(super) looked: Option<u64>,
    pub(super) done: Option<u64>,
    pub(super) seen: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Served {
    pub(super) class: usize,
    pub(super) read: usize,
    pub(super) sent: u64,
    pub(super) started: u64,
    pub(super) on_disk: u64,
    pub(super) ended: u64,
}

pub(super) struct Outcome {
    pub(super) asks: Vec<Progress>,
    pub(super) served: Vec<Served>,
    pub(super) frames: Vec<u64>,
    pub(super) taken: Taken,
    pub(super) waiting_most: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Send(usize),
    Look(usize),
    Disk(usize),
    Again(usize, u64),
    Frame,
}

#[derive(Clone, Copy)]
enum Role {
    Hand(usize),
    Main,
    Helper,
}

enum Doing {
    Sleeps,
    Looks,
    Asks(Box<Job>),
    Waits(Box<Job>),
    Works(Box<Job>),
    Lands(Box<Job>),
}

struct Hand {
    pace: Pace,
    rests: i32,
    current: i32,
    thread: usize,
    doing: Doing,
    naps: u64,
}

struct Title {
    frames: Frames,
    main: usize,
    resting: Vec<usize>,
    round: usize,
    pieces: usize,
    unfinished: usize,
    alone: bool,
    began: u64,
    number: u64,
    lengths: Vec<u64>,
}

pub(super) struct Play<'a> {
    load: &'a Load,
    start: std::time::Instant,
    now: u64,
    order: u64,
    events: BinaryHeap<Reverse<(u64, u64, Event)>>,
    pub(super) lanes: Lanes,
    processors: Processors,
    drive: Drive,
    roles: Vec<Role>,
    hands: Vec<Hand>,
    asleep: [VecDeque<usize>; 2],
    title: Title,
    under_way: HashMap<u64, Served>,
    array: Array,
    asks: Vec<Progress>,
    open: HashMap<u64, VecDeque<usize>>,
    followers: HashMap<usize, Vec<Event>>,
    left: usize,
    served: Vec<Served>,
    waiting_most: usize,
}

impl<'a> Play<'a> {
    pub(super) fn new(load: &'a Load, pc: Pc, crew: Crew) -> Play<'a> {
        let mut lanes = Lanes::new(true);
        let threads = pc.processor.threads;
        lanes.staging = staging_for(STAGING, true, Some(pc.ram_gib));
        (lanes.large_plain, lanes.barrier_first, lanes.allow_bypass) = (true, true, true);
        lanes.limit = DecodeLimit::of(None, None, pc.processor.cores, false, crew.primary + crew.burst - crew.helpers);
        lanes.primary_workers = crew.primary;
        lanes.burst_threshold = (crew.burst > 0).then_some((2 * crew.primary).max(4));
        for &(id, priority, capacity) in &load.queues {
            lanes.lanes.insert(id, Lane::new(priority, capacity, true));
        }
        let mut processors = Processors::new(pc.processor);
        let (mut roles, mut hands) = (Vec::new(), Vec::new());
        let guard = starvation_guard(None, threads, 0, false);
        let (mut leading, mut slot) = (0, 0);
        spawn_split(crew.primary, crew.burst, |_, overflow| {
            let lead = !overflow && leading < LEADING_WORKERS;
            let pace = Pace {
                base: if overflow { BURST_PRIORITY } else { NORMAL_PRIORITY },
                overflow,
                adaptive: adapts(true, false, overflow, lead),
                many_threads: threads > ABOVE_NORMAL_PAST,
                guard: guard && guard_reader(overflow, slot, crew.primary),
            };
            slot += 1;
            leading += usize::from(lead);
            roles.push(Role::Hand(hands.len()));
            let thread = processors.thread(pace.base, true);
            let rests = lock_priority(pace.base, overflow && crew.helpers > 0);
            hands.push(Hand {
                pace,
                rests,
                current: pace.base,
                thread,
                doing: Doing::Sleeps,
                naps: 0,
            });
            true
        });
        let frames = pc.frames;
        roles.push(Role::Main);
        let main = processors.thread(MAIN_PRIORITY, false);
        let helpers: Vec<usize> = (0..frames.helpers)
            .map(|i| {
                roles.push(Role::Helper);
                processors.thread(if i < frames.raised { 2 } else { 0 }, false)
            })
            .collect();
        let statuses = StatusArray::new(load.asks.len(), true);
        let asleep = [false, true].map(|burst| (0..hands.len()).filter(|&i| hands[i].pace.overflow == burst).collect());
        let mut play = Play {
            load,
            start: std::time::Instant::now(),
            now: 0,
            order: 0,
            events: BinaryHeap::new(),
            lanes,
            processors,
            drive: Drive::new(pc.disk),
            roles,
            hands,
            asleep,
            title: Title {
                frames,
                main,
                resting: helpers,
                round: 0,
                pieces: 0,
                unfinished: 0,
                alone: false,
                began: 0,
                number: 0,
                lengths: Vec::new(),
            },
            under_way: HashMap::new(),
            array: Instance::create(Object::new("dstorage status array", &STATUS_ARRAY_METHODS), statuses).cast(),
            asks: vec![Progress::default(); load.asks.len()],
            open: HashMap::new(),
            followers: HashMap::new(),
            left: load.asks.len(),
            served: Vec::new(),
            waiting_most: 0,
        };
        for (i, ask) in load.asks.iter().enumerate() {
            match ask.after {
                Some((first, _)) => play.followers.entry(first).or_default().push(Event::Send(i)),
                None => play.at(ask.due, Event::Send(i)),
            }
        }
        play.at(0, Event::Frame);
        play
    }

    fn at(&mut self, time: u64, event: Event) {
        self.order += 1;
        self.events.push(Reverse((time.max(self.now), self.order, event)));
    }

    pub(super) fn run(mut self) -> Outcome {
        let gives_up = self.load.ends() + LONGEST_US;
        while self.left > 0 && self.now < gives_up {
            let event = self.events.peek().map(|event| event.0.0);
            let Some(next) = event.into_iter().chain(self.processors.next()).min() else { break };
            self.now = self.now.max(next);
            NOW.set(Some(self.start + Duration::from_micros(self.now)));
            loop {
                let done = self.processors.advance(self.now);
                if done.is_empty() {
                    break;
                }
                for thread in done {
                    match self.roles[thread] {
                        Role::Hand(hand) => self.hand_goes_on(hand),
                        Role::Main | Role::Helper => self.title_goes_on(thread),
                    }
                }
            }
            while self.events.peek().is_some_and(|event| event.0.0 <= self.now) {
                let Reverse((_, _, event)) = self.events.pop().unwrap();
                match event {
                    Event::Send(ask) => self.send(ask),
                    Event::Look(ask) => self.look_at(ask),
                    Event::Disk(hand) => self.the_disk_answers(hand),
                    Event::Again(hand, nap) => self.looks_again(hand, nap),
                    Event::Frame => self.frame(),
                }
            }
        }
        NOW.set(None);
        release(self.array);
        Outcome {
            asks: self.asks,
            served: self.served,
            frames: self.title.lengths,
            taken: self.processors.taken,
            waiting_most: self.waiting_most,
        }
    }

    fn looks_again(&mut self, hand: usize, nap: u64) {
        let Hand { pace, naps, .. } = &self.hands[hand];
        let asleep = &mut self.asleep[usize::from(pace.overflow)];
        let Some(at) = asleep.iter().position(|&one| one == hand && *naps == nap) else { return };
        asleep.remove(at);
        self.looks(hand);
    }

    fn looks(&mut self, hand: usize) {
        self.hands[hand].doing = Doing::Looks;
        self.processors.run(self.hands[hand].thread, LOOKS_US);
    }

    fn frame(&mut self) {
        let title = &mut self.title;
        (title.round, title.alone, title.began) = (0, true, self.now);
        title.number += 1;
        let work = title.frames.alone_us / title.frames.rounds as f64;
        self.processors.run(title.main, work);
    }

    fn simulated(&self) -> Option<u64> {
        let title = &self.title;
        (self.lanes.limit != DecodeLimit::Off && title.round < title.frames.simulated).then_some(title.number)
    }

    fn title_goes_on(&mut self, thread: usize) {
        let title = &mut self.title;
        let frames = title.frames;
        if title.alone {
            title.alone = false;
            title.pieces = ((frames.shared_us / frames.rounds as f64 / frames.piece_us).round() as usize).max(1);
            title.unfinished = title.pieces;
            title.resting.push(thread);
            let mut woken = std::mem::take(&mut title.resting);
            woken.sort_by_key(|&id| (id != title.main, id));
            for id in woken {
                if title.pieces > 0 {
                    title.pieces -= 1;
                    self.processors.run(id, frames.piece_us);
                } else {
                    title.resting.push(id);
                }
            }
            return;
        }
        title.unfinished -= 1;
        if title.pieces > 0 {
            title.pieces -= 1;
            return self.processors.run(thread, frames.piece_us);
        }
        title.resting.push(thread);
        if title.unfinished > 0 {
            return;
        }
        title.round += 1;
        title.resting.retain(|&id| id != title.main);
        if title.round == frames.rounds {
            title.lengths.push(self.now - title.began);
            let next = (title.began + frames.least_us).max(self.now);
            return self.at(next, Event::Frame);
        }
        title.alone = true;
        let (main, over) = (title.main, title.round == frames.simulated);
        self.processors.run(main, frames.alone_us / frames.rounds as f64);
        if over && self.lanes.deferred.is_some() {
            self.wake(false, 1);
        }
    }

    fn wake(&mut self, burst: bool, most: usize) {
        for _ in 0..most {
            let Some(hand) = self.asleep[usize::from(burst)].pop_front() else { return };
            self.looks(hand);
        }
    }

    fn wake_all(&mut self) {
        self.wake(false, usize::MAX);
        self.wake(true, usize::MAX);
    }

    fn send(&mut self, number: usize) {
        let ask: &Ask = &self.load.asks[number];
        let class = self.lanes.lanes[&ask.lane].class;
        for (seq, read) in (self.lanes.next_seq..).zip(ask.reads.clone()) {
            let served = Served { class, read, sent: self.now, started: 0, on_disk: 0, ended: 0 };
            self.under_way.insert(seq, served);
            self.lanes.lanes[&ask.lane].hold(Command::Read(QueuedRead::fixture(request(&self.load.reads[read]))));
        }
        let entry = number as u32;
        assert!(unsafe { &*self.array }.state.begin(number));
        add_object_ref(self.array);
        self.lanes.lanes[&ask.lane].hold(Command::Status(Status {
            array: self.array,
            index: entry,
            submitted: SubmitTime::now(),
            at: right_now(),
        }));
        self.asks[number].sent = Some(self.now);
        self.open.entry(ask.lane).or_default().push_back(number);
        let added = self.lanes.submit(ask.lane);
        self.waiting_most = self.waiting_most.max(self.lanes.lanes.values().map(|lane| lane.reads.len()).sum());
        match self.lanes.wakes_for(added) {
            Wake::All => self.wake_all(),
            Wake::Reads { primary, burst } => {
                self.wake(false, primary);
                self.wake(true, burst);
            }
        }
        self.settle(ask.lane);
        match ask.looks {
            None => {}
            Some(looks) => match looks.behind.filter(|&other| self.asks[other].seen.is_none()) {
                Some(other) => self.followers.entry(other).or_default().push(Event::Look(number)),
                None => self.at(self.now + looks.first, Event::Look(number)),
            },
        }
    }

    fn look_at(&mut self, number: usize) {
        if self.asks[number].seen.is_some() {
            return;
        }
        let now = self.now;
        let result = unsafe { &*self.array }.state.result(number, || now);
        let looks = self.load.asks[number].looks.unwrap();
        if result != E_PENDING {
            return self.see(number);
        }
        if self.asks[number].looked.is_none() {
            self.asks[number].looked = Some(now);
        }
        if looks.every > 0 {
            self.at(now + looks.every, Event::Look(number));
        }
    }

    fn see(&mut self, number: usize) {
        self.asks[number].seen = Some(self.now);
        self.left -= 1;
        for follower in self.followers.remove(&number).unwrap_or_default() {
            let time = match follower {
                Event::Send(ask) => {
                    let ask = &self.load.asks[ask];
                    ask.due.max(self.now + ask.after.map_or(0, |after| after.1))
                }
                Event::Look(ask) => {
                    let sent = self.asks[ask].sent.unwrap_or(self.now);
                    (sent + self.load.asks[ask].looks.map_or(0, |looks| looks.first)).max(self.now)
                }
                Event::Disk(_) | Event::Again(..) | Event::Frame => self.now,
            };
            self.at(time, follower);
        }
    }

    fn settle(&mut self, lane: u64) {
        while let Some(&number) = self.open.get(&lane).and_then(|open| open.front()) {
            let entry = unsafe { &*self.array }.state.entries[number].load(Ordering::Relaxed);
            if entry == E_PENDING {
                return;
            }
            self.open.get_mut(&lane).unwrap().pop_front();
            self.asks[number].done = Some(self.now);
            match self.load.asks[number].looks {
                None => self.see(number),
                Some(looks) if looks.every == 0 && self.asks[number].looked.is_some() => self.see(number),
                Some(_) => {}
            }
        }
    }

    fn set_priority(&mut self, hand: usize, priority: i32) {
        self.hands[hand].current = priority;
        self.processors.prioritize(self.hands[hand].thread, priority);
    }

    fn look_for_a_read(&mut self, hand: usize) {
        let (now, frame) = (self.now, self.simulated());
        if self.lanes.resume(frame, || now) {
            self.wake_all();
        }
        let (pace, burst) = (self.hands[hand].pace, self.hands[hand].pace.overflow);
        let Some(job) = self.lanes.start_at(burst, frame, || now) else {
            let rests = self.hands[hand].rests;
            if self.hands[hand].current != rests {
                self.set_priority(hand, rests);
            }
            if burst && self.lanes.leaves_a_read(frame, || now) {
                self.wake(false, 1);
            }
            let again = self.lanes.looks_again_in(burst, || now);
            self.hands[hand].doing = Doing::Sleeps;
            self.hands[hand].naps += 1;
            self.asleep[usize::from(burst)].push_back(hand);
            if let Some(at_most) = again {
                self.at(now + at_most.as_micros() as u64, Event::Again(hand, self.hands[hand].naps));
            }
            return;
        };
        if self.lanes.leaves_a_read(frame, || now) {
            self.wake(false, 1);
        }
        if !burst && self.lanes.burst_wake() {
            self.wake(true, usize::MAX);
        }
        self.under_way.get_mut(&job.seq).unwrap().started = now;
        let wanted = pace.for_read(job.pressed, job.urgent);
        if wanted != self.hands[hand].current {
            self.set_priority(hand, wanted);
        }
        self.hands[hand].doing = Doing::Asks(Box::new(job));
        self.processors.run(self.hands[hand].thread, ASKS_THE_DISK_US);
    }

    fn wanted(&self, job: &Job) -> &Wanted {
        &self.load.reads[self.under_way[&job.seq].read]
    }

    fn the_disk_answers(&mut self, hand: usize) {
        let Doing::Waits(job) = std::mem::replace(&mut self.hands[hand].doing, Doing::Sleeps) else { unreachable!() };
        let work = f64::from(self.wanted(&job).works_us);
        self.hands[hand].doing = Doing::Works(job);
        self.processors.run(self.hands[hand].thread, work);
    }

    fn hand_goes_on(&mut self, hand: usize) {
        match std::mem::replace(&mut self.hands[hand].doing, Doing::Sleeps) {
            Doing::Sleeps | Doing::Waits(_) => unreachable!(),
            Doing::Looks => self.look_for_a_read(hand),
            Doing::Asks(job) => {
                let (wanted, seq) = (*self.wanted(&job), job.seq);
                self.hands[hand].doing = Doing::Waits(job);
                if wanted.from_memory {
                    self.the_disk_answers(hand);
                } else {
                    let answered = self.drive.read(self.now, wanted.source.into(), wanted.disk_us.into());
                    self.under_way.get_mut(&seq).unwrap().on_disk = answered - self.now;
                    self.at(answered, Event::Disk(hand));
                }
            }
            Doing::Works(job) if !self.wanted(&job).texture => self.finish(hand, *job),
            Doing::Works(mut job) => {
                let (pace, current) = (self.hands[hand].pace, self.hands[hand].current);
                let staged = std::mem::take(&mut job.staging);
                let mut set = Vec::new();
                pace.before_landing(current, true, staged != 0, |priority| { set.push(priority); true }, || ());
                self.lanes.staged -= staged;
                if staged != 0 && std::mem::take(&mut self.lanes.starved) {
                    self.wake_all();
                }
                for priority in set {
                    self.set_priority(hand, priority);
                }
                let lands = f64::from(self.wanted(&job).lands_us);
                self.hands[hand].doing = Doing::Lands(job);
                self.processors.run(self.hands[hand].thread, lands);
            }
            Doing::Lands(job) => self.finish(hand, *job),
        }
    }

    fn finish(&mut self, hand: usize, job: Job) {
        let (pace, current) = (self.hands[hand].pace, self.hands[hand].current);
        if pace.holds_escape(current) {
            self.set_priority(hand, pace.base);
        }
        let served = self.under_way.remove(&job.seq).unwrap();
        self.served.push(Served { ended: self.now, ..served });
        self.lanes.finish_as(job.burst, job.lane, job.seq, job.staging, job.compressed, Ok(()));
        if std::mem::take(&mut self.lanes.starved) {
            self.wake_all();
        }
        self.settle(job.lane);
        self.look_for_a_read(hand);
    }
}

fn request(wanted: &Wanted) -> Request {
    Request {
        options: wanted.options | if wanted.from_memory { OPT_MEMORY_SOURCE } else { 0 },
        destination: std::ptr::null_mut(),
        _page_offset: 0,
        destination_size: wanted.destination,
        source: std::ptr::null(),
        offset: 0,
        source_size: wanted.source,
        intermediate_size: wanted.intermediate,
        tag: 0,
        name: std::ptr::null(),
    }
}
