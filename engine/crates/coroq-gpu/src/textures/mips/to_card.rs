// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Hosted, Mips, Slot, evacuation};
use crate::memory::card_budget::{EVACUATE_BYTES, evacuate_fits, six_gb};
use crate::memory::sparse::gives_way;
use crate::textures::events::Maker;
use crate::textures::heap::refused::{self, SIZES, size_class};
use crate::textures::heap;

const EVERY: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_millis(3);

fn on() -> bool {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let asked = six_gb::asked(std::env::var("COROQ_PC_TEXTURES_BACK").ok().as_deref());
            tracing::info!(
                "mip handles: a shown texture the card had no room for {} (COROQ_PC_TEXTURES_BACK: 1 on every card, 0 on \
                 none, unset on a card under 7 GB, or where COROQ_TEXTURES_FIRST is 1): once a second at most, the \
                 largest first, {} MB at most a pass ({} there), where its size has room in the heaps there are and no \
                 other was refused since the last pass; the kept ones of its size give way to it",
                match asked {
                    Some(true) => "comes back from the PC's memory",
                    Some(false) => "stays in the PC's memory until the title changes its levels",
                    None if gives_way::on() => "comes back from the PC's memory",
                    None => "comes back from the PC's memory on a card under 7 GB, and stays there on the others",
                },
                EVACUATE_BYTES >> 20,
                gives_way::AT_ONCE >> 20
            );
            asked
        })
        .unwrap_or_else(|| six_gb::on() || gives_way::on())
}

pub(crate) struct Pass {
    free: [u64; SIZES],
    calm: [bool; SIZES],
    short: [u64; SIZES],
    copied: u64,
    moves: usize,
    most: Option<u64>,
}

impl Pass {
    pub(crate) fn new(free: [u64; SIZES], calm: [bool; SIZES]) -> Self {
        Self { free, calm, short: [0; SIZES], copied: 0, moves: 0, most: None }
    }

    pub(crate) fn within(self, most: u64) -> Self {
        Self { most: Some(most), ..self }
    }

    fn fits(&self, bytes: u64) -> bool {
        evacuate_fits(self.copied, self.moves, bytes) && self.most.is_none_or(|most| self.copied + bytes <= most)
    }

    pub(crate) fn takes(&mut self, bytes: u64) -> bool {
        let class = size_class(bytes);
        if !self.calm[class] || self.most.is_some_and(|most| bytes > most) {
            return false;
        }
        if self.free[class] < bytes {
            self.short[class] += bytes;
            return false;
        }
        self.moves == 0 || self.fits(bytes)
    }

    pub(crate) fn placed(&mut self, bytes: u64) {
        let free = &mut self.free[size_class(bytes)];
        *free = free.saturating_sub(bytes);
        self.copied += bytes;
        self.moves += 1;
    }

    fn no_place(&mut self, bytes: u64) {
        let class = size_class(bytes);
        self.free[class] = self.free[class].min(bytes.saturating_sub(1));
        self.short[class] += bytes;
    }

    fn full(&self) -> bool {
        self.moves > 0 && !self.fits(1)
    }

    pub(crate) fn asks(&self) -> [u64; SIZES] {
        self.short.map(|short| short.min(EVACUATE_BYTES))
    }
}

struct Last {
    at: Instant,
    refused: [u64; SIZES],
    finished: u64,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);
static BACK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static WAITING: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn due() -> bool {
    on()
        && heap::tracked()
        && crate::memory::host_pools::streamed_in_pc() > 0
        && (!gives_way::on() || gives_way::may_copy())
        && LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|last| last.at.elapsed() >= EVERY)
}

fn begins() -> Option<(Pass, u64)> {
    if !due() {
        return None;
    }
    let now = Last { at: Instant::now(), refused: refused::ever().map(|[times, _]| times), finished: crate::host::finished() };
    let refused = now.refused;
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now)?;
    let free = refused::free_by_size()?;
    let pass = Pass::new(free, std::array::from_fn(|i| last.refused[i] == refused[i]));
    if !gives_way::on() {
        return Some((pass, last.finished));
    }
    gives_way::copies_begin().then(|| (pass.within(gives_way::AT_ONCE), last.finished))
}

pub(super) fn run(m: &mut Mips) {
    if let Some((pass, shown_by)) = begins() {
        bring_back(m, pass, shown_by);
    }
}

fn on_card(new: &Hosted) -> bool {
    heap::moving(|| new.texture(Maker::Thread).and_then(heap::piece_of)).is_some()
}

pub(super) struct Chosen {
    pass: Pass,
    held: Duration,
    moves: Vec<evacuation::Move>,
}

pub(super) fn choose(m: &mut Mips) -> Option<Chosen> {
    let (pass, shown_by) = begins()?;
    Some(chosen(m, pass, shown_by))
}

fn chosen(m: &Mips, pass: Pass, shown_by: u64) -> Chosen {
    let began = Instant::now();
    let moves = counted(waiting(&m.slots, shown_by))
        .into_iter()
        .filter_map(|(index, bytes)| evacuation::Move::of(&m.slots[index], index, bytes))
        .collect();
    Chosen { pass, held: began.elapsed(), moves }
}

impl Chosen {
    pub(super) fn place(mut self) -> Self {
        let (began, pass) = (Instant::now(), &mut self.pass);
        self.moves.retain_mut(|one| {
            let bytes = one.bytes();
            if pass.full() || (pass.moves > 0 && began.elapsed() >= LONGEST) || !pass.takes(bytes) {
                return false;
            }
            let placed = one.make(on_card);
            if placed {
                pass.placed(bytes);
            } else {
                pass.no_place(bytes);
            }
            placed
        });
        refused::ask(self.pass.asks());
        self
    }

    pub(super) fn show(self, m: &mut Mips) {
        let began = Instant::now();
        let (mut shown, mut copied) = (0, 0);
        for one in self.moves {
            let bytes = one.bytes();
            if one.show(&mut m.store, &mut m.slots) {
                shown += 1;
                copied += bytes;
            }
        }
        if shown > 0 {
            gives_way::copies_go();
        }
        brought(shown, copied, self.held + began.elapsed());
    }
}

pub(crate) fn shown_from_the_pc() -> u64 {
    WAITING[1].load(Relaxed).min(crate::memory::host_pools::streamed_in_pc())
}

fn counted(waiting: Vec<(usize, u64)>) -> Vec<(usize, u64)> {
    WAITING[0].store(waiting.len() as u64, Relaxed);
    WAITING[1].store(waiting.iter().map(|w| w.1).sum(), Relaxed);
    waiting
}

fn brought(moves: u64, bytes: u64, held: Duration) {
    BACK[0].fetch_add(moves, Relaxed);
    BACK[1].fetch_add(bytes, Relaxed);
    crate::diag::hitch::note_timed(crate::diag::hitch::Activity::MipEvacuations, held.as_micros() as u64, bytes);
}

fn bring_back(m: &mut Mips, mut pass: Pass, shown_by: u64) {
    let began = Instant::now();
    for (index, bytes) in counted(waiting(&m.slots, shown_by)) {
        if pass.full() || (pass.moves > 0 && began.elapsed() >= LONGEST) {
            break;
        }
        if !pass.takes(bytes) {
            continue;
        }
        if evacuation::replace(&mut m.store, &mut m.slots[index], index, on_card) {
            pass.placed(bytes);
        } else {
            pass.no_place(bytes);
        }
    }
    refused::ask(pass.asks());
    brought(pass.moves as u64, pass.copied, began.elapsed());
}

fn waiting(slots: &[Slot], shown_by: u64) -> Vec<(usize, u64)> {
    let mut found: HashMap<*const Hosted, (usize, u64, u32)> = HashMap::new();
    for (index, slot) in slots.iter().enumerate() {
        let Some((_, _, shown)) = slot.record.as_ref().and_then(|r| r.shown.as_ref()) else { continue };
        if !shown.in_pc() {
            continue;
        }
        let settled = evacuation::settled(slot).is_some_and(|h| h.sent_number() <= shown_by);
        let bytes = shown.bytes().filter(|_| settled).unwrap_or(0);
        let seen = found.entry(Arc::as_ptr(shown)).or_insert((index, bytes, 0));
        seen.2 += 1;
    }
    let mut waiting: Vec<(usize, u64)> =
        found.into_values().filter(|&(_, bytes, users)| bytes > 0 && users == 1).map(|(index, bytes, _)| (index, bytes)).collect();
    waiting.sort_unstable_by_key(|&(index, bytes)| (std::cmp::Reverse(bytes), index));
    waiting
}

pub(super) fn report() {
    static SAID: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let [back, bytes] = BACK.each_ref().map(|n| n.load(Relaxed));
    let [left, left_bytes] = WAITING.each_ref().map(|n| n.load(Relaxed));
    if back + left == 0 {
        return;
    }
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.as_ref().is_some_and(|&(at, last)| last == back + left || at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some((Instant::now(), back + left));
    }
    tracing::info!(
        "streamed textures brought back to the card from the PC's memory since the start (COROQ_PC_TEXTURES_BACK): {back} \
         ({} MB); shown from there at the last pass {left} ({} MB), {} MB in it now",
        bytes >> 20,
        left_bytes >> 20,
        crate::memory::host_pools::streamed_in_pc() >> 20
    );
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{Kind, Mips, OPS, Op, Range, Record};
    use super::*;
    use std::collections::{BTreeMap, VecDeque};

    const KB: u64 = 1 << 10;
    const MB: u64 = 1 << 20;
    const APART: &str = "COROQ_TEST_BROUGHT_WITHOUT_THE_LOCK";

    #[test]
    fn the_switch_decides_for_every_card_and_its_absence_for_the_small_ones() {
        assert_eq!(
            [None, Some(""), Some(" 1 "), Some("0"), Some(" 0")].map(six_gb::asked),
            [None, None, Some(true), Some(false), Some(false)]
        );
    }

    #[test]
    fn a_texture_comes_back_only_where_its_size_has_room_and_is_left_alone() {
        let mut pass = Pass::new([MB, 3 * MB, 40 * MB, 0], [true, true, false, true]);
        assert!(!pass.takes(2 * MB), "others of its size are refused");
        assert!(!pass.takes(6 * MB) && !pass.takes(5 * MB), "no room");
        assert!(pass.takes(MB));
        pass.placed(MB);
        assert!(pass.takes(MB));
        pass.no_place(MB);
        assert!(!pass.takes(MB) && pass.takes(700 * KB), "a smaller one may still fit");
        pass.placed(700 * KB);
        assert!(pass.takes(64 * KB));
        assert_eq!(pass.asks(), [0, 2 * MB, 0, 11 * MB]);
        assert_eq!((pass.moves, pass.copied), (2, MB + 700 * KB));
    }

    #[test]
    fn where_textures_go_first_no_pass_copies_more_than_its_most_not_even_a_large_texture_alone() {
        let mut pass = Pass::new([u64::MAX; SIZES], [true; SIZES]).within(8 * MB);
        assert!(!pass.takes(8 * MB + 1) && !pass.takes(22 * MB));
        assert!(pass.takes(5 * MB));
        pass.placed(5 * MB);
        assert!(!pass.full() && !pass.takes(4 * MB) && pass.takes(3 * MB));
        pass.placed(3 * MB);
        assert!(pass.full() && !pass.takes(64 * KB));
    }

    #[test]
    fn a_pass_stays_within_its_bounds_but_a_large_texture_goes_alone() {
        let mut pass = Pass::new([u64::MAX; SIZES], [true; SIZES]);
        assert!(!pass.full() && pass.takes(22 * MB));
        pass.placed(22 * MB);
        assert!(pass.full() && !pass.takes(64 * KB));
        let mut pass = Pass::new([u64::MAX; SIZES], [true; SIZES]);
        let mut moved = 0;
        while pass.takes(64 * KB) {
            pass.placed(64 * KB);
            moved += 1;
        }
        assert!(moved == 32 && pass.full());
        let mut pass = Pass::new([0; SIZES], [true; SIZES]);
        assert!((0..90).all(|_| !pass.takes(MB)));
        assert_eq!(pass.asks(), [0, EVACUATE_BYTES, 0, 0]);
    }

    pub(in super::super) fn shown(width: u32) -> Slot {
        let key = [3, 0, 0, 0, width, 0, width, 0x10001, 28, 1, 0, 1, 0, 0];
        let shape = crate::textures::events::handle_shape(&key, 0).expect("a shape");
        let hosted = Hosted::for_handle(&shape).expect("a texture");
        Slot {
            generation: 1,
            record: Some(Record {
                range: Range {
                    kind: Kind::Whole,
                    texinfo: 0,
                    class: 0,
                    desc: key,
                    first: 0,
                    size: 0,
                    cpu_read: false,
                    shifted: false,
                    content: None,
                },
                key,
                shown: Some((0, shape, hosted)),
                shown_name: None,
                shown_whole: true,
                target: 0,
                changes: VecDeque::new(),
                next_change: 0,
                cpu_slices: BTreeMap::new(),
                cpu_image: None,
                loaded: None,
            }),
        }
    }

    pub(in super::super) fn texture_of(slot: &Slot) -> &Arc<Hosted> {
        &slot.record.as_ref().unwrap().shown.as_ref().unwrap().2
    }

    #[test]
    fn a_shown_texture_leaves_the_pc_once_the_card_s_heaps_have_room() {
        if std::env::var("COROQ_PC_TEXTURES_BACK").as_deref() != Ok("1") {
            for apart in ["0", "1"] {
                let child = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", std::thread::current().name().unwrap()])
                    .env("COROQ_PC_TEXTURES_BACK", "1")
                    .env("COROQ_D3D12_WARP", "1")
                    .env(APART, apart)
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&child.stdout);
                assert!(
                    child.status.success() && said.contains("1 passed;"),
                    "{apart}: {said}{}",
                    String::from_utf8_lossy(&child.stderr)
                );
            }
            return;
        }
        let apart = std::env::var(APART).as_deref() == Ok("1");
        let bring_back = |m: &mut Mips, pass: Pass, shown_by: u64| {
            if apart { chosen(m, pass, shown_by).place().show(m) } else { bring_back(m, pass, shown_by) }
        };
        assert!(on());
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let mut m = Mips { slots: vec![shown(64), shown(64), shown(64)], ..Default::default() };
        for slot in &m.slots {
            heap::in_pc_for_test(|| texture_of(slot).texture(Maker::Thread).expect("a texture in the PC's memory"));
        }
        texture_of(&m.slots[0]).set_sent(4);
        texture_of(&m.slots[2]).set_sent(9);
        let in_pc = |m: &Mips| {
            assert!(m.slots.iter().all(|s| texture_of(s).in_pc() == heap::is_in_pc(texture_of(s).made().unwrap())));
            m.slots.iter().map(|s| texture_of(s).in_pc()).collect::<Vec<_>>()
        };
        assert_eq!(waiting(&m.slots, 8), [(0, texture_of(&m.slots[0]).bytes().unwrap())], "neither one not sent nor one just shown");
        assert_eq!(crate::memory::host_pools::streamed_in_pc() > 0, in_pc(&m) == [true; 3]);

        bring_back(&mut m, Pass::new([64 * MB; SIZES], [true; SIZES]), 8);
        assert_eq!(in_pc(&m), [true; 3], "no heap on the card yet");
        assert!(refused::waiting(), "room is asked for it");

        let _room = {
            let slot = shown(64);
            let texture = texture_of(&slot).texture(Maker::Thread).expect("a texture on the card").clone();
            assert!(heap::piece_of(&texture).is_some());
            slot
        };
        OPS.lock().unwrap().ops.clear();
        bring_back(&mut m, Pass::new([64 * MB; SIZES], [true; SIZES]), 8);
        assert_eq!(in_pc(&m), [false, true, true]);
        assert!(heap::piece_of(texture_of(&m.slots[0]).made().unwrap()).is_some());
        let ops = std::mem::take(&mut OPS.lock().unwrap().ops);
        let [Op::Copy { from, into, subresources }, Op::Shows { hosted, .. }] = &ops[..] else { panic!("a copy, then the new one shown") };
        assert!(heap::is_in_pc(from.made().unwrap()) && Arc::ptr_eq(into, hosted) && Arc::ptr_eq(into, texture_of(&m.slots[0])));
        assert_eq!(subresources[..], [(0, 0)]);
        assert_eq!(BACK.each_ref().map(|n| n.load(Relaxed))[0], 1);

        bring_back(&mut m, Pass::new([64 * MB; SIZES], [true; SIZES]), 9);
        assert_eq!(in_pc(&m), [false, true, false], "the other one a second later, the one never sent not at all");
        bring_back(&mut m, Pass::new([64 * MB; SIZES], [true; SIZES]), 9);
        assert_eq!(BACK.each_ref().map(|n| n.load(Relaxed))[0], 2, "what is on the card is left there");
    }
}
