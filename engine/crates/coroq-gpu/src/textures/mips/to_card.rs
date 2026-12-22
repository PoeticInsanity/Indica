// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Hosted, Mips, Slot, evacuation};
use crate::memory::card_budget::{EVACUATE_BYTES, evacuate_fits, six_gb};
use crate::textures::events::Maker;
use crate::textures::heap::refused::{self, SIZES, size_class};
use crate::textures::heap;

const EVERY: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_millis(3);

fn on() -> bool {
    static ASKED: OnceLock<Option<bool>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let asked = asked(std::env::var("COROQ_PC_TEXTURES_BACK").ok().as_deref());
            tracing::info!(
                "mip handles: a shown texture the card had no room for {} (COROQ_PC_TEXTURES_BACK: 1 on every card, 0 on \
                 none, unset on a card under 7 GB): once a second at most, the largest first, {} MB at most a pass, where \
                 its size has room in the heaps there are and no other was refused since the last pass; the kept ones of \
                 its size give way to it",
                match asked {
                    Some(true) => "comes back from the PC's memory",
                    Some(false) => "stays in the PC's memory until the title changes its levels",
                    None => "comes back from the PC's memory on a card under 7 GB, and stays there on the others",
                },
                EVACUATE_BYTES >> 20
            );
            asked
        })
        .unwrap_or_else(six_gb::on)
}

fn asked(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        None | Some("") => None,
        Some(value) => Some(value != "0"),
    }
}

pub(crate) struct Pass {
    free: [u64; SIZES],
    calm: [bool; SIZES],
    short: [u64; SIZES],
    copied: u64,
    moves: usize,
}

impl Pass {
    pub(crate) fn new(free: [u64; SIZES], calm: [bool; SIZES]) -> Self {
        Self { free, calm, short: [0; SIZES], copied: 0, moves: 0 }
    }

    pub(crate) fn takes(&mut self, bytes: u64) -> bool {
        let class = size_class(bytes);
        if !self.calm[class] {
            return false;
        }
        if self.free[class] < bytes {
            self.short[class] += bytes;
            return false;
        }
        self.moves == 0 || evacuate_fits(self.copied, self.moves, bytes)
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
        self.moves > 0 && !evacuate_fits(self.copied, self.moves, 1)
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
        && LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|last| last.at.elapsed() >= EVERY)
}

pub(super) fn run(m: &mut Mips) {
    if !due() {
        return;
    }
    let now = Last { at: Instant::now(), refused: refused::ever().map(|[times, _]| times), finished: crate::host::finished() };
    let refused = now.refused;
    let Some(last) = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now) else { return };
    let Some(free) = refused::free_by_size() else { return };
    bring_back(m, Pass::new(free, std::array::from_fn(|i| last.refused[i] == refused[i])), last.finished);
}

fn bring_back(m: &mut Mips, mut pass: Pass, shown_by: u64) {
    let began = Instant::now();
    let waiting = waiting(&m.slots, shown_by);
    WAITING[0].store(waiting.len() as u64, Relaxed);
    WAITING[1].store(waiting.iter().map(|w| w.1).sum(), Relaxed);
    for (index, bytes) in waiting {
        if pass.full() || (pass.moves > 0 && began.elapsed() >= LONGEST) {
            break;
        }
        if !pass.takes(bytes) {
            continue;
        }
        let on_card = |new: &Hosted| heap::moving(|| new.texture(Maker::Thread).and_then(heap::piece_of)).is_some();
        if evacuation::replace(&mut m.store, &mut m.slots[index], index, on_card) {
            pass.placed(bytes);
        } else {
            pass.no_place(bytes);
        }
    }
    refused::ask(pass.asks());
    BACK[0].fetch_add(pass.moves as u64, Relaxed);
    BACK[1].fetch_add(pass.copied, Relaxed);
    crate::diag::hitch::note_timed(
        crate::diag::hitch::Activity::MipEvacuations,
        began.elapsed().as_micros() as u64,
        pass.copied,
    );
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
mod tests {
    use super::super::{Kind, Mips, OPS, Op, Range, Record};
    use super::*;
    use std::collections::{BTreeMap, VecDeque};

    const KB: u64 = 1 << 10;
    const MB: u64 = 1 << 20;

    #[test]
    fn the_switch_decides_for_every_card_and_its_absence_for_the_small_ones() {
        assert_eq!([None, Some(""), Some(" 1 "), Some("0"), Some(" 0")].map(asked), [None, None, Some(true), Some(false), Some(false)]);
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

    fn shown(width: u32) -> Slot {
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

    fn texture_of(slot: &Slot) -> &Arc<Hosted> {
        &slot.record.as_ref().unwrap().shown.as_ref().unwrap().2
    }

    #[test]
    fn a_shown_texture_leaves_the_pc_once_the_card_s_heaps_have_room() {
        if std::env::var("COROQ_PC_TEXTURES_BACK").as_deref() != Ok("1") {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env("COROQ_PC_TEXTURES_BACK", "1")
                .env("COROQ_D3D12_WARP", "1")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&child.stdout);
            assert!(child.status.success() && said.contains("1 passed;"), "{said}{}", String::from_utf8_lossy(&child.stderr));
            return;
        }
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
