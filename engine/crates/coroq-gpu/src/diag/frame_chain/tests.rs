// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::solve::Piece;
use super::*;

const HZ: i64 = 1_000_000;

#[derive(Default)]
struct Film {
    threads: Vec<(Role, Vec<Event>)>,
}

impl Film {
    fn thread(&mut self, role: Role) -> usize {
        self.threads.push((role, Vec::new()));
        self.threads.len() - 1
    }

    fn put(&mut self, n: usize, what: What, name: Name, [from, to]: [i64; 2], key: u64) {
        self.threads[n].1.push(Event { what, name, from, to, key });
    }

    fn ran(&mut self, n: usize, name: Name, at: [i64; 2]) {
        self.put(n, What::Ran, name, at, 0);
    }

    fn waited(&mut self, n: usize, at: [i64; 2], key: u64) {
        self.put(n, What::Waited, Name::default(), at, key);
    }

    fn woke(&mut self, n: usize, at: i64, key: u64) {
        self.put(n, What::Woke, Name::default(), [at, at], key);
    }

    fn sent(&mut self, n: usize, sent: i64, at: [i64; 2]) {
        self.put(n, What::Sent, Name::default(), [sent, sent], 0);
        self.put(n, What::Card, Name::card(Origin::Title, 0), at, sent as u64);
    }

    fn record(&self) -> Record {
        Record::of(Reach::of(HZ), self.threads.iter().map(|(role, events)| (*role, events.as_slice())))
    }

    fn chain(&self, thread: usize, from: i64, to: i64) -> Vec<Piece> {
        let pieces = self.record().chain(thread, from, to);
        let mut at = to;
        for piece in &pieces {
            assert_eq!(piece.to, at);
            assert!(piece.from < piece.to);
            at = piece.from;
        }
        assert_eq!(at, from);
        pieces
    }
}

fn told(pieces: &[Piece]) -> Vec<(Name, i64)> {
    pieces.iter().map(|p| (p.name, p.to - p.from)).collect()
}

fn of(kind: Kind) -> Name {
    Name::of(kind)
}

fn by(kind: Kind, role: Role) -> Name {
    Name::by(kind, role)
}

const WAKE: u64 = 0x40;
const DONE: u64 = 0x80;
const LISTS: u64 = 0xC0;

fn wave(film: &mut Film, at: i64, phases: [i64; 3]) -> i64 {
    let [render, first] = [0, 1];
    film.ran(render, of(Kind::BeforeWave), [at, at + 1000]);
    let mut ends = at + 1000;
    for (k, took) in phases.into_iter().enumerate() {
        let (n, key) = (first + k, 4 * k as u64);
        film.woke(render, at + 1000, WAKE + key);
        film.waited(n, [at - 200, at + 1020], WAKE + key);
        film.ran(n, Name::phase(10 + k as u32, 0), [at + 1020, at + 1020 + took]);
        film.woke(n, at + 1020 + took, DONE + key);
        ends = ends.max(at + 1020 + took);
    }
    let mut from = at + 1000;
    for (k, took) in phases.into_iter().enumerate() {
        let ended = at + 1020 + took + 30;
        if ended > from {
            film.waited(render, [from, ended], DONE + 4 * k as u64);
            from = ended;
        }
    }
    film.ran(render, of(Kind::Wave), [at + 1000, ends + 30]);
    film.ran(render, of(Kind::AfterWave), [ends + 30, ends + 530]);
    ends + 530
}

fn film_of_a_wave(phases: [i64; 3]) -> Film {
    let mut film = Film::default();
    film.thread(Role::Render);
    (0..3).for_each(|_| {
        film.thread(Role::Recording);
    });
    film.thread(Role::Submitting);
    let over = wave(&mut film, 0, phases);
    film.woke(0, over, LISTS);
    film.waited(4, [-5000, over + 15], LISTS);
    film.ran(4, of(Kind::Present), [over + 15, over + 315]);
    film
}

#[test]
fn one_thread_alone_is_told_by_its_innermost_spans() {
    let mut film = Film::default();
    let n = film.thread(Role::Update);
    film.ran(n, of(Kind::Join), [300, 400]);
    film.ran(n, of(Kind::Update), [100, 700]);
    film.ran(n, of(Kind::Present), [800, 1000]);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [
            (of(Kind::Present), 200),
            (by(Kind::Rest, Role::Update), 100),
            (of(Kind::Update), 300),
            (of(Kind::Join), 100),
            (of(Kind::Update), 200),
            (by(Kind::Rest, Role::Update), 100),
        ]
    );
}

#[test]
fn the_longest_phase_of_a_wave_is_on_the_chain_and_the_others_are_not() {
    let film = film_of_a_wave([4000, 9000, 2000]);
    let over = 1020 + 9000 + 530;
    assert_eq!(
        told(&film.chain(4, 0, over + 315)),
        [
            (of(Kind::Present), 300),
            (by(Kind::WakeUp, Role::Submitting), 15),
            (of(Kind::AfterWave), 500),
            (by(Kind::WakeUp, Role::Render), 30),
            (Name::phase(11, 0), 9000),
            (by(Kind::WakeUp, Role::Recording), 20),
            (of(Kind::BeforeWave), 1000),
        ]
    );
}

#[test]
fn a_part_that_waited_for_another_gives_the_chain_to_it() {
    let mut film = Film::default();
    let (a, b) = (film.thread(Role::Recording), film.thread(Role::Recording));
    film.ran(a, Name::phase(1, 1), [0, 5000]);
    film.woke(a, 3000, key::LIGHTING);
    film.woke(a, 5000, key::LIGHTING);
    film.waited(b, [1000, 3010], key::LIGHTING);
    film.ran(b, Name::phase(1, 3), [500, 9000]);
    assert_eq!(
        told(&film.chain(b, 0, 9000)),
        [(Name::phase(1, 3), 5990), (by(Kind::WakeUp, Role::Recording), 10), (Name::phase(1, 1), 3000)]
    );
}

#[test]
fn a_submission_behind_the_heap_pass_leads_to_the_helper_that_came_last() {
    let mut film = Film::default();
    let (records, helps, submits) = (film.thread(Role::Recording), film.thread(Role::Other), film.thread(Role::Submitting));
    film.ran(records, Name::phase(1, 0), [0, 9000]);
    film.ran(records, of(Kind::HeapPass), [1000, 5000]);
    film.waited(records, [2000, 4030], key::HEAP_HELPERS);
    film.woke(records, 2000, key::HEAP_WORK);
    film.waited(helps, [-9000, 2100], key::HEAP_WORK);
    film.ran(helps, of(Kind::HeapPass), [2100, 4000]);
    film.woke(helps, 4000, key::HEAP_HELPERS);
    film.woke(records, 4990, key::HEAP_PASS);
    film.ran(submits, of(Kind::Submission), [2500, 6000]);
    film.waited(submits, [3000, 5010], key::HEAP_PASS);
    assert_eq!(
        told(&film.chain(submits, 0, 6000)),
        [
            (of(Kind::Submission), 990),
            (by(Kind::WakeUp, Role::Submitting), 20),
            (of(Kind::HeapPass), 960),
            (by(Kind::WakeUp, Role::Recording), 30),
            (of(Kind::HeapPass), 1900),
            (by(Kind::WakeUp, Role::Other), 100),
            (of(Kind::HeapPass), 1000),
            (Name::phase(1, 0), 1000),
        ]
    );
}

#[test]
fn a_wait_whose_cause_was_not_seen_is_told_and_the_thread_followed_on() {
    let mut film = Film::default();
    let n = film.thread(Role::Render);
    film.ran(n, of(Kind::BeforeWave), [0, 1000]);
    film.waited(n, [200, 700], WAKE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [(of(Kind::BeforeWave), 300), (by(Kind::NoCause, Role::Render), 500), (of(Kind::BeforeWave), 200)]
    );
}

#[test]
fn a_wake_given_before_the_wait_is_not_what_ended_it() {
    let mut film = Film::default();
    let (n, m) = (film.thread(Role::Render), film.thread(Role::Job));
    film.woke(m, 100, WAKE);
    film.ran(n, of(Kind::BeforeWave), [0, 1000]);
    film.waited(n, [500, 540], WAKE);
    assert_eq!(told(&film.chain(n, 0, 1000)), [(of(Kind::BeforeWave), 1000)]);
    film.waited(n, [600, 900], WAKE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [(of(Kind::BeforeWave), 100), (by(Kind::NoCause, Role::Render), 300), (of(Kind::BeforeWave), 600)]
    );
}

#[test]
fn a_thread_known_only_by_its_wakes_does_not_take_the_chain() {
    let mut film = Film::default();
    let (n, m) = (film.thread(Role::Job), film.thread(Role::Other));
    film.waited(n, [300, 600], WAKE);
    film.woke(m, 590, WAKE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [(by(Kind::Rest, Role::Job), 400), (by(Kind::NoCause, Role::Job), 300), (by(Kind::Rest, Role::Job), 300)]
    );
    film.waited(m, [0, 100], DONE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [
            (by(Kind::Rest, Role::Job), 400),
            (by(Kind::WakeUp, Role::Job), 10),
            (by(Kind::Rest, Role::Other), 490),
            (by(Kind::NoCause, Role::Other), 100),
        ]
    );
}

#[test]
fn past_the_first_thing_a_thread_told_the_chain_goes_on_from_the_present_before() {
    let mut film = Film::default();
    let (n, m, submits) = (film.thread(Role::Job), film.thread(Role::Other), film.thread(Role::Submitting));
    film.ran(submits, of(Kind::Present), [100, 200]);
    film.ran(m, of(Kind::HeapPass), [400, 580]);
    film.woke(m, 590, WAKE);
    film.waited(n, [300, 600], WAKE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [
            (by(Kind::Rest, Role::Job), 400),
            (by(Kind::WakeUp, Role::Job), 10),
            (by(Kind::Rest, Role::Other), 10),
            (of(Kind::HeapPass), 180),
            (by(Kind::NoCause, Role::Other), 200),
            (of(Kind::Present), 100),
            (by(Kind::Rest, Role::Submitting), 100),
        ]
    );
}

#[test]
fn a_wait_for_the_clock_stays_on_its_thread() {
    let mut film = Film::default();
    let n = film.thread(Role::Submitting);
    film.put(n, What::Waited, of(Kind::Pace), [100, 900], key::CLOCK);
    film.ran(n, of(Kind::Present), [950, 1000]);
    let paced = Name { id: Role::Submitting as u16, ..of(Kind::Pace) };
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [(of(Kind::Present), 50), (by(Kind::Rest, Role::Submitting), 50), (paced, 800), (by(Kind::Rest, Role::Submitting), 100)]
    );
}

#[test]
fn a_wait_for_a_lock_stays_on_its_thread_and_is_told_apart() {
    let mut film = Film::default();
    let (n, m, submitting) = (film.thread(Role::Job), film.thread(Role::Job), film.thread(Role::Submitting));
    film.sent(submitting, 10, [20, 640]);
    film.woke(m, 640, key::CARD);
    film.put(n, What::Waited, of(Kind::Lock), [200, 650], key::CARD);
    film.woke(m, 100, WAKE);
    film.waited(n, [0, 120], WAKE);
    assert_eq!(
        told(&film.chain(n, 0, 1000)),
        [
            (by(Kind::Rest, Role::Job), 350),
            (by(Kind::Lock, Role::Job), 450),
            (by(Kind::Rest, Role::Job), 80),
            (by(Kind::WakeUp, Role::Job), 20),
            (by(Kind::Rest, Role::Job), 100),
        ]
    );
    assert_eq!(by(Kind::Lock, Role::Job).said(&[]), "a job thread waiting for a lock");
    let no_page = "a recording thread asleep until a page of constants is given back";
    assert_eq!(by(Kind::NoPage, Role::Recording).said(&[]), no_page);
}

#[test]
fn a_card_behind_its_sends_is_followed_from_batch_to_batch() {
    let mut film = Film::default();
    let n = film.thread(Role::Submitting);
    film.sent(n, 100, [150, 4000]);
    film.sent(n, 2000, [4005, 9000]);
    film.waited(n, [2500, 9050], key::CARD);
    film.ran(n, of(Kind::Present), [9050, 9100]);
    film.ran(n, of(Kind::Submission), [0, 2400]);
    let title = Name::card(Origin::Title, 0);
    assert_eq!(
        told(&film.chain(n, 0, 9100)),
        [
            (of(Kind::Present), 50),
            (by(Kind::WakeUp, Role::Submitting), 50),
            (title, 4995),
            (of(Kind::CardGap), 5),
            (title, 3850),
            (of(Kind::ToCard), 50),
            (of(Kind::Submission), 100),
        ]
    );
}

#[test]
fn a_card_out_of_work_gives_the_chain_to_the_thread_that_sent_late() {
    let mut film = Film::default();
    let (n, m) = (film.thread(Role::Submitting), film.thread(Role::CardCalls));
    film.sent(n, 100, [150, 1000]);
    film.sent(m, 3000, [3100, 5000]);
    film.ran(m, of(Kind::CardCalls), [500, 3000]);
    film.waited(n, [200, 5010], key::CARD);
    assert_eq!(
        told(&film.chain(n, 0, 5010)),
        [
            (by(Kind::WakeUp, Role::Submitting), 10),
            (Name::card(Origin::Title, 0), 1900),
            (of(Kind::ToCard), 100),
            (of(Kind::CardCalls), 2500),
            (by(Kind::Rest, Role::CardCalls), 500),
        ]
    );
}

fn overlapping(update: i64, phase: i64, images: i64) -> Film {
    const TICK: u64 = 0x100;
    const READY: u64 = 0x140;
    let mut film = Film::default();
    let (main, render) = (film.thread(Role::Update), film.thread(Role::Render));
    let (mut main_at, mut render_at) = (0, 0);
    for _ in 0..images {
        let built = main_at + update;
        film.ran(main, of(Kind::Update), [main_at, built]);
        film.woke(main, built, READY);
        let begins = built.max(render_at) + 10;
        film.waited(render, [render_at, begins], READY);
        film.ran(render, of(Kind::BeforeWave), [begins, begins + 500]);
        film.ran(render, Name::phase(1, 0), [begins + 500, begins + 500 + phase]);
        film.ran(render, of(Kind::Present), [begins + 500 + phase, begins + 600 + phase]);
        film.woke(render, begins, TICK);
        film.waited(main, [built, built.max(begins) + 10], TICK);
        render_at = begins + 600 + phase;
        main_at = built.max(begins) + 10;
    }
    film
}

fn shares(film: &Film, thread: usize) -> Vec<(Name, i64, usize, usize)> {
    let record = film.record();
    let (n, edges) = window(&record, None, i64::MAX, HZ).unwrap();
    assert_eq!(n, thread);
    let images = edges.len() - 1;
    let links = solve::links(&record.chain(n, edges[0], edges[images]), &edges);
    assert_eq!(links.iter().map(|l| l.ticks).sum::<i64>(), edges[images] - edges[0]);
    links.iter().map(|l| (l.name, l.ticks / images as i64, l.images, images)).collect()
}

#[test]
fn of_two_images_at_once_the_thread_that_holds_the_rate_is_followed() {
    let slow_render = shares(&overlapping(4000, 15_000, 20), 1);
    assert_eq!(slow_render[0], (Name::phase(1, 0), 15_000, 19, 19));
    assert!(slow_render.iter().all(|l| l.0 != of(Kind::Update)));
    let slow_update = shares(&overlapping(20_000, 9000, 20), 1);
    assert_eq!(slow_update[0].0, of(Kind::Update));
    assert_eq!(slow_update[0].2, 19);
    assert!(slow_update[0].1 > 19_000);
    let phase = slow_update.iter().find(|l| l.0 == Name::phase(1, 0)).unwrap();
    assert_eq!((phase.1, phase.2), (9000 / 19, 1));
}

#[test]
fn a_link_counts_once_in_each_image_it_touches() {
    let name = of(Kind::Update);
    let other = of(Kind::Present);
    let pieces = [
        Piece { from: 250, to: 300, name },
        Piece { from: 230, to: 250, name: other },
        Piece { from: 90, to: 230, name },
        Piece { from: 60, to: 90, name: other },
        Piece { from: 0, to: 60, name },
    ];
    let links = solve::links(&pieces, &[0, 100, 200, 300]);
    assert_eq!(links.iter().map(|l| (l.name, l.ticks, l.images)).collect::<Vec<_>>(), [(name, 250, 3), (other, 50, 2)]);
}

#[test]
fn windows_follow_one_another_without_a_hole_and_start_anew_after_a_pause() {
    let film = overlapping(4000, 15_000, 20);
    let record = film.record();
    let all = record.presents(None, i64::MAX);
    let (_, first) = window(&record, None, all[9].0, HZ).unwrap();
    let (_, second) = window(&record, first.last().copied(), i64::MAX, HZ).unwrap();
    assert_eq!((first.len(), second.len()), (10, 11));
    assert_eq!(first.last(), second.first());
    let (_, after) = window(&record, Some(all[0].0 - 2 * HZ), i64::MAX, HZ).unwrap();
    assert_eq!(after[0], all[0].0);
    assert!(window(&record, Some(all[19].0), i64::MAX, HZ).is_none());
}

fn overlapping_with_sends() -> Film {
    let mut film = Film::default();
    let (main, render, submits) = (film.thread(Role::Update), film.thread(Role::Render), film.thread(Role::Submitting));
    for k in 0..4 {
        let t = k * 20_000;
        film.ran(main, of(Kind::Update), [t, t + 5000]);
        film.ran(render, of(Kind::BeforeWave), [t + 6000, t + 7000]);
        film.ran(render, of(Kind::Wave), [t + 7000, t + 22_000]);
        film.ran(render, of(Kind::AfterWave), [t + 22_000, t + 22_500]);
        film.ran(submits, of(Kind::Submission), [t + 9000, t + 9500]);
        film.ran(submits, of(Kind::Submission), [t + 22_600, t + 23_000]);
        film.sent(submits, t + 9400, [t + 9600, t + 15_000]);
        film.sent(submits, t + 22_900, [t + 23_100, t + 28_000]);
        film.ran(submits, of(Kind::Present), [t + 23_100, t + 23_500]);
    }
    film
}

#[test]
fn a_mean_image_is_told_from_the_start_of_its_update() {
    let record = overlapping_with_sends().record();
    let (_, edges) = window(&record, None, i64::MAX, HZ).unwrap();
    let shape = record.shape(edges[0], edges[3]);
    assert_eq!(shape.images, 3);
    assert_eq!(shape.sums.map(|s| s / 3), [5000, 6000, 7000, 22_000, 22_500, 9000, 23_000, 9600, 28_000, 23_100, 23_500]);
    let line = shape_line(&shape, &edges, HZ).unwrap();
    assert!(line.contains("one every 20.00, 1.40 at once"), "{line}");
    assert!(shape_line(&Shape::default(), &edges, HZ).is_none());
}

fn film_of_a_full_line(idle: i64) -> Film {
    let mut film = Film::default();
    let (main, render) = (film.thread(Role::Update), film.thread(Role::Render));
    let (submits, relay, other) = (film.thread(Role::Submitting), film.thread(Role::Relay), film.thread(Role::Other));
    for k in 0..4 {
        let t = k * 20_000;
        film.ran(main, of(Kind::Update), [t, t + 1000]);
        film.ran(render, of(Kind::BeforeWave), [t + 1000, t + 2000]);
        film.ran(render, of(Kind::Wave), [t + 2000, t + 8000]);
        film.ran(render, of(Kind::AfterWave), [t + 8000, t + 8500]);
        film.ran(submits, of(Kind::Submission), [t + 9000, t + 15_100]);
        film.sent(submits, t + 9100, [t + 9100, t + 14_900 - idle]);
        film.put(submits, What::Waited, of(Kind::Full), [t + 9200, t + 15_050], key::LANDED);
        film.waited(relay, [t + 5000, t + 14_920 - idle], key::CARD);
        film.ran(relay, of(Kind::Landing), [t + 14_920 - idle, t + 15_040]);
        film.woke(relay, t + 15_030, key::LANDED);
        film.put(other, What::Waited, of(Kind::Turn), [t + 12_000, t + 15_120], key::TURN);
        film.woke(submits, t + 15_110, key::TURN);
        film.ran(submits, of(Kind::Present), [t + 15_200, t + 15_300]);
    }
    film
}

#[test]
fn a_send_with_too_many_lists_in_the_air_leads_to_the_card() {
    let film = film_of_a_full_line(0);
    assert_eq!(
        told(&film.chain(2, 9100, 15_300)),
        [
            (of(Kind::Present), 100),
            (by(Kind::Rest, Role::Submitting), 100),
            (of(Kind::Submission), 50),
            (by(Kind::WakeUp, Role::Submitting), 20),
            (of(Kind::Landing), 110),
            (by(Kind::WakeUp, Role::Relay), 20),
            (Name::card(Origin::Title, 0), 5800),
        ]
    );
}

#[test]
fn a_send_behind_another_leads_to_what_held_the_other() {
    let film = film_of_a_full_line(0);
    let chain = told(&film.chain(4, 9100, 15_120));
    assert_eq!(
        chain[..4],
        [
            (by(Kind::WakeUp, Role::Other), 10),
            (by(Kind::Rest, Role::Submitting), 10),
            (of(Kind::Submission), 50),
            (by(Kind::WakeUp, Role::Submitting), 20),
        ]
    );
    assert_eq!(chain.last(), Some(&(Name::card(Origin::Title, 0), 5800)));
}

#[test]
fn a_mean_image_tells_the_sends_that_stood_and_what_stood_behind_them() {
    let of_film = |film: Film| {
        let record = film.record();
        let (_, edges) = window(&record, None, i64::MAX, HZ).unwrap();
        let shape = record.shape(edges[0], edges[3]);
        let line = shape_line(&shape, &edges, HZ).unwrap();
        (shape, line)
    };
    let (shape, line) = of_film(film_of_a_full_line(0));
    assert_eq!(shape.images, 3);
    assert_eq!(shape.full, Full { times: 3, ticks: 3 * 5850, from: 3 * 9200, idle: 3 * 150, behind: 3 * 3050 });
    assert!(
        line.ends_with(
            "at once; sends stood 1.00 times an image with too many lists in the air, 5.85 ms from 9.20 on: 0.15 of them \
             with the card idle, 3.05 with another thread's send behind"
        ),
        "{line}"
    );
    let (idle, _) = of_film(film_of_a_full_line(2000));
    assert_eq!(idle.full.idle, 3 * 2150);
    let (none, line) = of_film(overlapping_with_sends());
    assert_eq!(none.full, Full::default());
    assert!(line.ends_with(" at once"), "{line}");
}

#[test]
fn time_covered_by_spans_that_overlap_counts_once() {
    let covered = |spans: &[[i64; 2]]| solve::covered(spans.iter().copied(), 100, 200);
    assert_eq!(covered(&[]), 0);
    assert_eq!(covered(&[[0, 50], [250, 300]]), 0);
    assert_eq!(covered(&[[150, 170], [0, 120], [110, 160]]), 70);
    assert_eq!(covered(&[[0, 300], [120, 130]]), 100);
}

#[test]
fn the_line_tells_each_link_its_time_and_its_share() {
    let links = [
        Link { name: Name::phase(1, 0), ticks: 36_000, images: 2 },
        Link { name: Name::phase(11, 6), ticks: 3000, images: 1 },
        Link { name: by(Kind::WakeUp, Role::Render), ticks: 1000, images: 2 },
    ];
    let line = chain_line(&links, &[0, 20_000, 40_000], HZ, 0, &[(1, "lighting")]);
    assert!(
        line.ends_with("phase 1 lighting 18.00 (100 %), phase 11 part 6 1.50 (50 %), waking the render thread 0.50 (100 %)"),
        "{line}"
    );
    assert!(line.starts_with("frame chain: 20.00 ms an image over 2 images"));
    let many: Vec<Link> = (0..SAID as u16 + 2).map(|id| Link { name: Name { id, ..Name::phase(0, 0) }, ticks: 2000, images: 1 }).collect();
    assert!(chain_line(&many, &[0, 20_000], HZ, 3, &[]).ends_with(", 2 others 4.00; 3 events lost"));
}

#[test]
fn the_switch_is_off_unless_it_is_asked_for() {
    for off in [None, Some(""), Some("0"), Some("off"), Some(" no ")] {
        assert!(asked(off.map(OsStr::new)).is_none(), "{off:?}");
    }
    for on in ["1", "on", "C:/chain.csv"] {
        assert_eq!(asked(Some(OsStr::new(on))).unwrap(), on);
    }
}

#[test]
fn nothing_is_recorded_while_the_switch_is_off() {
    if on() {
        return;
    }
    assert_eq!(mark(), 0);
    waited(mark(), WAKE);
    wakes(WAKE);
    behind_a_lock(1, 1_000_000);
    phases_begin();
    wave_opens(true, [(1, 0)]);
    wave_waited();
    phases_end();
    updated();
    built();
    drop(span(Kind::Update));
    drop(phase(1, 0));
    assert!(TRACK.get().is_none());
}

#[test]
fn what_a_thread_does_is_recorded_as_it_happened() {
    let track: &'static Track = Box::leak(Box::new(Track::new()));
    std::thread::spawn(move || {
        TRACK.set(Some(track));
        WAVE.set(Wave { from: counter(), opened: 0, waited: 0, frame: 7 });
        wave_opens(true, [(1, 0), (11, 5)]);
        wave_waited();
        phases_end();
        let from = counter();
        std::thread::sleep(Duration::from_millis(1));
        waited(from, WAKE);
        waited(counter() + frequency(), WAKE);
        lock_over(4, 3_000_000);
        lock_over(4, 100);
    })
    .join()
    .unwrap();
    let mut seen = Vec::new();
    track.take(|e| seen.push(e));
    let kinds: Vec<(What, Name)> = seen.iter().map(|e| (e.what, e.name)).collect();
    assert_eq!(
        kinds,
        [
            (What::Ran, of(Kind::BeforeWave)),
            (What::Queued, Name::phase(1, 0)),
            (What::Queued, Name::phase(11, 5)),
            (What::Ran, of(Kind::Wave)),
            (What::Ran, of(Kind::AfterWave)),
            (What::Waited, Name::default()),
            (What::Waited, of(Kind::Lock)),
        ]
    );
    let behind = seen[6].to - seen[6].from;
    assert!(behind >= frequency() / 1000 * 3 && behind < frequency() / 100 && seen[6].key == 4, "{behind} ticks behind a lock of 3 ms");
    assert_eq!((seen[0].to, seen[3].to), (seen[3].from, seen[4].from));
    assert_eq!([seen[0].key, seen[3].key, seen[4].key], [1, 7, 0], "the file says how the wave was handed out, and its frame");
    assert!(seen[5].to - seen[5].from >= frequency() / 1000);
    assert_eq!(track.role(), Role::Render);
}

fn on_a_track(work: impl FnOnce() + Send + 'static) -> Vec<Event> {
    let track: &'static Track = Box::leak(Box::new(Track::new()));
    std::thread::spawn(move || {
        TRACK.set(Some(track));
        work();
    })
    .join()
    .unwrap();
    let mut seen = Vec::new();
    track.take(|e| seen.push(e));
    assert_eq!((track.role(), track.lost()), (Role::Job, 0));
    seen
}

#[test]
fn a_long_job_is_named_and_says_how_many_short_ones_came_before() {
    let ms = frequency() / 1000;
    let seen = on_a_track(move || {
        put_job(counter() - ms, 5, 1000 * ms);
        put_job(counter() - ms, 6, 1000 * ms);
        put_job(counter() - 3 * ms, 7, 2 * ms);
        put_job(counter() - 3 * ms, u32::MAX, 2 * ms);
    });
    let told: Vec<(What, u32, u16)> = seen.iter().map(|e| (e.what, e.key as u32, e.name.id)).collect();
    assert_eq!(told, [(What::Job, 7, 2), (What::Job, u32::MAX, 0)]);
    let before = (seen[0].key >> 32) as i64;
    assert!(before >= 2 * ms && before < 1000 * ms, "{before} ticks in the two short ones");
    assert_eq!(seen[1].key >> 32, 0);
    assert!(seen.iter().all(|e| e.to - e.from >= 3 * ms));
}

#[test]
fn a_long_step_is_named_beside_its_job_and_a_short_one_is_not() {
    let ms = frequency() / 1000;
    let seen = on_a_track(move || {
        put_step(counter() - ms, 5, 1000 * ms);
        put_step(counter() - 3 * ms, 6, 2 * ms);
        put_job(counter() - 4 * ms, 7, 2 * ms);
    });
    let told: Vec<(What, u64, u16)> = seen.iter().map(|e| (e.what, e.key, e.name.id)).collect();
    assert_eq!(told, [(What::Step, 6, 0), (What::Job, 7, 0)]);
    assert!(seen[0].to - seen[0].from >= 3 * ms && seen.iter().all(|e| e.what.only_in_the_file()));
    assert!(![What::Ran, What::Waited, What::Woke, What::Queued, What::Sent, What::Holds, What::Card].iter().any(|w| w.only_in_the_file()));
}

#[test]
fn each_image_notes_what_every_thread_of_the_program_has_worked() {
    let track: &'static Track = Box::leak(Box::new(Track::new()));
    let own = std::thread::spawn(move || {
        TRACK.set(Some(track));
        put_worked(0x1_0007);
        let busy = std::thread::spawn(|| {
            let (began, before) = (Instant::now(), cycles());
            while began.elapsed() < Duration::from_millis(5) {
                std::hint::spin_loop();
            }
            cycles() - before
        });
        let elsewhere = busy.join().unwrap();
        put_worked(0x1_0008);
        elsewhere
    });
    let elsewhere = own.join().unwrap();
    let mut seen = Vec::new();
    track.take(|e| seen.push(e));
    assert_eq!(seen.iter().map(|e| (e.what, e.name.id)).collect::<Vec<_>>(), [(What::Worked, 7), (What::Worked, 8)]);
    assert!(seen[1].key - seen[0].key >= elsewhere, "the work of another thread counts too");
    assert!(seen.iter().all(|e| e.what.only_in_the_file()) && track.role() == Role::Render);
}

#[test]
fn short_jobs_never_run_over_their_counts() {
    let many = ShortJobs { many: u16::MAX, ticks: u32::MAX - 5 };
    assert_eq!(many.and(4), ShortJobs { many: u16::MAX, ticks: u32::MAX - 1 });
    assert_eq!(many.and(i64::MAX), ShortJobs { many: u16::MAX, ticks: u32::MAX });
}

#[test]
fn jobs_of_ten_microseconds_are_named_unless_told_otherwise() {
    assert_eq!([None, Some("25"), Some(" 1 "), Some("0"), Some("many")].map(least_job_us), [Some(10), Some(25), Some(1), None, Some(10)]);
}

#[test]
#[ignore = "times this PC's processor, run alone with --ignored --nocapture"]
fn what_the_name_of_a_job_costs() {
    const JOBS: u32 = 1 << 20;
    for (said, least) in [("counted", i64::MAX), ("named", 0)] {
        let track: &'static Track = Box::leak(Box::new(Track::new()));
        let ns = std::thread::spawn(move || {
            TRACK.set(Some(track));
            let mut spent = Duration::ZERO;
            for turn in 0..JOBS >> 11 {
                let began = Instant::now();
                (0..1 << 11).for_each(|job| put_job(counter(), turn ^ job, least));
                spent += began.elapsed();
                track.take(|_| {});
            }
            spent.as_secs_f64() * 1e9 / f64::from(JOBS)
        });
        println!("a job {said}: {:.1} ns", ns.join().unwrap());
    }
}

#[test]
fn the_file_holds_each_event_and_the_time_of_day() {
    let path = std::env::temp_dir().join(format!("coroq-frame-chain-{}.csv", std::process::id()));
    let ms = frequency() / 1000;
    let mut rows = Rows::create(&path).unwrap();
    rows.event(1, &Event { what: What::Queued, name: Name::phase(1, 3), from: 5 * ms, to: 5 * ms, key: 4 });
    rows.event(0, &Event { what: What::Ran, name: Name::phase(1, 3), from: 6 * ms, to: 9 * ms, key: 12 });
    rows.event(1, &Event { what: What::Waited, name: of(Kind::Lock), from: 6 * ms, to: 7 * ms, key: 1 });
    let job = Name { id: 3, ..Name::default() };
    rows.event(2, &Event { what: What::Job, name: job, from: 7 * ms, to: 9 * ms, key: (ms as u64) << 32 | 0x25d_7f80 });
    rows.event(2, &Event { what: What::Step, from: 7 * ms, to: 8 * ms, key: 0x6_3cd0, ..Event::default() });
    rows.event(3, &Event { what: What::Holds, name: Name::phase(6, 2), from: 8 * ms, to: 8 * ms, key: 1 });
    rows.event(3, &Event { what: What::Card, name: Name::card(Origin::Neural, 2), from: 9 * ms, to: 12 * ms, key: 8 * ms as u64 });
    rows.event(3, &Event { what: What::Worked, name: job, from: 12 * ms, to: 12 * ms, key: 1 << 40 });
    rows.threads([(Role::Recording, 7), (Role::Render, 9)].into_iter());
    drop(rows);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("frame_chain,1,cycles_hz,"), "{text}");
    assert_eq!(
        lines[1..11],
        [
            "queued,1,1,3,0.0,4",
            "ran,0,Phase,1,3,1000.0,4000.0,12",
            "waited,1,Lock,1000.0,2000.0,1",
            "job,2,25d7f80,2000.0,4000.0,3,1000.0",
            "step,2,63cd0,2000.0,3000.0",
            "holds,3000.0,6,2,1",
            "card,2,6,3000.0,4000.0,7000.0",
            "worked,3,7000.0,3,1099511627776",
            "thread,0,Recording,7",
            "thread,1,Render,9"
        ]
    );
    let clock: Vec<&str> = lines[11].split(',').collect();
    let us: f64 = clock[1].parse().unwrap();
    let unix: u64 = clock[2].parse().unwrap();
    let [cycles, counter] = [3, 4].map(|at| clock[at].parse::<i64>().unwrap());
    assert!(clock[0] == "clock" && unix > 1_700_000_000_000 && cycles > 0, "{text}");
    let told = (counter - 5 * ms) as f64 * 1e6 / frequency() as f64;
    assert!((us - told).abs() < 0.1, "{us} us from the first event, by the counter {told}");
}

#[test]
fn a_list_is_of_the_phase_that_opened_it_until_another_records_it_or_it_opens_outside_of_one() {
    let mut recorded = HashMap::new();
    let [near, far] = [Name::phase(6, 0), Name::phase(6, 1)];
    is_of(&mut recorded, 1, Some(near));
    is_of(&mut recorded, 2, Some(far));
    is_of(&mut recorded, 1, Some(far));
    assert_eq!([1, 2, 3].map(|list| recorded.get(&list).copied()), [Some(far), Some(far), None]);
    is_of(&mut recorded, 1, None);
    assert_eq!([1, 2].map(|list| recorded.get(&list).copied()), [None, Some(far)]);
}

#[test]
fn a_queue_of_the_layers_own_is_not_on_the_chain_of_the_titles() {
    let mut film = Film::default();
    let render = film.thread(Role::Render);
    film.ran(render, of(Kind::Update), [0, 1000]);
    film.sent(render, 1000, [1000, 9000]);
    film.waited(render, [1000, 9000], key::CARD);
    let titles = told(&film.chain(render, 0, 9000));
    film.put(render, What::Card, Name::card(Origin::Neural, 2), [2000, 8000], 1500);
    film.put(render, What::Card, Name::card(Origin::Generation, 3), [8000, 8900], 1500);
    film.put(render, What::Holds, Name::phase(6, 0), [1000, 1000], 0);
    assert_eq!(told(&film.chain(render, 0, 9000)), titles);
}
