// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList7;
use windows::core::Interface;

use super::{Back, Chunk, Command, Mode, Stream};
use crate::diag::turns::Turns;
use crate::host::compute_queue::left_out;
use crate::host::middle::Word;
use crate::host::middle::fog::rests::stays_away;
use crate::host::sends::{Small, park_prologue};
use crate::submission::barriers::coalesce::Held;
use crate::submission::record_workers;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_OWN_LISTS";
const FIRST: u8 = 1;
const COMMANDS_A_LAUNCH: u64 = 24;
const LISTS_LOOKED_AT: u32 = 16;
const LISTS_AT_REST: u32 = 1024;

static KINDS: Mutex<BTreeMap<u64, Kind>> = Mutex::new(BTreeMap::new());
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static WRITE_NS: AtomicU64 = AtomicU64::new(0);
static WAIT_NS: AtomicU64 = AtomicU64::new(0);
static COMMANDS: AtomicU64 = AtomicU64::new(0);
static ABSENT: AtomicU64 = AtomicU64::new(0);
static WAITS_GONE: AtomicU64 = AtomicU64::new(0);
static AT_REST: AtomicU64 = AtomicU64::new(0);
static BEHIND: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    pub(crate) static FORCED: std::cell::Cell<Option<Asked>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Apart {
    #[default]
    NotYet,
    Never,
    Rests,
    Learns(u64),
    NotWhole(u64),
    All(u64),
    WrittenPast(u64),
}

impl Apart {
    pub(super) fn written_past(&mut self) {
        *self = match *self {
            Apart::NotYet => Apart::Never,
            Apart::Learns(kind) => Apart::NotWhole(kind),
            Apart::All(kind) => Apart::WrittenPast(kind),
            known => known,
        };
    }

    fn of(kind: u64) -> Apart {
        if !may_go_apart() {
            return Apart::Never;
        }
        let mut kinds = lock(&KINDS);
        let Some(known) = kinds.get_mut(&kind) else { return Apart::Learns(kind) };
        if !known.whole {
            Apart::Never
        } else if asked() == Asked::Dense && known.rests() {
            AT_REST.fetch_add(1, Relaxed);
            Apart::Rests
        } else {
            Apart::All(kind)
        }
    }

    fn learnt(self) {
        match self {
            Apart::Learns(kind) => _ = lock(&KINDS).entry(kind).or_insert(Kind::seen(true)),
            Apart::NotWhole(kind) | Apart::WrittenPast(kind) => _ = lock(&KINDS).insert(kind, Kind::seen(false)),
            Apart::NotYet | Apart::Never | Apart::Rests | Apart::All(_) => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kind {
    whole: bool,
    lists: u32,
    commands: u64,
    absent: u64,
    rests_for: u32,
}

impl Kind {
    fn seen(whole: bool) -> Kind {
        Kind { whole, ..Kind::default() }
    }

    fn takes(&mut self, commands: u64, absent: u64) {
        if self.lists == 2 * LISTS_LOOKED_AT {
            (self.lists, self.commands, self.absent) = (self.lists / 2, self.commands / 2, self.absent / 2);
        }
        self.lists += 1;
        self.commands += commands;
        self.absent += absent;
    }

    fn rests(&mut self) -> bool {
        if self.rests_for == 0 && self.lists >= LISTS_LOOKED_AT && self.commands > self.absent * COMMANDS_A_LAUNCH {
            *self = Kind { rests_for: LISTS_AT_REST, ..Kind::seen(self.whole) };
        }
        let rests = self.rests_for != 0;
        self.rests_for = self.rests_for.saturating_sub(1);
        rests
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Not,
    Dense,
    All,
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(|value| value.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => Asked::All,
        Some("dense") => Asked::Dense,
        _ => Asked::Not,
    }
}

fn asked() -> Asked {
    #[cfg(test)]
    if let Some(asked) = FORCED.get() {
        return asked;
    }
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            ?asked,
            "the image in the middle: a list that holds launches of the title's image only {} ({SWITCH}: off unless 1, or dense)",
            match asked {
                Asked::All => "is written a second time for that image, without them, and the title's own list holds no word the card has to read",
                Asked::Dense => "is written a second time for that image, without them, unless there are few of them for all it holds",
                Asked::Not => "goes again as it is, each of them behind a word the card reads",
            }
        );
        asked
    })
}

#[cfg(test)]
pub(crate) fn holds_few(kind: u64) {
    let (commands, absent) = (3000, 2);
    lock(&KINDS).insert(kind, Kind { lists: LISTS_LOOKED_AT, commands, absent, ..Kind::seen(true) });
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

fn may_go_apart() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() != Asked::Not && TURNS.on() && !stays_away() && record_workers::wide() && record_workers::keep_objects()
}

enum Made {
    ToCome,
    There(Small),
    Not,
}

pub(in crate::host) struct Own {
    made: Mutex<Made>,
    known: Condvar,
}

unsafe impl Send for Own {}
unsafe impl Sync for Own {}

impl Own {
    fn to_come() -> Arc<Own> {
        Arc::new(Own { made: Mutex::new(Made::ToCome), known: Condvar::new() })
    }

    fn tag(&self) -> usize {
        std::ptr::from_ref(self) as usize
    }

    fn becomes(&self, made: Made) {
        *lock(&self.made) = made;
        self.known.notify_all();
    }

    pub(in crate::host) fn taken(&self) -> Option<Small> {
        let mut made = lock(&self.made);
        if matches!(*made, Made::ToCome) {
            let began = Instant::now();
            record_workers::streams().promote(&[self.tag()], FIRST);
            while matches!(*made, Made::ToCome) {
                made = self.known.wait(made).unwrap_or_else(|e| e.into_inner());
            }
            WAIT_NS.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        }
        match std::mem::replace(&mut *made, Made::Not) {
            Made::There(small) => Some(small),
            _ => None,
        }
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let made = self.made.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Made::There(small) = std::mem::replace(made, Made::Not) {
            park_prologue(0, small, Vec::new());
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::host::compute_queue) struct Told {
    pub(in crate::host::compute_queue) absent: u64,
    pub(in crate::host::compute_queue) waits_gone: u64,
}

#[derive(Default)]
pub(super) struct Writes {
    held: Held,
    left: Option<Word>,
    told: Told,
}

impl Writes {
    pub(super) fn takes(&mut self, chunk: &Chunk, command: &Command, l: &ID3D12GraphicsCommandList7) {
        match command {
            Command::Apart(word) => self.becomes(*word, l),
            Command::Global(barrier) => self.waits(|held| held.merge(&[*barrier], &[]), l),
            Command::Barriers(more) => self.waits(|held| held.absorb(more), l),
            _ => self.goes(chunk, command, l),
        }
    }

    pub(super) fn was_written(&mut self, left: Option<Word>, absent: u64, waits_gone: u64) {
        self.left = left;
        self.told.absent += absent;
        self.told.waits_gone += waits_gone;
    }

    pub(super) fn left(&self) -> Option<Word> {
        self.left
    }

    pub(super) fn ends(mut self, l: &ID3D12GraphicsCommandList7) -> Told {
        self.lets_go(l);
        self.becomes(None, l);
        self.told
    }

    fn waits(&mut self, more: impl Fn(&mut Held) -> bool, l: &ID3D12GraphicsCommandList7) {
        let alone = self.held.is_empty();
        if more(&mut self.held) {
            self.told.waits_gone += u64::from(!alone);
            return;
        }
        self.lets_go(l);
        let taken = more(&mut self.held);
        debug_assert!(taken, "an empty batch takes any call");
    }

    pub(super) fn lets_go(&mut self, l: &ID3D12GraphicsCommandList7) {
        if !self.held.is_empty() {
            self.held.record(l);
            self.held.clear();
        }
    }

    fn becomes(&mut self, word: Option<Word>, l: &ID3D12GraphicsCommandList7) {
        let read = |word: Option<Word>| word.filter(|word| !word.is_always_left_out());
        if read(self.left).is_some() || read(word).is_some() {
            left_out::issue(l, read(word));
        }
        self.left = word;
    }

    fn goes(&mut self, chunk: &Chunk, command: &Command, l: &ID3D12GraphicsCommandList7) {
        let absent = self.left.filter(|word| word.is_always_left_out() && command.can_be_left_out());
        if absent.is_some() && !matches!(command, Command::Call(_)) {
            self.told.absent += 1;
            return;
        }
        if command.work() != 0 {
            self.lets_go(l);
        }
        if absent.is_some() {
            left_out::issue(l, absent);
        }
        chunk.issue_one(command, l);
        if absent.is_some() {
            left_out::issue(l, None);
        }
    }
}

pub(super) fn written(chunks: &[Chunk], l: &ID3D12GraphicsCommandList7) -> Told {
    let mut writes = Writes::default();
    for (chunk, command) in chunks.iter().flat_map(|chunk| chunk.commands.iter().map(move |command| (chunk, command))) {
        writes.takes(chunk, command, l);
    }
    writes.ends(l)
}

fn made_by(kind: u64, commands: u64, writes: impl FnOnce(&ID3D12GraphicsCommandList7) -> Told) -> Made {
    let began = Instant::now();
    let Some((lease, list)) = crate::host::host().and_then(|host| host.open_small_list(false)) else { return Made::Not };
    let told = list.cast::<ID3D12GraphicsCommandList7>().map(|list| writes(&list));
    let closed = unsafe { list.Close() }.is_ok();
    lease.closed();
    let Some(told) = told.ok().filter(|_| closed) else {
        park_prologue(0, (lease, list), Vec::new());
        return Made::Not;
    };
    if let Some(known) = lock(&KINDS).get_mut(&kind) {
        known.takes(commands, told.absent);
    }
    WRITTEN.fetch_add(1, Relaxed);
    COMMANDS.fetch_add(commands, Relaxed);
    ABSENT.fetch_add(told.absent, Relaxed);
    WAITS_GONE.fetch_add(told.waits_gone, Relaxed);
    WRITE_NS.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    Made::There((lease, list))
}

impl Stream {
    pub(in crate::host::compute_queue) fn goes_apart(&self, kind: u64) -> bool {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 {
            return false;
        }
        if front.apart == Apart::NotYet {
            front.apart = Apart::of(kind);
        }
        if front.apart == Apart::Rests {
            BEHIND.fetch_add(1, Relaxed);
        }
        matches!(front.apart, Apart::All(_))
    }

    pub(in crate::host::compute_queue) fn was_written_past(&self) -> bool {
        let apart = self.front().apart;
        apart.learnt();
        matches!(apart, Apart::WrittenPast(_))
    }

    pub(in crate::host::compute_queue) fn written_again(self: &Arc<Self>) -> Option<Arc<Own>> {
        let Apart::All(kind) = self.front().apart else { return None };
        let mut back = self.back();
        if let Some(own) = &back.own {
            return Some(Arc::clone(own));
        }
        let own = Own::to_come();
        back.own = Some(Arc::clone(&own));
        drop(back);
        let (stream, asked) = (Arc::clone(self), Arc::clone(&own));
        record_workers::streams().run_tagged(own.tag(), move || stream.writes_again(&asked, kind));
        Some(own)
    }

    fn writes_again(&self, own: &Arc<Own>, kind: u64) {
        let mut back = self.back();
        if back.writes_it || !back.own.as_ref().is_some_and(|asked| Arc::ptr_eq(asked, own)) {
            return;
        }
        back.writes_it = true;
        let mut chunks = std::mem::take(&mut back.retained);
        drop(back);
        let commands = chunks.iter().map(|chunk| chunk.commands.len() as u64).sum();
        let made = made_by(kind, commands, |list| {
            if self.ordered() && crate::host::pass_order::orders_second_lists() {
                self.order().writes_second(&mut chunks, list)
            } else {
                written(&chunks, list)
            }
        });
        let mut back = self.back();
        back.retained = chunks;
        (back.own, back.writes_it) = (None, false);
        drop(back);
        own.becomes(made);
        self.idle.notify_all();
    }

    pub(super) fn not_written_again<'a>(&'a self, mut back: MutexGuard<'a, Back>) -> MutexGuard<'a, Back> {
        if !back.writes_it
            && let Some(own) = back.own.take()
        {
            own.becomes(Made::Not);
        }
        while back.writes_it {
            back = self.idle.wait(back).unwrap_or_else(|e| e.into_inner());
        }
        back
    }

    #[cfg(test)]
    pub(in crate::host::compute_queue) fn written_again_onto(&self, list: &ID3D12GraphicsCommandList7) -> Told {
        assert!(matches!(self.front().apart, Apart::All(_)));
        written(&self.back().retained, list)
    }
}

pub(in crate::host) fn taken(images: u64) -> String {
    let [lists, commands, absent, waits, write, waited] = [&WRITTEN, &COMMANDS, &ABSENT, &WAITS_GONE, &WRITE_NS, &WAIT_NS]
        .map(|count| count.swap(0, Relaxed) as f64 / images.max(1) as f64);
    let [at_rest, behind] = [&AT_REST, &BEHIND].map(|count| count.swap(0, Relaxed) as f64 / images.max(1) as f64);
    let kinds = lock(&KINDS).values().filter(|kind| !kind.whole).count();
    if lists == 0.0 && at_rest == 0.0 && kinds == 0 {
        return String::new();
    }
    let sparse = match asked() {
        Asked::Dense => format!(
            "; {at_rest:.1} lists go again as they are, with less than one such launch in {COMMANDS_A_LAUNCH} commands, and \
             {behind:.0} launches stay behind the words in them"
        ),
        _ => String::new(),
    };
    format!(
        "; for each of them {lists:.1} lists written a second time ({commands:.0} commands, {:.2} ms of the workers, waited for \
         {:.2} ms), {absent:.0} launches absent and {waits:.0} waits gone with them; {kinds} kinds of lists left as they are, a \
         part of them written past the packets{sparse} ({SWITCH})",
        write / 1e6,
        waited / 1e6,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_of_list_with_few_launches_to_leave_out_rests_and_is_looked_at_again() {
        let mut kind = Kind::seen(true);
        for _ in 1..LISTS_LOOKED_AT {
            kind.takes(3000, 2);
            assert!(!kind.rests(), "too few lists were looked at");
        }
        kind.takes(3000, 2);
        assert!((0..LISTS_AT_REST).all(|_| kind.rests()));
        assert!(!kind.rests(), "its lists are written again, to look at them");
        (0..LISTS_LOOKED_AT).for_each(|_| kind.takes(180, 45));
        assert!((0..100).all(|_| !kind.rests()));
    }

    #[test]
    fn a_kind_is_judged_by_all_its_lists_and_by_the_last_ones_most() {
        let mut kind = Kind::seen(true);
        for _ in 0..LISTS_LOOKED_AT / 2 {
            kind.takes(1000, 10);
            kind.takes(400, 100);
        }
        assert!(!kind.rests());
        (0..5 * LISTS_LOOKED_AT).for_each(|_| kind.takes(1000, 10));
        assert!(kind.rests());
    }

    #[test]
    fn a_list_written_past_its_packets_is_not_written_a_second_time() {
        let after = |mut apart: Apart| {
            apart.written_past();
            apart
        };
        assert_eq!(after(Apart::NotYet), Apart::Never);
        assert_eq!(after(Apart::Learns(7)), Apart::NotWhole(7));
        assert_eq!(after(Apart::All(7)), Apart::WrittenPast(7));
        assert_eq!(after(after(Apart::All(7))), Apart::WrittenPast(7));
        assert_eq!([Apart::Never, Apart::Rests].map(after), [Apart::Never, Apart::Rests]);
    }

    #[test]
    fn it_is_off_unless_asked_for() {
        assert!([None, Some("0"), Some("off"), Some("")].into_iter().all(|value| asked_by(value) == Asked::Not));
        assert!(["1", " On ", "true", "yes"].into_iter().all(|value| asked_by(Some(value)) == Asked::All));
        assert_eq!(asked_by(Some(" Dense")), Asked::Dense);
    }
}
