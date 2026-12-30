// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const VIEW: usize = IN_A_PHASE;
const ROWS: usize = 0x5C0;

static HANDED: Mutex<Option<(usize, Box<View>)>> = Mutex::new(None);

extern "system" fn keeps_its_view(view: usize) -> usize {
    *held(&HANDED) = Some((view, Box::new(unsafe { copied(view) })));
    7
}

extern "system" fn keeps_the_view_of_a_volume(_: usize, view: usize) -> usize {
    keeps_its_view(view)
}

extern "system" fn finds_two_levels(_: usize, found: *mut [u8; 2], _: u32, _: usize, _: usize, _: usize) -> usize {
    unsafe { found.write([0b0_0110, 0b0_0010]) };
    9
}

struct Leads(usize, usize, Vec<u8>);

impl Leads {
    fn to(base: usize, at: usize, ours: usize) -> Leads {
        let jump = [&[0x48, 0xB8][..], &ours.to_le_bytes(), &[0xFF, 0xE0]].concat();
        let own = unsafe { std::slice::from_raw_parts((base + at) as *const u8, jump.len()) }.to_vec();
        lent(base, at, &jump);
        Leads(base, at, own)
    }
}

impl Drop for Leads {
    fn drop(&mut self) {
        lent(self.0, self.1, &self.2);
    }
}

struct Past(usize);

impl Past {
    fn calls() -> Vec<Call> {
        [groups::VOLUME, water::TILES, water::FAR_TILES, water::ANY_WATER].into_iter().chain(groups::LEVELS).collect()
    }

    fn off() {
        let given = [&groups::WIDER, &groups::AS_NEAR].into_iter().chain(&water::WIDER);
        given.for_each(|given| given.takes_after(&Err(String::new())));
    }
}

impl Drop for Past {
    fn drop(&mut self) {
        Past::calls().into_iter().for_each(|Call { at, bytes, .. }| lent(self.0, at, &bytes));
        Past::off();
    }
}

fn holds_its_own(base: usize, call: Call) -> bool {
    unsafe { std::slice::from_raw_parts((base + call.at) as *const u8, 5) == call.bytes }
}

fn handed() -> (usize, Box<View>) {
    held(&HANDED).take().expect("the title's own function is called")
}

fn number(view: &View, at: usize) -> f32 {
    f32::from_le_bytes(view.0[at..at + 4].try_into().expect("four bytes"))
}

fn beyond_the_volume(base: usize, view: &mut View, stood: &Stood, points: &[[f64; 3]]) -> usize {
    let (wide, high) = (3840.0, 2160.0);
    let to_its_points =
        [[0.5 * wide, 0.0, 0.0, 0.0], [0.0, -0.5 * high, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.5 * wide, 0.5 * high, 0.0, 1.0f32]];
    let at = &raw mut *view as usize;
    unsafe { ((at + 0x200) as *mut [Point; 4]).write(to_its_points) };
    let to_the_world: Unprojected = unsafe { std::mem::transmute(base + TO_THE_WORLD) };
    let corners = [(0.0, 0.0), (wide, 0.0), (wide, high), (0.0, high)].map(|(x, y)| {
        let mut ends = [Aligned([0.0f32; 4]), Aligned([0.0f32; 4])];
        let [near, far] = &mut ends;
        unsafe { to_the_world(at, x, y, &raw mut near.0, &raw mut far.0) };
        let [x, y, z, _] = ends[1].0.map(f64::from);
        [x, y, z]
    });
    let top: [f64; 3] = std::array::from_fn(|k| f64::from(number(view, PLACE + 4 * k)));
    let from_the_top = |point: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| point[k] - top[k]) };
    let middle = held_by([0.0, 0.0, -1.0], &stood.axes);
    let beyond = |point: &&[f64; 3]| {
        (0..4).any(|side| {
            let out = turning::cross(from_the_top(corners[side]), from_the_top(corners[(side + 1) % 4]));
            let along = turning::dot(out, middle).signum() * turning::dot(out, from_the_top(**point));
            along / turning::dot(out, out).sqrt() < -0.01
        })
    };
    points.iter().filter(beyond).count()
}

#[test]
fn the_title_makes_these_calls_past_the_picture_too() {
    for Call { at, bytes, to } in Past::calls() {
        title_image::assert_holds(at, &bytes);
        title_image::assert_aims(&[(to, at + 1, 0)]);
    }
}

#[test]
fn nothing_is_asked_unless_it_is_said_and_said_as_known() {
    use groups::Asked::{Bits, Volume};
    let groups = [None, Some("0"), Some(" off "), Some("1"), Some("BITS")].map(groups::asked);
    assert_eq!(groups, [Ok(None), Ok(None), Ok(None), Ok(Some(Volume)), Ok(Some(Bits))]);
    assert_eq!([None, Some("0"), Some("on")].map(water::asked), [Ok(false), Ok(false), Ok(true)]);
    assert!(groups::asked(Some("2")).is_err() && water::asked(Some("bits")).is_err());
}

#[test]
fn a_group_near_enough_keeps_its_levels_and_the_last_one() {
    assert_eq!(groups::with_its_levels(0b0_0110, 0b0_0010, 5), 0b1_0110);
    assert_eq!(groups::with_its_levels(0b0_0001, 0, 1), 1);
    assert_eq!([0, 9].map(|levels| groups::with_its_levels(0b100, 0b1, levels)), [0b101; 2], "a count that is not known adds nothing");
}

#[test]
fn what_lies_past_the_picture_is_looked_for_from_wherever_the_eye_may_stand() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    what_the_title_calls_is_lent(base);
    let _placed = Placed::on(base);
    let _past = Past(base);
    let _goes = GoesRound::on(ARM);
    let _leads = [
        Leads::to(base, groups::VOLUME.to, keeps_the_view_of_a_volume as *const () as usize),
        Leads::to(base, water::TILES.to, keeps_its_view as *const () as usize),
        Leads::to(base, water::ANY_WATER.to, keeps_its_view as *const () as usize),
        Leads::to(base, groups::LEVELS[0].to, finds_two_levels as *const () as usize),
    ];
    let camera = Camera::turned();
    let stood = Stood::at(&camera);
    let in_sight = stood.in_sight();
    let half = LENS.edges().map(|edge| edge as f32);
    let of_the_title = |camera: &Camera| {
        let mut phase = camera.phase();
        phase.put(VIEW + water::HALVES[0], &[half[0], half[2]]);
        unsafe { compute(phase.at() + VIEW, 0.0, 0.0) };
        phase
    };
    let begins = |number: u32, by: [f32; 4], view: usize| {
        let [left, right, up, down] = by;
        set(left, right, up, down);
        unsafe { of_the_picture(number, view) };
    };
    let phase = of_the_title(&camera);
    let (view, own) = (phase.at() + VIEW, phase.0);
    let boxed = || {
        let mut ends = [Aligned([0.0f32; 4]), Aligned([0.0f32; 4])];
        let [least, most] = &mut ends;
        unsafe { water::box_of_the_far_water(&raw mut least.0, &raw mut most.0, view) };
        ends.map(|end| end.0)
    };
    let outside = |[least, most]: [Point; 2]| {
        let out = |point: &&[f64; 3]| (0..3).any(|k| point[k] < f64::from(least[k]) - 0.01 || point[k] > f64::from(most[k]) + 0.01);
        in_sight.iter().filter(out).count()
    };
    let rows = |view: &View| {
        let mut rows = Memory::empty();
        rows.0[..0x40].copy_from_slice(&view.0[ROWS..ROWS + 0x40]);
        rows
    };
    let ahead = held_by([0.0, 0.0, -50.0], &stood.axes);
    let middle = std::array::from_fn(|k| stood.at[k] + ahead[k]);

    begins(12_000, AWAY, view);
    let before = boxed();
    assert_eq!(unsafe { groups::volume_of_the_groups(0, view) }, 7);
    assert_eq!(handed().0, view, "not asked: the title's own view");
    unsafe { water::tiles_of_the_water(view) };
    let (at, mut given) = handed();
    assert_eq!(at, view);
    let missed = [beyond_the_volume(base, &mut given, &stood, &in_sight), left_out(&rows(&given), &in_sight, middle), outside(before)];
    assert!(missed.into_iter().all(|missed| missed > 50), "{missed:?} of {}", in_sight.len());

    unsafe { groups::install(base, groups::Asked::Volume) };
    unsafe { water::install(base) };
    assert!(Past::calls()[..4].iter().all(|call| !holds_its_own(base, *call)), "its four calls come to us");
    assert!(groups::LEVELS.iter().all(|call| holds_its_own(base, *call)), "the other way is not asked");
    assert_eq!(unsafe { groups::volume_of_the_groups(0, view) }, 7);
    let (at, mut given) = handed();
    assert_ne!(at, view);
    assert_eq!(beyond_the_volume(base, &mut given, &stood, &in_sight), 0, "of {}", in_sight.len());

    let even = wider(AWAY).even().edges();
    for water in [water::tiles_of_the_water, water::any_water] {
        assert_eq!(unsafe { water(view) }, 7);
        let (at, given) = handed();
        assert_ne!(at, view);
        assert_eq!(left_out(&rows(&given), &in_sight, middle), 0, "of {}", in_sight.len());
        let halves = water::HALVES.map(|at| f64::from(number(&given, at)));
        assert!((halves[0] - even[0]).abs() < 1e-5 && (halves[1] - even[2]).abs() < 1e-5, "{halves:?} {even:?}");
        assert!(given.0[PLACE..PLACE + 12] == own[VIEW + PLACE..VIEW + PLACE + 12], "it stands where the title has it");
        assert!(given.0[0x40..0x80] == own[VIEW + 0x40..VIEW + 0x80] && given.0[0xC0..0xF0] == own[VIEW + 0xC0..VIEW + 0xF0]);
    }
    let after = boxed();
    assert_eq!(outside(after), 0, "of {}", in_sight.len());
    assert!((0..3).all(|k| after[0][k] < before[0][k] && after[1][k] > before[1][k]), "{before:?} {after:?}");
    assert!(phase.0 == own, "what the title draws with");
    let since = groups::WIDER.since_the_last_line();
    assert_eq!((since.times, since.widest), ([1, 0, 0, 0], 12.0));
    assert_eq!(water::WIDER.each_ref().map(|given| given.since_the_last_line().times), [[1, 0, 0, 0]; 3]);

    let another = Camera { at: camera.at, right: camera.up, up: camera.right, back: camera.back };
    let another = of_the_title(&another);
    begins(12_001, [2.0; 4], another.at() + VIEW);
    unsafe { groups::volume_of_the_groups(0, view) };
    assert_eq!(beyond_the_volume(base, &mut handed().1, &stood, &in_sight), 0, "the next picture has begun, this one keeps its margin");
    unsafe { water::tiles_of_the_water(another.at() + VIEW) };
    let two = wider([2.0; 4]).edges();
    assert!((f64::from(number(&handed().1, water::HALVES[0])) - two[0]).abs() < 1e-5);
    assert_eq!(groups::WIDER.since_the_last_line().times, [1, 0, 0, 0]);

    begins(12_002, [0.0; 4], view);
    unsafe { groups::volume_of_the_groups(0, view) };
    assert_eq!(handed().0, view, "without a margin, the title's own view");
    assert_eq!((boxed(), groups::WIDER.since_the_last_line().times), (before, [0, 0, 1, 0]));

    let mut found = [0u8; 2];
    let mut levels = || {
        assert_eq!(unsafe { groups::levels_of_a_group(1, &raw mut found, 5, 2, 3, 4) }, 9);
        found
    };
    assert_eq!(levels(), [0b0_0110, 0b0_0010]);
    unsafe { groups::install(base, groups::Asked::Bits) };
    assert!(groups::LEVELS.iter().all(|call| !holds_its_own(base, *call)));
    assert_eq!(levels(), [0b0_0110, 0b1_0110]);
}

#[test]
fn other_code_at_one_place_stops_its_own_switch_alone() {
    let _turn = held(&ONE_TITLE_AT_A_TIME);
    let Some((base, _title)) = title_image::mapped_without_running() else { return };
    let past = Past(base);
    lent(base, water::FAR_TILES.at, &[0x90; 5]);
    unsafe { water::install(base) };
    unsafe { groups::install(base, groups::Asked::Volume) };
    assert!(!water::WIDER.iter().any(Given::is_asked) && groups::WIDER.is_asked());
    assert!([water::TILES, water::ANY_WATER].into_iter().all(|call| holds_its_own(base, call)), "nothing of the water is changed");
    drop(past);
    assert!(Past::calls().into_iter().all(|call| holds_its_own(base, call)));
}
