// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod load;
mod machine;
mod play;
mod recorded;

pub(super) use play::NOW;

use super::REALTIME_CLASS;
use load::{Load, Part};
use machine::{HELD, NVME, Processor, RECORDED, SATA, SLOW};
use play::{Crew, Frames, Outcome, Pc, Play, Progress};
use recorded::Record;

fn pc(name: &'static str, cores: usize, speed: f64, ram_gib: u64) -> Pc {
    let threads = 2 * cores;
    Pc {
        name,
        processor: Processor { cores, threads, speed },
        ram_gib,
        disk: NVME,
        frames: Frames {
            alone_us: 12_000.0,
            shared_us: 110_000.0,
            piece_us: 400.0,
            rounds: 12,
            simulated: 6,
            least_us: 18_000,
            raised: if threads >= 16 { 8 } else { 0 },
            helpers: 14,
        },
    }
}

#[derive(Clone, Copy)]
struct Remedy {
    name: &'static str,
    more_low: usize,
    more: usize,
    shared: bool,
}

const TODAY: Remedy = Remedy { name: "today", more_low: 0, more: 0, shared: false };
const REMEDIES: [Remedy; 7] = [
    TODAY,
    Remedy { name: "+2 low", more_low: 2, ..TODAY },
    Remedy { name: "+4 low", more_low: 4, ..TODAY },
    Remedy { name: "+8 low", more_low: 8, ..TODAY },
    Remedy { name: "+4", more: 4, ..TODAY },
    Remedy { name: "share", shared: true, ..TODAY },
    Remedy { name: "share +4 low", more_low: 4, shared: true, ..TODAY },
];

fn play(load: &Load, pc: Pc, remedy: Remedy) -> (Crew, Outcome) {
    let today = Crew::of(pc.processor, pc.ram_gib, false);
    let helpers = remedy.more_low;
    let crew = Crew { primary: today.primary + remedy.more, burst: today.burst + helpers, helpers };
    let mut play = Play::new(load, pc, crew);
    play.lanes.shared = remedy.shared;
    (crew, play.run())
}

fn at(sorted: &[u64], share: f64) -> f64 {
    let last = sorted.len().saturating_sub(1);
    sorted.get((last as f64 * share).round() as usize).map_or(0.0, |&us| us as f64 / 1e3)
}

fn spread(mut times: Vec<u64>) -> String {
    times.sort_unstable();
    format!("{:6.1} {:6.1} {:6.1} {:7.1}", at(&times, 0.5), at(&times, 0.95), at(&times, 0.99), at(&times, 1.0))
}

fn longest_to_start(played: &Outcome, realtime: bool) -> f64 {
    let of = played.served.iter().filter(|served| (served.class == REALTIME_CLASS) == realtime);
    of.map(|served| served.started.saturating_sub(served.sent)).max().unwrap_or(0) as f64 / 1e3
}

fn tell(load: &Load, played: &Outcome) -> String {
    let of = |part: Part| load.asks.iter().zip(&played.asks).filter(move |(ask, _)| ask.part == part);
    let head = of(Part::Ring).filter_map(|(_, told)| Some(told.seen? - told.sent?)).collect();
    let stood = |told: &Progress| Some(told.done?.saturating_sub(told.looked?));
    let spot: Vec<u64> = of(Part::Spot).map(|(_, told)| stood(told).unwrap_or(0)).collect();
    let seconds = load.ends().max(1) as f64 / 1e6;
    let late = |part: Part, ms: u64| {
        let (mut late, mut all) = (0, 0);
        for (ask, told) in of(part) {
            all += ask.reads.len();
            late += ask.reads.len() * usize::from(told.seen.is_none_or(|seen| seen >= ask.due + ms * 1_000));
        }
        100.0 * late as f64 / all.max(1) as f64
    };
    let mut lengths = played.frames.clone();
    lengths.sort_unstable();
    let frames = lengths.len().max(1) as f64;
    let per_frame = |ns: f64| ns / 1e6 / frames;
    let stood = spot.iter().sum::<u64>() as f64 / 1e3 / seconds;
    format!(
        "{:5} | {} | {:5.2} {:5.2} {:5.2} {:7.1} | {} {:6.2} | {:5.2} {:5.2} {:7.1} | {:5.1} {:5.1} | {:5.2} {:5.2} {:5.2}",
        played.waiting_most,
        spread(head),
        late(Part::Ring, 50),
        late(Part::Ring, 100),
        late(Part::Ring, 250),
        longest_to_start(played, true),
        spread(spot),
        stood,
        late(Part::Unwatched, 100),
        late(Part::Unwatched, 250),
        longest_to_start(played, false),
        lengths.iter().sum::<u64>() as f64 / 1e3 / frames,
        at(&lengths, 0.99),
        per_frame(played.taken.held_off_ns),
        per_frame(played.taken.slowed_ns),
        per_frame(played.taken.worked_ns),
    )
}

const HEADINGS: &str = "most waiting | ring: ms from sent to seen: half 95 % 99 % most | ring: % of the reads 50 100 250 ms late, \
     longest wait to start | on the spot: ms the title stood: half 95 % 99 % most, per second | others: % 100 250 ms late, longest wait \
     to start | frame ms: mean 99 % | per frame, ms: title held off, title slowed, workers' own work";

fn compare(load: &Load, pcs: &[Pc], remedies: &[Remedy]) {
    println!("{HEADINGS}");
    for &pc in pcs {
        for &remedy in remedies {
            let (crew, played) = play(load, pc, remedy);
            println!("{:<22} {} {:>2}+{:<2} {:<12} {}", pc.name, pc.disk.name, crew.primary, crew.burst, remedy.name, tell(load, &played));
            assert!(played.asks.iter().all(|ask| ask.seen.is_some()));
            assert_eq!(played.served.len(), load.reads.len());
        }
    }
}

#[test]
fn a_made_up_drive_is_served_to_the_end_on_every_pc() {
    let load = Load::made_up(1, 1);
    for (cores, ram, disk) in [(4, 16, NVME), (6, 16, SATA), (8, 16, SLOW), (16, 64, NVME)] {
        let pc = Pc { disk, ..pc("", cores, 1.0, ram) };
        for remedy in [TODAY, Remedy { more_low: 4, ..TODAY }] {
            let (_, played) = play(&load, pc, remedy);
            assert!(played.asks.iter().all(|ask| ask.seen.is_some()));
            assert_eq!(played.served.len(), load.reads.len());
        }
    }
}

fn longest_wait(played: &Outcome) -> u64 {
    played.served.iter().map(|served| served.started - served.sent).max().unwrap()
}

#[test]
fn a_burst_waits_much_longer_for_four_workers_than_for_twelve() {
    let load = Load::made_up(1, 3);
    let [few, many] = [16, 32].map(|ram| {
        let (crew, played) = play(&load, pc("", 8, 1.0, ram), TODAY);
        (crew.primary, longest_wait(&played))
    });
    assert_eq!((few.0, many.0), (4, 12));
    assert!(few.1 > 2 * many.1, "{few:?} {many:?}");
}

#[test]
fn helpers_shorten_a_burst_on_six_and_eight_cores_and_hold_the_title_off_less() {
    let load = Load::made_up(1, 3);
    for (cores, crews, at_most) in [(8, [4, 8], 0.6), (6, [4, 6], 0.9)] {
        let pc = pc("", cores, 1.0, 16);
        let [(few, alone), (many, helped)] = [false, true].map(|helped| {
            let crew = Crew::of(pc.processor, pc.ram_gib, helped);
            (crew.primary + crew.burst, Play::new(&load, pc, crew).run())
        });
        assert_eq!([few, many], crews);
        let [waited, before] = [&helped, &alone].map(|played| longest_wait(played) as f64);
        assert!(waited < at_most * before, "{cores} cores: {waited} {before}");
        assert!(helped.taken.held_off_ns < alone.taken.held_off_ns);
        let mean = |played: &Outcome| played.frames.iter().sum::<u64>() as f64 / played.frames.len() as f64;
        assert!(mean(&helped) < 1.01 * mean(&alone));
    }
}

#[test]
fn the_made_up_road_waits_as_the_two_drives_it_was_measured_on() {
    let load = Load::road(1, 4);
    for (ram, workers, most, longest) in [(16, 4, 1_700..2_300, 400.0..730.0), (64, 16, 300..1_400, 3.0..30.0)] {
        let (crew, played) = play(&load, Pc { disk: HELD, ..pc("", 16, 1.0, ram) }, TODAY);
        let waited = longest_to_start(&played, true).max(longest_to_start(&played, false));
        assert_eq!(crew.primary, workers);
        assert!(most.contains(&played.waiting_most) && longest.contains(&waited), "{workers}: {} {waited}", played.waiting_most);
    }
}

#[test]
fn models_wait_less_behind_textures_where_real_time_weighs_as_much_as_high() {
    let load = Load::road(1, 4);
    for cores in [4, 8] {
        let [today, shared] = [false, true].map(|shared| play(&load, pc("", cores, 1.0, 16), Remedy { shared, ..TODAY }).1);
        let [textures, models] = [true, false].map(|realtime| [&today, &shared].map(|played| longest_to_start(played, realtime)));
        assert!(models[1] < 0.8 * models[0] && textures[1] < 1.2 * textures[0], "{cores}: {models:?} {textures:?}");
    }
}

#[test]
#[ignore = "a table to read, no check: --ignored --nocapture"]
fn remedies_on_a_made_up_road() {
    let load = Load::road(1, 20);
    let measured = [16, 64].map(|ram| Pc { disk: HELD, ..pc("16 cores", 16, 1.0, ram) });
    let small = [4, 6, 8].map(|cores| pc(["4 cores", "6 cores", "8 cores"][cores / 2 - 2], cores, 1.0, 16));
    compare(&load, &measured, &REMEDIES);
    compare(&load, &small, &REMEDIES);
}

#[test]
#[ignore = "a table to read, no check: --ignored --nocapture"]
fn remedies_on_a_made_up_drive() {
    let load = Load::made_up(1, 20);
    let eight = pc("8 cores, 16 GB", 8, 1.0, 16);
    let pcs = [
        pc("4 cores, 16 GB", 4, 1.0, 16),
        pc("6 cores, 16 GB", 6, 1.0, 16),
        eight,
        pc("8 cores, 32 GB", 8, 1.0, 32),
        pc("8 slow cores, 16 GB", 8, 0.55, 16),
        pc("16 cores, 64 GB", 16, 1.0, 64),
    ];
    compare(&load, &pcs, &REMEDIES);
    compare(&load, &[SATA, SLOW].map(|disk| Pc { disk, ..eight }), &REMEDIES);
}

#[test]
#[ignore = "COROQ_DSTORAGE_REPLAY=<a file of COROQ_DSTORAGE_RECORD>,<from second>,<to second>: --ignored --nocapture"]
fn remedies_on_a_recorded_drive() {
    let asked = std::env::var("COROQ_DSTORAGE_REPLAY").expect("COROQ_DSTORAGE_REPLAY names the record");
    let mut asked = asked.split(',');
    let path = asked.next().unwrap();
    let mut second = |other| asked.next().map_or(other, |s| s.parse::<u64>().unwrap() * 1_000_000);
    let record = Record::open(path.as_ref(), second(0), second(u64::MAX)).unwrap();
    let (told, load) = (record.outcome(), Load::from(record));
    println!("{HEADINGS}");
    println!("{:<46} {}", "the record itself", tell(&load, &told));
    let played = Pc { disk: RECORDED, ..pc("6 cores, 16 GB", 6, 1.0, 16) };
    let eight = pc("8 cores, 16 GB", 8, 1.0, 16);
    compare(&load, &[played, Pc { disk: NVME, ..played }], &REMEDIES);
    compare(&load, &[pc("4 cores, 16 GB", 4, 1.0, 16), eight, pc("8 slow cores, 16 GB", 8, 0.55, 16)], &REMEDIES);
    compare(&load, &[SATA, SLOW].map(|disk| Pc { disk, ..eight }), &REMEDIES);
    compare(&load, &[pc("16 cores, 64 GB", 16, 1.0, 64)], &REMEDIES);
}
