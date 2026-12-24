// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed, Ordering::SeqCst, fence};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use super::counts::{self, N, add};
use super::{Notes, PLAYED, live};
use crate::device::object::This;

const AT_ONCE: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    None,
    Left(u64),
    Buffer(u64, u64),
    OnThisThread,
}

struct End {
    after: Vec<(Arc<Notes>, u64)>,
    object: usize,
    place: Place,
    end: unsafe fn(This),
    since: Instant,
}

static ENDS: Mutex<VecDeque<End>> = Mutex::new(VecDeque::new());
static WAITING: AtomicUsize = AtomicUsize::new(0);

impl End {
    fn ready(&self) -> bool {
        self.after.iter().all(|(notes, upto)| notes.tape.played() >= *upto)
    }

    fn comes_after_the_call_played_now(&self) -> bool {
        self.after.iter().any(|(notes, upto)| std::ptr::eq(&raw const **notes, PLAYED.get()) && notes.tape.played() < *upto)
    }
}

pub(super) fn later() -> bool {
    static LATER: OnceLock<bool> = OnceLock::new();
    *LATER.get_or_init(|| {
        let later = std::env::var("COROQ_NOTED_ENDS_LATER").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            later,
            "command lists noted: an object the title lets go while calls noted before are still to be carried out {} \
             (COROQ_NOTED_ENDS_LATER)",
            if later { "ends once they are, and the title's thread goes on" } else { "makes the title's thread wait for them" }
        );
        later
    })
}

fn ends() -> MutexGuard<'static, VecDeque<End>> {
    ENDS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn waiting() -> bool {
    WAITING.load(SeqCst) != 0
}

pub(super) fn put_off(object: This, end: unsafe fn(This), leave: impl FnOnce() -> Place) -> bool {
    let after = live::owing();
    #[cfg(test)]
    super::for_test::between();
    if after.is_empty() {
        return false;
    }
    let place = leave();
    if place == Place::OnThisThread {
        super::before_an_end();
        return false;
    }
    after.iter().for_each(|(notes, _)| notes.ask());
    #[cfg(test)]
    super::for_test::before_it_waits();
    {
        let mut ends = ends();
        ends.push_back(End { after, object: object as usize, place, end, since: Instant::now() });
        WAITING.store(ends.len(), SeqCst);
    }
    fence(SeqCst);
    look();
    true
}

fn next() -> Option<End> {
    if !waiting() {
        return None;
    }
    let mut ends = ends();
    if !ends.front()?.ready() {
        return None;
    }
    let next = ends.pop_front();
    WAITING.store(ends.len(), SeqCst);
    next
}

pub(super) fn look() -> bool {
    for _ in 0..AT_ONCE {
        let Some(over) = next() else {
            return false;
        };
        unsafe { (over.end)(over.object as This) };
        counts::put_off(over.since);
    }
    true
}

pub(super) fn another_buffer_over(start: u64, end: u64) {
    if WAITING.load(Relaxed) == 0 {
        return;
    }
    for over in ends().iter_mut() {
        if let Place::Buffer(from, to) = over.place
            && from < end
            && start < to
        {
            over.place = Place::None;
            crate::memory::shadow::unregister(over.object, from);
            add(N::BuffersOver, 1);
        }
    }
}

pub(super) fn missed_at(address: u64) {
    if WAITING.load(Relaxed) != 0 && !PLAYED.get().is_null() {
        looked_for(address);
    }
}

#[cold]
fn looked_for(address: u64) {
    let there = |end: &End| end.place == Place::Left(address) && end.comes_after_the_call_played_now();
    if ENDS.try_lock().is_ok_and(|ends| ends.iter().any(there)) {
        add(N::LookedForLate, 1);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::super::for_test::{self, Owed, until};
    use super::super::{playing, tape, translators};
    use super::*;
    use crate::device::object::{self, Object, Table};

    const ROUNDS: usize = 400;
    const THREADS: usize = 4;
    const EACH: usize = 8;
    const MANY: usize = ROUNDS * THREADS * EACH;
    const ALONE: usize = MANY;
    const OVERTAKEN: usize = MANY + 1;

    static LEFT: [AtomicU32; MANY + 2] = [const { AtomicU32::new(0) }; MANY + 2];
    static ENDED: [AtomicU32; MANY + 2] = [const { AtomicU32::new(0) }; MANY + 2];
    static EARLY: AtomicU32 = AtomicU32::new(0);

    #[repr(C)]
    struct Thing {
        header: Object,
        number: usize,
    }

    static TABLE: Table<3> = Table([std::ptr::null(), object::add_ref as *const (), let_go as *const ()]);

    extern "system" fn let_go(this: This) -> u32 {
        object::release_boxed_leaving(this, |thing: &Thing| {
            LEFT[thing.number].fetch_add(1, SeqCst);
            Place::None
        })
    }

    impl Drop for Thing {
        fn drop(&mut self) {
            ENDED[self.number].fetch_add(1, SeqCst);
        }
    }

    fn thing(number: usize) -> This {
        let thing: This = Box::into_raw(Box::new(Thing { header: Object::new(&TABLE), number })).cast();
        object::add_ref(thing);
        thing
    }

    fn times(of: &[AtomicU32], number: usize) -> u32 {
        of[number].load(SeqCst)
    }

    #[test]
    fn an_object_let_go_while_calls_noted_before_are_owed_ends_after_them_and_nobody_waits() {
        if !for_test::alone(module_path!(), "an_object_let_go_while_calls_noted_before_are_owed_ends_after_them_and_nobody_waits") {
            return;
        }
        let owed = Owed::new();
        assert_eq!(let_go(thing(ALONE)), 0);
        assert_eq!([&LEFT, &ENDED].map(|of| times(of, ALONE)), [1, 0], "it ended before the calls noted before it");
        assert!(waiting());
        owed.carried_out();
        assert!(until(|| times(&ENDED, ALONE) != 0), "it never ended");
        assert_eq!([&LEFT, &ENDED].map(|of| times(of, ALONE)), [1, 1]);
    }

    #[test]
    fn an_object_let_go_as_the_last_calls_are_carried_out_ends_all_the_same() {
        if !for_test::alone(module_path!(), "an_object_let_go_as_the_last_calls_are_carried_out_ends_all_the_same") {
            return;
        }
        for_test::overtaken(Owed::new());
        assert_eq!(let_go(thing(OVERTAKEN)), 0);
        assert!(until(|| times(&ENDED, OVERTAKEN) != 0), "nobody looked at it after the calls were carried out");
        assert_eq!([&LEFT, &ENDED].map(|of| times(of, OVERTAKEN)), [1, 1]);
    }

    #[test]
    fn what_a_noted_call_names_is_there_until_it_is_carried_out_and_ends_once() {
        if !for_test::alone(module_path!(), "what_a_noted_call_names_is_there_until_it_is_carried_out_and_ends_once") {
            return;
        }
        unsafe fn names(_: This, at: *const u8) -> usize {
            let number: usize = unsafe { tape::read(at) };
            EARLY.fetch_add(times(&ENDED, number), SeqCst);
            tape::one::<usize>()
        }
        unsafe fn last(_: This, _: *const u8) -> usize {
            playing().player.closed.set(true);
            tape::one::<usize>()
        }
        assert!(translators::there_are());
        for_test::made_as(true, || ());
        let recorded = |round: usize, thread: usize| {
            let notes = Arc::new(Notes::new());
            let mut dice = ((round * THREADS + thread) as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            notes.begin();
            for k in 0..EACH {
                let number = (round * THREADS + thread) * EACH + k;
                let object = thing(number);
                (0..1 + dice % 3).for_each(|_| notes.tape.write(names, number));
                if dice % 5 < 2 {
                    notes.ask();
                }
                for_test::pause(&mut dice);
                let_go(object);
                assert!(times(&LEFT, number) + times(&ENDED, number) > 0, "neither gone from its place nor ended");
                for_test::pause(&mut dice);
            }
            notes.tape.write(last, 0usize);
            notes.finish();
        };
        let later = counts::of(N::PutOff);
        for round in 0..ROUNDS {
            std::thread::scope(|scope| (0..THREADS).for_each(|thread| drop(scope.spawn(move || recorded(round, thread)))));
            let of_the_round = round * THREADS * EACH..(round + 1) * THREADS * EACH;
            let ended = || of_the_round.clone().all(|number| times(&ENDED, number) > 0);
            assert!(until(ended), "round {round}: every noted call is carried out, and an object they waited for never ended");
        }
        let later = counts::of(N::PutOff) - later;
        println!("{later} of {MANY} objects ended after calls that were still to be carried out when the title let them go");
        assert_eq!(EARLY.load(SeqCst), 0, "an object ended before a call that names it was carried out");
        assert!((0..MANY).all(|number| times(&ENDED, number) == 1), "an object ended twice");
        assert!(later as usize > MANY / 4);
    }
}
