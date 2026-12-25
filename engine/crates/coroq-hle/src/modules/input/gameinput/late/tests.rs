// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use super::super::{Bindings, Hub, KeyState, Rumbler, Source, TITLE_PAD_DEVICE, driving};
use super::*;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const CHILD: &str = "COROQ_TEST_LATE_STICK";

fn pad(left: [f32; 2], right: [f32; 2]) -> PadState {
    PadState { left_x: left[0], left_y: left[1], right_x: right[0], right_y: right[1], ..PadState::default() }
}

fn ours() -> (coroq_game::hooks::LateSticks, NativeActions) {
    let hooks = coroq_game::hooks::find_build_hooks(IMAGE).unwrap();
    (hooks.late_sticks.unwrap(), hooks.native_actions.unwrap())
}

fn axis(source: u32, how: u8) -> StickAxis {
    let (l, layout) = ours();
    StickAxis::of_source((source, layout.no_source, how), layout.no_source, l.first_source).unwrap()
}

#[test]
fn the_switch_is_asked_for() {
    assert!(asked(Some("1")) && asked(Some(" 1 ")));
    assert!([None, Some(""), Some("0"), Some("yes")].into_iter().all(|value| !asked(value)));
}

#[test]
fn only_what_the_title_takes_from_the_sticks_is_taken_again() {
    let (was, now) = ([[0.5, 0.0], [0.4, -0.3]], [[0.7, 0.0], [-0.2, 0.6]]);
    let moved = Moved { was, now };
    let through = |axes: &[StickAxis], own: f32| moved.through(axes, own, &AtomicBool::new(false));
    let (across, down, up) = (axis(0x3012, 2), axis(0x3013, 2), axis(0x3013, 3));
    assert_eq!([through(&[across], 0.4), through(&[down], -0.3), through(&[up], 0.3)], [Some(-0.2), Some(0.6), Some(-0.6)]);
    assert_eq!([through(&[across], 1.0), through(&[across], 0.399), through(&[], 0.4)], [None; 3], "a button, a mouse");
    assert_eq!(through(&[across, down], 0.4), Some(0.6), "the furthest of the two, as the title has it");
    let (right, left) = (axis(0x3012, 0), axis(0x3012, 1));
    assert_eq!([through(&[right], 0.4), through(&[right, left], 0.4)], [Some(0.0), Some(0.2)], "half an axis");
}

#[test]
fn a_stick_that_leaves_its_rest_counts_once_the_title_has_shown_it() {
    let passes = AtomicBool::new(false);
    let (rest, pushed) = ([[0.0; 2]; 2], [[0.0; 2], [0.6, 0.0]]);
    let across = [axis(0x3012, 2)];
    let leaves = || Moved { was: rest, now: pushed }.through(&across, 0.0, &passes);
    let stops = |own: f32| Moved { was: pushed, now: rest }.through(&across, own, &passes);
    assert_eq!(leaves(), None);
    assert_eq!(stops(0.0), None, "the title keeps it to itself");
    assert_eq!(leaves(), None);
    assert_eq!(stops(0.6), Some(0.0));
    assert_eq!(leaves(), Some(0.6));
}

#[test]
fn a_reading_counts_while_it_is_the_titles_pad_and_new() {
    let mut readings = Readings::NONE;
    let (zone, made) = ([0.2, 0.05], [0.3, 0.1]);
    let both = |readings: &mut Readings, step: u64, right: [f32; 2]| {
        readings.taken(LEFT, step, [0.1, -0.2], zone, made);
        readings.taken(RIGHT, step, right, zone, made);
    };
    assert_eq!(readings.taken_in(1), None);
    readings.polled(Some(&pad([0.1, 0.2], [0.3, 0.4])), 1_000);
    both(&mut readings, 1, [0.3, -0.4]);
    let ours = Taken { step: 1, at: Some(1_000), zone, made };
    assert_eq!((readings.taken_in(1), readings.taken_in(2)), (Some([ours; 2]), None));
    both(&mut readings, 1, [0.0, 0.0]);
    assert_eq!(readings.taken_in(1), Some([ours; 2]), "a pad with nobody, after ours");
    both(&mut readings, 2, [0.9, 0.0]);
    let taken = readings.taken_in(2).unwrap();
    assert_eq!(taken.map(|taken| taken.at), [Some(1_000), None], "another pad's stick");
    readings.taken(LEFT, 3, [0.1, -0.2], zone, made);
    assert_eq!(readings.taken_in(3), None, "one stick alone");

    assert_eq!(readings.newer_than(1_000, 1_001), None, "the same reading");
    readings.polled(Some(&pad([0.1, 0.2], [0.5, 0.4])), 9_000);
    let newer = Some(Polled { sticks: [[0.1, -0.2], [0.5, -0.4]], at: 9_000 });
    assert_eq!([9_000, 9_000 + MOST_AGE_US].map(|now| readings.newer_than(1_000, now)), [newer; 2]);
    assert_eq!(readings.newer_than(1_000, 9_001 + MOST_AGE_US), None, "too old");
    readings.polled(None, 9_500);
    assert_eq!(readings.newer_than(1_000, 9_600), None, "unplugged");
}

#[test]
fn the_log_tells_what_an_update_gained() {
    assert_eq!(Counts::NONE.line(), None);
    let counts = Counts {
        steps: 4,
        moved: 3,
        given: 5,
        kept: 6,
        fresher_us: 44_000,
        most_us: 14_200,
        waited_us: 240,
        none_newer: 1,
        not_ours: 2,
    };
    let line = counts.line().unwrap();
    let gained = ["in 4 steps", "11.0 ms fresher", "14.2 at most", "0.06 ms waited"];
    for said in gained.into_iter().chain(["moved in 3,", "took 5 values", "kept 6;", "1 steps without", "2 with a stick"]) {
        assert!(line.contains(said), "{said}: {line}");
    }
    assert!(Counts { not_ours: 1, ..Counts::NONE }.line().is_some());
}

fn title_image() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    coroq_base::names::cached_image(Path::new(&local), "series-x", &IMAGE[..16]).filter(|at| at.is_file())
}

fn mapped_without_running(at: &Path) -> usize {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, LoadLibraryExW};
    let wide: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
    assert!(!module.is_null());
    module as usize
}

unsafe fn put<T>(at: usize, value: T) {
    unsafe { (at as *mut T).write_unaligned(value) }
}

unsafe fn got<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

const TAKES_LEFT: usize = 0x1F_EC90;
const TAKES_RIGHT: usize = 0x20C_D2B0;
const ANY_READER: usize = 0x53D_54A0;
const CONTROLS_IN_USE: [usize; 3] = [0xA02_CF08, 0xA02_CF10, 0xA95_835C];

const TITLES_PAD: usize = 0;
const MAPPER: usize = 0x800;
const LOOKS_FOR: usize = 0xA00;
const OUT: usize = 0xC00;
const ACTIONS: usize = 0x1000;
const ROWS: usize = 0x3000;
const LISTS: usize = 0x3200;
const MAPPINGS: usize = 0x3400;
const SETS: usize = 0x3800;
const ENTRIES: usize = 0x3A00;
const ROOM: usize = 0x4000;
const HEADING_PITCH_THIRD: [(u32, u8); 3] = [(0x3012, 2), (0x3013, 3), (0x3010, 0)];
const A_BUTTON: u32 = 0x3002;

static HELD: Mutex<Option<PadState>> = Mutex::new(None);
static STOPPED: AtomicBool = AtomicBool::new(false);

struct Nothing;

impl Source for Nothing {
    fn pad(&mut self, _: usize) -> Option<PadState> {
        None
    }
    fn keys(&mut self) -> Vec<KeyState> {
        Vec::new()
    }
    fn rumbler(&self) -> Rumbler {
        Box::new(|_, _, _| {})
    }
}

fn reads_the_pad() {
    let hub = Hub::new(Box::new(Nothing));
    TITLE_PAD_DEVICE.store(0, Relaxed);
    fresh::POLLING.store(true, Relaxed);
    std::thread::spawn(move || {
        loop {
            let turn = fresh::FRESH.next_turn(super::super::POLL);
            while STOPPED.load(Relaxed) {
                std::thread::yield_now();
            }
            let pads = [*lock(&HELD), None, None, None];
            hub.state().poll(&hub.devices, pads, Vec::new(), Bindings::default, PadState::default, now());
            fresh::FRESH.served(turn);
        }
    });
}

type Seen = [u32; 3];

struct Made {
    base: usize,
    room: usize,
    state_at: usize,
    action_size: usize,
}

impl Made {
    unsafe fn new(base: usize, layout: &NativeActions) -> Made {
        let room = Vec::leak(vec![0u64; ROOM / 8]).as_mut_ptr() as usize;
        let (action_size, state_at) = (layout.action_size, layout.state_at);
        let controls = base + layout.controls;
        unsafe {
            let [in_use, step, now] = CONTROLS_IN_USE.map(|at| base + at);
            put(in_use, controls);
            put(step, 7u32);
            put(now, 7u32);
            put(controls + layout.actions_at, room + ACTIONS);
            put(controls + layout.scheme_at, 1u8);
            put(room + MAPPER + 0x48, room + LOOKS_FOR);
            for (inner, outer) in [(0x120, 0x1D0), (0x1B4, 0x1E4)] {
                put(room + TITLES_PAD + inner, 0.2f32);
                put(room + TITLES_PAD + outer, 0.05f32);
            }
            for asked in [0x470, 0x474, 0x478, 0x47C] {
                put(room + TITLES_PAD + asked, -1.0f32);
            }
            for (i, (source, how)) in HEADING_PITCH_THIRD.into_iter().enumerate() {
                let (id, index) = (i + 1, i + 3);
                put(room + LOOKS_FOR + 0x30 + 4 * i, id as u32);
                put(controls + layout.binding_at + 4 * id, index as u16);
                put(controls + layout.binding_at + 4 * id + 2, 1u8);
                let action = room + ACTIONS + index * action_size;
                let [list, mapping, set, entry] =
                    [LISTS + 8 * i, MAPPINGS + 0x80 * i, SETS + 0x20 * i, ENTRIES + 12 * i].map(|at| room + at);
                put(action + 4, 1u32);
                put(action + 8, list);
                put(action + 0x158, 2u8);
                put(action + state_at + 4, 1u32);
                put(action + state_at + 8, room + ROWS + 48 * i);
                put(action + state_at + 0x40, 1.0f32);
                put(action + state_at + 0x45, 1u8);
                put(list, mapping);
                put(mapping + 0x10, set);
                put(mapping + layout.mapping_action_at as usize, index as u16);
                put(mapping + layout.mapping_active_at as usize, 1u8);
                put(set + 4, 1u32);
                put(set + 8, entry);
                put(entry, source);
                put(entry + 4, layout.no_source);
                put(entry + 8, how);
            }
        }
        VIEW.set((room + ACTIONS) as u64, 8, action_size as u64, state_at as u64);
        Made { base, room, state_at, action_size }
    }

    fn third_comes_from(&self, source: u32) {
        unsafe { put(self.room + ENTRIES + 12 * 2, source) };
    }

    fn update(&self, held: PadState) {
        self.update_with(held, held);
    }

    fn update_with(&self, held: PadState, read: PadState) {
        *lock(&HELD) = Some(held);
        native::at_tick();
        assert!(fresh::FRESH.ask(Duration::ZERO, Duration::from_secs(30)));
        self.title_reads(read);
    }

    fn title_reads(&self, pad: PadState) {
        let titles_pad = self.room + TITLES_PAD;
        for (takes, [x, y]) in [(TAKES_LEFT, [pad.left_x, pad.left_y]), (TAKES_RIGHT, [pad.right_x, pad.right_y])] {
            let takes: unsafe extern "win64" fn(usize, f32, f32) = unsafe { std::mem::transmute(self.base + takes) };
            unsafe { takes(titles_pad, x, -y) };
        }
        let [left_x, _, right_x, right_y] = [0x38, 0x3C, 0x40, 0x44].map(|at| unsafe { got::<f32>(titles_pad + at) });
        for (i, value) in [right_x, -right_y, left_x.max(0.0)].into_iter().enumerate() {
            unsafe { put(self.room + ROWS + 48 * i + 4, value) };
        }
    }

    fn seen_by(&self, look: usize) -> Seen {
        let look: Look = unsafe { std::mem::transmute(look) };
        let out = self.room + OUT;
        unsafe { look(self.room + MAPPER, out, out + 8) };
        assert_eq!(LOOKING.get(), None);
        [0, 4, 8].map(|at| unsafe { got(out + at) })
    }

    fn camera(&self, site: usize) -> Seen {
        let call = self.base + ours().0.looks[site].0.rva;
        self.seen_by((call + 5).wrapping_add_signed(unsafe { got::<i32>(call + 1) } as isize))
    }

    fn today(&self) -> Seen {
        let [first, second] = ours().0.looks.map(|(_, look)| self.seen_by(self.base + look.rva));
        assert_eq!(first, second);
        first
    }

    fn anything_else(&self) -> Seen {
        let reads: unsafe extern "win64" fn(usize, u32) -> f32 = unsafe { std::mem::transmute(self.base + ANY_READER) };
        [3, 4, 5].map(|index| {
            let state = self.room + ACTIONS + index * self.action_size + self.state_at;
            (-unsafe { reads(state, 0) }).to_bits()
        })
    }

    fn next(&self, pad: PadState) -> Seen {
        self.update(pad);
        self.today()
    }

    fn while_it_moves(&self, from: PadState, to: Option<PadState>) -> Option<Seen> {
        (0..500).find_map(|_| {
            self.update(from);
            *lock(&HELD) = to;
            let (today, seen) = (self.today(), self.camera(0));
            assert_eq!((self.today(), self.anything_else()), (today, today), "what else reads the sticks");
            *lock(&HELD) = Some(pad([-1.0, 0.0], [0.0, 1.0]));
            assert_eq!([self.camera(1), self.camera(0)], [seen; 2], "one reading serves the whole update");
            (seen != today).then_some(seen)
        })
    }
}

fn counted() -> [u64; 3] {
    let counts = lock(&COUNTS);
    [counts.steps, counts.none_newer, counts.not_ours]
}

fn values() -> [u64; 3] {
    let counts = lock(&COUNTS);
    [counts.moved, counts.given, counts.kept]
}

fn played(made: &Made) {
    let (rest, slow, fast) =
        (pad([0.0; 2], [0.0; 2]), pad([0.4, 0.2], [0.5, 0.3]), pad([0.9, -0.1], [-0.8, 0.45]));
    prompts::pad_pressed();
    let [at_rest, slowly, fastly] = [rest, slow, fast].map(|pad| made.next(pad));
    assert!(at_rest != slowly && slowly != fastly && at_rest != fastly);
    for held in [rest, slow, fast] {
        made.update(held);
        assert_eq!([made.camera(0), made.camera(1)], [made.today(); 2], "a stick that rests, to the bit");
    }
    for (from, to, then) in [(slow, fast, fastly), (fast, slow, slowly), (slow, rest, at_rest), (rest, fast, fastly)] {
        assert_eq!(made.while_it_moves(from, Some(to)), Some(then), "what the title gives an update later, to the bit");
    }
    let [moved, given, kept] = values();
    assert!(moved >= 4 && given == 9 * moved && kept == 0, "{moved} {given} {kept}");
    line();
    made.third_comes_from(A_BUTTON);
    assert!(made.while_it_moves(slow, Some(fast)).is_some());
    let [moved, given, kept] = values();
    assert!(moved >= 1 && given == 6 * moved && kept == 0, "a button is not counted: {moved} {given} {kept}");
    made.third_comes_from(HEADING_PITCH_THIRD[2].0);
    let as_today = |why: &str, from: PadState, to: Option<PadState>| {
        for _ in 0..20 {
            made.update(from);
            *lock(&HELD) = to;
            assert_eq!(made.camera(0), made.today(), "{why}");
        }
    };
    line();
    as_today("unplugged", slow, None);
    assert_eq!(counted()[0], 0);
    prompts::keyboard_pressed();
    line();
    as_today("the keyboard in hand", slow, Some(fast));
    assert_eq!(counted(), [0; 3], "no reading is even asked for");
    prompts::pad_pressed();
    made.update_with(slow, fast);
    *lock(&HELD) = Some(rest);
    assert_eq!(made.camera(0), made.today(), "a stick that is not this pad's");
    made.update(slow);
    STOPPED.store(true, Relaxed);
    *lock(&HELD) = Some(fast);
    assert_eq!(made.camera(0), made.today(), "no newer reading in time");
    STOPPED.store(false, Relaxed);
    assert_eq!(counted(), [0, 1, 1]);
}

type Case = (&'static [(&'static str, &'static str)], bool);
const CASES: [Case; 6] = [
    (&[(SWITCH, "1")], true),
    (&[], false),
    (&[(SWITCH, "0")], false),
    (&[(SWITCH, "1"), ("COROQ_NATIVE_KBM", "0")], false),
    (&[(SWITCH, "1"), ("COROQ_INPUT_SCRIPT", "a script")], false),
    (&[(SWITCH, "1"), ("BENCHMARK_RUN_DIR", "a run")], false),
];

#[test]
fn the_titles_camera_turns_an_update_sooner_and_nothing_else_changes() {
    let Some(image) = title_image() else { return };
    if let Ok(case) = std::env::var(CHILD) {
        let (l, layout) = ours();
        let base = mapped_without_running(&image);
        let calls = l.taken.into_iter().chain(l.looks.map(|(call, _)| call));
        let as_built =
            || calls.clone().filter(|call| unsafe { got::<[u8; 5]>(base + call.rva) } == call.bytes).count();
        assert_eq!(as_built(), 4);
        driving::install(IMAGE, base);
        let placed = CASES[case.parse::<usize>().unwrap()].1;
        assert_eq!((as_built(), PLACED.get().is_some()), (if placed { 0 } else { 4 }, placed));
        if placed {
            reads_the_pad();
            played(&unsafe { Made::new(base, &layout) });
        }
        return;
    }
    let name = concat!(module_path!(), "::the_titles_camera_turns_an_update_sooner_and_nothing_else_changes");
    let name = name.split_once("::").unwrap().1;
    for (case, (variables, _)) in CASES.iter().enumerate() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", name, "--nocapture", "--test-threads=1"]).env(CHILD, case.to_string());
        for of_ours in [SWITCH, "COROQ_NATIVE_KBM", "COROQ_INPUT_SCRIPT", "COROQ_INPUT_SCRIPT_ONLY", "COROQ_TURNS", "BENCHMARK_RUN_DIR"] {
            child.env_remove(of_ours);
        }
        let done = child.envs(variables.iter().copied()).output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        assert!(done.status.success() && said.contains("1 passed"), "{variables:?}: {done:?}");
    }
}
