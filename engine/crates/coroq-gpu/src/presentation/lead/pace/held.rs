// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const IMAGES: usize = 900;
const SETTLED: usize = 300;
const LATE: usize = 3;
const SENT_IN_MS: f64 = 5.9;
const NEXT_AFTER_MS: f64 = 5.1;
const HOLE_MS: f64 = 0.55;
const SENT_AFTER_MS: f64 = 0.1;
const LET_GO_AFTER_MS: f64 = 2.5;

#[derive(Clone, Copy)]
struct Load {
    update: f64,
    lists: [(f64, f64); 4],
    card: f64,
    again: f64,
}

const CITY: Load = Load { update: 13.0, lists: [(2.0, 0.1), (4.0, 0.15), (8.0, 0.6), (9.6, 0.15)], card: 14.3, again: 11.1 };
const ROAD: Load = Load { update: 15.0, lists: [(2.5, 0.1), (5.0, 0.15), (10.0, 0.6), (12.0, 0.15)], card: 15.2, again: 11.9 };

#[derive(Clone, Copy, Debug, PartialEq)]
enum Judged {
    No,
    ByAll,
    ByTheTitle,
}

#[derive(Debug)]
struct Course {
    step_ms: f64,
    delay_ms: f64,
}

fn us(ms: f64) -> i64 {
    (ms * 1e3) as i64
}

fn course(load: Load, judged: Judged, uneven: f64) -> Course {
    let mut law = Law { comes_back: true, takes_back: judged == Judged::ByTheTitle, wanted: SPARE_US[1], ..Law::new(IDLE_US) };
    let (mut ends, mut paces) = (vec![0.0f64; 3], Vec::new());
    let [mut free, mut render, mut let_go, mut began, mut late, mut delay] = [0.0f64; 6];
    for image in 0..IMAGES {
        let swing = 1.0 + uneven * [0.0, 1.0, -0.6, 0.4, -1.0, 0.2][image % 6];
        let taken = (began + load.update * swing).max(render);
        let before = ends[ends.len() - 1];
        let (mut sent, mut end, mut spare, mut idle) = (let_go, free, f64::MAX, 0.0);
        for (at, share) in load.lists {
            let recorded = taken + at * swing;
            let part = if recorded < let_go { 4.0 } else { 16.0 };
            sent = recorded.max(sent + SENT_IN_MS / part);
            spare = spare.min(end - sent);
            idle += (sent - end).max(0.0);
            end = end.max(sent) + share * load.card;
        }
        let title = Pace { work: us(end - free - idle), idle: us(idle), spare: us(spare) };
        let step = Pace { work: us(end - before - idle - late), idle: us(idle + late), spare: us(spare.min(-late)) };
        paces.push(if judged == Judged::ByTheTitle { step.led_by(title) } else { step });
        (render, let_go) = (sent + NEXT_AFTER_MS, end + LET_GO_AFTER_MS);
        (late, free) = (SENT_AFTER_MS, end + HOLE_MS + load.again);
        ends.push(end);
        delay += if image < SETTLED { 0.0 } else { end - began };
        let soonest = taken.max(ends[image + 1]);
        let known = image.checked_sub(LATE).map(|told| paces[told]).filter(|_| judged != Judged::No);
        let since = Duration::from_secs_f64((soonest - began).max(0.0) / 1e3);
        began = soonest + law.wait(known, Some(since)).as_secs_f64() * 1e3;
    }
    let images = (IMAGES - SETTLED) as f64;
    Course { step_ms: (ends[ends.len() - 1] - ends[SETTLED + 2]) / images, delay_ms: delay / images }
}

#[test]
fn a_lead_lost_while_the_title_is_held_comes_back_once_its_own_lists_alone_tell_it() {
    for (what, load, waits, answers) in [("city", CITY, 60.0..68.0, 30.0..38.0), ("road", ROAD, 63.0..75.0, 34.0..44.0)] {
        for uneven in [0.0, 0.1, 0.2] {
            let [free, all, title] = [Judged::No, Judged::ByAll, Judged::ByTheTitle].map(|judged| course(load, judged, uneven));
            assert!(waits.contains(&free.delay_ms), "{what}, {uneven}: {free:?}");
            assert!(all.delay_ms > free.delay_ms - 2.0, "{what}, {uneven}: the lists in the middle hide the lead: {free:?} {all:?}");
            assert!(answers.contains(&title.delay_ms), "{what}, {uneven}: {free:?} {title:?}");
            assert!(title.step_ms < free.step_ms * 1.015, "{what}, {uneven}: {free:?} {title:?}");
        }
    }
}

#[test]
fn a_shorter_image_in_the_middle_keeps_the_answer_and_gives_images() {
    for (load, uneven) in [CITY, ROAD].into_iter().flat_map(|load| [0.0, 0.1].map(|uneven| (load, uneven))) {
        let [long, short, shortest] = [load.again, 8.0, 5.0].map(|again| course(Load { again, ..load }, Judged::ByTheTitle, uneven));
        assert!([&short, &shortest].iter().all(|other| (long.delay_ms - other.delay_ms).abs() < 1.5), "{long:?} {short:?} {shortest:?}");
        assert!(short.step_ms < long.step_ms - 2.5 && shortest.step_ms < short.step_ms - 1.5, "{long:?} {short:?} {shortest:?}");
    }
}
