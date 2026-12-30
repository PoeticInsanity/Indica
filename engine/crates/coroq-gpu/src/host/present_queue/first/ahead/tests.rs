// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::tests::{Bench, until};
use super::*;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const PATIENT: Duration = Duration::from_secs(15);

#[test]
fn a_wait_goes_behind_the_work_the_card_did_when_the_picture_was_sent() {
    let mut plan = Plan::default();
    let first = plan.frame(100, 2);
    assert_eq!((first, first.of(1)), (Place { mark: 1, base: 100 }, Place { mark: 2, base: 100 }));
    assert_eq!(plan.due(1_000), None, "nothing is known of the first frame");
    plan.learn(first, 101);
    plan.learn(first.of(1), 104);
    let second = plan.frame(110, 2);
    assert_eq!(second.mark, PICTURES + 1);
    assert_eq!([111, 112, 113, 114, 115, 116].map(|value| plan.due(value)), [None, Some(9), None, None, Some(10), None]);
    plan.learn(second, 113);
    plan.frame(120, 2);
    assert_eq!([122, 123, 124].map(|value| plan.due(value)), [None, None, Some(17)], "the latest of the last four frames");
    for _ in 0..FRAMES {
        plan.learn(second, 110);
    }
    plan.frame(130, 2);
    assert_eq!([131, 135].map(|value| plan.due(value)), [Some(25), Some(26)]);
    plan.frame(140, 2);
    assert_eq!(plan.due(200), Some(34), "one wait for both when their places have passed");
    assert_eq!(plan.last(), 40);
}

#[test]
fn a_place_where_the_card_stood_for_nothing_rests() {
    let mut plan = Plan::default();
    let first = plan.frame(0, 2);
    plan.learn(first, 0);
    plan.learn(first.of(1), 0);
    plan.rest(first.of(1).mark);
    for n in 0..RESTS_FOR {
        let base = 10 * u64::from(n + 1);
        let frame = plan.frame(base, 2);
        assert_eq!(plan.due(base + 9), Some(frame.mark), "the other picture keeps its place");
    }
    let frame = plan.frame(9_000, 2);
    assert_eq!(plan.due(9_009), Some(frame.of(1).mark));
}

struct Title {
    host: &'static Host,
    steps: ID3D12Fence,
    submitted: [u64; 2],
    from: u64,
}

impl Title {
    fn work(&mut self, pieces: u64) {
        for _ in 0..pieces {
            let next = self.submitted[GRAPHICS] + 1;
            unsafe { self.host.queues[GRAPHICS].Wait(&self.steps, next - self.from) }.expect("a step");
            self.host.signal(&mut self.submitted, GRAPHICS).expect("a signal");
        }
        crate::host::issue::drain(crate::host::issue::Why::Own);
    }

    fn done(&self) -> u64 {
        unsafe { self.host.fences[GRAPHICS].GetCompletedValue() - self.from }
    }

    fn steps(&self, value: u64) {
        unsafe { self.steps.Signal(value) }.expect("a step");
    }

    fn stands_at(&self, value: u64) {
        until("the card gets there", || self.done() == value);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(self.done(), value, "the card stands there");
    }
}

#[test]
fn the_card_waits_for_a_picture_where_it_stood_in_the_last_frame() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_card_waits_for_a_picture_where_it_stood_in_the_last_frame", true);
    }
    unsafe { std::env::set_var(SWITCH, "2") };
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let pictures = Bench::new(PATIENT);
    let own = make(&host.device, &host.queues[GRAPHICS], Holder::Nobody, ShownOn::default()).expect("a present queue");
    assert!(own.first.set(First::start(own, PATIENT)).is_ok());
    let first = own.ahead().expect("made");
    let taken = || [&EXPECTED, &AHEAD, &GONE, &TOO_SOON, &LET_GO].map(|n| n.load(Relaxed));
    let submitted = host.signalled[GRAPHICS].load(Acquire);
    let mut title = Title { host, steps: pictures.gate(), submitted: [submitted, 0], from: submitted };
    let learned = |place: Place| first.plan().learned[nth(place.mark)].behind.iter().filter(|&&behind| behind > 0).count();
    let send = |place: Place| {
        own.sending(place);
        own.gone(place);
    };

    let frame = own.expects(2).expect("asked for");
    title.work(5);
    title.steps(1);
    title.stands_at(1);
    send(frame);
    until("the first place is learned", || learned(frame) == 1);
    title.steps(3);
    title.stands_at(3);
    send(frame.of(1));
    until("the second place is learned", || learned(frame.of(1)) == 1);
    title.steps(5);
    title.stands_at(5);
    assert_eq!(taken(), [2, 0, 0, 0, 0], "the first frame only shows the places");

    let screen = pictures.gate();
    unsafe { own.queue.Wait(&screen, 1) }.expect("a wait nobody is told of");
    let frame = own.expects(2).expect("asked for");
    title.work(5);
    title.steps(10);
    title.stands_at(7);
    until("it is there before the first picture is sent", || taken() == [4, 2, 0, 1, 0]);
    send(frame);
    title.stands_at(7);
    unsafe { screen.Signal(1) }.expect("the screen takes it");
    title.stands_at(9);
    until("it is there before the second picture is sent", || taken() == [4, 2, 0, 2, 0]);
    send(frame.of(1));
    title.stands_at(10);
    until("it stood for both", || STOOD.load(Relaxed) >= 2);

    until("the places are learned again", || learned(frame) == 2 && learned(frame.of(1)) == 2);
    let frame = own.expects(2).expect("asked for");
    send(frame);
    send(frame.of(1));
    until("both are gone", || first.passed() >= frame.of(1).mark);
    until("their places are learned", || learned(frame) == 3 && learned(frame.of(1)) == 3);
    title.steps(18);
    title.work(8);
    title.stands_at(18);
    assert!(matches!(taken(), [6, 2, 1 | 2, 2, 0]), "no wait for pictures that have gone: {:?}", taken());

    let frame = own.expects(2).expect("asked for");
    title.work(8);
    title.steps(26);
    until("the card gets to the first place", || unsafe { first.reached.GetCompletedValue() } >= frame.mark);
    let stands = title.done();
    title.stands_at(stands);
    assert!(stands < 26, "it stands before the end of the work");
    own.expects_nothing_more();
    title.stands_at(26);
    assert!(first.passed() >= frame.of(1).mark, "pictures let go hold nothing back");
    line();
}

#[test]
fn the_card_goes_on_where_the_picture_does_not_come_and_the_place_rests() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_card_goes_on_where_the_picture_does_not_come_and_the_place_rests", true);
    }
    unsafe { std::env::set_var(SWITCH, "2") };
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let mut bench = Bench::new(MOST);
    let screen = bench.gate();
    unsafe { bench.queue.queue.Wait(&screen, 1) }.expect("a wait nobody is told of");
    let sent = bench.picture();
    let place = bench.queue.expects(1).expect("asked for");
    bench.queue.sending(place);
    bench.queue.gone(place);
    until("a wait goes behind the work already sent", || LATE.load(Relaxed) == 1);
    bench.next_work(1);
    until("the next work goes on without the picture", || bench.goes_on() == 1);
    until("the place rests", || bench.first().plan().learned[0].rests == RESTS_FOR);
    assert_eq!((bench.queue.completed(), LET_GO.load(Relaxed)), (sent - 1, 1));
    unsafe { screen.Signal(1) }.expect("the screen takes it");
    until("the picture is shown at last", || bench.queue.completed() == sent);
    let frame = bench.queue.expects(1).expect("asked for");
    let far = host.signalled[GRAPHICS].load(Acquire) + 100;
    assert_eq!((frame.mark, bench.first().plan().due(far)), (PICTURES + 1, None), "no wait while it rests");
}
