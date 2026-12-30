// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use coroq_hle::opening_movies as asked;

const SWITCH: &str = "COROQ_OPENING_MOVIES";
const BUTTON: &str = "COROQ_OPENING_MOVIES_BUTTON";
const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const PREFERRED: usize = 0x1_4000_0000;

const TABLES: [usize; 2] = [0x61B_42B0, 0x61B_D3C0];
const UPDATE: (usize, usize) = (0x38, 0x234_8ED0);
const LEAVE: (usize, usize) = (0x70, 0x234_90F0);
const UPDATE_BYTES: [u8; 12] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE, 0xE8, 0xA1];
const LEAVE_BYTES: [u8; 12] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0xE8, 0x82, 0x14];
const TO_ITS_END: usize = 0x198_BB60;
const TO_ITS_END_BYTES: [u8; 14] = [0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20, 0xC5, 0xF8, 0x28, 0xF1];
const ITS_OWN_TO_ITS_END: usize = 0x198_BBC0;
const ITS_OWN_TO_ITS_END_BYTES: [u8; 12] = [0xC5, 0xFA, 0x10, 0x05, 0x90, 0xE0, 0x7C, 0x04, 0x48, 0x8B, 0x51, 0x50];
const FIND: usize = 0x5_1B60;
const FIND_BYTES: [u8; 12] = [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x54, 0x24, 0x24, 0x45, 0x31, 0xC0];

const KNOWN: [(usize, &[u8]); 5] = [
    (UPDATE.1, &UPDATE_BYTES),
    (LEAVE.1, &LEAVE_BYTES),
    (TO_ITS_END, &TO_ITS_END_BYTES),
    (ITS_OWN_TO_ITS_END, &ITS_OWN_TO_ITS_END_BYTES),
    (FIND, &FIND_BYTES),
];

const NAME_AT: usize = 0x60;
const ITS_OWN_AT: usize = 0x68;
const HANDLE_AT: usize = 0x70;
const OPENING_AT: usize = 0x7C;
const PLAYER_AT: usize = 8;
const VIDEO_AT: usize = 0x50;
const STATE_AT: usize = 0x1C4;
const FRAME_AT: usize = 0x1D0;
const PLAYS: u8 = 9;
const WHOLE: f32 = 100.0;

type Step = unsafe extern "C" fn(*mut u8, usize, usize, usize) -> usize;
type ToItsEnd = unsafe extern "C" fn(u32, f32);
type ItsOwnToItsEnd = unsafe extern "C" fn(*const u8, f32);
type Find = unsafe extern "C" fn(u32) -> *const u8;

#[derive(Clone, Copy)]
struct Placed {
    update: Step,
    leave: Step,
    to_its_end: ToItsEnd,
    its_own_to_its_end: ItsOwnToItsEnd,
    find: Find,
    waits: bool,
    button: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Video {
    size: [u32; 2],
    frames: u32,
    a_second: f32,
}

#[derive(Clone, Copy, Debug)]
struct Movie {
    action: usize,
    name: u32,
    number: u32,
    presses: u32,
    passed: bool,
    video: Option<(Video, Instant)>,
}

#[derive(Default)]
struct Movies {
    count: u32,
    now: Option<Movie>,
}

static PLACED: OnceLock<Placed> = OnceLock::new();
static MOVIES: Mutex<Movies> = Mutex::new(Movies { count: 0, now: None });

unsafe fn read<T: Copy>(at: *const u8, offset: usize) -> T {
    unsafe { at.add(offset).cast::<T>().read_unaligned() }
}

unsafe fn its_own(action: *const u8) -> Option<*const u8> {
    let player: *const u8 = unsafe { read(action, ITS_OWN_AT) };
    (!player.is_null()).then_some(player)
}

unsafe fn player(placed: &Placed, action: *const u8) -> Option<*const u8> {
    if let Some(player) = unsafe { its_own(action) } {
        return Some(player);
    }
    let handle: u32 = unsafe { read(action, HANDLE_AT) };
    let entry = if handle == 0 { std::ptr::null() } else { unsafe { (placed.find)(handle) } };
    let player: *const u8 = if entry.is_null() { std::ptr::null() } else { unsafe { read(entry, PLAYER_AT) } };
    (!player.is_null()).then_some(player)
}

unsafe fn video(player: *const u8) -> Option<Video> {
    let video: *const u8 = unsafe { read(player, VIDEO_AT) };
    if video.is_null() || unsafe { read::<u8>(player, STATE_AT) } != PLAYS {
        return None;
    }
    let [width, height, frames, _, _, rate, over]: [u32; 7] = unsafe { read(video, 0) };
    Some(Video { size: [width, height], frames, a_second: rate as f32 / over.max(1) as f32 })
}

impl Movies {
    fn enters(&mut self, action: usize, name: u32, presses: u32) -> &mut Movie {
        if self.now.is_none_or(|movie| (movie.action, movie.name) != (action, name)) {
            self.count += 1;
            self.now = Some(Movie { action, name, number: self.count, presses, passed: false, video: None });
        }
        self.now.as_mut().expect("just set")
    }

    fn leaves(&mut self, action: usize) -> Option<Movie> {
        self.now.take_if(|movie| movie.action == action)
    }
}

fn held(movies: &Mutex<Movies>) -> MutexGuard<'_, Movies> {
    movies.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe fn step(
    placed: &Placed,
    movies: &Mutex<Movies>,
    action: *mut u8,
    rest: [usize; 3],
    covered: impl FnOnce() -> bool,
    presses: u32,
) -> usize {
    let [b, c, d] = rest;
    let opening = unsafe { read::<u8>(action, OPENING_AT) } & 1 == 1;
    if opening && placed.waits && covered() {
        return 0;
    }
    let result = unsafe { (placed.update)(action, b, c, d) };
    if !opening {
        return result;
    }
    let (passed, just_now) = {
        let mut movies = held(movies);
        let movie = movies.enters(action as usize, unsafe { read(action, NAME_AT) }, presses);
        if movie.video.is_none()
            && let Some(video) = unsafe { player(placed, action).and_then(|player| video(player)) }
        {
            movie.video = Some((video, Instant::now()));
            tracing::info!(
                name = format_args!("{:#010x}", movie.name),
                size = ?video.size,
                frames = video.frames,
                a_second = video.a_second,
                "opening movies: number {} plays",
                movie.number
            );
        }
        let just_now = placed.button && !movie.passed && presses != movie.presses;
        if just_now {
            movie.passed = true;
            tracing::info!(
                "opening movies: number {} passed by the player ({BUTTON}=0: by the title alone)",
                movie.number
            );
        }
        (movie.passed, just_now)
    };
    let handle: u32 = unsafe { read(action, HANDLE_AT) };
    if passed && handle != 0 {
        unsafe { (placed.to_its_end)(handle, WHOLE) };
    } else if just_now && let Some(player) = unsafe { its_own(action) } {
        unsafe { (placed.its_own_to_its_end)(player, WHOLE) };
    }
    result
}

unsafe extern "C" fn updated(action: *mut u8, b: usize, c: usize, d: usize) -> usize {
    match PLACED.get() {
        Some(placed) => unsafe {
            step(placed, &MOVIES, action, [b, c, d], asked::behind_the_launch_window, asked::presses())
        },
        None => 0,
    }
}

unsafe extern "C" fn left(action: *mut u8, b: usize, c: usize, d: usize) -> usize {
    let Some(placed) = PLACED.get() else { return 0 };
    if let Some(movie) = held(&MOVIES).leaves(action as usize) {
        let frame = unsafe { player(placed, action) }.map(|player| unsafe { read::<u32>(player, FRAME_AT) });
        tracing::info!(
            seconds = movie.video.map(|(_, began)| began.elapsed().as_secs_f32()),
            frame,
            frames = movie.video.map(|(video, _)| video.frames),
            passed = movie.passed,
            "opening movies: number {} ends",
            movie.number
        );
    }
    unsafe { (placed.leave)(action, b, c, d) }
}

fn place(base: usize, placed: Placed) -> Result<(), String> {
    if let Some((rva, _)) = KNOWN
        .iter()
        .find(|(rva, bytes)| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != *bytes)
    {
        return Err(format!("title+{rva:#x} is not the code read for this"));
    }
    let slots = TABLES.iter().flat_map(|table| {
        [(UPDATE, updated as *const () as usize), (LEAVE, left as *const () as usize)]
            .map(|((slot, rva), ours)| (base + table + slot, (base + rva).to_le_bytes(), ours.to_le_bytes()))
    });
    let slots: Vec<_> = slots.collect();
    PLACED.set(placed).map_err(|_| "placed before".to_owned())?;
    let edits: Vec<(usize, &[u8], &[u8])> = slots.iter().map(|(at, old, new)| (*at, &old[..], &new[..])).collect();
    unsafe { coroq_loader::patch_all(&edits) }.map_err(|e| e.to_string())
}

fn placed_at(base: usize, waits: bool, button: bool) -> Placed {
    unsafe {
        Placed {
            update: std::mem::transmute::<usize, Step>(base + UPDATE.1),
            leave: std::mem::transmute::<usize, Step>(base + LEAVE.1),
            to_its_end: std::mem::transmute::<usize, ToItsEnd>(base + TO_ITS_END),
            its_own_to_its_end: std::mem::transmute::<usize, ItsOwnToItsEnd>(base + ITS_OWN_TO_ITS_END),
            find: std::mem::transmute::<usize, Find>(base + FIND),
            waits,
            button,
        }
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let word = std::env::var(SWITCH).unwrap_or_default();
    let shown = asked::shown();
    if word.trim() == "0" || !shown && word.trim() != "log" {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::info!("opening movies: no site for this build: they start behind the launch window");
        return;
    }
    let button = shown && std::env::var(BUTTON).map_or(true, |v| v.trim() != "0");
    match place(base, placed_at(base, shown, button)) {
        Ok(()) if !shown => tracing::info!("opening movies: only listed here ({SWITCH}=log)"),
        Ok(()) => tracing::info!(
            button,
            "opening movies: each one starts once the launch window is gone; A, Menu, Enter, Space, Escape or a click \
             passes it ({SWITCH}=0: neither; {BUTTON}=0: by the title alone)"
        ),
        Err(why) => tracing::warn!("opening movies: {why}: they start behind the launch window"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::super::title_image;
    use super::*;

    thread_local! {
        static DONE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static ENTRY: RefCell<[usize; 2]> = const { RefCell::new([0; 2]) };
    }

    fn say(what: String) {
        DONE.with_borrow_mut(|done| done.push(what));
    }

    fn done() -> Vec<String> {
        DONE.take()
    }

    unsafe extern "C" fn update(_: *mut u8, b: usize, _: usize, _: usize) -> usize {
        say("update".to_owned());
        b + 1
    }

    unsafe extern "C" fn leave(_: *mut u8, _: usize, _: usize, _: usize) -> usize {
        say("leave".to_owned());
        0
    }

    unsafe extern "C" fn to_its_end(handle: u32, percent: f32) {
        say(format!("{handle} to {percent}"));
    }

    unsafe extern "C" fn its_own_to_its_end(player: *const u8, percent: f32) {
        say(format!("its own {} to {percent}", player as usize));
    }

    unsafe extern "C" fn find(_: u32) -> *const u8 {
        ENTRY.with_borrow(|entry| entry.as_ptr().cast())
    }

    const PLAIN: Placed = Placed { update, leave, to_its_end, its_own_to_its_end, find, waits: true, button: true };

    fn action(opening: u8) -> Vec<u8> {
        let mut action = vec![0; 0x80];
        action[NAME_AT..NAME_AT + 4].copy_from_slice(&0x1234u32.to_le_bytes());
        action[HANDLE_AT..HANDLE_AT + 4].copy_from_slice(&7u32.to_le_bytes());
        action[OPENING_AT] = opening;
        action
    }

    type Kept = Mutex<Movies>;

    fn turn(placed: &Placed, movies: &Kept, action: &mut [u8], covered: bool, presses: u32) -> (usize, Vec<String>) {
        let result = unsafe { step(placed, movies, action.as_mut_ptr(), [4, 0, 0], || covered, presses) };
        (result, done())
    }

    #[test]
    fn a_movie_waits_for_the_launch_window_then_plays_until_a_button_passes_it() {
        let movies = Kept::default();
        let mut logo = action(1);
        assert_eq!(turn(&PLAIN, &movies, &mut logo, true, 0), (0, vec![]), "behind the launch window");
        assert_eq!(
            turn(&PLAIN, &movies, &mut logo, false, 3),
            (5, vec!["update".to_owned()]),
            "a press made before it does not pass it"
        );
        assert_eq!(turn(&PLAIN, &movies, &mut logo, false, 3).1, ["update"]);
        for _ in 0..2 {
            assert_eq!(
                turn(&PLAIN, &movies, &mut logo, false, 4).1,
                ["update", "7 to 100"],
                "to its end until the title leaves it"
            );
        }
        let ended = held(&movies).leaves(logo.as_ptr() as usize).expect("the one that plays");
        assert!(ended.passed && ended.name == 0x1234);
        let mut next = action(1);
        assert_eq!(
            turn(&PLAIN, &movies, &mut next, false, 4).1,
            ["update"],
            "the press that passed one leaves the next alone"
        );
        assert_eq!(held(&movies).leaves(next.as_ptr() as usize).map(|movie| movie.number - ended.number), Some(1));
        assert_eq!(turn(&Placed { button: false, ..PLAIN }, &movies, &mut next, false, 9).1, ["update"]);
        assert_eq!(turn(&Placed { button: false, ..PLAIN }, &movies, &mut next, false, 10).1, ["update"]);
        assert!(held(&movies).leaves(next.as_ptr() as usize).is_some());
    }

    #[test]
    fn a_movie_with_a_player_of_its_own_is_passed_once() {
        let movies = Kept::default();
        let mut logo = action(1);
        logo[HANDLE_AT..HANDLE_AT + 4].fill(0);
        let player = vec![0u8; 0x200];
        let at = player.as_ptr() as usize;
        logo[ITS_OWN_AT..ITS_OWN_AT + 8].copy_from_slice(&at.to_le_bytes());
        assert_eq!(turn(&PLAIN, &movies, &mut logo, false, 20).1, ["update"]);
        assert_eq!(
            turn(&PLAIN, &movies, &mut logo, false, 21).1,
            ["update".to_owned(), format!("its own {at} to 100")]
        );
        assert_eq!(turn(&PLAIN, &movies, &mut logo, false, 21).1, ["update"], "asked again, it would never end");
        assert!(held(&movies).leaves(logo.as_ptr() as usize).is_some_and(|movie| movie.passed));
    }

    #[test]
    fn the_title_s_other_movies_are_left_alone() {
        let movies = Kept::default();
        let mut other = action(0);
        assert_eq!(turn(&PLAIN, &movies, &mut other, true, 0), (5, vec!["update".to_owned()]));
        assert_eq!(turn(&PLAIN, &movies, &mut other, false, 8), (5, vec!["update".to_owned()]));
    }

    #[test]
    fn a_video_is_read_once_it_plays() {
        let video_of: [u32; 7] = [2560, 1440, 300, 1, 1, 30_000, 1_001];
        let mut player = vec![0u8; 0x200];
        player[VIDEO_AT..VIDEO_AT + 8].copy_from_slice(&(video_of.as_ptr() as usize).to_le_bytes());
        assert_eq!(unsafe { video(player.as_ptr()) }, None);
        player[STATE_AT] = PLAYS;
        let read = unsafe { video(player.as_ptr()) }.expect("it plays");
        assert_eq!((read.size, read.frames), ([2560, 1440], 300));
        assert!((read.a_second - 29.97).abs() < 0.01);
        ENTRY.set([0, player.as_ptr() as usize]);
        let logo = action(1);
        assert_eq!(unsafe { super::player(&PLAIN, logo.as_ptr()) }, Some(player.as_ptr()));
    }

    #[test]
    fn the_places_are_those_of_the_title_image_on_this_machine() {
        for (rva, bytes) in KNOWN {
            title_image::assert_holds(rva, bytes);
        }
        for table in TABLES {
            for (slot, rva) in [UPDATE, LEAVE] {
                title_image::assert_holds(table + slot, &(PREFERRED + rva).to_le_bytes());
            }
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_title_skips_its_movies_for_its_first_argument_alone() {
        const READS: (usize, usize) = (0x221_6220, 0x68);
        const COMPARES: usize = 0x679_4840;
        const WORD: usize = 0x678_6C3C;
        const SKIPS: usize = 0x74F_C238;
        const OTHERS: [usize; 5] = [0x999_AB98, 0x684_5E28, 0x71B_6358, 0x71B_6360, 0x677_EBCB];
        unsafe extern "C" {
            fn strncmp(a: *const std::ffi::c_char, b: *const std::ffi::c_char, most: usize) -> i32;
        }
        let data: Vec<usize> = OTHERS.into_iter().chain([COMPARES, SKIPS]).collect();
        let Some(base) = title_image::with_code(&[READS, (WORD, 12)], &data) else { return };
        title_image::write(base + COMPARES, &(strncmp as *const () as usize).to_le_bytes());
        let read: extern "C" fn(i32, *const *const std::ffi::c_char) = unsafe { std::mem::transmute(base + READS.0) };
        let skips = |args: &[&str]| {
            title_image::write(base + SKIPS, &[0]);
            let args: Vec<_> =
                ["game.exe"].iter().chain(args).map(|arg| std::ffi::CString::new(*arg).expect("no nul")).collect();
            let list: Vec<_> = args.iter().map(|arg| arg.as_ptr()).chain([std::ptr::null()]).collect();
            read(args.len() as i32, list.as_ptr());
            unsafe { std::ptr::read_volatile((base + SKIPS) as *const u8) == 1 }
        };
        assert!(skips(&["-skipToIIS"]));
        assert!(!skips(&[]));
        assert!(!skips(&["-other", "-skipToIIS"]));
        assert!(!skips(&["-SkipToIIS"]));
    }
}
