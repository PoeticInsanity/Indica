// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::recording::Recording;
use crate::diag::turns::Turns;
use crate::host::pass_order::programs::{is_proved, number};
use crate::submission::barriers::stages::{DISPATCHED, INDIRECT};
use crate::submission::draw::reach::Touch;

pub(crate) const SWITCH: &str = "COROQ_CARD_CONSTANTS_KEPT";
pub(crate) const LAUNCHES: u8 = 4;
const MOST: usize = 4;
const PARTICLES: [u64; 4] = [0x2cfa_4a6a_d9ef_005a, 0x585e_cfc8_622d_ffca, 0xa53a_7977_fe76_2268, 0xf1ef_f11f_3156_6a6e];

pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "constants the card wrote, copied for the launch that reads them: {} ({SWITCH}: off by default, 1 on)",
            if on {
                "the launches after it read the same copy for as long as each is known to write elsewhere"
            } else {
                "copied again for each launch after one that writes"
            }
        );
        on
    })
}

pub(crate) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

pub(crate) fn follows(program: &str) -> bool {
    is_proved(program) || number(program).is_some_and(|program| PARTICLES.contains(&program))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Read {
    pub(crate) buffer: usize,
    pub(crate) offset: u64,
    pub(crate) address: u64,
    pub(crate) bytes: u64,
    pub(crate) reach: u64,
    pub(crate) refresh: u64,
}

impl Read {
    fn is_written_by(&self, launch: &[Touch]) -> bool {
        let bytes = Touch::bytes(self.address, self.bytes, false);
        launch.iter().any(|touch| bytes.meets(touch))
    }
}

#[derive(Debug)]
pub(crate) struct Copy {
    read: Read,
    to: (ID3D12Resource, u64),
    unread_for: u8,
}

#[derive(Default)]
pub(crate) struct Kept {
    open: AtomicBool,
    told: AtomicBool,
    copies: Mutex<Vec<Copy>>,
}

impl Kept {
    #[inline]
    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Relaxed)
    }

    fn copies(&self) -> MutexGuard<'_, Vec<Copy>> {
        self.copies.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn found(&self, read: &Read) -> Option<(ID3D12Resource, u64)> {
        count(&ASKED);
        if !self.is_open() {
            return None;
        }
        let mut copies = self.copies();
        let copy = copies.iter_mut().find(|copy| copy.read == *read)?;
        copy.unread_for = 0;
        count(&READ_AGAIN);
        Some(copy.to.clone())
    }

    pub(crate) fn set_aside(&self) -> Vec<Copy> {
        if self.open.swap(false, Relaxed) { std::mem::take(&mut *self.copies()) } else { Vec::new() }
    }

    fn holds(&self, copies: Vec<Copy>) {
        self.told.store(false, Relaxed);
        self.open.store(!copies.is_empty(), Relaxed);
        *self.copies() = copies;
    }

    pub(crate) fn launch(&self, touches: Option<&[Touch]>) {
        let Some(touches) = touches else { return self.lost(&UNKNOWN) };
        let mut copies = self.copies();
        copies.retain_mut(|copy| {
            copy.unread_for += 1;
            let over = copy.read.is_written_by(touches);
            if over {
                count(&WRITTEN);
            }
            !over && copy.unread_for <= LAUNCHES
        });
        self.open.store(!copies.is_empty(), Relaxed);
        self.told.store(true, Relaxed);
    }

    #[inline]
    pub(super) fn work(&self, leaves: u32) {
        if self.is_open() {
            let told = self.told.swap(false, Relaxed);
            let launched = leaves & DISPATCHED != 0 && leaves & !(DISPATCHED | INDIRECT) == 0;
            if leaves != 0 && !(told && launched) {
                self.lost(&OTHER_WORK);
            }
        }
    }

    fn lost(&self, why: &AtomicU64) {
        why.fetch_add(self.copies().len() as u64, Relaxed);
        self.forget();
    }

    pub(super) fn forget(&self) {
        if self.is_open() {
            self.open.store(false, Relaxed);
            self.copies().clear();
        }
    }
}

impl<T> Recording<T> {
    pub(crate) fn keeps_constants(&self, mut kept: Vec<Copy>, read: Read, to: (ID3D12Resource, u64)) {
        if self.left_out.leaves_nothing() {
            if kept.len() >= MOST {
                kept.remove(0);
            }
            kept.push(Copy { read, to, unread_for: 0 });
        }
        self.notes().kept.holds(kept);
    }
}

static ASKED: AtomicU64 = AtomicU64::new(0);
static READ_AGAIN: AtomicU64 = AtomicU64::new(0);
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static UNKNOWN: AtomicU64 = AtomicU64::new(0);
static OTHER_WORK: AtomicU64 = AtomicU64::new(0);

fn count(what: &AtomicU64) {
    what.fetch_add(1, Relaxed);
}

fn counted() -> [u64; 5] {
    [&ASKED, &READ_AGAIN, &WRITTEN, &UNKNOWN, &OTHER_WORK].map(|n| n.swap(0, Relaxed))
}

pub(crate) fn second(frames: f64) {
    const LINE_EVERY: u64 = 5;
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let all = counted();
    if all[0] > 0 && frames > 0 {
        let [asked, again, written, unknown, other] = all.map(|n| n as f64 / frames as f64);
        tracing::info!(
            target: "coroq_gpu::host",
            "constants the card wrote, an image, over {frames} images: {asked:.1} asked for by launches while copies are \
             kept, {again:.1} read from a copy already made; copies let go: {written:.1} a launch writes over, {unknown:.1} \
             before a launch whose writes are not known, {other:.1} before other work ({SWITCH})"
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::notes::Notes;
    use super::*;
    use crate::submission::barriers::stages::{COPIED, DRAWN, EVERY};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};
    use crate::submission::indirect::together;

    pub(crate) fn counted_for_test() -> [u64; 5] {
        counted()
    }

    fn read(nth: u64) -> Read {
        Read { buffer: 7, offset: 256 * nth, address: 0x1_0000 + 256 * nth, bytes: 4, reach: 16, refresh: 3 }
    }

    fn copies(reads: &[Read]) -> Vec<Copy> {
        let to = crate::host::host().expect("the host").upload_buffer(crate::memory::host_pools::Pool::Bind, 256);
        let to = to.expect("a buffer").0;
        reads.iter().map(|&read| Copy { read, to: (to.clone(), read.offset), unread_for: 0 }).collect()
    }

    struct Launches {
        kept: Kept,
    }

    impl Launches {
        fn holding(reads: &[Read]) -> Launches {
            let kept = Kept::default();
            kept.holds(copies(reads));
            Launches { kept }
        }

        fn has(&self, nth: u64) -> bool {
            self.kept.found(&read(nth)).is_some_and(|(_, at)| at == 256 * nth)
        }
    }

    #[test]
    fn a_copy_lasts_until_a_launch_may_write_its_bytes_or_something_else_is_recorded() {
        const NAME: &str = "a_copy_lasts_until_a_launch_may_write_its_bytes_or_something_else_is_recorded";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let all = [read(0), read(1)];
        let at = read(0).address;
        let written = |from: u64, to: u64| Touch { from, to, writes: true };

        let two = Launches::holding(&all);
        two.kept.launch(Some(&[written(at - 64, at), written(at + 4, at + 256), Touch::bytes(at, 256, false)]));
        two.kept.work(DISPATCHED);
        assert!(two.has(0) && two.has(1), "written on both sides, and read");
        two.kept.work(0);
        assert!(two.has(0) && two.has(1), "behind a wait");
        two.kept.launch(Some(&[written(at + 3, at + 4)]));
        two.kept.work(DISPATCHED | INDIRECT);
        assert!(!two.has(0) && two.has(1), "the last byte of one");
        two.kept.launch(None);
        assert!(!two.has(1) && !two.kept.is_open(), "a launch nothing is known of");

        for leaves in [COPIED, DRAWN, EVERY, DISPATCHED | COPIED, INDIRECT] {
            let two = Launches::holding(&all);
            two.kept.launch(Some(&[]));
            two.kept.work(leaves);
            assert!(!two.has(0) && !two.has(1), "work {leaves:#x}");
        }

        let untold = Launches::holding(&all);
        untold.kept.launch(Some(&[]));
        untold.kept.work(DISPATCHED);
        assert!(untold.has(0));
        untold.kept.work(DISPATCHED);
        assert!(!untold.has(0), "a second launch, which nobody told of");

        let waited = Launches::holding(&all);
        waited.kept.launch(Some(&[]));
        waited.kept.work(0);
        waited.kept.work(DISPATCHED);
        assert!(!waited.has(0), "a launch told of before a wait");
    }

    #[test]
    fn a_copy_stays_only_across_programs_whose_code_was_read() {
        let hashes = |programs: &[u64]| programs.iter().map(|program| format!("{program:016x}")).collect::<Vec<_>>();
        assert!(hashes(&PARTICLES).iter().all(|program| follows(program)));
        assert!(["1e2975e51218868a", "5ed77e9e8f084dea", "8317f8682f5b541c"].into_iter().all(follows));
        let next = hashes(&PARTICLES.map(|program| program + 1));
        let edited = hashes(&PARTICLES).into_iter().map(|program| program + ".edited");
        assert!(!next.into_iter().chain(edited).any(|program| follows(&program)) && !follows(""));
    }

    #[test]
    fn a_copy_is_the_one_of_the_same_bytes_only() {
        const NAME: &str = "a_copy_is_the_one_of_the_same_bytes_only";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let one = Launches::holding(&[read(1)]);
        let others = [
            Read { buffer: 8, ..read(1) },
            Read { offset: 0, ..read(1) },
            Read { address: 0x1_0000, ..read(1) },
            Read { bytes: 8, ..read(1) },
            Read { reach: 32, ..read(1) },
            Read { refresh: 4, ..read(1) },
        ];
        assert!(others.iter().all(|other| one.kept.found(other).is_none()));
        assert!(one.has(1));
    }

    #[test]
    fn a_list_begins_with_no_copy_and_a_launch_that_ends_the_last_one_leaves_no_word_behind() {
        const NAME: &str = "a_list_begins_with_no_copy_and_a_launch_that_ends_the_last_one_leaves_no_word_behind";
        if !is_the_child() {
            for others in ["1", "0"] {
                in_a_process_with(module_path!(), NAME, true, &[(together::SWITCH, others)]);
            }
            return;
        }
        crate::host::install_warp();
        let notes = Notes::default();
        notes.kept.holds(copies(&[read(0)]));
        notes.begin();
        assert!(!notes.kept.is_open() && notes.kept.found(&read(0)).is_none(), "the list after it");

        notes.kept.holds(copies(&[read(0)]));
        notes.next_call(DISPATCHED);
        notes.kept.launch(None);
        notes.call();
        notes.kept.holds(copies(&[read(0)]));
        notes.kept.launch(Some(&[]));
        notes.call();
        assert!(!notes.kept.is_open(), "work nobody named, after a launch that ended the last copy");
    }

    #[test]
    fn a_copy_nobody_reads_again_is_let_go_after_a_few_launches() {
        const NAME: &str = "a_copy_nobody_reads_again_is_let_go_after_a_few_launches";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let two = Launches::holding(&[read(0), read(1)]);
        for launch in 0..3 * LAUNCHES {
            two.kept.launch(Some(&[]));
            two.kept.work(DISPATCHED);
            assert!(two.has(1), "launch {launch}");
        }
        assert!(!two.has(0));
        for _ in 0..=LAUNCHES {
            two.kept.launch(Some(&[]));
            two.kept.work(DISPATCHED);
        }
        assert!(!two.kept.is_open());
    }
}
