// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::reflex::{self, flip_config::{self, for_test as driver}};

const WORK: Duration = Duration::from_millis(30);
const IMAGES: u32 = 60;
const MOST_AN_IMAGE: Duration = Duration::from_micros(20);
const COUNTED: Duration = Duration::from_secs(2);
const SEEN_LATE_MS: f32 = 10.0;

fn from_a_tick_to_its_present() -> u64 {
    reflex::frame_built();
    reflex::tick_end();
    reflex::frame_posted(0);
    reflex::submit_begin();
    reflex::submit_end_before_pace();
    reflex::present_prepare()
}

fn an_image_costs() -> Duration {
    const IN_A_ROW: u32 = 500;
    let row = |_| {
        let since = Instant::now();
        for _ in 0..IN_A_ROW {
            reflex::tick_begin();
            let frame = from_a_tick_to_its_present();
            latency::sent(latency::tick().expect("a tick"), frame);
            latency::title_shown();
            latency::drawn(&[latency::Drawn { frame, ..Default::default() }]);
            reflex::present_finish(frame);
        }
        since.elapsed() / IN_A_ROW
    };
    (0..20).map(row).min().expect("a row")
}

fn ms(time: Duration) -> f32 {
    time.as_secs_f32() * 1e3
}

fn plays() {
    reflex::without_a_driver_for_test();
    let spaced_by_the_driver = std::env::var(flip_config::SWITCH).as_deref() == Ok("1");
    if spaced_by_the_driver {
        driver::takes_the_place_of_the_driver();
    }
    let mut title = generating_with_a_stand_in();
    let mut seen: Vec<(Instant, Duration)> = Vec::new();
    for n in 1..=IMAGES {
        reflex::tick_begin();
        let began = Instant::now();
        std::thread::sleep(WORK);
        title.sends_as(Origin::Title, |_| Vec::new());
        let frame = from_a_tick_to_its_present();
        assert!(title.frame(n, false), "picture {n}");
        title.host.frame_time_end(n.into(), true);
        reflex::present_finish(frame);
        title.settled();
        seen.push((began, began.elapsed()));
    }
    let told = latency::figure(0.0).expect("a latency");
    let (mut soonest, mut latest) = (f32::MAX, 0.0f32);
    for (&(before, _), &(began, shown)) in seen.iter().zip(&seen[1..]).filter(|(_, (began, _))| began.elapsed() < COUNTED) {
        let (each, shown) = (ms(began - before), ms(shown));
        let [from, to] = if spaced_by_the_driver { [0.25, 0.75].map(|of| shown + of * each) } else { [shown - SEEN_LATE_MS, shown] };
        (soonest, latest) = (soonest.min(from), latest.max(to));
    }
    println!("{told:?} between {soonest:.1} and {latest:.1} ms, spaced by the driver: {spaced_by_the_driver}");
    assert!((soonest..=latest).contains(&told.ms));
    assert_eq!(told.estimated, spaced_by_the_driver);
    let costs = an_image_costs();
    println!("numbering an image and measuring its latency: {costs:?}");
    assert!(costs < MOST_AN_IMAGE, "{costs:?}");
    title.ends();
}

#[test]
fn the_latency_runs_from_the_tick_to_the_title_s_own_picture_behind_the_generated_one() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "the_latency_runs_from_the_tick_to_the_title_s_own_picture_behind_the_generated_one";
    let ended_well = ["0", "1"].map(|by_the_driver| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (flip_config::SWITCH, by_the_driver)];
        in_a_process_of_its_own(module_path!(), test, "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}
