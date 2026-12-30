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

mod same_order;
mod written_slots;

const CONTENTS: usize = 6_000;
const PLACES: usize = 700;
const MOST_A_JOB: usize = 256;
const STORAGE: usize = 3;
const FEW_COPIES: usize = 4;

const APART: &str = "COROQ_MIP_RELEASE_APART";
const LEAN: &str = "COROQ_MIP_SCAN_LEAN";
const TURNS: &str = "COROQ_TURNS";
const CHECKED: &str = "COROQ_D3D12_DEBUG";
const UNLOCKED: &str = "COROQ_EVACUATION_UNLOCKED";
const LISTS: &str = "COROQ_LEVEL_LISTS";
const SLOTS: &str = "COROQ_SLOTS_APART";
const AHEAD: &str = "COROQ_WRITTEN_SLOTS_AHEAD";
const SHARED: &str = "COROQ_SLOTS_SHARED";
const A_SMALL_STORE_MOVED_OFTEN: [(&str, &str); 7] = [
    (SLOTS, "0"),
    (AHEAD, "0"),
    (SHARED, "0"),
    ("COROQ_MIP_KEPT_HIGH", "0"),
    ("COROQ_CARD_EVACUATE", "1"),
    ("COROQ_EVACUATION_EVERY_MS", "50"),
    ("COROQ_EVACUATION_APART", "1"),
];
const SET_UPS: [(&str, &[(&str, &str)]); 16] = [
    ("by default", &[]),
    ("under Direct3D's debug layer", &[(CHECKED, "1")]),
    ("moved without the lock", &[(UNLOCKED, "1")]),
    ("moved without the lock, under Direct3D's debug layer", &[(UNLOCKED, "1"), (CHECKED, "1")]),
    ("in turns", &[(TURNS, "COROQ_MIP_RELEASE_APART:40f,COROQ_MIP_SCAN_LEAN:28f")]),
    ("copied by several threads", &[(LISTS, "1")]),
    ("copied by several threads, under Direct3D's debug layer", &[(LISTS, "1"), (CHECKED, "1")]),
    ("shown by a thread of their own", &[(SLOTS, "1")]),
    ("shown by a thread of their own, in turns", &[(SLOTS, "1"), (TURNS, "COROQ_SLOTS_APART:40f")]),
    ("their slots made ahead", &[(AHEAD, "1")]),
    ("their slots made ahead, under Direct3D's debug layer", &[(AHEAD, "1"), (CHECKED, "1")]),
    ("their slots made ahead, copied by several threads and shown by a thread of their own, in turns", &[
        (AHEAD, "1"),
        (LISTS, "1"),
        (SLOTS, "1"),
        (TURNS, "COROQ_WRITTEN_SLOTS_AHEAD:20f,COROQ_LEVEL_LISTS:40f,COROQ_SLOTS_APART:80f"),
    ]),
    ("their slots made by several threads", &[(SHARED, "4")]),
    ("their slots made by several threads, under Direct3D's debug layer", &[(SHARED, "4"), (CHECKED, "1")]),
    ("their slots made by several threads, and all the above, in turns", &[
        (SHARED, "4"),
        (AHEAD, "1"),
        (LISTS, "1"),
        (SLOTS, "1"),
        (TURNS, "COROQ_SLOTS_SHARED:10f,COROQ_WRITTEN_SLOTS_AHEAD:20f,COROQ_LEVEL_LISTS:40f,COROQ_SLOTS_APART:80f"),
    ]),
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

fn shows_its_texture(slot: u64, handle: u64) -> bool {
    use windows::core::Interface;
    let hosted = with_mips_read(|m| Some(record_ref(m, handle).ok()?.shown.as_ref()?.2.clone()));
    let made = hosted.and_then(|hosted| hosted.made().map(|made| made.as_raw() as usize));
    made.is_some_and(|made| title::shows_for_test(slot, made))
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

fn heap_of_the_title(places: usize) -> &'static title::Heap {
    let mut heap: *const () = std::ptr::null();
    let words = [0u32, places as u32, 1, 0, 0, 0, 0, 0];
    let iid = &crate::textures::resource::PAGEABLE_IIDS[0];
    assert_eq!(title::create_heap(std::ptr::null(), words.as_ptr().cast(), iid, (&raw mut heap).cast()), 0);
    title::heap(heap.cast())
}

fn heap_of_views(places: usize) -> u64 {
    let heap = heap_of_the_title(places);
    assert!(heap.host().is_some(), "no heap of views on the card's side");
    heap.end() - 32 * places as u64
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(otherwise)
}

fn all_at_once(seconds: u64, seed: u64) {
    Said::aloud();
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    crate::host::LEAST_FOR_TEST.store(FEW_COPIES, Relaxed);
    title::written_ahead::WORTH_FOR_TEST.store(FEW_COPIES, Relaxed);
    let first_slot = heap_of_views(PLACES);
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
            until("the card's view of it", || shows_its_texture(slot, handle));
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
    let takes_turns = std::env::var(TURNS).is_ok_and(|turns| turns.contains(APART));
    let released_apart = std::env::var(APART).is_err();
    until("as many let go by the thread of their own as the switch asks", || {
        let apart = let_go_by_its_thread();
        match (released_apart, takes_turns) {
            (true, false) => apart == counts.given_back,
            (true, true) => apart != 0 && apart < counts.given_back,
            (false, _) => apart == 0,
        }
    });
    let apart = let_go_by_its_thread();
    let moved = super::evacuation::MOVED.load(Relaxed);
    println!(
        "{sent} submissions; {} textures handed out, {} of them read, {} given back ({apart} let go by the thread of \
         their own), {} looked at; {} times all of them at once; {} heaps trimmed, {} of the oldest kept dropped, \
         {most} kept at most; {moved} moved to another heap; evacuated {:?}",
        counts.handed_out,
        counts.read,
        counts.given_back,
        counts.looked_at,
        counts.all_at_once,
        gone[0],
        gone[1],
        EVACUATED.each_ref().map(|n| n.load(Relaxed)),
    );
    assert!(std::env::var(UNLOCKED).is_err() || moved != 0, "no texture moved without the lock");
    let lists = crate::host::LISTS_FOR_TEST.load(Relaxed);
    assert_eq!(std::env::var(LISTS).is_ok(), lists != 0, "{lists} lists of copies by several threads");
    let shown = crate::host::SHOWN_APART_FOR_TEST.load(Relaxed);
    let apart = std::env::var(SLOTS).is_ok_and(|asked| asked == "1");
    assert_eq!(apart, shown != 0, "{shown} slots shown by a thread of their own");
    let ahead = title::written_ahead::SEEN_FOR_TEST.load(Relaxed);
    let asked = std::env::var(AHEAD).is_ok_and(|asked| asked == "1");
    assert_eq!(asked, ahead != 0, "{ahead} written slots seen ahead of a submission");
    let helped = title::passes::HELPED_FOR_TEST.load(Relaxed);
    println!("{helped} written slots made by threads that help the one that submits");
    assert_eq!(std::env::var(SHARED).is_ok_and(|shared| shared != "0"), helped != 0, "{helped} written slots made by several threads");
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
        for name in [APART, LEAN, TURNS, CHECKED, UNLOCKED, LISTS, SLOTS, AHEAD, SHARED] {
            unsafe { std::env::remove_var(name) };
        }
        for (name, value) in A_SMALL_STORE_MOVED_OFTEN.iter().chain(set_up) {
            unsafe { std::env::set_var(name, value) };
        }
        in_a_process_of_its_own(module_path!(), "textures_come_and_go_on_every_thread_at_once", true);
    }
}

const CHANGED: usize = 1_300;
const SHOWN_APART: usize = 24;
const OUT_OF_THE_CACHES: usize = 192 << 20;
const TWO_IMAGES_OF_SUBMISSIONS: u64 = 6;

fn slot_at(first_slot: u64, place: usize) -> u64 {
    first_slot + 32 * (SHOWN_APART * place) as u64
}

fn others_shown(first_slot: u64) {
    let others = (0..CHANGED * SHOWN_APART).filter(|slot| slot % SHOWN_APART != 0);
    let mixed: Vec<usize> = others.collect();
    let count = mixed.len();
    crate::textures::events::a_crowd_for_test((0..count).map(|i| {
        let slot = mixed[i * 7_919 % count];
        let generation = (slot * 40_503 % (1 << GENERATION_BITS)) as u64;
        (HANDLE | generation << INDEX_BITS | (1 << (INDEX_BITS - 1)) | slot as u64, first_slot + 32 * slot as u64)
    }));
}

struct Away(Vec<u64>);

impl Away {
    fn new() -> Self {
        Self(vec![1; OUT_OF_THE_CACHES / 8])
    }

    fn caches_emptied(&mut self) {
        self.0.iter_mut().step_by(8).for_each(|word| *word = word.wrapping_add(1));
    }
}

fn title_changes(places: &mut [(u64, usize)], first_slot: u64, content_of: impl Fn(usize) -> usize) -> usize {
    let mut reads = 0;
    let mut coming = Vec::with_capacity(places.len());
    for place in 0..places.len() {
        let content = content_of(place);
        let range = range_of(content);
        let handle = hand_out(&range);
        if wants_reads(handle) {
            let at = read_into(handle, 0, range.size).expect("memory for the read") as usize;
            issued(handle);
            unsafe { std::slice::from_raw_parts_mut(at as *mut u32, range.size as usize / 4) }.fill(word_of(content));
            landed(destination(at, range.size as usize), Ok(()), None);
            reads += 1;
        } else {
            issued(handle);
        }
        coming.push((handle, content));
    }
    for (place, (handle, content)) in coming.into_iter().enumerate() {
        let desc = desc_of(content);
        let (old, _) = std::mem::replace(&mut places[place], (handle, content));
        unsafe { view(&desc, &view_of_all(&desc, handle), slot_at(first_slot, place)) };
        if old != 0 {
            given_back(old);
        }
    }
    reads
}

fn images_after(what: &str, reads: usize, away: &mut Away) {
    use crate::diag::hitch::{Activity, counted};
    const PARTS: [(&str, Activity); 4] = [
        ("new levels", Activity::NewLevels),
        ("written slots", Activity::WrittenSlots),
        ("held slots", Activity::HeldSlots),
        ("ended slots", Activity::EndedSlots),
    ];
    let host = crate::host::host().unwrap();
    println!("{what}, {reads} of them read:");
    for image in 0..8 {
        crate::submission::frame::pass_for_test(1);
        for submission in 0..3 {
            away.caches_emptied();
            let before = PARTS.map(|(_, part)| counted(part));
            let began = Instant::now();
            host.execute(&[]);
            let took = began.elapsed().as_secs_f64() * 1e3;
            let parts: Vec<String> = PARTS
                .iter()
                .zip(before)
                .filter_map(|(&(name, part), before)| {
                    let after = counted(part);
                    let [events, micros, amount] = std::array::from_fn(|i| after[i] - before[i]);
                    (events != 0).then(|| {
                        format!("{name} {amount} in {:.2} ms ({:.1} us each)", micros as f64 / 1e3, micros as f64 / amount.max(1) as f64)
                    })
                })
                .collect();
            if took >= 0.3 || !parts.is_empty() {
                println!("  image {image}, submission {submission}: {took:.2} ms; {}", parts.join(", "));
            }
            std::thread::sleep(Duration::from_millis(6));
        }
    }
}

#[test]
#[ignore = "a measure of what the submitting thread does for a burst of changed textures, on the software card, run alone \
            with --ignored --nocapture"]
fn what_a_burst_of_changed_textures_takes() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_a_burst_of_changed_textures_takes", true);
    }
    Said::aloud();
    crate::host::install_warp_or_say_why();
    crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    crate::diag::capture::show_the_scene();
    let first_slot = heap_of_views(CHANGED * SHOWN_APART);
    others_shown(first_slot);
    let mut away = Away::new();
    crate::host::SAID_LATE_FOR_TEST.store(TWO_IMAGES_OF_SUBMISSIONS, Relaxed);
    let mut places = vec![(0, 0); CHANGED];
    let same_kind = |place: usize, turn: usize| place % 64 + 64 * (place / 64 + turn * CHANGED.div_ceil(64));
    for (what, turn) in [("shown for the first time", 0), ("changed", 1), ("changed again", 2), ("changed back", 1), ("and back again", 2)] {
        let reads = title_changes(&mut places, first_slot, |place| same_kind(place, turn));
        images_after(what, reads, &mut away);
        for (place, &(handle, _)) in places.iter().enumerate() {
            let slot = slot_at(first_slot, place);
            assert_eq!(crate::textures::events::slots_showing(handle), [slot], "{what}: place {place}");
            assert!(shows_its_texture(slot, handle), "{what}: place {place} shows another texture");
        }
    }
    let wrong: Vec<_> = PREMISE_NAMES.iter().zip(&WRONG).filter(|(_, n)| n.load(Relaxed) != 0).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore = "one texture at a time on the software card, run alone with --ignored --nocapture"]
fn a_texture_is_first_shown_by_the_submission_that_brings_it_and_its_new_levels_soon_after() {
    if !is_the_child() {
        unsafe { std::env::set_var(SLOTS, "1") };
        let name = "a_texture_is_first_shown_by_the_submission_that_brings_it_and_its_new_levels_soon_after";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    Said::aloud();
    crate::host::install_warp_or_say_why();
    let host = crate::host::host().expect("a device");
    crate::overlay::bench::a_flight_for_test();
    let first_slot = heap_of_views(PLACES);
    for place in 0..10 {
        let slot = first_slot + 32 * place;
        let mut shown = [(0, 0); 1];
        for change in 0..4 {
            until("the card at rest", crate::host::idle);
            crate::submission::frame::pass_for_test(1);
            title_changes(&mut shown, slot, |_| 64 * (4 * place as usize + change));
            let handle = shown[0].0;
            title::asked_by_a_draw_for_test(slot);
            assert!(!shows_its_texture(slot, handle), "place {place}, change {change}: shown before its copy is sent");
            host.execute(&[]);
            if change == 0 {
                assert!(shows_its_texture(slot, handle), "place {place}: not shown by the submission that brings it");
            }
            until("the new levels shown", || shows_its_texture(slot, handle));
        }
    }
    let apart = crate::host::SHOWN_APART_FOR_TEST.load(Relaxed);
    assert!(apart >= 30, "{apart} shown by the thread of their own");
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
