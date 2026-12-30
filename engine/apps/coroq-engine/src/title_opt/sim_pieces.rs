// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch, _rdtsc};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use coroq_hle::diag::turns::Turns;

use super::check_title_code;

mod ahead;
pub(super) use ahead::wanted as ahead_wanted;

const SIMULATION: u32 = 0x2ec6_dc84;
const JOBS_PER_WORKER: u32 = 8;
const OBJECTS_PER_PIECE: u32 = 32;
const SHORT_PIECE_TICKS: u64 = 12_000;
const SHORT_PIECES: u32 = 4;

const MOST_RECORDS: u32 = 8;
const TAKE_TICKS: u32 = 24_000;
const FIRST_COST: u32 = 2_500;
const MOST_COST: u32 = 100_000;

const REGISTER: usize = 0x01c8_6590;
const LAUNCH: usize = 0x021c_3b20;
const PROCESS: usize = 0x04d9_c460;
const INVOKE: usize = 0x0512_9810;
const RANGE_OF_JOB: usize = 0x4200;
const OBJECT_COUNT: usize = 0x0898_2144;
const RECORDS: usize = 0x077a_e168;
const FRAME: usize = 0x077a_e494;

type Range = (usize, usize, &'static str);
type Call = (usize, [u8; 5]);

const SIMULATION_CODE: [Range; 5] = [
    (0x021c_3a50, 0x10e, "7e0ec1b1e3977c09a816b1b0a519507b7491bc5bb42fc5c43d3de95bf418c71c"),
    (0x01f4_1c4c, 0x67, "a1b5aff0a50ad1c4aa471fb975f7ffd79bbc243264fee53fda642e890440111d"),
    (RANGE_OF_JOB, 0x11, "b436e5d5802744fa92f9396712d70b448d62b66b87b8579789771dac142a17d7"),
    (PROCESS, 0x1292, "0c7c49233d6b6d45e281aeed60c73fa50a16d2dcf40da11765d05a7197844372"),
    (INVOKE, 0x1a, "a1d6be6ab139bf4cad1f494657ae30c683bc1c1bf9c438de3767d8e362203b43"),
];
const REGISTER_CALL: Call = (0x021c_3a9a, [0xe8, 0xf1, 0x2a, 0xac, 0xff]);

const UPDATE_CODE: [Range; 2] = [
    (0x0267_77b0, 0xcf, "ad7c4956a9a80ae0f45fc678564609a2fac6d16d8d01f37b397b49ddd33616f1"),
    (0x04ee_a9a0, 0xcd, "45f47cb8dab55d69db4cbedb32a0707c35425df3fa9306bf026103bbe8940e01"),
];
const UPDATE_CALLS: [Call; 2] =
    [(0x0267_7814, [0xe8, 0x87, 0x31, 0x87, 0x02]), (0x0267_7864, [0xe8, 0x37, 0x31, 0x87, 0x02])];

static TITLE: AtomicUsize = AtomicUsize::new(0);
static SEVERAL_AT_A_TIME: AtomicBool = AtomicBool::new(false);
static AHEAD: AtomicBool = AtomicBool::new(false);
static AHEAD_IN_TURNS: Turns = Turns::of(ahead::SWITCH);

fn title() -> usize {
    TITLE.load(Ordering::Relaxed)
}

#[repr(C)]
struct Launch {
    jobs: i32,
    group: *mut u8,
}

#[repr(C)]
struct Pieces {
    next: AtomicU32,
    count: AtomicU32,
}

const _: () = assert!(size_of::<Pieces>() == 8);

fn can_cut(jobs: i32) -> bool {
    (8..=2040).contains(&jobs) && jobs as u32 % JOBS_PER_WORKER == 0
}

fn cut(objects: u32, jobs: u32) -> (u32, u32) {
    let objects = objects.max(1);
    let pieces = objects.div_ceil(OBJECTS_PER_PIECE).clamp(jobs, jobs * 2).min(objects);
    let workers = jobs / JOBS_PER_WORKER;
    (pieces, (workers * 2).max(objects.div_ceil(128).min(8)).min(pieces))
}

type Register = unsafe extern "win64" fn(*const [usize; 4], u32, usize) -> usize;
type Launcher = unsafe extern "win64" fn(*const Launch) -> u8;
type Process = unsafe extern "win64" fn(u32, u32);

unsafe extern "win64" fn register(node: *const [usize; 4], id: u32, parent: usize) -> usize {
    unsafe {
        let register = std::mem::transmute::<usize, Register>(title() + REGISTER);
        let mut given = node.read();
        if id == SIMULATION && given[1] == title() + LAUNCH && can_cut((*(given[0] as *const Launch)).jobs) {
            given[1] = launch as *const () as usize;
        }
        register(&given, id, parent)
    }
}

unsafe extern "win64" fn launch(node: *const Launch) -> u8 {
    unsafe {
        let title = title();
        let launch = std::mem::transmute::<usize, Launcher>(title + LAUNCH);
        let Launch { jobs, group } = node.read();
        let captured = group.add(group.align_offset(16));
        let invoke = group.add(0x30).cast::<usize>();
        let ours = take_pieces as *const () as usize;
        let of_a_range = captured.add(8).cast::<usize>().read() == title + RANGE_OF_JOB;
        if !of_a_range || ![title + INVOKE, ours].contains(&invoke.read()) {
            return launch(node);
        }
        let objects = ((title + OBJECT_COUNT) as *const i32).read().max(0) as u32;
        let (pieces, active) = cut(objects, jobs as u32);
        captured.cast::<Pieces>().write(Pieces { next: AtomicU32::new(active), count: AtomicU32::new(pieces) });
        invoke.write(ours);
        launch(&Launch { jobs: active as i32, group })
    }
}

unsafe extern "win64" fn take_pieces(pieces: *const Pieces, job: *const u8) {
    unsafe {
        let process = std::mem::transmute::<usize, Process>(title() + PROCESS);
        let own = job.add(0x20).cast::<u32>().read();
        each_piece(&*pieces, own, || _rdtsc(), |piece, count| process(piece, count));
    }
}

fn each_piece(pieces: &Pieces, own: u32, clock: impl Fn() -> u64, mut process: impl FnMut(u32, u32)) {
    let count = pieces.count.load(Ordering::Relaxed);
    let (mut first, mut end) = (own, own + 1);
    while first < count {
        let began = clock();
        for piece in first..end {
            process(piece, count);
        }
        if pieces.next.load(Ordering::Relaxed) >= count {
            return;
        }
        let short = clock().wrapping_sub(began) < SHORT_PIECE_TICKS * u64::from(end - first);
        let take = if short { SHORT_PIECES } else { 1 };
        first = pieces.next.fetch_add(take, Ordering::SeqCst);
        end = first.saturating_add(take).min(count);
    }
}

#[repr(C)]
struct Record {
    object: *mut u8,
    _reserved: u32,
    flags: u32,
    data: u64,
    _rest: u64,
}

const _: () = assert!(size_of::<Record>() == 32);

type Update = unsafe extern "win64" fn(*mut u8, *mut u8, u32, u64);
type UpdateObjects = unsafe extern "win64" fn(*const Pieces);

static COSTS: [AtomicU32; 64] = [const { AtomicU32::new(FIRST_COST) }; 64];

unsafe extern "win64" fn update_objects(group: *const Pieces) {
    unsafe {
        let title = title();
        let records = ((title + RECORDS) as *const *const Record).read();
        let frame = ((title + FRAME) as *const u32).read();
        if AHEAD.load(Ordering::Relaxed) && AHEAD_IN_TURNS.on() {
            ahead::update(&*group, records, frame, title);
        } else if SEVERAL_AT_A_TIME.load(Ordering::Relaxed) {
            update_records(&*group, records, frame, &COSTS[group.addr() >> 6 & 63], || _rdtsc());
        } else {
            std::mem::transmute::<usize, UpdateObjects>(title + UPDATE_CODE[1].0)(group);
        }
    }
}

unsafe fn update_records(group: &Pieces, records: *const Record, frame: u32, cost: &AtomicU32, clock: impl Fn() -> u64) {
    let most = (TAKE_TICKS / cost.load(Ordering::Relaxed).max(1)).clamp(1, MOST_RECORDS);
    let began = clock();
    let mut done = 0u32;
    loop {
        let count = group.count.load(Ordering::Relaxed);
        let left = count.saturating_sub(group.next.load(Ordering::Relaxed));
        let take = most.min(left / 16).max(1);
        let first = group.next.fetch_add(take, Ordering::SeqCst);
        if first >= count {
            break;
        }
        let end = first.saturating_add(take).min(count);
        for i in first + 1..end {
            let object = unsafe { (*records.add(i as usize)).object };
            unsafe { _mm_prefetch::<_MM_HINT_T0>(object.wrapping_add(0x28).cast()) };
        }
        for i in first..end {
            unsafe { update_record(records.add(i as usize), frame) };
        }
        done += end - first;
    }
    if done != 0 {
        let ticks = (clock().wrapping_sub(began) / u64::from(done)).min(u64::from(MOST_COST)) as u32;
        cost.store((cost.load(Ordering::Relaxed) * 3 + ticks) / 4, Ordering::Relaxed);
    }
}

#[inline(always)]
unsafe fn update_record(record: *const Record, frame: u32) {
    unsafe {
        let Record { object, flags, data, .. } = record.read();
        if flags & 1 == 0 || object.is_null() {
            return;
        }
        let actor = object.add(0x28).cast::<*mut u8>().read();
        let methods = actor.cast::<*const usize>().read();
        let update = std::mem::transmute::<usize, Update>(methods.add(2).read());
        update(actor, object, frame, data >> 8);
    }
}

fn place(base: usize, info: &coroq_image::Image, code: &[Range], calls: &[Call], hook: usize) -> Result<(), String> {
    for &(rva, len, blake3) in code {
        check_title_code(base, info, rva, len, blake3)?;
    }
    for (rva, bytes) in calls {
        unsafe { coroq_loader::call_site(base + rva, bytes, hook) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(super) fn install(base: usize, info: &coroq_image::Image, pieces: bool, ahead: bool) {
    TITLE.store(base, Ordering::Relaxed);
    SEVERAL_AT_A_TIME.store(pieces, Ordering::Relaxed);
    AHEAD.store(ahead, Ordering::Relaxed);
    let say = |done: Result<(), String>, what: &str, switch: &str| match done {
        Ok(()) => tracing::info!("title_opt: {what} ({switch}=1)"),
        Err(e) => tracing::warn!("title_opt: not done, {what}: {e}"),
    };
    if pieces {
        let done = place(base, info, &SIMULATION_CODE, &[REGISTER_CALL], register as *const () as usize);
        say(done, "the simulation is cut by its number of objects", "COROQ_SIM_PIECES");
    }
    let done = place(base, info, &UPDATE_CODE, &UPDATE_CALLS, update_objects as *const () as usize);
    if ahead {
        say(done, "the data of the objects to update is asked for in advance, eight objects at a time", ahead::SWITCH);
    } else {
        say(done, "the objects to update are taken several at a time", "COROQ_SIM_PIECES");
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_image::{TitleImage, retail_image};
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::ptr::null;
    use std::sync::atomic::{AtomicU8, AtomicU64};

    #[test]
    fn a_cut_never_adds_jobs_and_covers_every_object() {
        for jobs in (8..=2040).step_by(8) {
            for objects in (0..200).chain([255, 256, 257, 1000, 1024, 4095, 4096, 9999, 65_536, i32::MAX as u32]) {
                let (pieces, active) = cut(objects, jobs);
                assert!(1 <= active && active <= pieces && active <= jobs, "{objects} objects, {jobs} jobs");
                assert!(pieces <= jobs * 2 && pieces <= objects.max(1));
                assert!(objects.div_ceil(pieces) <= objects.div_ceil(jobs), "{objects} objects, {jobs} jobs");
                let mut next = 0;
                for piece in 0..pieces {
                    let (each, over) = (objects / pieces, objects % pieces);
                    let first = each * piece + piece.min(over);
                    assert_eq!(first, next);
                    next = first + each + u32::from(piece < over);
                }
                assert_eq!(next, objects);
            }
        }
    }

    #[test]
    fn every_piece_is_done_once_before_the_last_job_ends() {
        for (round, (count, active)) in [(1, 1), (16, 16), (17, 16), (64, 16), (94, 16), (128, 12), (500, 3)].into_iter().enumerate() {
            for quick in [false, true] {
                let pieces = Pieces { next: AtomicU32::new(active), count: AtomicU32::new(count) };
                let done: Vec<AtomicU8> = (0..count).map(|_| AtomicU8::new(0)).collect();
                std::thread::scope(|scope| {
                    for own in 0..active {
                        let (pieces, done) = (&pieces, &done);
                        scope.spawn(move || {
                            let time = Cell::new(0u64);
                            let clock = || {
                                time.set(time.get() + if quick { 100 } else { 20_000_000 });
                                time.get()
                            };
                            each_piece(pieces, own, clock, |piece, of| {
                                assert_eq!(of, count);
                                done[piece as usize].fetch_add(1, Ordering::Relaxed);
                                if (piece + own) % 7 == 0 {
                                    std::thread::yield_now();
                                }
                            });
                        });
                    }
                });
                assert!(done.iter().all(|n| n.load(Ordering::Relaxed) == 1), "round {round}, quick {quick}");
            }
        }
    }

    #[repr(C, align(16))]
    struct Actor {
        methods: *const usize,
        _shape: *const u8,
        calls: AtomicU32,
        _free: [u32; 2],
        _parts: u32,
        _list: *const [usize; 2],
        _kinds: u64,
        given: [AtomicU64; 3],
    }

    impl Actor {
        fn new(methods: *const usize) -> Actor {
            static LIST: [usize; 2] = [0x10, 0x20];
            let (calls, given) = (AtomicU32::new(0), Default::default());
            Actor { methods, _shape: null(), calls, _free: [0; 2], _parts: 2, _list: &raw const LIST, _kinds: 1 << 40, given }
        }
    }

    #[repr(C, align(64))]
    struct Object {
        _before: [u64; 5],
        actor: *const Actor,
    }

    unsafe impl Sync for Actor {}
    unsafe impl Sync for Object {}

    thread_local! {
        static ORDER: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "win64" fn updated(actor: *const Actor, object: *const Object, frame: u32, data: u64) {
        let actor = unsafe { &*actor };
        actor.calls.fetch_add(1, Ordering::Relaxed);
        for (to, value) in actor.given.iter().zip([object as u64, u64::from(frame), data]) {
            to.store(value, Ordering::Relaxed);
        }
        ORDER.with_borrow_mut(|order| order.push(std::ptr::from_ref(actor) as usize));
    }

    struct World {
        _methods: Box<[usize; 3]>,
        actors: Vec<Actor>,
        _objects: Vec<Object>,
        records: Vec<Record>,
    }

    unsafe impl Sync for World {}

    impl World {
        fn new(count: usize) -> World {
            let methods = Box::new([0, 0, updated as *const () as usize]);
            let actors: Vec<Actor> = (0..count).map(|_| Actor::new(methods.as_ptr())).collect();
            let objects: Vec<Object> = actors.iter().map(|actor| Object { _before: [0; 5], actor }).collect();
            let records = objects
                .iter()
                .zip(0u64..)
                .map(|(object, i)| Record {
                    object: std::ptr::from_ref(object).cast_mut().cast(),
                    _reserved: 0,
                    flags: 1 | (i as u32) << 1,
                    data: i.wrapping_mul(0x9e37_79b9_7f4a_7c15),
                    _rest: 0,
                })
                .collect();
            World { _methods: methods, actors, _objects: objects, records }
        }

        fn check(&self, times: u32, frame: u32) {
            for (actor, record) in self.actors.iter().zip(&self.records) {
                assert_eq!(actor.calls.load(Ordering::Relaxed), times);
                let given: Vec<u64> = actor.given.iter().map(|v| v.load(Ordering::Relaxed)).collect();
                assert_eq!(given, [record.object as u64, u64::from(frame), record.data >> 8]);
            }
        }
    }

    #[test]
    fn every_object_is_updated_once_with_what_the_title_gives() {
        for (round, count) in [0usize, 1, 15, 16, 17, 100, 1000, 5000].into_iter().enumerate() {
            for cost in [1, FIRST_COST, 5_000, MOST_COST] {
                let world = World::new(count);
                let group = Pieces { next: AtomicU32::new(0), count: AtomicU32::new(count as u32) };
                let cost = AtomicU32::new(cost);
                std::thread::scope(|scope| {
                    for _ in 0..6 {
                        let (group, world, cost) = (&group, &world, &cost);
                        scope.spawn(move || unsafe {
                            update_records(group, world.records.as_ptr(), 77 + round as u32, cost, || _rdtsc());
                        });
                    }
                });
                world.check(1, 77 + round as u32);
                assert!(group.next.load(Ordering::Relaxed) >= count as u32);
                assert!(cost.load(Ordering::Relaxed) <= MOST_COST);
            }
        }
    }

    #[test]
    fn every_object_is_updated_once_when_its_data_is_asked_for_in_advance() {
        for kind in [ahead::WITH_PARTS, 0] {
            for (round, count) in [0usize, 1, 15, 16, 17, 100, 1000, 5000].into_iter().enumerate() {
                let world = World::new(count);
                let group = Pieces { next: AtomicU32::new(0), count: AtomicU32::new(count as u32) };
                let (frame, title) = (77 + round as u32, (updated as *const () as usize).wrapping_sub(kind));
                std::thread::scope(|scope| {
                    for _ in 0..6 {
                        let (group, world) = (&group, &world);
                        scope.spawn(move || unsafe { ahead::update(group, world.records.as_ptr(), frame, title) });
                    }
                });
                world.check(1, frame);
                assert!(group.next.load(Ordering::Relaxed) >= count as u32);
            }
        }
    }

    #[test]
    fn a_record_without_an_object_is_left_alone() {
        for ahead in [false, true] {
            let mut world = World::new(140);
            world.records[3].flags = 0;
            world.records[9].object = std::ptr::null_mut();
            let group = Pieces { next: AtomicU32::new(0), count: AtomicU32::new(140) };
            let records = world.records.as_ptr();
            unsafe {
                match ahead {
                    true => ahead::update(&group, records, 5, 0),
                    false => update_records(&group, records, 5, &AtomicU32::new(1), || 0),
                }
            }
            let calls: Vec<u32> = world.actors.iter().map(|a| a.calls.load(Ordering::Relaxed)).collect();
            assert!(calls.iter().enumerate().all(|(i, &n)| n == u32::from(i != 3 && i != 9)));
        }
    }

    thread_local! {
        static JOBS: RefCell<Vec<(usize, u32, u32, usize)>> = const { RefCell::new(Vec::new()) };
        static STARTED: RefCell<Vec<(usize, u32)>> = const { RefCell::new(Vec::new()) };
        static PROCESSED: RefCell<Vec<(u32, u32)>> = const { RefCell::new(Vec::new()) };
        static NODES: RefCell<Vec<([usize; 4], u32, usize)>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "win64" fn add_job(group: usize, index: u32, priority: u32, after: usize) {
        JOBS.with_borrow_mut(|jobs| jobs.push((group, index, priority, after)));
    }

    unsafe extern "win64" fn start(group: usize, count: u32) -> u8 {
        STARTED.with_borrow_mut(|started| started.push((group, count)));
        1
    }

    unsafe extern "win64" fn processed(piece: u32, count: u32) {
        PROCESSED.with_borrow_mut(|done| done.push((piece, count)));
    }

    unsafe extern "win64" fn registered(node: *const [usize; 4], id: u32, parent: usize) -> usize {
        NODES.with_borrow_mut(|nodes| nodes.push((unsafe { node.read() }, id, parent)));
        0x1234
    }

    unsafe extern "win64" fn nothing() -> usize {
        0x5678
    }

    const ADD_JOB: usize = 0x04e6_a930;
    const START: usize = 0x04e6_a4b0;
    const GRAPH: usize = 0x012e_c210;
    const NODE: usize = 0x021c_3a50;

    #[repr(C, align(64))]
    struct Group([u8; 0x100]);

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE"]
    fn cut_simulation_matches_retail() {
        let (file, info) = retail_image();
        let stood_in = [REGISTER, GRAPH, ADD_JOB, START].map(|at| (at, at + 16));
        let compared = SIMULATION_CODE.iter().chain(&UPDATE_CODE).map(|&(rva, len, _)| (rva, rva + len));
        let image = TitleImage::retail(&file, &info, &compared.chain(stood_in).collect::<Vec<_>>());
        let base = image.base();
        TITLE.store(base, Ordering::Relaxed);
        for (count, frame) in [(0usize, 1u32), (1, 2), (33, 3), (700, 4)] {
            let world = World::new(count);
            unsafe {
                ((base + RECORDS) as *mut *const Record).write(world.records.as_ptr());
                ((base + FRAME) as *mut u32).write(frame);
            }
            let mut orders = Vec::new();
            for (times, (several, ahead)) in (1..).zip([(false, false), (true, false), (false, true)]) {
                SEVERAL_AT_A_TIME.store(several, Ordering::Relaxed);
                AHEAD.store(ahead, Ordering::Relaxed);
                let group = Pieces { next: AtomicU32::new(0), count: AtomicU32::new(count as u32) };
                ORDER.take();
                unsafe { update_objects(&group) };
                orders.push(ORDER.take());
                world.check(times, frame);
            }
            assert!(orders.iter().all(|order| *order == orders[0]), "one thread alone keeps the title's order");
        }

        install(base, image.info(), true, false);
        image.jump_at(REGISTER, registered as *const () as usize);
        image.jump_at(GRAPH, nothing as *const () as usize);
        image.jump_at(ADD_JOB, add_job as *const () as usize);
        image.jump_at(START, start as *const () as usize);
        image.jump_at(PROCESS, processed as *const () as usize);

        let node: unsafe extern "win64" fn(u32, *const [usize; 4], *mut Group, u32) -> usize =
            unsafe { std::mem::transmute(base + NODE) };
        let captured = [0, base + RANGE_OF_JOB, 0, 0];
        for (id, jobs, ours) in
            [(SIMULATION, 64, true), (SIMULATION + 1, 64, false), (SIMULATION, 12, false), (SIMULATION, 4096, false)]
        {
            let mut group = Box::new(Group([0; 0x100]));
            let at = &raw mut *group;
            NODES.take();
            assert_eq!(unsafe { node(jobs, &captured, at, id) }, 0x1234);
            let nodes = NODES.take();
            let (given, to, parent) = nodes[0];
            assert_eq!((nodes.len(), to, parent), (1, id, 0));
            let run = if ours { launch as *const () as usize } else { base + LAUNCH };
            assert_eq!(given[1], run);
            assert_eq!(unsafe { at.cast::<u8>().add(0x30).cast::<usize>().read() }, base + INVOKE);
        }

        for objects in [0u32, 1, 40, 500, 3000, 9000] {
            unsafe { ((base + OBJECT_COUNT) as *mut u32).write(objects) };
            let mut group = Box::new(Group([0; 0x100]));
            let at = &raw mut *group as usize;
            unsafe { node(64, &captured, at as *mut Group, SIMULATION) };
            for again in 0..2 {
                JOBS.take();
                STARTED.take();
                unsafe { launch(&Launch { jobs: 64, group: at as *mut u8 }) };
                let (pieces, active) = cut(objects, 64);
                assert_eq!(STARTED.take(), [(at, u32::MAX)]);
                let jobs = JOBS.take();
                assert_eq!(jobs, (0..active).map(|i| (at, i, 7, 0)).collect::<Vec<_>>(), "launch {again}");
                let invoke = unsafe { ((at + 0x30) as *const usize).read() };
                let invoke: unsafe extern "win64" fn(usize, *const u32) = unsafe { std::mem::transmute(invoke) };
                PROCESSED.take();
                for i in 0..active {
                    let mut job = [0u32; 16];
                    job[8] = i;
                    unsafe { invoke(at, job.as_ptr()) };
                }
                let mut done = PROCESSED.take();
                done.sort_unstable();
                assert_eq!(done, (0..pieces).map(|piece| (piece, pieces)).collect::<Vec<_>>());
            }
        }

        let mut group = Box::new(Group([0; 0x100]));
        let at = &raw mut *group as usize;
        unsafe { ((at + 0x30) as *mut usize).write(0x77) };
        JOBS.take();
        STARTED.take();
        unsafe { launch(&Launch { jobs: 24, group: at as *mut u8 }) };
        assert_eq!(JOBS.take().len(), 24);
        assert_eq!(STARTED.take(), [(at, u32::MAX)]);
        assert_eq!(unsafe { ((at + 0x30) as *const usize).read() }, 0x77);
    }
}
