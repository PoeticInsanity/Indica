// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::{HOLDING_QUEUES, Held, Queue, Releaser, held_report, lock_release_pass};

const COMPUTE: u32 = 2;
const PRESENTS: u64 = 4;
const QUIET_MS: u64 = 2000;
const MOST_MS: u64 = 5000;
const NEXT_MS: u64 = 50;

const SWITCH: &str = "COROQ_QUEUE_LOST_WAITS";

static LOST: AtomicBool = AtomicBool::new(false);
static LONGEST: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(super) struct Stood {
    present: AtomicU64,
    moment: AtomicU64,
}

impl Stood {
    pub(super) fn over(&self) {
        self.present.store(0, Ordering::Relaxed);
        self.moment.store(0, Ordering::Relaxed);
    }
}

fn noted(since: &AtomicU64, now: u64) -> u64 {
    match since.load(Ordering::Relaxed) {
        0 => {
            since.store(now.max(1), Ordering::Relaxed);
            0
        }
        first => now.saturating_sub(first),
    }
}

fn passed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os(SWITCH).map_or_else(crate::host::compute_queue::asynchronous, |v| v != "0");
        tracing::info!(
            on,
            "queues: a memory value nobody writes {} ({SWITCH})",
            if on {
                "holds a queue for four presents, or two seconds with nothing left on the card"
            } else {
                "holds the title's compute queue for as long as it takes"
            }
        );
        on
    })
}

pub(super) fn any() -> bool {
    LOST.load(Ordering::Relaxed)
}

fn stands(queue: &Queue) -> bool {
    (queue.kind == COMPUTE || crate::host::compute_queue::asynchronous())
        && queue.held.try_lock().is_ok_and(|held| matches!(held.first(), Some(Held::Value(wait)) if !wait.met()))
}

fn longest(waiting: &[usize], stood: impl Fn(&Queue) -> u64) -> Option<u64> {
    waiting.iter().map(|&q| unsafe { &*(q as *const Queue) }).filter(|queue| stands(queue)).map(stood).max()
}

fn give_up(why: std::fmt::Arguments<'_>) {
    if LOST.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::warn!(
        "queues: {why}, and nobody wrote it: until the game ends, no picture waits for the title's compute queue any \
         more, and what it computes may be missing from some ({SWITCH}=0: the queue stands there)"
    );
    for line in held_report() {
        tracing::warn!("  {line}");
    }
}

pub(super) fn presented(present: u64) {
    if any() || HOLDING_QUEUES.is_empty() {
        return;
    }
    let stood = {
        let _one = lock_release_pass(Releaser::Present);
        let waiting = smallvec::SmallVec::<[usize; 4]>::from_slice(&HOLDING_QUEUES.lock());
        longest(&waiting, |queue| noted(&queue.stood.present, present))
    };
    let Some(presents) = stood.filter(|&n| n > LONGEST.load(Ordering::Relaxed)) else {
        return;
    };
    LONGEST.store(presents, Ordering::Relaxed);
    if presents.is_power_of_two() {
        tracing::info!("queues: a queue has stood at a memory value for {presents} presents, the longest so far");
    }
    if presents >= PRESENTS && passed() {
        give_up(format_args!("a queue stood at a memory value for {presents} presents"));
    }
}

fn hopeless(stood: u64, quiet: impl FnOnce() -> bool) -> bool {
    let least = if any() { NEXT_MS } else { QUIET_MS };
    stood >= MOST_MS || (stood >= least && quiet())
}

pub(super) fn overdue() -> bool {
    if !passed() {
        return false;
    }
    let stood = HOLDING_QUEUES
        .try_lock()
        .and_then(|waiting| longest(&waiting, |queue| noted(&queue.stood.moment, crate::host::now_ms())));
    let Some(stood) = stood.filter(|&ms| hopeless(ms, || !crate::host::flying())) else {
        return false;
    };
    give_up(format_args!("a queue stood at a memory value for {stood} ms"));
    true
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::{QUEUE_INTERFACES, QueueDesc, create, lock, present, queue, release_held, signal};
    use super::*;
    use crate::device::fence;
    use crate::device::object::{S_OK, This};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::submission::list::ValueWait;

    const GRAPHICS: u32 = 0;

    struct Waiter {
        queue: This,
        fence: This,
        label: &'static AtomicU64,
    }

    fn made(kind: u32) -> Waiter {
        let (mut title_queue, mut end): (This, This) = (std::ptr::null(), std::ptr::null());
        let desc = QueueDesc { kind, priority: 0, flags: 0, nodes: 1 };
        assert_eq!(create(std::ptr::null(), &desc, &QUEUE_INTERFACES[0], &mut title_queue), S_OK);
        assert_eq!(fence::create(std::ptr::null(), 0, 0, &fence::FENCE_INTERFACES[0], &mut end), S_OK);
        Waiter { queue: title_queue, fence: end, label: Box::leak(Box::new(AtomicU64::new(0))) }
    }

    impl Waiter {
        fn stands_at(&self, value: u64) {
            let wait = ValueWait::for_test(self.label.as_ptr() as u64, 7, value, true);
            lock(&queue(self.queue).held).push(Held::Value(wait));
            HOLDING_QUEUES.lock().push(self.queue as usize);
            assert_eq!(signal(self.queue, self.fence, value), S_OK);
        }

        fn ended(&self) -> u64 {
            fence::value(self.fence)
        }
    }

    fn shown(queue: This) -> i32 {
        present(queue, 0, std::ptr::null(), std::ptr::null())
    }

    #[test]
    fn a_wait_is_hopeless_once_nothing_can_answer_it_any_more() {
        assert!(!hopeless(QUIET_MS - 1, || true));
        assert!(hopeless(QUIET_MS, || true));
        assert!(!hopeless(QUIET_MS, || false));
        assert!(hopeless(MOST_MS, || false));
        let since = AtomicU64::new(0);
        assert_eq!([7, 9, 12].map(|now| noted(&since, now)), [0, 2, 5]);
    }

    #[test]
    fn pictures_go_on_past_a_compute_queue_that_waits_for_nothing() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "pictures_go_on_past_a_compute_queue_that_waits_for_nothing", false);
        }
        unsafe { std::env::set_var(SWITCH, "1") };
        let (graphics, compute) = (made(GRAPHICS), made(COMPUTE));
        compute.stands_at(1);
        compute.label.store(1, Ordering::Release);
        assert_eq!((shown(graphics.queue), compute.ended()), (S_OK, 1), "a value written in time");
        compute.stands_at(2);
        for present in 0..=PRESENTS {
            assert_eq!((shown(graphics.queue), compute.ended(), any()), (S_OK, 1, present == PRESENTS), "present {present}");
        }
        assert_eq!((shown(graphics.queue), compute.ended()), (S_OK, 2), "the present after it gave up");
        compute.stands_at(3);
        assert_eq!((shown(graphics.queue), compute.ended()), (S_OK, 3), "no present waits for the next one");
    }

    #[test]
    fn a_present_behind_a_value_nobody_writes_is_let_go() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_present_behind_a_value_nobody_writes_is_let_go", false);
        }
        unsafe { std::env::set_var("COROQ_ASYNC_COMPUTE", "1") };
        assert!(crate::host::compute_queue::asynchronous());
        let graphics = made(GRAPHICS);
        graphics.stands_at(1);
        release_held(None, Releaser::Queue);
        let since = Instant::now();
        assert_eq!((shown(graphics.queue), graphics.ended()), (S_OK, 1));
        let waited = since.elapsed();
        assert!((Duration::from_millis(QUIET_MS)..Duration::from_millis(MOST_MS)).contains(&waited), "{waited:?}");
        graphics.stands_at(2);
        let since = Instant::now();
        assert_eq!((shown(graphics.queue), graphics.ended()), (S_OK, 2));
        assert!(since.elapsed() < Duration::from_millis(500), "{:?}", since.elapsed());
    }

    #[test]
    fn nothing_changes_without_the_compute_queue() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "nothing_changes_without_the_compute_queue", false);
        }
        assert!(!crate::host::compute_queue::asynchronous());
        let (graphics, compute) = (made(GRAPHICS), made(COMPUTE));
        compute.stands_at(1);
        for _ in 0..4 * PRESENTS {
            assert_eq!((shown(graphics.queue), compute.ended(), any()), (S_OK, 0, false));
        }
        assert_eq!((LONGEST.load(Ordering::Relaxed), passed()), (4 * PRESENTS - 1, false));
    }
}
