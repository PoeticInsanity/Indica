// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::title_image::{with_pages, write};
use super::far_sun::for_test::{ABOVE, Done, Slice};
use super::title::for_test as quiet_title;
use super::*;

const CALLED: usize = 0x876_E800;

fn counted(rva: usize, entry: &[u8], called: usize, back: &[u8]) -> Vec<u8> {
    let field = rva + entry.len() + 2;
    let distance = ((CALLED + 4 * called) as i32 - field as i32 - 4).to_le_bytes();
    [entry, &[0xFF, 0x05], &distance, back].concat()
}

fn a_title() -> usize {
    let pages: Vec<_> = quiet_title::PAGES
        .into_iter()
        .chain(light::for_test::PAGES)
        .chain(probes::for_test::PAGES)
        .chain(far_sun::for_test::PAGES)
        .collect();
    let base = with_pages(probes::for_test::PAGES[3].end, &pages);
    quiet_title::quiet(base);
    let back = [0x48, 0x81, 0xC4, 0xE8, 0, 0, 0, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0xC3];
    write(base + UPDATE, &counted(UPDATE, &UPDATE_ENTRY, 0, &back));
    probes::for_test::at_work(base, counted);
    far_sun::for_test::at_work(base);
    base
}

fn call(at: usize) -> u32 {
    let code: extern "system" fn() -> u32 = unsafe { std::mem::transmute(at) };
    code()
}

fn long_settled(fps: f64) {
    let mut state = state();
    let played = beat::for_test::Played::settled(LEVERS.map(|lever| lever.rank), fps);
    (state.beat, state.rules) = (played.beat, played.rules);
}

#[test]
fn what_rests_leaves_the_rest_of_the_picture_as_the_title_makes_it() {
    let base = a_title();
    let refused = unsafe { place(base, 0b11) }.expect("a title that is as it was read");
    assert!(refused.is_empty() && PLACED.load(Acquire) == 0b11, "{refused:?}");
    let object = far_sun::for_test::object();
    let called = || [0, 1, 2].map(|k| unsafe { ((base + CALLED + 4 * k) as *const u32).read_volatile() });
    let at_work = |sites: &[usize]| sites.iter().filter(|&&site| call(base + site) & 0xFF != 0).count();
    let lights = || probes::for_test::LIGHTS.map(|read| call(base + read));
    let mut held = Slice { mark: 0, camera: [0.0; 3], angle: 0.0, radius: 221.0 };
    let mut picture = |number: u32| {
        let slice = Slice {
            mark: number as u8,
            camera: [3000.0 + 0.4 * f64::from(number), 500.0, 30.0],
            angle: 0.3 + 3e-5 * f64::from(number),
            radius: 221.0,
        };
        let (before, lit, angle) = (called(), lights(), slice.angle);
        unsafe { slice.made(base) };
        far_sun::for_test::slices(base);
        let new = unsafe { slice.is_what_is_read(base, angle) };
        if new {
            held = slice;
        }
        assert!(unsafe { held.is_what_is_read(base, angle) }, "picture {number}: the slice drawn last or this one");
        far_sun::for_test::flips(base);
        call(base + UPDATE);
        probes::for_test::tables(base);
        far_sun::for_test::draws(base, &object);
        let after = called();
        let probes_ran = after[0] - before[0];
        assert_eq!([1, 2].map(|k| after[k] - before[k]), [probes_ran, 1 - probes_ran]);
        assert_eq!(at_work(&probes::for_test::RESTED), 21 * probes_ran as usize);
        assert_eq!(at_work(&probes::for_test::SMOKE), 5);
        assert_eq!(lights(), lit.map(|list| 1 - list), "the lights turn in every picture");
        (probes_ran == 1, new, far_sun::for_test::taken())
    };
    let drawn = [Done::Made, Done::Drawn(0), Done::Cleared(None), Done::Drawn(1), Done::Drawn(2), Done::Drawn(3)];
    assert_eq!(picture(1), (true, true, drawn.to_vec()), "the start: two calm seconds");
    long_settled(100.0);
    let pictures: Vec<_> = (2..26).map(&mut picture).collect();
    let rest = [
        Done::Made,
        Done::Drawn(0),
        Done::Cleared(ABOVE),
        Done::Drawn(1),
        Done::Drawn(2),
        Done::Entered(0x1A, 0),
        Done::Raster(0xB),
        Done::Bias([70, 71, 72]),
        Done::Left,
    ];
    for (number, (_, new, done)) in pictures.iter().enumerate() {
        assert_eq!(&done[..], if *new { &drawn[..] } else { &rest[..] }, "picture {number}");
    }
    for ran in [|picture: &(bool, bool, Vec<Done>)| picture.0, |picture: &(bool, bool, Vec<Done>)| picture.1] {
        let runs = pictures.iter().filter(|picture| ran(picture)).count();
        assert!((8..=10).contains(&runs), "{runs} of 24");
    }
    assert!(pictures[3..].iter().all(|(probes, sun, _)| !(*probes && *sun)), "never both in one picture");
}

#[test]
fn it_is_off_unless_asked_and_takes_the_levers_by_their_numbers() {
    let values = [None, Some(""), Some("0"), Some("1"), Some(" 1 "), Some("2"), Some("1,2"), Some("2, 1,1"), Some("7,x,2")];
    assert_eq!(values.map(asked), [0, 0, 0, 1, 1, 2, 3, 3, 2]);
}

#[test]
fn turns_take_the_levers_one_after_the_other() {
    let turns = |placed: u8| [None, Some(0), Some(1), Some(2), Some(3), Some(4)].map(|turn| in_turn(placed, turn));
    assert_eq!(turns(0b11), [0b11, 0b01, 0, 0b10, 0, 0b01]);
    assert_eq!(turns(0b10), [0b10, 0b10, 0, 0b10, 0, 0b10]);
    assert_eq!(turns(0), [0; 6]);
}

#[test]
fn it_tells_every_ten_seconds_how_often_they_ran_and_why() {
    let (mut told, start) = (Told::new(), Instant::now());
    PLACED.fetch_or(0b11, Release);
    let step = |k: u32| if k % 2 == 0 { Step::Run(if k < 200 { Why::Calm } else { Why::Due }) } else { Step::Rest };
    let picture = |k: u32| told.picture(start + Duration::from_millis(10) * k, 0b01, [Some(step(k)), Some(Step::Run(Why::Off))]);
    let lines: Vec<_> = (0..1001).flat_map(picture).collect();
    let [on, probes, sun] = &lines[..] else { panic!("{lines:?}") };
    assert!(on.ends_with("from this picture on: the light probes"), "{on}");
    let pace = "the light probes ran 50.0 times a second in 100.0 pictures a second, and rested in 500 of 1000 pictures";
    assert!(probes.contains(pace) && sun.contains("rested in 0 of 1000 pictures"), "{lines:?}");
    assert!(probes.contains("at their turn 400,") && probes.contains("change of the light 100,"), "{probes}");
    assert_eq!(told.pictures, 1);
    let card = [(0, (29.0, 2)), (0b10, (14.0, 1)), (0b11, (0.0, 0))]
        .map(|(resting, (busy_ms, frames))| (resting, rested_frames::Card { busy_ms, frames }));
    let lines = told.lines(10.0, &card);
    let of_the_card = "the card worked 14.50 ms with nothing at rest (2 pictures), 14.00 ms with the sun's far shadows at \
                       rest (1 pictures)";
    assert!(lines.last().is_some_and(|line| line.contains(of_the_card)), "{lines:?}");
}
