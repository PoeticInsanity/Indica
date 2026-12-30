// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn a_chunk_never_ends_between_two_barriers_that_go_together() {
    let waits = |access: [u32; 2]| GlobalBarrier { sync: [2; 2], access };
    let most = record_workers::chunk();
    let mut chunk = Chunk::default();
    chunk.commands.extend((1..most).map(|_| Command::Dispatch(1, 1, 1)));
    assert!(!chunk.ends());
    chunk.commands.push(Command::Global(waits([16, 128])));
    assert!(chunk.calls() == most && !chunk.ends());
    assert!(chunk.merge_barriers(&[waits([16, 64])], &[]));
    assert!(matches!(chunk.commands.last(), Some(Command::Barriers(_))) && chunk.calls() == most && !chunk.ends());
    chunk.commands.push(Command::Dispatch(1, 1, 1));
    assert!(chunk.ends());
}

struct Written {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    stream: Arc<Stream>,
    played: Arc<Mutex<Vec<usize>>>,
    _opened: crate::host::SoftwareDevice,
}

impl Written {
    fn new() -> Self {
        let device = crate::host::software_device();
        unsafe {
            let allocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList7 =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            Written { allocator, stream: Stream::new(list.clone()), list, played: Arc::default(), _opened: device }
        }
    }

    fn begin(&self, packets: usize) {
        record_workers::PACKETS_FORCED.set(Some(packets));
        self.stream.begin();
        self.played.lock().unwrap().clear();
    }

    fn call(&self, n: usize) {
        let played = Arc::clone(&self.played);
        assert!(self.stream.capture(|_| Command::Call(Box::new(move |_| played.lock().unwrap().push(n)))));
    }

    fn played(&self) -> usize {
        self.played.lock().unwrap().len()
    }

    fn asked(&self) -> bool {
        self.stream.back().owner.busy()
    }

    fn begin_unopened(&self, opened: &Arc<std::sync::atomic::AtomicUsize>) {
        unsafe { self.list.Close() }.expect("the list closed first");
        let (allocator, list, opened) = (self.allocator.clone(), self.list.clone(), Arc::clone(opened));
        self.stream.open_late(Box::new(move || unsafe {
            opened.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            allocator.Reset().expect("the allocator");
            list.Reset(&allocator, None).expect("the list");
        }));
        self.begin(1);
    }

    fn written(&self) -> Vec<usize> {
        self.stream.back().retained.iter().map(|chunk| chunk.commands.len()).filter(|&commands| commands > 0).collect()
    }

    fn until(&self, done: impl Fn() -> bool) {
        let since = std::time::Instant::now();
        while !done() {
            assert!(since.elapsed().as_secs() < 20, "{} calls played, written {:?}", self.played(), self.written());
            std::thread::yield_now();
        }
    }

    fn again(&self) {
        self.stream.clear();
        unsafe {
            self.allocator.Reset().expect("the allocator again");
            self.list.Reset(&self.allocator, None).expect("the list again");
        }
    }
}

#[test]
fn packets_left_to_wait_are_played_in_order_whoever_ends_the_list() {
    let packet = record_workers::chunk();
    let written = Written::new();
    let ends: [fn(&Written); 4] = [
        |w| assert!(w.stream.close(None) && w.stream.join()),
        |w| {
            assert!(w.stream.close(None));
            std::thread::scope(|scope| assert!(scope.spawn(|| w.stream.join()).join().unwrap()));
        },
        |w| {
            w.stream.native(Location::caller());
            unsafe { w.list.Close() }.expect("a list that was played here");
        },
        |w| {
            w.stream.quiesce();
            assert!(!w.stream.join());
            unsafe { w.list.Close() }.expect("a list that was played here");
        },
    ];
    for packets in [1, 4] {
        for (end, ends) in ends.iter().enumerate() {
            for calls in [1, packet - 1, packet, packet + 1, 4 * packet - 1, 4 * packet, 4 * packet + 1, 11 * packet + 7] {
                for in_place in [false, true] {
                    written.begin(packets);
                    for n in 0..calls {
                        written.call(n);
                        if in_place && n == calls / 2 {
                            let played = written.stream.enter_native(Location::caller()).then(|| written.played());
                            assert_eq!(played, Some(n + 1), "what comes before is in the list");
                            written.stream.leave_native();
                        }
                    }
                    ends(&written);
                    let played = std::mem::take(&mut *written.played.lock().unwrap());
                    assert!(played.iter().copied().eq(0..calls), "{packets} packets, end {end}, {calls} calls, {in_place}");
                    written.again();
                }
            }
        }
    }
}

#[test]
fn a_worker_is_asked_only_once_enough_packets_wait() {
    let packet = record_workers::chunk();
    let written = Written::new();
    let until = |done: &dyn Fn() -> bool| {
        let since = std::time::Instant::now();
        while !done() {
            assert!(since.elapsed().as_secs() < 20, "{} calls played", written.played());
            std::thread::yield_now();
        }
    };
    written.begin(4);
    for round in 1..=3 {
        for n in 0..4 * packet - 1 {
            written.call(n);
        }
        assert!(!written.asked() && written.played() == (round - 1) * 4 * packet, "three packets wait");
        assert_eq!(written.stream.waiting_commands(), 0, "no submission counts on a worker for them");
        written.call(0);
        until(&|| written.played() == round * 4 * packet && !written.asked());
    }
    written.call(0);
    assert!(written.stream.close(None));
    until(&|| written.played() == 12 * packet + 1 && !written.asked());
    assert!(written.stream.join());
    written.again();
    written.begin(1);
    (0..packet).for_each(|n| written.call(n));
    until(&|| written.played() == packet);
    assert!(written.stream.close(None) && written.stream.join());
}

#[test]
fn a_launch_shares_the_wait_of_the_one_before_it_when_only_settings_lie_between() {
    use crate::submission::barriers::{ACCESS_COMMON, ACCESS_UNORDERED_ACCESS, SYNC_ALL, SYNC_COMPUTE_SHADING};
    let written = Written::new();
    let stream = &written.stream;
    let wait = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_ALL], access: [ACCESS_UNORDERED_ACCESS, ACCESS_COMMON] };
    let everything = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
    let set = || assert!(stream.capture(|_| Command::StencilRef(1)));
    let launch = || {
        written.call(0);
        assert!(stream.capture_barriers(&[wait], &[]));
        stream.ends_launch();
    };
    let waits = || {
        let waits = |command: &&Command| match command {
            Command::Global(_) => true,
            Command::Barriers(held) => !held.is_empty(),
            _ => false,
        };
        stream.front().open.commands.iter().filter(waits).count()
    };

    written.begin(4);
    assert!(!stream.joins_launch(), "nothing was started before the first");
    launch();
    for _ in 0..3 {
        set();
        assert!(stream.joins_launch());
        assert!(!stream.joins_launch(), "a wait is taken back once");
        assert_eq!(waits(), 0);
        launch();
    }
    assert_eq!(waits(), 1, "one wait after the last of four");

    let between: [(&str, Joins, &dyn Fn()); 6] = [
        ("a barrier right after", Joins::BarrierBetween, &|| assert!(stream.capture_barriers(&[everything], &[]))),
        ("a barrier after a setting", Joins::BarrierBetween, &|| {
            set();
            assert!(stream.capture_barriers(&[everything], &[]));
        }),
        ("other work", Joins::WorkBetween, &|| written.call(1)),
        ("a wait no launch asked for", Joins::WorkBetween, &|| {
            written.call(1);
            assert!(stream.capture_barriers(&[wait], &[]));
        }),
        ("work written in place", Joins::First, &|| {
            assert!(stream.enter_native(Location::caller()));
            stream.leave_native();
        }),
        ("a packet handed on", Joins::First, &|| (0..record_workers::chunk()).for_each(|_| set())),
    ];
    for (what, kept_apart, between) in between {
        let before = waits();
        launch();
        between();
        assert_eq!(stream.how_a_launch_joins(), kept_apart, "{what}");
        let still = matches!(what, "work written in place" | "a packet handed on") || waits() > before;
        assert!(still, "{what}: the wait stays");
    }
    assert!(stream.close(None) && stream.join());
    assert_eq!(stream.how_a_launch_joins(), Joins::WrittenInPlace, "the list is closed");
    assert_eq!(written.played(), 12);
}

#[test]
fn names_leave_the_packets_and_the_waits_as_they_are() {
    use crate::submission::barriers::{ACCESS_COMMON, ACCESS_UNORDERED_ACCESS, SYNC_ALL, SYNC_COMPUTE_SHADING};
    let wait = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_ALL], access: [ACCESS_UNORDERED_ACCESS, ACCESS_COMMON] };
    let everything = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };
    let passes = 2 * record_workers::chunk();
    let plays = |names: bool| {
        let written = Written::new();
        let stream = &written.stream;
        written.begin(4);
        let (mut joined, mut calls) = (0, 0);
        for pass in 0..passes {
            assert!(stream.capture_barriers(&[everything], &[]));
            if names {
                assert!(stream.capture_name(pass > 0, Some(b"a pass\0")));
            }
            for _ in 0..1 + pass % 4 {
                assert!(stream.capture(|_| Command::StencilRef(pass as u32)));
                if stream.joins_launch() {
                    joined += 1;
                } else {
                    assert!(stream.capture_barriers(&[everything], &[]));
                }
                written.call(calls);
                calls += 1;
                assert!(stream.capture_barriers(&[wait], &[]));
                stream.ends_launch();
            }
        }
        if names {
            assert!(stream.capture_name(true, None));
        }
        assert!(stream.close(None) && stream.join());
        assert!(written.played.lock().unwrap().iter().copied().eq(0..calls));
        let back = stream.back();
        let named = back.retained.iter().flat_map(|chunk| &chunk.commands).filter(|c| matches!(c, Command::Named(..))).count();
        assert_eq!(named, if names { passes + 1 } else { 0 });
        let kind = |command: &Command| {
            let empty = matches!(command, Command::Barriers(held) if held.is_empty());
            (!matches!(command, Command::Named(..))).then(|| (std::mem::discriminant(command), empty))
        };
        let packets: Vec<Vec<_>> =
            back.retained.iter().map(|chunk| chunk.commands.iter().filter_map(kind).collect()).collect();
        (joined, packets)
    };
    let (without, with) = (plays(false), plays(true));
    assert!(without.0 > passes && without.1.len() > 2, "launches joined, in several packets: {}, {}", without.0, without.1.len());
    assert!(without == with, "{} launches joined without names, {} with", without.0, with.0);
}

const A_WAIT: GlobalBarrier = GlobalBarrier { sync: [0x80, 0x80], access: [0x10, 0x80] };

fn a_wait() -> Vec<Folded> {
    vec![Folded::Batch(Held::new(&[A_WAIT], &[]))]
}

#[test]
fn a_list_kept_open_takes_what_follows_and_is_closed_by_whoever_ends_it() {
    let written = Written::new();
    let stream = &written.stream;
    let places = || behind::kept_open_for_test().load(std::sync::atomic::Ordering::Relaxed);
    let ends: [(&str, fn(&Stream)); 6] = [
        ("joined", |stream| assert!(stream.join())),
        ("written past the packets", |stream| stream.native(Location::caller())),
        ("a part written past the packets", |stream| assert!(!stream.enter_native(Location::caller()))),
        ("left alone", |stream| stream.quiesce()),
        ("forgotten", |stream| stream.clear()),
        ("finished with those of its submission", |stream| {
            assert!(!stream.front().is_unopened());
            stream.settle(&mut stream.front());
        }),
    ];
    for last_is_a_wait in [false, true] {
        for (what, ends) in ends {
            written.begin(4);
            written.call(0);
            if last_is_a_wait {
                assert!(stream.capture_barriers(&[A_WAIT], &[]));
            }
            assert!(stream.closes(None, true) && places() == 1, "{what}");
            assert!(!stream.capture(|_| Command::StencilRef(1)) && !stream.capturing(), "{what}: the title has closed it");
            assert!(!stream.unopened() && stream.barriers_alone().is_none(), "{what}: it holds work");
            written.until(|| written.played() == 1 && !written.asked());
            assert_eq!(written.written(), [1], "{what}: all but its last wait goes at once");
            unsafe { written.allocator.Reset() }.expect_err("still open for the driver");
            let merged = stream.goes_on_with(&a_wait());
            assert_eq!(merged, Some(last_is_a_wait && coalesce::list_on()), "{what}");
            ends(stream);
            assert_eq!(places(), 0, "{what}: its place is given back");
            assert_eq!(stream.goes_on_with(&a_wait()), None, "{what}: it takes nothing more");
            if what != "forgotten" {
                let waits = 1 + usize::from(last_is_a_wait && !coalesce::list_on());
                assert_eq!(written.written(), [1, waits], "{what}: then what was kept for the end");
            }
            written.again();
        }
    }
}

#[test]
fn a_list_of_barriers_alone_is_opened_only_when_it_is_asked_for() {
    let written = Written::new();
    let stream = &written.stream;
    let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let times = || opened.load(std::sync::atomic::Ordering::Relaxed);
    let recorded = || {
        written.begin_unopened(&opened);
        assert!(stream.capture(|_| Command::StencilRef(1)));
        assert!(stream.capture_barriers(&[A_WAIT], &[]));
        assert!(stream.closes(None, true));
        assert_eq!(behind::kept_open_for_test().load(std::sync::atomic::Ordering::Relaxed), 0, "it takes no place");
        assert!(stream.unopened() && !written.asked());
    };
    recorded();
    assert_eq!(stream.barriers_alone().map(|barriers| barriers.len()), Some(1), "its settings go with it");
    stream.quiesce();
    stream.clear();
    assert_eq!((times(), written.written()), (0, Vec::new()), "never opened");
    unsafe { written.allocator.Reset().and_then(|()| written.list.Reset(&written.allocator, None)) }.expect("still closed");

    recorded();
    assert_eq!(stream.goes_on_with(&a_wait()), Some(coalesce::list_on()), "the next one goes behind it");
    assert!(stream.join() && times() == 1, "opened as it is sent after all");
    assert_eq!(written.written(), [3 - usize::from(coalesce::list_on())]);
    assert!(stream.barriers_alone().is_none());
    written.again();

    written.begin_unopened(&opened);
    written.call(0);
    assert!(stream.closes(None, true) && !stream.unopened(), "work keeps it open");
    assert!(stream.barriers_alone().is_none() && stream.join() && times() == 2);
    written.again();
}

#[test]
fn a_list_of_names_alone_is_as_empty_as_without_them() {
    let written = Written::new();
    let stream = &written.stream;
    let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let times = || opened.load(std::sync::atomic::Ordering::Relaxed);
    let begins = || assert!(stream.capture_name(false, Some(b"a pass\0")));
    let ends = || assert!(stream.capture_name(true, None));
    for sent in [false, true] {
        written.begin_unopened(&opened);
        begins();
        ends();
        assert!(stream.closes(None, sent) && stream.unopened() && !written.asked(), "nothing to open it for");
        stream.quiesce();
        stream.clear();
        assert_eq!((times(), written.written()), (0, Vec::new()), "never opened, its names forgotten");
        unsafe { written.allocator.Reset().and_then(|()| written.list.Reset(&written.allocator, None)) }.expect("still closed");
    }

    written.begin_unopened(&opened);
    begins();
    ends();
    assert!(stream.closes(None, false) && stream.join(), "sent all the same");
    assert_eq!((times(), written.written()), (1, Vec::new()), "opened and closed with nothing in it");
    written.again();

    written.begin_unopened(&opened);
    begins();
    assert!(stream.enter_native(Location::caller()));
    stream.leave_native();
    ends();
    assert!(!stream.closes(None, false), "its caller closes it, as without names");
    assert_eq!((times(), written.written()), (2, vec![1, 1]), "the name begun in it is ended in it");
    unsafe { written.list.Close() }.expect("whole");
    written.again();

    written.begin_unopened(&opened);
    begins();
    written.call(0);
    ends();
    assert!(stream.closes(None, false) && !stream.unopened() && stream.join(), "work opens it");
    assert_eq!((times(), written.written(), written.played()), (3, vec![3], 1));
    written.again();
}

#[test]
fn a_list_is_closed_at_once_when_every_place_is_taken() {
    let written = Written::new();
    let places = behind::kept_open_for_test();
    for (taken, takes) in [(behind::MOST - 1, true), (behind::MOST, false)] {
        places.store(taken, std::sync::atomic::Ordering::Relaxed);
        written.begin(1);
        written.call(0);
        assert!(written.stream.closes(None, true));
        assert_eq!(written.stream.goes_on_with(&a_wait()).is_some(), takes);
        assert!(written.stream.join());
        assert_eq!(places.swap(0, std::sync::atomic::Ordering::Relaxed), taken, "one taken and given back, or none");
        written.again();
    }
}
