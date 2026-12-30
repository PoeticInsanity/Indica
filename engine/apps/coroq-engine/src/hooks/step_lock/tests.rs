// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use super::super::title_image::{self, assert_aims, assert_holds, with_code};
use super::*;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
static ANSWERS: Mutex<VecDeque<bool>> = Mutex::new(VecDeque::new());
static LEFT_OUT_NOW: AtomicBool = AtomicBool::new(false);
static CHILDREN: Mutex<VecDeque<Child>> = Mutex::new(VecDeque::new());
static EVENTS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static FORGOTTEN: AtomicUsize = AtomicUsize::new(0);
static SLEPT: AtomicU32 = AtomicU32::new(0);
static WOKEN: AtomicU32 = AtomicU32::new(0);

const MAPPED: usize = 0x503_F490;
const COMPONENT: usize = 0xA95_2378;
const NOT_YET: bool = true;
const DONE: bool = false;
const BEFORE_ITS_CHILDREN: u32 = 1;
const AFTER_ITS_CHILDREN: u32 = 0;

#[derive(Clone, Copy)]
struct Child {
    not_yet: bool,
    then_left_out: Option<bool>,
}

extern "system" fn question(_: usize, _: usize) -> u8 {
    u8::from(locked(&ANSWERS).pop_front().unwrap_or(LEFT_OUT_NOW.load(Ordering::Relaxed)))
}

extern "system" fn children(_: usize, _: usize, _: usize, _: f32) -> u8 {
    ended(FORGOTTEN.swap(0, Ordering::Relaxed));
    let Some(child) = locked(&CHILDREN).pop_front() else { return 0 };
    if let Some(left_out) = child.then_left_out {
        LEFT_OUT_NOW.store(left_out, Ordering::Relaxed);
    }
    u8::from(child.not_yet)
}

extern "system" fn event(_: usize, _: u32, event: *const u32) -> usize {
    locked(&EVENTS).push(unsafe { event.read() });
    0
}

extern "system" fn finished(_: usize) -> u8 {
    1
}

extern "system" fn sleep(lock: usize, _: u32, seen: *mut i64) -> u8 {
    SLEPT.fetch_add(1, Ordering::Relaxed);
    let word = unsafe { AtomicI64::from_ptr(lock as *mut i64) };
    unsafe { seen.write(word.fetch_sub(FREE, Ordering::AcqRel)) };
    1
}

extern "system" fn wake(lock: usize, _: u32, _: *mut i64) -> u8 {
    WOKEN.fetch_add(1, Ordering::Relaxed);
    unsafe { AtomicI64::from_ptr(lock as *mut i64) }.fetch_add(FREE, Ordering::AcqRel);
    1
}

struct Title {
    base: usize,
    task: Box<[usize; 16]>,
    node: Box<[usize; 16]>,
    _holds: [Box<[usize; 64]>; 4],
    clock: Box<[f32; 16]>,
}

impl Title {
    fn read() -> Option<Self> {
        let code = [
            (TIMED, 0x286),
            (DRIVER, 0x246),
            (AFTER, 0x290),
            (0x4E2_8F80, 0x10),
            (WAKE, 0x10),
            (SLEEP, 0x10),
            (0x4ED_4A70, 0x10),
        ];
        let sleeps = SLEEPS.map(|(rva, _)| (rva, 5));
        let base = with_code(&[&code[..], &sleeps].concat(), &[COMPONENT])?;
        title_image::write(base + LEFT_OUT, &LEFT_OUT_BYTES);
        let to = |rva: usize, stands_in: usize| title_image::jump(base + rva, stands_in);
        to(0x50E_49F0, children as *const () as usize);
        to(0x4ED_4A70, finished as *const () as usize);
        let mut holds = [(); 4].map(|()| Box::new([0usize; 64]));
        let at = [0, 1, 2, 3].map(|k| holds[k].as_ptr() as usize);
        let [owner, components, component, table] = at;
        holds[0][0x98 / 8] = components;
        holds[1][0x10 / 8] = component;
        holds[2][0x58 / 8] = component;
        (holds[3][0x28 / 8], holds[3][0x30 / 8]) = (base + MAPPED, base + MAPPED);
        holds[3][0x88 / 8] = event as *const () as usize;
        let mut title = Self {
            base,
            task: Box::new([0; 16]),
            node: Box::new([0; 16]),
            _holds: holds,
            clock: Box::new([0.016; 16]),
        };
        title.node[0] = table;
        title.node[1] = FREE as usize;
        title.node[0x60 / 8] = 0xFF00;
        title.task[0x38 / 8] = owner;
        title.task[NODE_OF_TASK / 8] = title.node.as_ptr() as usize;
        title.task[STATE_OF_TASK / 8] = usize::from(NO_STEP_UNDER_WAY);
        Some(title)
    }

    fn stand_in(&self) {
        let to = |rva: usize, stands_in: usize| title_image::jump(self.base + rva, stands_in);
        to(LEFT_OUT, question as *const () as usize);
        to(SLEEP, sleep as *const () as usize);
        to(WAKE, wake as *const () as usize);
    }

    fn lock(&self) -> i64 {
        unsafe { std::ptr::read_volatile(self.node.as_ptr().cast::<i64>().add(1)) }
    }

    fn set_lock(&mut self, word: i64) {
        unsafe { std::ptr::write_volatile(self.node.as_mut_ptr().cast::<i64>().add(1), word) }
    }

    fn state(&self) -> u8 {
        unsafe { std::ptr::read_volatile(self.task.as_ptr().cast::<u8>().add(STATE_OF_TASK)) & NO_STEP_UNDER_WAY }
    }

    fn visit(&mut self, before: u32) -> bool {
        let driver: extern "system" fn(usize, usize, u32) -> u8 = unsafe { std::mem::transmute(self.base + DRIVER) };
        driver(self.task.as_mut_ptr() as usize, self.clock.as_ptr() as usize, before) != 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum With {
    Nothing,
    TheCounts,
    TheFix,
}

fn title(with: With) -> Option<Title> {
    let title = Title::read()?;
    if with != With::Nothing {
        unsafe { place(title.base, with == With::TheFix, true) }.expect("the title's own code");
    }
    title.stand_in();
    LEFT_OUT_NOW.store(false, Ordering::Relaxed);
    locked(&ANSWERS).clear();
    locked(&CHILDREN).clear();
    locked(&EVENTS).clear();
    (SLEPT.store(0, Ordering::Relaxed), WOKEN.store(0, Ordering::Relaxed));
    Some(title)
}

fn children_do(what: &[(bool, Option<bool>)]) {
    let what = what.iter().map(|&(not_yet, then_left_out)| Child { not_yet, then_left_out });
    *locked(&CHILDREN) = what.collect();
}

fn events() -> Vec<u32> {
    std::mem::take(&mut locked(&EVENTS))
}

const BOTH: [u32; 2] = [BEFORE_ITS_CHILDREN, AFTER_ITS_CHILDREN];

#[test]
fn a_step_left_out_between_its_halves_keeps_the_lock_for_ever_and_gives_it_back_with_the_fix() {
    let _turn = locked(&ONE_AT_A_TIME);
    for visit in BOTH {
        for with in [With::Nothing, With::TheCounts, With::TheFix] {
            let Some(mut title) = title(with) else { return };
            children_do(&[(DONE, Some(true))]);
            assert!(title.visit(visit), "{with:?}");
            let left = title.lock();
            assert_eq!(left, if with == With::TheFix { FREE } else { 0 }, "{with:?}, visit {visit}");
            LEFT_OUT_NOW.store(false, Ordering::Relaxed);
            title.visit(visit);
            assert_eq!(
                SLEPT.load(Ordering::Relaxed),
                u32::from(with != With::TheFix),
                "{with:?}: the next step asks for it"
            );
        }
    }
}

#[test]
fn a_step_put_off_with_its_lock_then_left_out_gives_it_back_with_the_fix() {
    let _turn = locked(&ONE_AT_A_TIME);
    for visit in BOTH {
        for with in [With::Nothing, With::TheCounts, With::TheFix] {
            let Some(mut title) = title(with) else { return };
            children_do(&[(NOT_YET, None)]);
            assert!(!title.visit(visit));
            assert_eq!(
                (title.lock(), title.state()),
                (0, if visit == 1 { 0b10 } else { 0b01 }),
                "put off, its lock kept"
            );
            LEFT_OUT_NOW.store(true, Ordering::Relaxed);
            events();
            let counted = LEFT_LOCKED.load(Ordering::Relaxed);
            assert!(title.visit(visit));
            let fixed = with == With::TheFix;
            assert_eq!(title.lock(), if fixed { FREE } else { 0 }, "{with:?}, visit {visit}");
            assert_eq!(title.state() == NO_STEP_UNDER_WAY, fixed);
            let counts = LEFT_LOCKED.load(Ordering::Relaxed) - counted;
            assert_eq!(counts, u64::from(with != With::Nothing));
            assert_eq!(events(), [0u32; 0], "a step left out does nothing else, with or without the fix");
            assert!(title.visit(visit));
            assert_eq!(title.lock(), if fixed { FREE } else { 0 }, "and gives it back once");
            assert_eq!(LEFT_LOCKED.load(Ordering::Relaxed) - counted, counts, "and is counted once");
            if with == With::TheCounts {
                let said = watch::who_has_it(title.node.as_ptr() as usize);
                assert!(said.contains("left out with the lock"), "{said}");
            }
            LEFT_OUT_NOW.store(false, Ordering::Relaxed);
            let never = NEVER_LOCKED.load(Ordering::Relaxed);
            assert!(title.visit(visit));
            assert_eq!(
                (title.lock(), SLEPT.load(Ordering::Relaxed)),
                (FREE, 0),
                "{with:?}: the same task ends its step"
            );
            assert_eq!(NEVER_LOCKED.load(Ordering::Relaxed), never);
            assert!(ended(title.task.as_ptr() as usize).is_none());
        }
    }
}

#[test]
fn a_second_half_alone_does_not_give_back_a_lock_nobody_took_with_the_fix() {
    let _turn = locked(&ONE_AT_A_TIME);
    for visit in BOTH {
        for with in [With::Nothing, With::TheCounts, With::TheFix] {
            let Some(mut title) = title(with) else { return };
            locked(&ANSWERS).extend([false, true, false]);
            assert!(title.visit(visit));
            let fixed = with == With::TheFix;
            assert_eq!(title.lock(), if fixed { FREE } else { 2 * FREE }, "{with:?}, visit {visit}");
            assert_eq!(events().len(), usize::from(!fixed));
            assert!(title.visit(visit));
            assert_eq!(title.lock(), if fixed { FREE } else { 2 * FREE });
        }
    }
}

#[test]
fn the_one_asleep_on_a_lock_given_back_is_woken() {
    let _turn = locked(&ONE_AT_A_TIME);
    let Some(mut title) = title(With::TheFix) else { return };
    children_do(&[(NOT_YET, None)]);
    assert!(!title.visit(BEFORE_ITS_CHILDREN));
    title.set_lock(-FREE);
    LEFT_OUT_NOW.store(true, Ordering::Relaxed);
    assert!(title.visit(BEFORE_ITS_CHILDREN));
    assert_eq!((title.lock(), WOKEN.load(Ordering::Relaxed)), (0, 1), "it has the lock now");
}

#[test]
fn a_step_whose_answer_holds_goes_as_in_the_title() {
    let _turn = locked(&ONE_AT_A_TIME);
    let played = |with: With| {
        let mut title = title(with)?;
        let mut seen = Vec::new();
        for round in 0..40u32 {
            let visit = BOTH[round as usize % 2];
            LEFT_OUT_NOW.store(round % 7 == 6, Ordering::Relaxed);
            children_do(&[(round % 5 == 3, None)]);
            let mut ended = title.visit(visit);
            seen.push((ended, title.lock(), title.state(), events()));
            while !ended {
                ended = title.visit(visit);
                seen.push((ended, title.lock(), title.state(), events()));
            }
        }
        assert_eq!(SLEPT.load(Ordering::Relaxed), 0);
        Some(seen)
    };
    let Some(alone) = played(With::Nothing) else { return };
    assert!(alone.iter().any(|(ended, lock, ..)| !ended && *lock == 0), "some were put off");
    assert_eq!(played(With::TheCounts), Some(alone.clone()));
    assert_eq!(played(With::TheFix), Some(alone));
}

#[test]
fn a_lock_that_is_free_is_never_given_back() {
    for free in [FREE, FREE + 0x7F, 3 * FREE] {
        let word = AtomicI64::new(free);
        assert!(!unsafe { give_back(word.as_ptr() as usize, wake) });
        assert_eq!(word.load(Ordering::Relaxed), free);
    }
    for held in [0i64, 0x4480] {
        let word = AtomicI64::new(held);
        assert!(unsafe { give_back(word.as_ptr() as usize, wake) });
        assert_eq!(word.load(Ordering::Relaxed), held + FREE);
    }
}

#[test]
fn a_step_kept_from_a_task_that_is_gone_gives_nothing_back() {
    let _turn = locked(&ONE_AT_A_TIME);
    let Some(mut title) = title(With::TheFix) else { return };
    let (task, node) = (title.task.as_ptr() as usize, title.node.as_ptr() as usize);
    let step = Step { task, node, thread: 0, since: Instant::now(), left_out: false };
    title.set_lock(0);
    begun(step);
    LEFT_OUT_NOW.store(true, Ordering::Relaxed);
    assert!(title.visit(BEFORE_ITS_CHILDREN));
    assert_eq!(title.lock(), 0, "a new task has no step under way: whoever has the lock keeps it");
    begun(Step { node: node + 0x100, ..step });
    title.task[STATE_OF_TASK / 8] = 0b10;
    assert!(title.visit(BEFORE_ITS_CHILDREN));
    assert_eq!(title.lock(), 0, "the step was of another node");
    assert!(ended(task).is_none());
}

#[test]
fn what_a_half_does_depends_on_both_answers() {
    assert_eq!(second_half(true, true), Some(Fault::LeftLocked));
    assert_eq!(second_half(false, false), Some(Fault::NeverLocked));
    assert_eq!(second_half(true, false), None);
    assert_eq!(second_half(false, true), None);
}

#[test]
fn steps_are_kept_by_task() {
    let _turn = locked(&ONE_AT_A_TIME);
    let step = |task: usize, node: usize| Step { task, node, thread: 7, since: Instant::now(), left_out: false };
    let tasks: Vec<usize> = (0..300).map(|k| 0x7F00_0000_0000 + k * 0x70).collect();
    tasks.iter().for_each(|&task| begun(step(task, task + 8)));
    begun(step(tasks[3], 0x10));
    assert_eq!(ended(tasks[3]).map(|s| s.node), Some(0x10), "the newest one");
    assert!(ended(tasks[3]).is_none());
    for &task in tasks.iter().filter(|&&task| task != tasks[3]) {
        assert_eq!(ended(task).map(|s| s.node), Some(task + 8));
    }
}

#[test]
fn a_sleeper_is_told_once_after_three_seconds() {
    let start = Instant::now();
    let mut asleep = [watch::sleeper(5, start), watch::sleeper(6, start + Duration::from_secs(2))];
    assert!(watch::long_asleep(&mut asleep, start + Duration::from_millis(2_999)).is_empty());
    assert_eq!(watch::long_asleep(&mut asleep, start + Duration::from_secs(4)).len(), 1);
    assert_eq!(watch::long_asleep(&mut asleep, start + Duration::from_secs(9)).len(), 1);
    assert!(watch::long_asleep(&mut asleep, start + Duration::from_secs(60)).is_empty());
}

#[test]
fn the_watch_says_who_has_the_lock() {
    let _turn = locked(&ONE_AT_A_TIME);
    let step =
        Step { task: 0x7F11_0000_0100, node: 0x7F11_0000_0900, thread: 41, since: Instant::now(), left_out: false };
    assert!(watch::who_has_it(step.node).starts_with("no step of a motion task has it"));
    begun(step);
    assert!(
        watch::who_has_it(step.node).contains("on thread 41, has it")
            && watch::who_has_it(step.node).ends_with("still under way")
    );
    ended(step.task);
    locked(&LEFT_BEHIND).push(step);
    assert!(watch::who_has_it(step.node).contains("left out before it gave it back"));
    locked(&LEFT_BEHIND).clear();
}

#[test]
fn both_switches_are_off_unless_one() {
    for off in [None, Some(""), Some("0"), Some("on"), Some("off")] {
        assert!(!asked(off));
    }
    assert!(asked(Some("1")) && asked(Some(" 1 ")));
}

#[test]
fn the_places_are_those_of_the_title_on_this_machine() {
    let read: [(usize, &[u8]); 6] = [
        (LEFT_OUT, &LEFT_OUT_BYTES),
        (WAKE, &WAKE_BYTES),
        (SLEEP, &SLEEP_BYTES),
        (DRIVER, &DRIVER_BYTES),
        (TIMED, &TIMED_BYTES),
        (AFTER, &AFTER_BYTES),
    ];
    read.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    for (rva, bytes) in SLEEPS {
        assert_holds(rva, &bytes);
        assert_aims(&[(SLEEP, rva + 1, 0)]);
    }
    for asks in [DRIVER + DRIVER_ASKS, TIMED + TIMED_ASKS, AFTER + AFTER_ASKS] {
        assert_aims(&[(LEFT_OUT, asks + 1, 0)]);
    }
    assert_aims(&[(TIMED, 0x50E_4816, 0), (AFTER, 0x50E_48EC, 0), (MAPPED, 0x50E_4803, 0), (MAPPED, 0x50E_4912, 0)]);
}

#[test]
fn other_code_is_left_alone() {
    let _turn = locked(&ONE_AT_A_TIME);
    for rva in [DRIVER + DRIVER_ASKS + 1, TIMED + 13, AFTER + AFTER_ASKS + 5, SLEEPS[6].0 + 1, LEFT_OUT + 3] {
        let Some(title) = Title::read() else { return };
        let was = unsafe { ((title.base + rva) as *const u8).read() };
        title_image::write(title.base + rva, &[was ^ 1]);
        assert!(unsafe { place(title.base, true, true) }.is_err(), "title+{rva:#x}");
        for asks in [DRIVER + DRIVER_ASKS, TIMED + TIMED_ASKS, AFTER + AFTER_ASKS] {
            let call = unsafe { ((title.base + asks) as *const u8).read() };
            assert_eq!(call, 0xE8);
        }
        let first: [u8; 5] = unsafe { ((title.base + TIMED + TIMED_ASKS) as *const [u8; 5]).read() };
        assert_eq!(first, five(&TIMED_BYTES, TIMED_ASKS));
    }
}

#[test]
fn a_thread_asleep_on_such_a_lock_is_in_sight_until_it_goes_on() {
    let _turn = locked(&ONE_AT_A_TIME);
    static SEEN: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    extern "system" fn looked_at(lock: usize, count: u32, seen: *mut i64) -> u8 {
        *locked(&SEEN) = watch::asleep_now();
        sleep(lock, count, seen)
    }
    let Some(mut title) = title(With::TheCounts) else { return };
    title_image::jump(title.base + SLEEP, looked_at as *const () as usize);
    title.set_lock(0);
    title.visit(BEFORE_ITS_CHILDREN);
    let lock = title.node.as_ptr() as usize + LOCK_OF_NODE;
    assert_eq!(*locked(&SEEN), [(lock, SLEEPS[0].0)]);
    assert!(watch::asleep_now().is_empty());
    title.set_lock(0);
    title.visit(AFTER_ITS_CHILDREN);
    assert_eq!(*locked(&SEEN), [(lock, SLEEPS[3].0)]);
}

#[test]
fn the_one_who_sleeps_is_never_named_as_the_one_who_has_the_lock() {
    let _turn = locked(&ONE_AT_A_TIME);
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    extern "system" fn asks_who(lock: usize, count: u32, seen: *mut i64) -> u8 {
        locked(&SAID).push(watch::who_has_it(lock - LOCK_OF_NODE));
        sleep(lock, count, seen)
    }
    for visit in BOTH {
        let Some(mut title) = title(With::TheCounts) else { return };
        title_image::jump(title.base + SLEEP, asks_who as *const () as usize);
        children_do(&[(DONE, Some(true))]);
        title.visit(visit);
        LEFT_OUT_NOW.store(false, Ordering::Relaxed);
        title.visit(visit);
        let said = std::mem::take(&mut *locked(&SAID));
        assert!(said.len() == 1 && said[0].contains("was left out before it gave it back"), "{said:?}");
        locked(&LEFT_BEHIND).clear();
        let node = title.node.as_ptr() as usize;
        let since = Instant::now() - Duration::from_millis(1);
        let put_off = Step { task: 0x7F22_0000_0100, node, thread: thread(), since, left_out: false };
        begun(put_off);
        title.set_lock(0);
        title.visit(visit);
        ended(put_off.task);
        let said = std::mem::take(&mut *locked(&SAID));
        assert!(said.len() == 1 && said[0].contains(&format!("{:#x}", put_off.task)), "{said:?}");
        title.set_lock(0);
        title.visit(visit);
        let said = std::mem::take(&mut *locked(&SAID));
        assert!(said.len() == 1 && said[0].starts_with("no step of a motion task has it"), "{said:?}");
    }
}

#[test]
fn the_line_of_each_minute_says_what_was_looked_at() {
    let _turn = locked(&ONE_AT_A_TIME);
    let Some(mut title) = title(With::TheCounts) else { return };
    let before = watch::counted();
    title.visit(BEFORE_ITS_CHILDREN);
    title.visit(AFTER_ITS_CHILDREN);
    title.set_lock(0);
    title.visit(BEFORE_ITS_CHILDREN);
    LEFT_OUT_NOW.store(true, Ordering::Relaxed);
    title.visit(BEFORE_ITS_CHILDREN);
    let after = watch::counted();
    assert_eq!(after.steps - before.steps, 3);
    assert_eq!(after.sleeps.expect("watched") - before.sleeps.expect("watched"), 1);
    assert_eq!(after.tasks_left_out - before.tasks_left_out, 1);
    assert_eq!((after.left_locked, after.never_locked), (before.left_locked, before.never_locked));
}

#[test]
fn the_line_of_each_minute_reads_the_same_for_whoever_searches_it() {
    let quiet = watch::Counted {
        steps: 91_204,
        sleeps: Some(37),
        long_sleeps: 0,
        left_locked: 0,
        given_back: 0,
        never_locked: 0,
        tasks_left_out: 812,
    };
    assert_eq!(
        watch::line(quiet),
        "step lock: 0 left out with the lock taken, 0 given back; 0 left out in their first half alone; looked at: 91204 \
         steps, 812 times a task left out, 37 sleeps on such a lock watched, 0 of three seconds or more"
    );
    assert!(watch::line(watch::Counted { sleeps: None, ..quiet }).ends_with("sleeps on such a lock not watched"));
}

#[test]
fn a_lock_that_is_held_is_given_back_by_the_title_when_its_first_half_was_missed() {
    let _turn = locked(&ONE_AT_A_TIME);
    for visit in BOTH {
        for with in [With::Nothing, With::TheCounts, With::TheFix] {
            let Some(mut title) = title(with) else { return };
            FORGOTTEN.store(title.task.as_ptr() as usize, Ordering::Relaxed);
            assert!(title.visit(visit));
            assert_eq!((title.lock(), events().len()), (FREE, 2), "{with:?}, visit {visit}: never a lock kept by us");
            assert!(title.visit(visit));
            assert_eq!((title.lock(), SLEPT.load(Ordering::Relaxed)), (FREE, 0));
        }
    }
}
