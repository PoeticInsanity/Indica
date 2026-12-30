// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::super::title_image::{self, assert_aims, assert_holds, jump, write};
use super::*;

const IN_A_PICTURE: usize = 0x222_673B;
const END_OF_IT: usize = A_PICTURE_PASSES.0 + A_PICTURE_PASSES.1.len();
const PAUSED_GOES_BY: (usize, [u8; 8]) = (0x222_6733, [0x3C, 0x01, 0x0F, 0x85, 0x95, 0, 0, 0]);
const REQUEST: usize = 0x142_0E90;
const HUNDRED_PICTURES: [u8; 8] = [0xC7, 0x44, 0x24, 0x20, 0x64, 0, 0, 0];
const TAKES_A_PHOTO: [usize; 2] = [0x262_7D9D, 0x262_7DAB];
const WRITES_OR_READS_A_PHOTO: [usize; 2] = [0x289_9578, 0x289_9580];
const WRITES_OR_READS_A_SAVE: [usize; 2] = [0x289_B612, 0x289_B61D];
const PUTS_A_SAVE_TOGETHER: [usize; 2] = [0x289_CB3E, 0x289_CB49];
const MAKES: usize = 0x23D_5CD0;
const FINDS: usize = 0x51D_0A60;
const STREAMS: usize = 0x4FE_FC40;
const TIME: usize = 0x679_3550;
const GAME_MS: usize = PICTURES - 4;
const CLOCKS: [usize; 2] = [0x74F_A558, 0xA94_3768];
const LEAST_STEPS: [usize; 2] = [0x684_9844, 0x684_7660];
const BOUNDED: usize = 0x745_3CC0;
const MODULE: usize = 0x764_A92C;
const CODE: [(usize, usize); 10] = [
    (REQUEST, 0x78),
    (IS_LATE.0, IS_LATE.1.len()),
    (MOVES_A_CLOCK, 0xE6),
    (IN_A_PICTURE, END_OF_IT - IN_A_PICTURE),
    (0x615_9C28, 4),
    (0x615_9EC0, 8),
    (0x5FC_6ED8, 4),
    (0x5F4_3778, 4),
    (LEAST_STEPS[0], 4),
    (LEAST_STEPS[1], 4),
];
const BEGINS: [u8; 31] = [
    0x56, 0x48, 0x83, 0xEC, 0x70, 0xC5, 0xF8, 0x11, 0x7C, 0x24, 0x30, 0xC5, 0x78, 0x11, 0x44, 0x24, 0x40, 0xC5, 0x78, 0x11,
    0x4C, 0x24, 0x50, 0xC5, 0xF8, 0x28, 0xF8, 0xC5, 0x78, 0x28, 0xC1,
];
const ENDS: [u8; 24] = [
    0xC5, 0xF8, 0x10, 0x7C, 0x24, 0x30, 0xC5, 0x78, 0x10, 0x44, 0x24, 0x40, 0xC5, 0x78, 0x10, 0x4C, 0x24, 0x50, 0x48, 0x83,
    0xC4, 0x70, 0x5E, 0xC3,
];

const OF_A_SAVE: u32 = 100;
const AT_THE_CONSOLES_PACE: u32 = 101;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
static THERE: AtomicBool = AtomicBool::new(false);

extern "system" fn lets_go(buffer: *mut [u32; 2]) {
    unsafe { buffer.write([0x0FFF_FFFF, 0]) };
}

extern "system" fn makes(made: *mut u32, _: u64, _: u32) {
    unsafe { made.write(5) };
}

extern "system" fn finds(found: *mut u32, _: u32, _: u32) {
    unsafe { found.write(7) };
}

extern "system" fn streams(buffer: *mut u32, found: u32, _: u32) {
    unsafe { buffer.write(found) };
}

extern "system" fn holds_its_bytes(_: *mut u32) -> u8 {
    THERE.load(Relaxed).into()
}

extern "system" fn time(at: *mut i64) -> i32 {
    unsafe { at.write(0) };
    1
}

struct Game {
    base: usize,
    _turn: MutexGuard<'static, ()>,
}

impl Game {
    fn new(pace: Option<Pace>) -> Option<Game> {
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let data = [LETS_GO, MAKES, FINDS, STREAMS, HOLDS_ITS_BYTES, TIME, PICTURES, CLOCKS[0], CLOCKS[1], BOUNDED, MODULE];
        let base = title_image::with_code(&CODE, &data)?;
        write(base + IN_A_PICTURE - BEGINS.len(), &BEGINS);
        write(base + END_OF_IT, &ENDS);
        write(base + TIME, &(time as *const () as usize).to_le_bytes());
        write(base + BOUNDED, &[1]);
        LEAST_STEPS.into_iter().for_each(|step| write(base + step, &0.0005f32.to_le_bytes()));
        for (rva, stand_in) in [
            (LETS_GO, lets_go as *const () as usize),
            (MAKES, makes as *const () as usize),
            (FINDS, finds as *const () as usize),
            (STREAMS, streams as *const () as usize),
            (HOLDS_ITS_BYTES, holds_its_bytes as *const () as usize),
        ] {
            jump(base + rva, stand_in);
        }
        THERE.store(false, Relaxed);
        COUNT.store(0, Release);
        if let Some(pace) = pace {
            unsafe { place(base, pace) }.expect("the title as it was read");
        }
        Some(Game { base, _turn: turn })
    }

    fn picture(&self, seconds: f32) {
        let passes: extern "system" fn(f32, f32) = unsafe { std::mem::transmute(self.base + IN_A_PICTURE - BEGINS.len()) };
        passes(seconds, 1.0);
    }

    fn read(&self, rva: usize) -> u32 {
        unsafe { ((self.base + rva) as *const u32).read() }
    }

    fn asks(&self, pictures: u32) -> [u32; 2] {
        let request: extern "system" fn(*mut u32, u64, u32, u32, u32) = unsafe { std::mem::transmute(self.base + REQUEST) };
        let mut buffer = [0x0FFF_FFFF, 0];
        request(buffer.as_mut_ptr(), 1_546_697, 1, 0x29, pictures);
        assert_eq!(buffer[0], 7);
        buffer
    }

    fn is_late(&self, buffer: &mut [u32; 2]) -> bool {
        let is_late: extern "system" fn(*mut u32) -> u8 = unsafe { std::mem::transmute(self.base + IS_LATE.0) };
        is_late(buffer.as_mut_ptr()) != 0
    }

    fn pictures_until_late(&self, mut seconds: impl FnMut(u32) -> f32) -> (u32, f64) {
        let mut buffer = self.asks(OF_A_SAVE);
        let mut waited = 0.0;
        for picture in 1..10_000 {
            let step = seconds(picture);
            self.picture(step);
            waited += f64::from(step);
            if self.is_late(&mut buffer) {
                assert_eq!(buffer, [0x0FFF_FFFF, 0], "and the title lets go of it");
                return (picture, waited);
            }
        }
        panic!("it never gives up");
    }
}

#[test]
fn the_title_counts_its_pictures_where_it_was_read() {
    KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
    assert_holds(PAUSED_GOES_BY.0, &PAUSED_GOES_BY.1);
    assert_aims(&[
        (PICTURES, READS[0], 0),
        (PICTURES, READS[1], 0),
        (GAME_MS, 0x222_6744, 0),
        (CLOCKS[1], MOVES_ITS_CLOCKS.0 + 3, 0),
        (MOVES_A_CLOCK, 0x222_675A, 0),
        (MOVES_A_CLOCK, A_PICTURE_PASSES.0 + 1, 0),
        (HOLDS_ITS_BYTES, STILL_WAITS.0 + 1, 0),
        (LETS_GO, GIVES_UP.0 + 1, 0),
        (LETS_GO, REQUEST + 0x20, 0),
    ]);
    let after_the_branch = PAUSED_GOES_BY.0 + 8 + 0x95;
    assert!(after_the_branch > END_OF_IT, "a paused game goes by both the count and the clock");
}

#[test]
fn saves_and_photos_ask_for_a_hundred_pictures() {
    for [limit, asks] in [TAKES_A_PHOTO, WRITES_OR_READS_A_PHOTO, WRITES_OR_READS_A_SAVE, PUTS_A_SAVE_TOGETHER] {
        assert_holds(limit, &HUNDRED_PICTURES);
        assert_aims(&[(REQUEST, asks + 1, 0)]);
    }
}

#[test]
fn a_save_waits_as_long_at_every_pace_and_the_titles_own_wait_shrinks() {
    let of_the_title = |a_second: f32| Some(Game::new(None)?.pictures_until_late(|_| 1.0 / a_second));
    let ours = |a_second: f32| Some(Game::new(Some(Pace::Console))?.pictures_until_late(|_| 1.0 / a_second));
    for a_second in [30.0, 40.0, 60.0, 100.0, 144.0, 200.0, 360.0] {
        let Some((pictures, _)) = of_the_title(a_second) else { return };
        assert_eq!(pictures, AT_THE_CONSOLES_PACE, "the title at {a_second}");
        let Some((pictures, seconds)) = ours(a_second) else { return };
        println!("at {a_second} a second: {pictures} pictures, {seconds:.3} s; the title's own {:.3} s", 101.0 / a_second);
        assert!((3.33..3.38).contains(&seconds), "{seconds} s at {a_second}");
        assert!(a_second > 30.0 || pictures == AT_THE_CONSOLES_PACE, "{pictures} at the console's pace");
    }
}

#[test]
fn a_game_slower_than_the_console_or_uneven_waits_as_the_title_does() {
    for a_second in [5.0, 12.0, 20.0, 25.0, 29.0] {
        let Some(game) = Game::new(Some(Pace::Console)) else { return };
        assert_eq!(game.pictures_until_late(|_| 1.0 / a_second).0, AT_THE_CONSOLES_PACE, "at {a_second}");
    }
    let Some(game) = Game::new(Some(Pace::Console)) else { return };
    let uneven = |picture: u32| if picture.is_multiple_of(2) { 0.0303 } else { 0.0364 };
    assert_eq!(game.pictures_until_late(uneven).0, AT_THE_CONSOLES_PACE);
    let long = |picture: u32| if picture == 5 { 3.0 } else { 0.01 };
    let (pictures, _) = game.pictures_until_late(long);
    assert!((325..=337).contains(&pictures), "a stall counts for a picture or two, not for the whole wait: {pictures}");
}

#[test]
fn no_limit_stays_no_limit_and_memory_that_is_there_is_never_late() {
    let Some(game) = Game::new(Some(Pace::Console)) else { return };
    game.picture(0.01);
    let mut without = game.asks(0);
    assert_eq!(without, [7, 0]);
    let mut there = game.asks(OF_A_SAVE);
    THERE.store(true, Relaxed);
    let held = there;
    (0..2_000).for_each(|_| game.picture(0.01));
    assert!(!game.is_late(&mut there) && there == held);
    THERE.store(false, Relaxed);
    assert!(!game.is_late(&mut without) && without == [7, 0]);
    assert!(state().waits.is_empty(), "neither was waited for");
}

#[test]
fn a_paused_game_does_not_spend_the_wait() {
    let Some(game) = Game::new(Some(Pace::Console)) else { return };
    let mut buffer = game.asks(OF_A_SAVE);
    (0..200).for_each(|_| game.picture(0.01));
    assert!((0..10_000).all(|_| !game.is_late(&mut buffer)));
    let more = (1..).find(|_| {
        game.picture(0.01);
        game.is_late(&mut buffer)
    });
    assert!((130..=137).contains(&more.unwrap()), "{more:?}");
}

#[test]
fn the_titles_clocks_and_count_may_go_round_or_start_again() {
    for start in [u32::MAX - 50, u32::MAX, 0] {
        let Some(game) = Game::new(Some(Pace::Console)) else { return };
        for rva in [PICTURES, GAME_MS, CLOCKS[1], CLOCKS[1] + 4] {
            write(game.base + rva, &start.to_le_bytes());
        }
        let (_, seconds) = game.pictures_until_late(|_| 0.01);
        assert!((3.33..3.38).contains(&seconds), "{seconds} s from {start}");
        assert_eq!(game.read(PICTURES), start.wrapping_add((seconds * 100.0).round() as u32), "the title's own count goes on");
        assert!((3330..3380).contains(&game.read(CLOCKS[1]).wrapping_sub(start)), "and so does its clock");
    }
}

#[test]
fn the_switch_gives_the_title_its_count_back_or_makes_every_wait_fail() {
    let Some(game) = Game::new(Some(Pace::Title)) else { return };
    assert_eq!(game.pictures_until_late(|_| 0.01).0, AT_THE_CONSOLES_PACE);
    drop(game);
    let Some(game) = Game::new(Some(Pace::Short)) else { return };
    assert_eq!(game.pictures_until_late(|_| 0.01).0, 1);
    let words = [None, Some(""), Some("1"), Some(" 0 "), Some("short")];
    assert_eq!(words.map(asked), [Pace::Console, Pace::Console, Pace::Console, Pace::Title, Pace::Short]);
}

#[test]
fn other_code_is_left_alone() {
    let Some(game) = Game::new(None) else { return };
    let bytes = |(rva, len): (usize, usize)| unsafe { std::slice::from_raw_parts((game.base + rva) as *const u8, len) }.to_vec();
    let code = || CODE[..4].iter().copied().map(bytes);
    for (rva, bytes) in KNOWN {
        for at in [game.base + rva, game.base + rva + bytes.len() - 1] {
            let was = unsafe { (at as *const u8).read() };
            write(at, &[was ^ 1]);
            let before: Vec<_> = code().collect();
            let refused = unsafe { place(game.base, Pace::Console) }.expect_err("placed on other code");
            assert_eq!(refused, format!("other code at title+{rva:#x}"));
            assert_eq!(code().collect::<Vec<_>>(), before);
            write(at, &[was]);
        }
    }
    assert_eq!(game.pictures_until_late(|_| 0.01).0, AT_THE_CONSOLES_PACE, "the title's count");
    assert!(unsafe { place(game.base, Pace::Console) }.is_ok());
    assert!(unsafe { place(game.base, Pace::Console) }.is_err(), "placed once");
}

#[test]
fn it_says_how_long_a_wait_was_whether_it_ended_well_or_not() {
    let (mut state, start) = (State::new(Pace::Console), Instant::now());
    let at = |ms: u64| start + Duration::from_millis(ms);
    (0..=5).for_each(|k| state.still_waits(0x1000, 300, at(10 * k)));
    (0..=400).for_each(|k| state.still_waits(0x2000, 300, at(10 * k)));
    assert!(state.over(at(1_050)).is_empty(), "a second has not gone by since it was last looked at");
    let over: Vec<_> = state.over(at(1_051)).iter().map(|well| (well.buffer, well.milliseconds(), well.pictures)).collect();
    assert_eq!(over, [(0x1000, 50, 6)]);
    let late = state.gives_up(0x2000).expect("it was waited for");
    assert_eq!((late.milliseconds(), late.pictures), (4_000, 401));
    assert!(state.waits.is_empty() && state.gives_up(0x2000).is_none());
    state.still_waits(0x2000, 700, at(9_000));
    state.still_waits(0x2000, 900, at(9_010));
    assert_eq!(state.waits.len(), 2, "asked again, it is another wait");
}
