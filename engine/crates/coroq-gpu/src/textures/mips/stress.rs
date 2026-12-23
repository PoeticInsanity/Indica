// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::given_back::{TitleAtWork, given_back, let_go_by_its_thread};
use super::kept_scan::Scan;
use super::*;
use crate::submission::descriptor as title;
use crate::submission::draw::city::Said;
use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};

const CONTENTS: usize = 6_000;
const PLACES: usize = 700;
const MOST_A_JOB: usize = 256;
const STORAGE: usize = 3;

const APART: &str = "COROQ_MIP_RELEASE_APART";
const LEAN: &str = "COROQ_MIP_SCAN_LEAN";
const TURNS: &str = "COROQ_TURNS";
const CHECKED: &str = "COROQ_D3D12_DEBUG";
const A_SMALL_STORE_MOVED_OFTEN: [(&str, &str); 4] = [
    ("COROQ_MIP_KEPT_HIGH", "0"),
    ("COROQ_CARD_EVACUATE", "1"),
    ("COROQ_EVACUATION_EVERY_MS", "50"),
    ("COROQ_EVACUATION_APART", "1"),
];
const SET_UPS: [(&str, &[(&str, &str)]); 4] = [
    ("by default", &[]),
    ("under Direct3D's debug layer", &[(CHECKED, "1")]),
    ("in turns", &[(TURNS, "COROQ_MIP_RELEASE_APART:40f,COROQ_MIP_SCAN_LEAN:28f")]),
    ("as in 1.4.2", &[(APART, "0"), (LEAN, "1")]),
];

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn sleep_below(&mut self, us: usize) {
        std::thread::sleep(Duration::from_micros(self.below(us) as u64));
    }
}

struct Ends<'a>(&'a AtomicBool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

fn desc_of(content: usize) -> [u32; 14] {
    let size = [64u32, 128, 256, 128][content % 4];
    let mips = 1 + (content / 4 % 4) as u32;
    let format = [28, 28, 71, 98][content / 16 % 4];
    [3, 0, 0, 0, size, 0, size, 1 | mips << 16, format, 1, 0, 1, 0, 0]
}

fn word_of(content: usize) -> u32 {
    0x5A00_0000 | (content as u32 + 1)
}

fn range_of(content: usize) -> Range {
    let desc = desc_of(content);
    let key = crate::textures::resource::placed_desc_key(&desc);
    let size = crate::textures::events::handle_shape(&key, 0).expect("a shape").layout().size;
    let path = (content as u32).wrapping_mul(2_654_435_761);
    Range {
        kind: Kind::Whole,
        texinfo: 0x1000 + 8 * content,
        class: 0,
        desc,
        first: 0,
        size,
        cpu_read: false,
        shifted: false,
        content: Some(Content { path, index: content as u32 }),
    }
}

fn view_of_all(desc: &[u32; 14], handle: u64) -> [u32; 16] {
    let mut v = [0; 16];
    (v[0], v[1], v[2], v[5]) = (desc[8], 4, 0x1688, desc[7] >> 16);
    (v[10], v[11]) = (handle as u32, (handle >> 32) as u32);
    v
}

struct Read {
    at: usize,
    len: usize,
    word: u32,
}

fn storage(reads: &Mutex<mpsc::Receiver<Vec<Read>>>, seed: u64) {
    let mut dice = Dice(seed);
    loop {
        let Ok(parts) = reads.lock().unwrap().recv() else { return };
        if dice.below(4) == 0 {
            dice.sleep_below(3_000);
        }
        for part in parts {
            unsafe { std::slice::from_raw_parts_mut(part.at as *mut u32, part.len / 4) }.fill(part.word);
            landed(destination(part.at, part.len), Ok(()), None);
        }
    }
}

#[derive(Default)]
struct Counts {
    handed_out: u64,
    read: u64,
    given_back: u64,
    looked_at: u64,
    all_at_once: u64,
}

struct Title<'a> {
    dice: Dice,
    ranges: &'a [Range],
    reads: mpsc::Sender<Vec<Read>>,
    places: Vec<(u64, usize)>,
    coming: Vec<(usize, u64, usize)>,
    first_slot: u64,
    counts: Counts,
}

impl Title<'_> {
    fn ask(&mut self, place: usize) {
        let near = self.counts.handed_out as usize / 40 + self.dice.below(1_500);
        let content = if self.dice.below(4) == 0 { self.dice.below(CONTENTS) } else { near % CONTENTS };
        let range = &self.ranges[content];
        let handle = hand_out(range);
        self.counts.handed_out += 1;
        if wants_reads(handle) {
            let at = read_into(handle, 0, range.size).expect("memory for the read") as usize;
            let all = range.size as usize;
            let first = if self.dice.below(3) == 0 { (all / 2).next_multiple_of(4096).min(all) } else { all };
            let mut parts: Vec<Read> = [(0, first), (first, all - first)]
                .into_iter()
                .filter(|(_, len)| *len != 0)
                .map(|(from, len)| Read { at: at + from, len, word: word_of(content) })
                .collect();
            if self.dice.below(2) == 0 {
                parts.reverse();
            }
            if self.dice.below(2) == 0 {
                parts.into_iter().for_each(|part| self.reads.send(vec![part]).unwrap());
            } else {
                self.reads.send(parts).unwrap();
            }
            self.counts.read += 1;
        }
        issued(handle);
        self.coming.push((place, handle, content));
    }

    fn job(&mut self) {
        let _at_work = TitleAtWork::begins();
        for _ in 0..self.dice.below(MOST_A_JOB) {
            let place = self.dice.below(PLACES);
            if !self.coming.iter().any(|coming| coming.0 == place) {
                self.ask(place);
            }
        }
    }

    fn gives_back(&mut self, handle: u64) {
        if handle != 0 {
            given_back(handle);
            self.counts.given_back += 1;
        }
    }

    fn swap(&mut self) {
        let _at_work = TitleAtWork::begins();
        for (place, handle, content) in std::mem::take(&mut self.coming) {
            if reads_pending(handle) {
                self.coming.push((place, handle, content));
                continue;
            }
            let (old, _) = std::mem::replace(&mut self.places[place], (handle, content));
            let before = self.dice.below(8) == 0;
            if before {
                self.gives_back(old);
            }
            let desc = self.ranges[content].desc;
            unsafe { view(&desc, &view_of_all(&desc, handle), self.first_slot + 32 * place as u64) };
            if !before {
                self.gives_back(old);
            }
        }
    }

    fn leaves(&mut self) {
        let _at_work = TitleAtWork::begins();
        for place in 0..PLACES {
            let (handle, _) = std::mem::replace(&mut self.places[place], (0, 0));
            self.gives_back(handle);
        }
        self.counts.all_at_once += 1;
    }

    fn looks(&mut self, place: usize) -> bool {
        let (handle, content) = self.places[place];
        if handle == 0 {
            return false;
        }
        let shown = with_mips_read(|m| {
            let shown = record_ref(m, handle).ok().and_then(|r| r.shown.as_ref());
            shown.map(|(_, shape, hosted)| (shape.clone(), hosted.clone()))
        });
        let Some((shape, hosted)) = shown else {
            panic!("place {place}: handle {handle:#x} of content {content} shows nothing");
        };
        if !hosted.sent() {
            return false;
        }
        let level = self.dice.below((desc_of(content)[7] >> 16) as usize) as u32;
        let plan = plan(&shape, &hosted, level).expect("a plan");
        let bytes = crate::host::host()
            .unwrap()
            .read_now(hosted.made().expect("a texture"), hosted.rest(), &plan.parts, plan.total, |bytes| unsafe {
                tight(bytes.as_ptr().cast(), &plan.parts, plan.rows, plan.row_bytes)
            })
            .expect("a level read back");
        let word = word_of(content);
        let other = bytes.chunks_exact(4).map(|w| u32::from_ne_bytes(w.try_into().unwrap())).find(|w| *w != word);
        assert!(other.is_none(), "place {place}, content {content} ({word:#x}), level {level}: {other:x?}");
        self.counts.looked_at += 1;
        true
    }
}

fn agrees(m: &Mips) -> usize {
    let s = &m.store;
    let mut users: HashMap<Name, (u32, *const Hosted)> = HashMap::default();
    let mut user = |name: Option<Name>, hosted: Option<&Arc<Hosted>>| {
        if let (Some(name), Some(hosted)) = (name, hosted) {
            let known = users.entry(name).or_insert((0, Arc::as_ptr(hosted)));
            assert_eq!(known.1, Arc::as_ptr(hosted), "{name:?} is two textures");
            known.0 += 1;
        }
    };
    for r in m.slots.iter().filter_map(|slot| slot.record.as_ref()) {
        user(r.shown_name, r.shown.as_ref().map(|shown| &shown.2));
        r.changes.iter().filter(|c| c.found).for_each(|c| user(c.name, c.hosted.as_ref()));
    }
    for (name, stored) in &s.by_name {
        let used = users.remove(name).unwrap_or((0, Arc::as_ptr(&stored.hosted)));
        assert_eq!((stored.users, Arc::as_ptr(&stored.hosted)), used, "{name:?}");
        let kept = s.kept.get(&stored.since).is_some_and(|k| k.name == *name);
        assert_eq!(stored.users == 0, kept, "{name:?}");
    }
    assert!(users.is_empty(), "shown under a name the store does not know: {:?}", users.keys().next());
    assert_eq!(s.kept.len(), s.by_name.values().filter(|stored| stored.users == 0).count());
    assert_eq!(s.kept_bytes, s.kept.values().map(|k| s.by_name[&k.name].bytes).sum::<u64>());
    let free: HashSet<u32> = m.free.iter().copied().collect();
    assert_eq!(free.len(), m.free.len());
    assert!((0..).zip(&m.slots).all(|(i, slot)| slot.record.is_none() == free.contains(&i)));
    let now = Instant::now();
    let pieces = s.pieces_by(Scan::Beside, now);
    assert!(pieces == s.pieces_by(Scan::ByTexture, now) && pieces == s.pieces_by(Scan::ByPass, now));
    s.kept.len()
}

fn submits(stop: &AtomicBool, seed: u64) -> u64 {
    let (host, mut dice, mut sent) = (crate::host::host().unwrap(), Dice(seed), 0);
    while !stop.load(Relaxed) {
        crate::submission::frame::pass_for_test(1);
        crate::diag::turns::next_frame();
        host.execute(&[]);
        sent += 1;
        std::thread::sleep(Duration::from_micros(500));
        dice.sleep_below(4_000);
    }
    sent
}

fn trims(stop: &AtomicBool, seed: u64) -> [u64; 2] {
    let (mut dice, mut gone) = (Dice(seed), [0; 2]);
    while !stop.load(Relaxed) {
        let mut offered = Vec::new();
        trim_offer(200, 20, &mut offered);
        offered.truncate(1 + dice.below(3));
        if !offered.is_empty() {
            gone[0] += trim_let_go(&offered).objects;
        }
        if dice.below(3) == 0 {
            let (frame, most) = (crate::submission::frame::current(), dice.below(400));
            gone[1] += with_mips(|m| (0..most).filter(|_| m.store.drop_oldest(frame).is_some()).count()) as u64;
        }
        std::thread::sleep(Duration::from_millis(5));
        dice.sleep_below(40_000);
    }
    gone
}

fn checks(stop: &AtomicBool) -> usize {
    let mut most = 0;
    while !stop.load(Relaxed) {
        most = with_mips(|m| agrees(m)).max(most);
        std::thread::sleep(Duration::from_millis(20));
    }
    most
}

fn live() -> usize {
    with_mips_read(|m| m.slots.iter().filter(|slot| slot.record.is_some()).count())
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what}: not within 20 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn heap_of_views() -> u64 {
    let mut heap: *const () = std::ptr::null();
    let words = [0u32, PLACES as u32, 1, 0, 0, 0, 0, 0];
    let iid = &crate::textures::resource::PAGEABLE_IIDS[0];
    assert_eq!(title::create_heap(std::ptr::null(), words.as_ptr().cast(), iid, (&raw mut heap).cast()), 0);
    let heap = title::heap(heap.cast());
    assert!(heap.host().is_some(), "no heap of views on the card's side");
    heap.end() - 32 * PLACES as u64
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(otherwise)
}

fn all_at_once(seconds: u64, seed: u64) {
    Said::aloud();
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    let first_slot = heap_of_views();
    let ranges: Vec<Range> = (0..CONTENTS).map(range_of).collect();
    let stop = AtomicBool::new(false);
    let (reads, wanted) = mpsc::channel();
    let wanted = Mutex::new(wanted);
    let (counts, sent, gone, most) = std::thread::scope(|threads| {
        let ends = Ends(&stop);
        for storing in 0..STORAGE as u64 {
            let wanted = &wanted;
            threads.spawn(move || storage(wanted, seed * 7_919 + storing + 1));
        }
        let submitting = threads.spawn(|| submits(&stop, seed * 104_729 + 3));
        let trimming = threads.spawn(|| trims(&stop, seed * 1_299_709 + 5));
        let checking = threads.spawn(|| checks(&stop));
        let mut t = Title {
            dice: Dice(seed * 15_485_863 + 11),
            ranges: &ranges,
            reads,
            places: vec![(0, 0); PLACES],
            coming: Vec::new(),
            first_slot,
            counts: Counts::default(),
        };
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(seconds) {
            t.job();
            t.dice.sleep_below(3_000);
            t.swap();
            for _ in 0..t.dice.below(3) {
                let place = t.dice.below(PLACES);
                t.looks(place);
            }
            if t.dice.below(300) == 0 {
                t.leaves();
                t.dice.sleep_below(600_000);
            }
            let stopped = submitting.is_finished() || trimming.is_finished() || checking.is_finished();
            assert!(!stopped, "a thread stopped");
        }
        until("the last reads", || {
            t.swap();
            t.coming.is_empty()
        });
        for place in (0..PLACES).filter(|&place| t.places[place].0 != 0).collect::<Vec<_>>() {
            until("a texture sent", || t.looks(place));
            let (handle, slot) = (t.places[place].0, first_slot + 32 * place as u64);
            until("a view bound to its texture", || crate::textures::events::slots_showing(handle) == [slot]);
        }
        let last: Vec<u64> = t.places.iter().map(|place| place.0).filter(|&handle| handle != 0).collect();
        until("the textures given back", || live() == last.len());
        t.leaves();
        until("the last textures given back", || live() == 0);
        let bound = |handle: &u64| !crate::textures::events::slots_showing(*handle).is_empty();
        until("their views unbound", || !last.iter().any(bound));
        drop(ends);
        let threads = (submitting.join().unwrap(), trimming.join().unwrap(), checking.join().unwrap());
        (t.counts, threads.0, threads.1, threads.2)
    });
    with_mips(|m| agrees(m));
    assert!(crate::host::idle());
    let (released_apart, takes_turns) = (std::env::var(APART).is_err(), std::env::var(TURNS).is_ok());
    until("as many let go by the thread of their own as the switch asks", || {
        let apart = let_go_by_its_thread();
        match (released_apart, takes_turns) {
            (true, false) => apart == counts.given_back,
            (true, true) => apart != 0 && apart < counts.given_back,
            (false, _) => apart == 0,
        }
    });
    let apart = let_go_by_its_thread();
    println!(
        "{sent} submissions; {} textures handed out, {} of them read, {} given back ({apart} let go by the thread of \
         their own), {} looked at; {} times all of them at once; {} heaps trimmed, {} of the oldest kept dropped, \
         {most} kept at most; evacuated {:?}",
        counts.handed_out,
        counts.read,
        counts.given_back,
        counts.looked_at,
        counts.all_at_once,
        gone[0],
        gone[1],
        EVACUATED.each_ref().map(|n| n.load(Relaxed)),
    );
    let wrong: Vec<_> = PREMISE_NAMES.iter().zip(&WRONG).filter(|(_, n)| n.load(Relaxed) != 0).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(crate::host::debug_layer::messages(), 0, "messages of Direct3D's debug layer");
}

#[test]
#[ignore = "textures come and go on every thread for a few seconds on the software card, a process for each set-up, \
            run alone with --ignored --nocapture"]
fn textures_come_and_go_on_every_thread_at_once() {
    let (seconds, seed) = (number("COROQ_TEST_STRESS_S", 10), number("COROQ_TEST_STRESS_SEED", 1));
    if is_the_child() {
        return all_at_once(seconds, seed);
    }
    for (name, set_up) in SET_UPS {
        println!("{name}, seed {seed}:");
        for name in [APART, LEAN, TURNS, CHECKED] {
            unsafe { std::env::remove_var(name) };
        }
        for (name, value) in A_SMALL_STORE_MOVED_OFTEN.iter().chain(set_up) {
            unsafe { std::env::set_var(name, value) };
        }
        in_a_process_of_its_own(module_path!(), "textures_come_and_go_on_every_thread_at_once", true);
    }
}

const QUIT_CODE: i32 = 77;
const LONGEST_RUN: Duration = Duration::from_secs(40);

fn quits_while_they_go_on(seed: u64) {
    let quits = move || {
        Dice(seed * 32_452_843 + 13).sleep_below(2_000_000);
        crate::pipeline::stop_making(Duration::from_secs(5));
        println!("the quit begins");
        crate::host::exit_with_gpu_idle(|| std::process::exit(QUIT_CODE))
    };
    std::thread::Builder::new().name("coroq-quit".into()).spawn(quits).unwrap();
    all_at_once(120, seed);
}

#[test]
#[ignore = "a dozen runs of a few seconds on the software card, each quit while textures come and go, run alone with \
            --ignored --nocapture"]
fn a_quit_while_textures_come_and_go_ends_the_process_at_once() {
    let seed = number("COROQ_TEST_STRESS_SEED", 1);
    if is_the_child() {
        return quits_while_they_go_on(seed);
    }
    for (name, value) in A_SMALL_STORE_MOVED_OFTEN {
        unsafe { std::env::set_var(name, value) };
    }
    for seed in seed..seed + number("COROQ_TEST_QUITS", 12) {
        let mut run = a_process_for(module_path!(), "a_quit_while_textures_come_and_go_ends_the_process_at_once", true)
            .env("COROQ_TEST_STRESS_SEED", seed.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let said = run.stderr.take().unwrap();
        let said = std::thread::spawn(move || std::io::read_to_string(said).unwrap_or_default());
        let began = Instant::now();
        while run.try_wait().unwrap().is_none() && began.elapsed() < LONGEST_RUN {
            std::thread::sleep(Duration::from_millis(20));
        }
        let in_time = run.try_wait().unwrap().is_some() || run.kill().is_err();
        let (code, said) = (run.wait().unwrap().code(), said.join().unwrap());
        assert!(in_time && code == Some(QUIT_CODE), "seed {seed}, after {:?}: exit {code:?}\n{said}", began.elapsed());
        println!("seed {seed}: ended after {:.1} s{}", began.elapsed().as_secs_f32(), if said.is_empty() { "" } else { ", said:" });
        print!("{said}");
    }
}
