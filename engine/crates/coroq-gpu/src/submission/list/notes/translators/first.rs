// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, SetThreadPriority};

use super::super::counts::{N, add, priority};
use super::MOST;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_LISTS_DEMAND_PRIORITY";

struct Thread {
    handle: AtomicUsize,
    raised: AtomicBool,
}

static THREADS: [Thread; MOST] = [const { Thread { handle: AtomicUsize::new(0), raised: AtomicBool::new(false) } }; MOST];

thread_local! {
    static OWN: Cell<(u32, i32)> = const { Cell::new((0, 0)) };
}

pub(super) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = tests::ASKED.get() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "command lists: a thread that carries out the title's calls {} ({SWITCH}=1)",
            if on { "takes the priority of a higher one that waits for it" } else { "keeps its own priority, whoever waits for it" }
        );
        on
    });
    on && TURNS.on()
}

pub(in super::super) fn here() -> u32 {
    OWN.get().0
}

pub(super) fn known(index: usize, handle: usize) {
    THREADS[index].handle.store(handle, Release);
}

pub(super) fn begin(index: usize) {
    OWN.set((index as u32 + 1, priority()));
}

fn thread(number: u32) -> Option<&'static Thread> {
    THREADS.get(number.checked_sub(1)? as usize)
}

pub(in super::super) fn goes_first(number: u32) {
    let Some(thread) = thread(number).filter(|_| on()) else { return };
    let (handle, waits) = (thread.handle.load(Acquire) as HANDLE, priority());
    if handle.is_null() || waits <= unsafe { GetThreadPriority(handle) } || unsafe { SetThreadPriority(handle, waits) } == 0 {
        return;
    }
    thread.raised.store(true, Release);
    add(N::WentFirst, 1);
}

pub(super) fn as_before() {
    let (number, own) = OWN.get();
    if thread(number).is_some_and(|thread| thread.raised.load(Relaxed) && thread.raised.swap(false, Acquire)) {
        unsafe { SetThreadPriority(GetCurrentThread(), own) };
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::AsRawHandle;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask, GetThreadTimes, SetThreadAffinityMask};

    use super::super::super::for_test::until;
    use super::super::super::{FREE, Notes, playing, tape};
    use super::*;
    use crate::device::object::This;

    thread_local! {
        pub(super) static ASKED: Cell<Option<bool>> = const { Cell::new(None) };
    }

    fn at(level: i32) {
        assert!(unsafe { SetThreadPriority(GetCurrentThread(), level) } != 0);
    }

    fn only_on(processor: usize) {
        assert!(unsafe { SetThreadAffinityMask(GetCurrentThread(), processor) } != 0);
    }

    fn last_processor() -> usize {
        let (mut mine, mut all) = (0, 0);
        assert!(unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mine, &mut all) } != 0);
        1 << (usize::BITS - 1 - mine.leading_zeros())
    }

    fn worked() -> Duration {
        let [mut began, mut ended, mut inside, mut outside] = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
        assert!(unsafe { GetThreadTimes(GetCurrentThread(), &mut began, &mut ended, &mut inside, &mut outside) } != 0);
        let of = |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        Duration::from_nanos((of(inside) + of(outside)) * 100)
    }

    fn waiting(level: i32, on: bool) {
        ASKED.set(Some(on));
        at(level);
    }

    fn told<R: Send + 'static>(does: impl FnOnce(&AtomicBool) -> R + Send + 'static) -> JoinHandle<R> {
        let told = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let told = Arc::clone(&told);
            move || does(&told)
        });
        assert!(until(|| told.load(SeqCst)));
        thread
    }

    fn taken(processor: usize, most: Duration, over: &Arc<AtomicBool>) -> JoinHandle<()> {
        let over = Arc::clone(over);
        told(move |there| {
            only_on(processor);
            at(1);
            there.store(true, SeqCst);
            while !over.load(SeqCst) && worked() < most {
                (0..1000).for_each(|_| std::hint::spin_loop());
            }
        })
    }

    fn carried_out_by<R: Send + 'static>(index: usize, own: i32, notes: &Arc<Notes>, then: impl FnOnce() -> R + Send + 'static) -> JoinHandle<R> {
        let (notes, ready) = (Arc::clone(notes), Arc::new(AtomicBool::new(false)));
        let thread = std::thread::spawn({
            let ready = Arc::clone(&ready);
            move || {
                at(own);
                begin(index);
                assert!(until(|| ready.load(SeqCst)) && notes.take(FREE));
                notes.carry_out();
                as_before();
                then()
            }
        });
        known(index, thread.as_raw_handle() as usize);
        ready.store(true, SeqCst);
        thread
    }

    #[test]
    fn a_thread_a_higher_one_waits_for_takes_its_priority_until_the_list_is_done() {
        static SEEN: AtomicI32 = AtomicI32::new(0);
        unsafe fn call(_: This, at: *const u8) -> usize {
            let most = Duration::from_millis(unsafe { tape::read(at) });
            assert!(until(|| playing().turn.waited.load(SeqCst) != 0));
            let from = Instant::now();
            while priority() == OWN.get().1 && from.elapsed() < most {
                std::thread::yield_now();
            }
            SEEN.store(priority(), SeqCst);
            tape::one::<u64>()
        }
        let lists = |on, own, waits| {
            let notes = Arc::new(Notes::new());
            notes.tape.begin();
            notes.tape.write(call, if on && waits > own { 10_000u64 } else { 60 });
            let thread = carried_out_by(MOST - 1, own, &notes, move || {
                until(|| {
                    as_before();
                    priority() == own
                });
                priority()
            });
            std::thread::spawn(move || {
                waiting(waits, on);
                assert!(until(|| notes.turn.now.load(SeqCst) != FREE));
                notes.finish();
            })
            .join()
            .unwrap();
            [SEEN.load(SeqCst), thread.join().unwrap()]
        };
        for (own, waits) in [(1, 15), (0, 2), (1, 2)] {
            assert_eq!(lists(true, own, waits), [waits, own]);
            assert_eq!(lists(false, own, waits), [own, own]);
        }
        for (own, waits) in [(1, 1), (1, 0), (2, -1)] {
            assert_eq!(lists(true, own, waits), [own, own], "a thread that waits lower down puts no one first");
        }
    }

    #[test]
    fn a_thread_raised_while_it_goes_back_to_its_own_priority_does_not_keep_the_higher_one() {
        const INDEX: usize = MOST - 3;
        const RAISED: usize = 5000;
        const ENOUGH: usize = 1000;
        let processor = last_processor();
        for loses_its_place in [true, false] {
            let (over, raised) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
            let thread = told({
                let (over, raised) = (Arc::clone(&over), Arc::clone(&raised));
                move |there| {
                    only_on(processor);
                    at(0);
                    begin(INDEX);
                    there.store(true, SeqCst);
                    while !over.load(Relaxed) {
                        if THREADS[INDEX].raised.load(Relaxed) {
                            raised.fetch_add(1, Relaxed);
                        }
                        as_before();
                    }
                    as_before();
                    priority()
                }
            });
            known(INDEX, thread.as_raw_handle() as usize);
            let taker = loses_its_place.then(|| taken(processor, Duration::from_secs(60), &over));
            let counted = std::thread::spawn(move || {
                waiting(2, true);
                let from = Instant::now();
                while raised.load(Relaxed) < RAISED && from.elapsed() < Duration::from_secs(10) {
                    goes_first(INDEX as u32 + 1);
                }
                raised.load(Relaxed)
            })
            .join()
            .unwrap();
            over.store(true, SeqCst);
            let last = thread.join().unwrap();
            taker.map(|taker| taker.join().unwrap());
            assert!(counted >= ENOUGH && last == 0, "raised {counted} times, and at {last} in the end; loses its place: {loses_its_place}");
        }
    }

    #[test]
    fn a_list_that_is_waited_for_is_done_though_its_processor_is_taken() {
        const TAKEN_FOR: Duration = Duration::from_millis(300);
        unsafe fn moved(_: This, at: *const u8) -> usize {
            only_on(unsafe { tape::read(at) });
            tape::one::<usize>()
        }
        unsafe fn work(_: This, _: *const u8) -> usize {
            (0..20_000).for_each(|_| std::hint::spin_loop());
            tape::one::<u64>()
        }
        let processor = last_processor();
        let waited = |on| {
            let (notes, over) = (Arc::new(Notes::new()), Arc::new(AtomicBool::new(false)));
            notes.tape.begin();
            notes.tape.write(moved, processor);
            (0..400).for_each(|_| notes.tape.write(work, 0u64));
            let taker = taken(processor, TAKEN_FOR, &over);
            let carries = carried_out_by(MOST - 2, 0, &notes, || ());
            let took = std::thread::spawn({
                let notes = Arc::clone(&notes);
                move || {
                    waiting(2, on);
                    assert!(until(|| notes.turn.now.load(SeqCst) != FREE));
                    let from = Instant::now();
                    notes.finish();
                    from.elapsed()
                }
            })
            .join()
            .unwrap();
            let before_the_other = !taker.is_finished();
            over.store(true, SeqCst);
            taker.join().unwrap();
            carries.join().unwrap();
            (before_the_other, took)
        };
        let [without, with] = [false, true].map(waited);
        println!("a submission waited {:?} for a list whose thread keeps its own priority, {:?} for one that is put first", without.1, with.1);
        assert_eq!([without.0, with.0], [false, true], "whether the list was done before the thread above it had enough");
    }
}
