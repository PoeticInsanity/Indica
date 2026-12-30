// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicU16;
use std::sync::{Barrier, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::super::title_image::{self, jump, with_code, write};
use super::*;

const WORKER: usize = 0x221_C1F0;
const PUSH: usize = 0x50F_6BD0;
const SLOT: usize = 0x40;
const LEVELS: usize = 7;
const RING: usize = 0x6008;
const THREADS: [usize; 2] = [8, 5];
const THREAD_BLOCK: usize = 0x600;
const LIST_IN_USE: usize = 0x510_53D0;
const LIST_OR_FIRST: usize = 0x502_FD00;
const LISTS_APART: usize = 0x2B1;
const WAITS: usize = 0x17_84D0;
const MERGE_LISTS: usize = 0x4DD_4BC0;
const FORGET_ALL: usize = 0x1_3E60;
const FREE: usize = 0x4D9_C130;

const CODE: [(usize, usize); 18] = [
    (WORKER, 0x1FA),
    (LINK, 0x56),
    (TAKE, 0xB1),
    (0x4DA_41A0, 0x136),
    (PUSH, 0x2D),
    (0x555_B340, 0x4D),
    (BODY, 0xCE),
    (BODY_CALL.0, 5),
    (LIST_OR_FIRST, 0x73),
    (0x510_4C50, 0x26),
    (LIST_IN_USE, 0x75),
    (0x25_31E0, 0xD5),
    (0xC4_8BD0, 0x23),
    (0x350_9850, 0x23),
    (0x52E_3B40, 0x29),
    (0x51F_71B0, 0x13),
    (MERGE_LISTS, 0x300),
    (FORGET_ALL, 0x18),
];
const DATA: [usize; 6] = [GROUPS, who::WORDS, 0x6C6_9946, 0x875_C029, 0xAB6_C900, 0xABB_E2E0];
const NOTHING_HERE: [usize; 13] = [
    0x4FA_B4B0, 0x221_B0F0, 0x221_B180, 0x21B_6FC0, 0x1D8_3960, 0x28B_C4A0, 0x6C_5340, 0x262_2120, 0xB3_E560,
    0x4F7_B6A0, 0x2E7_D530, 0x5930, FREE,
];
const STAGES: usize = 0x542_67A0;
const UNLINK: usize = 0x221_C4F0;
const SHARED_STAGES: usize = 0x7B_5A80;
const READS_THE_THREAD: [usize; 3] = [WORKER + 0x20, 0x502_FD60, 0x51F_71B0];

static ONE_TITLE_AT_A_TIME: Mutex<()> = Mutex::new(());

thread_local! {
    static HOME: Cell<u32> = const { Cell::new(u32::MAX) };
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn title_tls_block() -> usize {
    let at: usize;
    unsafe {
        std::arch::asm!("mov {}, gs:[0x28]", out(reg) at, options(nostack, readonly, preserves_flags));
        (at as *const usize).read()
    }
}

fn with_a_block<T>(place: u32, group: u32, then: impl FnOnce() -> T) -> T {
    let mut block = vec![0u32; THREAD_BLOCK / 4];
    block[who::PLACE_OF_THE_THREAD / 4] = place;
    block[GROUP_OF_THE_THREAD / 4] = group;
    let first = block.as_mut_ptr() as usize;
    let point = |at: usize| unsafe { std::arch::asm!("mov gs:[0x28], {}", in(reg) at, options(nostack)) };
    HOME.set(group);
    point(&raw const first as usize);
    let result = then();
    point(0);
    result
}

fn group_now() -> u32 {
    unsafe { ((title_tls_block() + GROUP_OF_THE_THREAD) as *const u32).read() }
}

unsafe extern "win64" fn waits(slot: usize) {
    let awake = unsafe { &*((slot + 0x10) as *const AtomicU32) };
    let lives = unsafe { &*((((slot + 8) as *const usize).read() + 0x20) as *const AtomicU32) };
    while awake.load(Acquire) == 0 && lives.load(Acquire) != 0 {
        std::thread::yield_now();
    }
}

unsafe extern "win64" fn gives_memory(bytes: usize) -> usize {
    vec![0xAAAA_AAAA_AAAA_AAAAu64; bytes / 8].leak().as_mut_ptr() as usize
}

unsafe extern "win64" fn copies_the_first(list: usize, first: usize) {
    unsafe { (list as *mut u64).write((first as *const u64).read()) };
}

static SEEN: Mutex<Vec<(&str, [usize; 4], bool)>> = Mutex::new(Vec::new());

fn links(base: usize) -> [usize; 4] {
    [(EIGHT, 0x28), (EIGHT, 0x30), (FIVE, 0x28), (FIVE, 0x30)].map(|(group, at)| {
        let to = unsafe { &*((base + GROUPS + GROUP * group as usize + at) as *const AtomicUsize) }.load(Acquire);
        to.checked_sub(base + GROUPS).map_or(usize::MAX, |to| to / GROUP)
    })
}

static TITLE: AtomicUsize = AtomicUsize::new(0);

fn notes_the_links(stage: &'static str) {
    held(&SEEN).push((stage, links(TITLE.load(Acquire)), OPEN.load(Acquire)));
    let from = Instant::now();
    while from.elapsed() < Duration::from_micros(60) {
        std::hint::spin_loop();
    }
}

unsafe extern "win64" fn stages() {
    notes_the_links("before");
}

unsafe extern "win64" fn shared_stages() {
    notes_the_links("shared");
}

fn a_title() -> Option<usize> {
    let data: Vec<usize> = DATA
        .iter()
        .chain(&NOTHING_HERE)
        .copied()
        .chain([STAGES, SHARED_STAGES, WAITS, who::ALLOCATE, who::COPY_LIST])
        .collect();
    let base = with_code(&CODE, &data)?;
    for rva in NOTHING_HERE {
        write(base + rva, &[0x31, 0xC0, 0xC3]);
    }
    for rva in READS_THE_THREAD {
        write(base + rva + 5, &[0x28]);
    }
    jump(base + STAGES, stages as *const () as usize);
    jump(base + SHARED_STAGES, shared_stages as *const () as usize);
    jump(base + WAITS, waits as *const () as usize);
    jump(base + who::ALLOCATE, gives_memory as *const () as usize);
    jump(base + who::COPY_LIST, copies_the_first as *const () as usize);
    write(
        base + BODY_CALL.0 - 4,
        &[&[0x48, 0x83, 0xEC, 0x28], &BODY_CALL.1[..], &[0x48, 0x83, 0xC4, 0x28, 0xC3]].concat(),
    );
    TITLE.store(base, Release);
    Some(base)
}

fn an_image_goes_by(base: usize) {
    let image: Body = unsafe { std::mem::transmute(base + BODY_CALL.0 - 4) };
    unsafe { image() };
}

#[repr(C, align(16))]
struct Task {
    run: unsafe extern "win64" fn(&Task) -> u8,
    parents: AtomicU16,
    children: u8,
    group: u8,
    level: u8,
    weight: u8,
    _to_the_children: [u8; 2],
    to: [usize; 8],
    from: Vec<usize>,
    seed: u64,
    found: AtomicU64,
    runs: AtomicU32,
}

const _: () = assert!(std::mem::offset_of!(Task, to) == 0x10 && std::mem::offset_of!(Task, weight) == 0xD);

static RAN: AtomicUsize = AtomicUsize::new(0);
static HELPING: AtomicUsize = AtomicUsize::new(0);
static MOST_HELPING: AtomicUsize = AtomicUsize::new(0);
static HELPED: AtomicUsize = AtomicUsize::new(0);
static ELSEWHERE: AtomicUsize = AtomicUsize::new(0);
static OTHER_GROUP: AtomicUsize = AtomicUsize::new(0);

fn mixed(a: u64) -> u64 {
    let a = (a ^ a >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let a = (a ^ a >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    a ^ a >> 31
}

unsafe extern "win64" fn runs(task: &Task) -> u8 {
    let helping = HOME.get() == FIVE && u32::from(task.group) == EIGHT;
    if helping {
        MOST_HELPING.fetch_max(HELPING.fetch_add(1, AcqRel) + 1, AcqRel);
        HELPED.fetch_add(1, Relaxed);
    }
    ELSEWHERE.fetch_add(usize::from(HOME.get() == EIGHT && u32::from(task.group) == FIVE), Relaxed);
    OTHER_GROUP.fetch_add(usize::from(group_now() != u32::from(task.group)), Relaxed);
    let parents = task.from.iter().map(|&at| unsafe { &*(at as *const Task) }.found.load(Acquire));
    let mut found = parents.fold(task.seed, |all, one| mixed(all ^ one.rotate_left(9)));
    for _ in 0..400 + task.seed % 4000 {
        found = mixed(found);
    }
    task.found.store(found, Release);
    task.runs.fetch_add(1, AcqRel);
    if helping {
        HELPING.fetch_sub(1, AcqRel);
    }
    RAN.fetch_add(1, AcqRel);
    1
}

static BEGAN: AtomicUsize = AtomicUsize::new(0);
static GO_ON: AtomicBool = AtomicBool::new(false);

unsafe extern "win64" fn waits_for_all(task: &Task) -> u8 {
    BEGAN.fetch_add(1, AcqRel);
    while !GO_ON.load(Acquire) {
        std::thread::yield_now();
    }
    unsafe { runs(task) }
}

impl Task {
    fn new(run: unsafe extern "win64" fn(&Task) -> u8, group: u32, level: usize, seed: usize) -> Task {
        Task {
            run,
            parents: AtomicU16::new(0),
            children: 0,
            group: group as u8,
            level: level as u8,
            weight: 16,
            _to_the_children: [0; 2],
            to: [0; 8],
            from: Vec::new(),
            seed: seed as u64,
            found: AtomicU64::new(0),
            runs: AtomicU32::new(0),
        }
    }
}

fn an_update(tasks: usize, seed: u64) -> Vec<Task> {
    let mut at = seed;
    let mut next = |most: usize| {
        at = at.wrapping_add(0x9E37_79B9_7F4A_7C15);
        (mixed(at) % most as u64) as usize
    };
    let mut all: Vec<Task> =
        (0..tasks).map(|_| Task::new(runs, u32::from(next(10) >= 7), next(LEVELS), next(1 << 40))).collect();
    for task in 12..tasks {
        for _ in 0..next(4) {
            let parent = task - 1 - next(task.min(70));
            let (from, to) = (&raw const all[parent] as usize, &raw const all[task] as usize);
            let children = usize::from(all[parent].children);
            if children < 8 && !all[task].from.contains(&from) {
                all[parent].to[children] = to;
                all[parent].children += 1;
                all[task].from.push(from);
                *all[task].parents.get_mut() += 1;
            }
        }
    }
    all
}

fn rings() -> Vec<u64> {
    let mut rings = vec![0u64; LEVELS * RING / 8];
    for level in 0..LEVELS {
        for (turn, two) in rings[level * RING / 8 + 1..][..1024].iter_mut().enumerate() {
            *two = 2 * turn as u64 | (2 * turn as u64 + 1) << 32;
        }
    }
    rings
}

#[repr(C, align(64))]
struct Slot([usize; SLOT / 8]);

fn put_groups(base: usize, rings: &[Vec<u64>; 2], slots: &mut [Vec<Slot>; 2]) {
    for (number, (rings, slots)) in rings.iter().zip(slots).enumerate() {
        let group = base + GROUPS + GROUP * number;
        *slots = (0..THREADS[number]).map(|place| Slot([0, group, 1, 0, place, 0, 0, 0])).collect();
        for slot in slots.iter_mut() {
            slot.0[3] = slot.0.as_ptr() as usize;
        }
        let words =
            [slots.as_ptr() as usize, rings.as_ptr() as usize, number | THREADS[number] << 32, LEVELS - 1, 1, 0, 0, 0];
        unsafe { (group as *mut [usize; 8]).write(words) };
    }
}

fn lives(base: usize, group: usize) -> &'static AtomicU32 {
    unsafe { &*((base + GROUPS + GROUP * group + 0x20) as *const AtomicU32) }
}

fn played(base: usize, tasks: &[Task], meanwhile: impl Fn()) -> Vec<u64> {
    for counter in [&RAN, &MOST_HELPING, &HELPED, &ELSEWHERE, &OTHER_GROUP] {
        counter.store(0, Release);
    }
    let rings = [rings(), rings()];
    let mut slots = [Vec::new(), Vec::new()];
    let kept = links(base);
    put_groups(base, &rings, &mut slots);
    if kept[3] == EIGHT as usize {
        unsafe { help_all_along(true) };
    }
    std::thread::scope(|scope| {
        for (group, slots) in slots.iter().enumerate() {
            for (place, slot) in slots.iter().enumerate() {
                let slot = &raw const *slot as usize;
                scope.spawn(move || {
                    let worker: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + WORKER) };
                    with_a_block(place as u32, group as u32, || {
                        unsafe { worker(slot) };
                        assert_eq!(group_now(), group as u32, "a thread keeps the group of another");
                    });
                });
            }
        }
        let push: unsafe extern "win64" fn(usize, &Task) = unsafe { std::mem::transmute(base + PUSH) };
        let roots = tasks.iter().filter(|task| task.from.is_empty());
        roots.for_each(|task| unsafe { push(base + GROUPS + GROUP * usize::from(task.group), task) });
        let from = Instant::now();
        while RAN.load(Acquire) < tasks.len() && from.elapsed() < Duration::from_secs(30) {
            meanwhile();
            std::thread::yield_now();
        }
        (0..2).for_each(|group| lives(base, group).store(0, Release));
    });
    assert_eq!(RAN.load(Acquire), tasks.len(), "tasks were lost");
    assert!(tasks.iter().all(|task| task.runs.load(Acquire) == 1));
    assert_eq!([LENT.load(Acquire), HELPING.load(Acquire)], [0, 0]);
    tasks.iter().map(|task| task.found.load(Acquire)).collect()
}

#[test]
fn the_places_are_those_of_the_title() {
    let calls = [BODY_CALL, TITLE_LINKS, TAKES_ITS_OWN[0], TAKES_ITS_OWN[1], TAKES_ELSEWHERE, WAKES_ELSEWHERE];
    calls.iter().for_each(|(rva, bytes)| title_image::assert_holds(*rva, bytes));
    title_image::assert_aims(&[
        (BODY, BODY_CALL.0 + 1, 0),
        (LINK, TITLE_LINKS.0 + 1, 0),
        (TAKE, TAKES_ITS_OWN[0].0 + 1, 0),
        (TAKE, TAKES_ITS_OWN[1].0 + 1, 0),
        (TAKE, TAKES_ELSEWHERE.0 + 1, 0),
        (WAKE, WAKES_ELSEWHERE.0 + 1, 0),
        (who::WORDS, 0xC4_8BE3, 0),
        (who::WORDS, 0x350_9866, 0),
        (who::WORDS, 0x52E_3B53, 0),
        (who::ALLOCATE, 0x25_3200, 0),
        (who::COPY_LIST, 0x25_322D, 0),
    ]);
    for (rva, first) in READS_THE_THREAD.into_iter().zip([0x0C, 0x04, 0x04]) {
        title_image::assert_holds(rva, &[0x65, 0x48, 0x8B, first, 0x25, 0x58, 0, 0, 0]);
    }
}

#[test]
fn an_update_gives_the_same_whether_the_five_help_or_not() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(alone) = a_title() else { return };
    let Some(helped) = a_title() else { return };
    unsafe { place(helped, USUALLY_LENT) }.expect("placed");
    for seed in 1..=6 {
        TITLE.store(alone, Release);
        let as_the_title = played(alone, &an_update(1500, seed), || {});
        assert_eq!([&HELPED, &ELSEWHERE, &OTHER_GROUP].map(|n| n.load(Acquire)), [0; 3]);
        TITLE.store(helped, Release);
        unsafe { help_all_along(true) };
        let with_help = played(helped, &an_update(1500, seed), || {});
        assert!(as_the_title == with_help, "another result with the seed {seed}");
        assert_eq!([&ELSEWHERE, &OTHER_GROUP].map(|n| n.load(Acquire)), [0; 2]);
        let most = MOST_HELPING.load(Acquire);
        assert!(most <= USUALLY_LENT, "{most} threads helped at once");
        unsafe { help_all_along(false) };
        unsafe { title::<Link>(UNLINK)(FIVE, EIGHT) };
    }
}

fn begun_at_once(base: usize, expected: usize) -> usize {
    BEGAN.store(0, Release);
    GO_ON.store(false, Release);
    let tasks: Vec<Task> = (0..14).map(|n| Task::new(waits_for_all, EIGHT, n % LEVELS, n)).collect();
    let (from, all_begun, at_once) = (Instant::now(), Cell::new(None), Cell::new(0));
    played(base, &tasks, || {
        if BEGAN.load(Acquire) >= expected || from.elapsed() > Duration::from_secs(20) {
            let since = all_begun.get().unwrap_or_else(Instant::now);
            all_begun.set(Some(since));
            if since.elapsed() > Duration::from_millis(30) && !GO_ON.load(Acquire) {
                at_once.set(BEGAN.load(Acquire));
                GO_ON.store(true, Release);
            }
        }
    });
    at_once.get()
}

#[test]
fn eight_tasks_run_at_once_and_as_many_more_as_may_help() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    for most in 2..=MOST_LENT {
        let Some(base) = a_title() else { return };
        assert_eq!(begun_at_once(base, 8), 8);
        unsafe { place(base, most) }.expect("placed");
        assert_eq!(begun_at_once(base, 8), 8);
        unsafe { help_all_along(true) };
        assert_eq!(begun_at_once(base, 8 + most), 8 + most);
        assert!(HELPED.load(Acquire) >= most);
        unsafe { help_all_along(false) };
    }
}

#[test]
fn the_title_lends_its_threads_itself_at_the_end_of_an_image_and_nothing_is_lost() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(alone) = a_title() else { return };
    let Some(helped) = a_title() else { return };
    const NONE: usize = usize::MAX;
    let [eight, five] = [EIGHT, FIVE].map(|group| group as usize);
    held(&SEEN).clear();
    TITLE.store(alone, Release);
    an_image_goes_by(alone);
    let nobody = [NONE; 4];
    let both = [five, five, eight, eight];
    assert_eq!(
        std::mem::take(&mut *held(&SEEN)),
        [("before", nobody, false), ("before", nobody, false), ("shared", both, false)]
    );
    assert_eq!(links(alone), nobody);
    unsafe { place(helped, USUALLY_LENT) }.expect("placed");
    TITLE.store(helped, Release);
    an_image_goes_by(helped);
    let ours = [five, NONE, NONE, eight];
    assert_eq!((links(helped), OPEN.load(Acquire)), (ours, true));
    held(&SEEN).clear();
    an_image_goes_by(helped);
    assert_eq!(
        std::mem::take(&mut *held(&SEEN)),
        [("before", ours, true), ("before", ours, true), ("shared", both, false)]
    );
    for seed in 11..=14 {
        TITLE.store(alone, Release);
        let as_the_title = played(alone, &an_update(3000, seed), || {});
        TITLE.store(helped, Release);
        an_image_goes_by(helped);
        let mut tasks = an_update(3000, seed);
        tasks[0].run = waits_for_all;
        GO_ON.store(false, Release);
        let images = Cell::new(0);
        let through_images = played(helped, &tasks, || {
            an_image_goes_by(helped);
            images.set(images.get() + 1);
            GO_ON.store(images.get() >= 3, Release);
        });
        assert!(as_the_title == through_images, "another result with the seed {seed}");
        assert!(images.get() >= 3);
    }
    unsafe { help_all_along(false) };
    an_image_goes_by(helped);
    held(&SEEN).clear();
}

#[test]
fn one_of_the_eight_that_helps_the_five_as_the_title_has_it_stays_one_of_the_eight() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(base) = a_title() else { return };
    unsafe { place(base, USUALLY_LENT) }.expect("placed");
    let rings = [rings(), rings()];
    let mut slots = [Vec::new(), Vec::new()];
    put_groups(base, &rings, &mut slots);
    unsafe { help_all_along(true) };
    let [eight, five] = [EIGHT, FIVE].map(|group| base + GROUPS + GROUP * group as usize);
    let push: unsafe extern "win64" fn(usize, &Task) = unsafe { std::mem::transmute(base + PUSH) };
    let task = Task::new(runs, FIVE, 0, 1);
    unsafe { push(five, &task) };
    with_a_block(0, EIGHT, || unsafe {
        assert_eq!(takes_elsewhere(five), &raw const task as usize);
        assert_eq!((group_now(), LENT.load(Acquire)), (EIGHT, 0));
        assert_eq!(takes_its_own(eight), 0);
        assert_eq!(group_now(), EIGHT);
    });
    unsafe { help_all_along(false) };
}

#[test]
fn no_more_threads_are_woken_than_may_help() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(base) = a_title() else { return };
    unsafe { place(base, USUALLY_LENT) }.expect("placed");
    let rings = [rings(), rings()];
    let mut slots = [Vec::new(), Vec::new()];
    let mut woken = |on: bool, pending: u32| {
        put_groups(base, &rings, &mut slots);
        unsafe { help_all_along(on) };
        slots[1].iter_mut().for_each(|slot| slot.0[2] = 0);
        if !on {
            unsafe { title::<Link>(LINK)(FIVE, EIGHT) };
        }
        let tell: Wake = title(0x4DA_4200);
        unsafe { tell(base + GROUPS, 16 * pending) };
        slots[1].iter().filter(|slot| unsafe { (&raw const slot.0[2]).read_volatile() } != 0).count()
    };
    assert_eq!([8, 9, 10, 11, 12, 20].map(|pending| woken(false, pending)), [0, 1, 2, 3, 4, 5]);
    assert_eq!([8, 9, 10, 11, 12, 20].map(|pending| woken(true, pending)), [0, 1, 2, 3, 3, 3]);
    unsafe { help_all_along(false) };
}

struct Object {
    bytes: Vec<u64>,
    turns: Vec<u32>,
    made: Vec<usize>,
}

impl Object {
    fn new() -> Box<Object> {
        let mut object = Box::new(Object { bytes: vec![0; 0x60], turns: (0..16).collect(), made: vec![0; 16] });
        let at = object.at();
        object.bytes[who::FIRST_LIST / 8] = 0x5E7;
        let (turns, made) = (object.turns.as_mut_ptr() as usize, object.made.as_mut_ptr() as usize);
        unsafe {
            ((at + who::MADE_ROOM) as *mut u32).write(16);
            ((at + who::MADE_TURNS) as *mut usize).write(turns);
            ((at + who::MADE) as *mut usize).write(made);
            ((at + LISTS_APART) as *mut u8).write(1);
        }
        object
    }

    fn at(&self) -> usize {
        self.bytes.as_ptr() as usize
    }

    fn lists_made(&self) -> Vec<usize> {
        let ends = [who::MADE_HEAD, who::MADE_TAIL].map(|at| unsafe { ((self.at() + at) as *const u32).read() });
        let made = unsafe { std::slice::from_raw_parts(self.made.as_ptr(), 16) };
        assert!((ends[0]..ends[1]).all(|at| unsafe { self.turns.as_ptr().add(at as usize).read_volatile() } == at + 1));
        (ends[0]..ends[1]).map(|at| made[at as usize]).collect()
    }
}

#[derive(Debug, PartialEq)]
struct Told {
    words: [u32; 3],
    first_word: u32,
    same_list_again: bool,
    list: [u64; 4],
    after: bool,
}

fn eight_pieces(base: usize, lent: usize) -> (Vec<Told>, usize, bool) {
    let of = |rva: usize| -> Of { unsafe { std::mem::transmute(base + rva) } };
    let word =
        || -> u32 { unsafe { std::mem::transmute::<usize, unsafe extern "win64" fn() -> u32>(base + who::WORD.0)() } };
    let (object, together) = (Object::new(), Barrier::new(8));
    write(base + who::WORDS, &[3, 0, 0, 0].repeat(8));
    let object_at = object.at();
    let piece = |k: usize| {
        let first_word = word();
        unsafe { of(who::SET_WORD.0)(10 + k) };
        together.wait();
        let set = word();
        let list = unsafe { of(LIST_IN_USE)(object_at) };
        together.wait();
        let same_list_again = [LIST_IN_USE, LIST_OR_FIRST].iter().all(|rva| unsafe { of(*rva)(object_at) } == list);
        unsafe { ((list + 8) as *mut u64).write(100 + k as u64) };
        together.wait();
        unsafe { of(who::TAKE_WORD_BACK.0)(0) };
        let list_now = unsafe { (list as *const [u64; 4]).read() };
        unsafe { of(who::FORGET_LIST.0)(object_at) };
        together.wait();
        let after = unsafe { of(LIST_OR_FIRST)(object_at) } == object_at + who::FIRST_LIST;
        Told { words: [set, word(), 10 + k as u32], first_word, same_list_again, list: list_now, after }
    };
    let told: Vec<Told> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|k| {
                let piece = &piece;
                scope.spawn(move || {
                    let guest = k >= 8 - lent;
                    let (place, group) = if guest { (k + lent - 8, FIVE) } else { (k, EIGHT) };
                    with_a_block(place as u32, group, || {
                        if guest {
                            LENT.fetch_add(1, AcqRel);
                            unsafe { lend() };
                        }
                        let told = piece(k);
                        assert_eq!(group_now(), EIGHT);
                        unsafe { give_back() };
                        assert_eq!(group_now(), group);
                        told
                    })
                })
            })
            .collect();
        threads.into_iter().map(|thread| thread.join().expect("a piece")).collect()
    });
    let mut lists = object.lists_made();
    let made = lists.len();
    lists.sort_unstable();
    lists.dedup();
    let empty = (0..8).all(|place| unsafe { ((object_at + 0x188 + 8 * place) as *const usize).read() } == 0);
    (told, made, lists.len() == made && empty)
}

#[test]
fn a_thread_that_helps_has_its_own_lists_and_its_own_word() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(alone) = a_title() else { return };
    let Some(helped) = a_title() else { return };
    let as_the_title = eight_pieces(alone, 0);
    assert!(as_the_title.0.iter().enumerate().all(|(k, told)| {
        *told
            == Told {
                words: [10 + k as u32, 3, 10 + k as u32],
                first_word: 3,
                same_list_again: true,
                list: [0x5E7, 100 + k as u64, 0, 0],
                after: true,
            }
    }));
    assert_eq!((as_the_title.1, as_the_title.2), (8, true));
    unsafe { place(helped, USUALLY_LENT) }.expect("placed");
    for lent in 0..=USUALLY_LENT {
        assert_eq!(eight_pieces(helped, lent), as_the_title, "{lent} threads lent");
    }
    assert_eq!(LENT.load(Acquire), 0);
}

type Of = unsafe extern "win64" fn(usize) -> usize;

fn as_a_guest<T>(place: u32, then: impl FnOnce() -> T) -> T {
    with_a_block(place, FIVE, || {
        LENT.fetch_add(1, AcqRel);
        unsafe { lend() };
        let result = then();
        unsafe { give_back() };
        result
    })
}

#[test]
fn a_list_is_lost_only_when_an_object_has_no_room_left_and_each_one_is_counted() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(base) = a_title() else { return };
    unsafe { place(base, USUALLY_LENT) }.expect("placed");
    let list_in_use: Of = title(LIST_IN_USE);
    for guests in [16, 13] {
        let object = Object::new();
        let lost = LISTS_LOST.load(Acquire);
        MOST_LISTS.store(0, Release);
        let mut lists: Vec<usize> =
            (0..guests).map(|k| as_a_guest(k % 5, || unsafe { list_in_use(object.at()) })).collect();
        lists.extend((guests..16).map(|k| with_a_block(k - guests, EIGHT, || unsafe { list_in_use(object.at()) })));
        assert_eq!(object.lists_made(), lists);
        assert_eq!([MOST_LISTS.load(Acquire), LISTS_LOST.load(Acquire) - lost], [16, 0]);
        as_a_guest(0, || unsafe {
            let list = list_in_use(object.at());
            assert!(!lists.contains(&list) && list_in_use(object.at()) == list);
        });
        assert_eq!(LISTS_LOST.load(Acquire) - lost, 1);
        with_a_block(7, EIGHT, || unsafe { list_in_use(object.at()) });
        assert_eq!([MOST_LISTS.load(Acquire), LISTS_LOST.load(Acquire) - lost], [16, 2]);
        assert_eq!(object.lists_made(), lists);
    }
}

#[test]
fn a_list_put_back_with_the_first_is_not_given_again() {
    let _one = held(&ONE_TITLE_AT_A_TIME);
    let Some(base) = a_title() else { return };
    unsafe { place(base, USUALLY_LENT) }.expect("placed");
    let [list_in_use, list_or_first, merge, forget_all] =
        [LIST_IN_USE, LIST_OR_FIRST, MERGE_LISTS, FORGET_ALL].map(title::<Of>);
    let seen = || {
        let mut object = Object::new();
        object.bytes[who::FIRST_LIST / 8] = 0;
        let (at, first) = (object.at(), object.at() + who::FIRST_LIST);
        let mut lists = Vec::new();
        (0..3)
            .map(|_| unsafe {
                let list = list_in_use(at);
                let kept = [list_in_use(at), list_or_first(at)] == [list; 2];
                merge(at);
                forget_all(at);
                let new = !lists.contains(&list) && list != first;
                lists.push(list);
                (kept, new, list_or_first(at) == first, object.lists_made().len())
            })
            .collect::<Vec<_>>()
    };
    let as_the_title = with_a_block(2, EIGHT, seen);
    assert_eq!(as_the_title, [(true, true, true, 0); 3]);
    assert_eq!(as_a_guest(2, seen), as_the_title);
}

fn fast_cores_of(fast: usize, slower: usize) -> Option<usize> {
    let all = u64::MAX >> (64 - 2 * fast - slower);
    let cores: Vec<(u8, u64)> = (0..fast)
        .map(|core| (u8::from(slower > 0), 0b11u64 << (2 * core)))
        .chain((2 * fast..2 * fast + slower).map(|processor| (0, 1u64 << processor)))
        .collect();
    fast_cores(HybridTopology::from_masks(&cores, &[(32 << 20, all)], all).as_ref())
}

#[test]
fn unasked_the_fast_cores_say_whether_they_help() {
    for nothing in [None, Some(""), Some("  ")] {
        for (fast, slower, helping) in
            [(16, 0, Some(3)), (24, 0, Some(3)), (8, 0, None), (12, 0, None), (8, 8, None), (8, 16, None), (6, 8, None)]
        {
            let counted = fast_cores_of(fast, slower);
            assert_eq!((counted, lent(nothing, counted)), (Some(fast), helping), "{fast} and {slower}, {nothing:?}");
        }
        assert_eq!(lent(nothing, fast_cores(None)), None, "{nothing:?}");
    }
}

#[test]
fn the_limit_is_the_constant() {
    let around = [LENDS_FROM_FAST_CORES - 1, LENDS_FROM_FAST_CORES, LENDS_FROM_FAST_CORES + 1];
    assert_eq!(around.map(|fast| lent(None, Some(fast))), [None, Some(USUALLY_LENT), Some(USUALLY_LENT)]);
}

#[test]
fn a_number_of_threads_a_yes_or_a_no_goes_before_the_cores() {
    for cores in [None, Some(6), Some(8), Some(16), Some(24)] {
        let of = |asked| lent(Some(asked), cores);
        assert_eq!(["0", " 0 ", "off", "5", "-1"].map(of), [None; 5], "{cores:?}");
        assert_eq!(["1", " ON ", "2", "4"].map(of), [Some(3), Some(3), Some(2), Some(4)], "{cores:?}");
    }
}

#[test]
fn the_log_says_why() {
    let unasked = |cores| why(None, cores);
    assert_eq!(unasked(Some(16)), "16 fast cores: on by itself, COROQ_SPARE_THREADS=0 to turn it off");
    assert_eq!(unasked(Some(8)), "8 fast cores: off, COROQ_SPARE_THREADS=1 to try");
    assert_eq!(unasked(None), "unknown number of fast cores: off, COROQ_SPARE_THREADS=1 to try");
    for cores in [None, Some(8), Some(16)] {
        assert_eq!(why(Some(" 0 "), cores), "COROQ_SPARE_THREADS=0");
        assert_eq!(why(Some("1"), cores), "COROQ_SPARE_THREADS=1");
    }
}
