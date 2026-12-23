// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod reads;
mod record;
mod report;
mod tally;
mod watch;

use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::device::object::This;
use crate::host::FastMap;
pub(crate) use record::{Fixed, Recorder, Wanted, table_names};
pub(crate) use tally::mix;
use tally::{Move, Recorded, Tally};
use watch::Watch;

pub const PHASES: usize = 2;

const RECORDS: u8 = 1;
const TIMES: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(0);

const SETTLES: Duration = Duration::from_millis(20);
const HANDED_WITHIN: Duration = Duration::from_millis(250);
const REPORT_EVERY: Duration = Duration::from_secs(20);
const SETS_WAITING_MOST: usize = 16;
const THREAD: &str = "coroq-split-proof";
const TOLD_MOST: usize = 64;

pub(crate) const DRAW: u8 = 0;
pub(crate) const DRAW_INDEXED: u8 = 1;
pub(crate) const DISPATCH: u8 = 2;
pub(crate) const DRAW_MESH: u8 = 3;
pub(crate) const INDIRECT: u8 = 4;
pub(crate) const COPY: u8 = 5;
pub(crate) const CLEAR: u8 = 6;
pub(crate) const RESOLVE: u8 = 7;
pub(crate) const WAIT: u8 = 8;
pub(crate) const QUERY: u8 = 9;
pub(crate) const VALUE: u8 = 10;

const AT_START: u32 = 0;
const AT_START_AGAIN: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct Cuts {
    pub phase: &'static str,
    pub first: u32,
    pub parts: &'static [(u32, &'static str)],
    pub end: u32,
    pub last: u32,
}

impl Cuts {
    fn part_of(&self, call: u32) -> &'static str {
        if call > self.end {
            return "end";
        }
        self.parts.iter().rev().find(|p| p.0 < call).map_or("start", |p| p.1)
    }
}

static CUTS: OnceLock<[Cuts; PHASES]> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub phase: usize,
    pub part: usize,
    pub parts: usize,
    pub frame: u32,
    pub block: u32,
    pub image: usize,
}

fn call_of(cuts: &Cuts, image: usize, body: usize) -> Option<u32> {
    let from = if body == 0 { 0 } else { unsafe { ((body - 8) as *const usize).read_volatile() } };
    let call = from.wrapping_sub(image);
    (call > cuts.first as usize && call <= cuts.last as usize).then_some(call as u32)
}

struct Ended {
    place: Place,
    recorded: Box<Recorded>,
    watch: Arc<Watch>,
    fills: Vec<(u32, u32)>,
    times: Vec<(u32, u64, u32)>,
    at: Instant,
}

enum Told {
    Ended(Ended),
    Fact(String),
}

static TELL: OnceLock<SyncSender<Told>> = OnceLock::new();
static LOST: AtomicU64 = AtomicU64::new(0);

struct Scope {
    place: Place,
    cuts: Cuts,
    body: usize,
    recorder: Recorder,
    watch: Arc<Watch>,
    fills: Vec<(u32, u32)>,
    times: FastMap<u32, (u64, u32)>,
    last: u64,
    list: usize,
}

thread_local! {
    static SCOPE: RefCell<Option<Box<Scope>>> = const { RefCell::new(None) };
    static SPARE: RefCell<Option<Box<Scope>>> = const { RefCell::new(None) };
}

fn ticks() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

pub fn start(times_only: bool, cuts: [Cuts; PHASES]) -> bool {
    if CUTS.set(cuts).is_err() {
        return false;
    }
    let (tell, told) = std::sync::mpsc::sync_channel(TOLD_MOST);
    let _ = TELL.set(tell);
    let run = std::thread::Builder::new().name(THREAD.into()).spawn(move || caught(|| Judge::new(cuts, times_only).run(&told)));
    if run.is_err() {
        return false;
    }
    MODE.store(if times_only { TIMES } else { RECORDS }, Ordering::Release);
    true
}

fn caught(judge: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(judge)).is_err() {
        MODE.store(0, Ordering::Release);
        tracing::error!("split proof: stopped on an error of its own, told above; the game goes on, nothing more is compared");
    }
}

pub fn on() -> bool {
    MODE.load(Ordering::Relaxed) != 0
}

pub fn enter(place: Place) {
    let Some(cuts) = CUTS.get().filter(|_| on()) else { return };
    let cuts = cuts[place.phase];
    let scope = match SPARE.with_borrow_mut(Option::take) {
        Some(mut scope) => {
            (scope.place, scope.cuts, scope.body, scope.list, scope.watch) = (place, cuts, 0, 0, Default::default());
            scope
        }
        None => Box::new(Scope::new(place, cuts)),
    };
    SCOPE.with_borrow_mut(|s| {
        let s = s.insert(scope);
        s.last = ticks();
    });
}

pub fn body(stack: usize) {
    if on() {
        SCOPE.with_borrow_mut(|s| {
            if let Some(s) = s {
                s.body = stack;
            }
        });
    }
}

pub fn leave() {
    if !on() {
        return;
    }
    let Some(mut scope) = SCOPE.with_borrow_mut(Option::take) else { return };
    scope.spend(scope.cuts.last);
    let recorded = scope.recorder.take(&scope.watch);
    let times = scope.times.drain().map(|(call, (spent, n))| (call, spent, n)).collect();
    let fills = std::mem::take(&mut scope.fills);
    tell(Told::Ended(Ended { place: scope.place, recorded, watch: scope.watch.clone(), fills, times, at: Instant::now() }));
    SPARE.with_borrow_mut(|s| *s = Some(scope));
}

pub fn fact(what: impl FnOnce() -> String) {
    if on() {
        tell(Told::Fact(what()));
    }
}

fn tell(what: Told) {
    if let Some(Err(TrySendError::Full(_))) = TELL.get().map(|t| t.try_send(what)) {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}

impl Scope {
    fn new(place: Place, cuts: Cuts) -> Scope {
        Scope {
            place,
            cuts,
            body: 0,
            recorder: Recorder::default(),
            watch: Default::default(),
            fills: Vec::new(),
            times: FastMap::default(),
            last: 0,
            list: 0,
        }
    }

    fn call(&self) -> u32 {
        let start = if self.place.part == 0 { AT_START } else { AT_START_AGAIN };
        call_of(&self.cuts, self.place.image, self.body).unwrap_or(start)
    }

    fn spend(&mut self, call: u32) {
        let now = ticks();
        let entry = self.times.entry(call).or_default();
        entry.0 += now.saturating_sub(self.last);
        entry.1 += 1;
        self.last = now;
    }

    fn keeps(&self, call: u32) -> bool {
        call <= self.cuts.end || self.place.part + 1 == self.place.parts
    }
}

fn scoped(f: impl FnOnce(&mut Scope, u32)) {
    SCOPE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        let Some(scope) = s.as_mut() else { return };
        let call = scope.call();
        if MODE.load(Ordering::Relaxed) == TIMES {
            scope.spend(call);
        } else {
            f(scope, call);
        }
    });
}

#[inline]
pub(crate) fn command(this: This, kind: u8, arguments: [u32; 4]) {
    if on() {
        program_command(this, kind, arguments);
    }
}

#[cold]
fn program_command(this: This, kind: u8, arguments: [u32; 4]) {
    scoped(|scope, call| {
        note_list(scope, this);
        if scope.keeps(call) {
            crate::submission::list::read_state(this, |s| s.prove(kind, call, arguments, &mut scope.recorder));
        }
    });
}

#[inline]
pub(crate) fn plain(this: This, kind: u8, reads: impl FnOnce() -> [(usize, u64); 3]) {
    if on() {
        plain_command(this, kind, reads());
    }
}

#[cold]
fn plain_command(this: This, kind: u8, reads: [(usize, u64); 3]) {
    scoped(|scope, call| {
        note_list(scope, this);
        if scope.keeps(call) {
            scope.recorder.plain(call, kind, &reads);
        }
    });
}

pub fn filling(block: usize) {
    if on() {
        scoped(|scope, call| scope.fills.push((block as u32, call)));
    }
}

#[inline]
pub(crate) fn groups(this: This, count: u32, groups: *const u8) {
    if on() {
        moves(this, |made| {
            crate::submission::barriers::title_barriers(count, groups, |texture, sub, states| {
                made.extend(Move::of(texture, sub, states));
            });
        });
    }
}

#[inline]
pub(crate) fn transitions<I: Iterator<Item = (usize, u32, [u32; 2])>>(this: This, all: impl FnOnce() -> I) {
    if on() {
        const LEGACY: u32 = 1 << 31;
        moves(this, |made| {
            made.extend(all().filter_map(|(texture, sub, states)| Move::of(texture, [sub, 0, 0, 0, 0, 0], states.map(|s| s | LEGACY))));
        });
    }
}

#[cold]
fn moves(this: This, make: impl FnOnce(&mut Vec<Move>)) {
    if MODE.load(Ordering::Relaxed) == TIMES {
        return;
    }
    SCOPE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        let list = this as usize;
        match s.as_mut().filter(|scope| [0, list].contains(&scope.list)) {
            Some(scope) => make(scope.recorder.moves()),
            None => {
                let mut made = Vec::new();
                make(&mut made);
                if !made.is_empty() {
                    noted(|lists| lists.moves.entry(list).or_default().append(&mut made));
                }
            }
        }
    });
}

struct OfPart {
    phase: usize,
    frame: u32,
    part: usize,
    nth: usize,
    watch: Arc<Watch>,
    before: Vec<Move>,
}

#[derive(Default)]
struct Lists {
    parts: FastMap<usize, OfPart>,
    moves: FastMap<usize, Vec<Move>>,
    since: Vec<Move>,
}

impl Lists {
    fn is_of(&mut self, list: usize, p: Place, nth: usize, watch: &Arc<Watch>) -> bool {
        if self.parts.get(&list).is_some_and(|of| Arc::ptr_eq(&of.watch, watch)) {
            return false;
        }
        let before = self.moves.remove(&list).unwrap_or_default();
        self.parts.insert(list, OfPart { phase: p.phase, frame: p.frame, part: p.part, nth, watch: watch.clone(), before });
        true
    }

    fn handed(&mut self, lists: impl Iterator<Item = usize>) -> Vec<OfPart> {
        let mut parts = Vec::new();
        for list in lists {
            let more = self.moves.remove(&list).unwrap_or_default();
            if let Some(mut of) = self.parts.remove(&list) {
                let mut before = std::mem::take(&mut self.since);
                before.append(&mut of.before);
                parts.push(OfPart { before, ..of });
            }
            self.since.extend(more);
        }
        if self.since.len() > MOVES_MOST {
            self.since.clear();
        }
        parts
    }
}

const MOVES_MOST: usize = 100_000;

fn noted<R>(f: impl FnOnce(&mut Lists) -> R) -> R {
    static LISTS: Mutex<Option<Lists>> = Mutex::new(None);
    f(LISTS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(Lists::default))
}

fn note_list(scope: &mut Scope, this: This) {
    let list = this as usize;
    if scope.list != list {
        scope.list = list;
        let nth = scope.recorder.lists();
        if noted(|lists| lists.is_of(list, scope.place, nth, &scope.watch)) {
            scope.recorder.list_begins();
        }
    }
}

fn out_of_order(places: &[(usize, u32, usize)], last: &mut [(u32, usize); PHASES]) -> Option<(usize, usize, usize)> {
    let mut wrong = None;
    for &(phase, frame, part) in places {
        let before = std::mem::replace(&mut last[phase], (frame, part));
        if before.0 == frame && before.1 > part {
            wrong.get_or_insert((phase, before.1, part));
        }
    }
    wrong
}

#[inline]
pub(crate) fn submitted(lists: &[This]) {
    if on() {
        lists_submitted(lists);
    }
}

#[cold]
fn lists_submitted(lists: &[This]) {
    static LAST: Mutex<[(u32, usize); PHASES]> = Mutex::new([(0, 0); PHASES]);
    let handed = noted(|all| all.handed(lists.iter().map(|&l| l as usize)));
    let places: Vec<(usize, u32, usize)> = handed.iter().map(|h| (h.phase, h.frame, h.part)).collect();
    let wrong = out_of_order(&places, &mut LAST.lock().unwrap_or_else(PoisonError::into_inner));
    if let (Some((phase, before, part)), Some(cuts)) = (wrong, CUTS.get()) {
        fact(|| {
            let [part, before] = [part, before].map(|p| p + 1);
            format!("{}: the commands of part {part} were handed to the card after those of part {before}", cuts[phase].phase)
        });
    }
    for of in handed {
        of.watch.handed(of.nth, of.before);
    }
}

struct Judge {
    cuts: [Cuts; PHASES],
    times_only: bool,
    tally: Tally,
    times: report::Times,
    fills: [report::Fills; PHASES],
    waiting: Vec<Vec<Ended>>,
    facts: Vec<(String, u32)>,
    said: Instant,
}

impl Judge {
    fn new(cuts: [Cuts; PHASES], times_only: bool) -> Judge {
        Judge {
            cuts,
            times_only,
            tally: Tally::default(),
            times: Default::default(),
            fills: Default::default(),
            waiting: Vec::new(),
            facts: Vec::new(),
            said: Instant::now(),
        }
    }

    fn run(mut self, told: &Receiver<Told>) {
        loop {
            match told.recv_timeout(Duration::from_secs(1)) {
                Ok(Told::Ended(ended)) => {
                    if let Some(set) = gathered(&mut self.waiting, ended) {
                        self.take(set);
                    }
                }
                Ok(Told::Fact(what)) => match self.facts.iter_mut().find(|f| f.0 == what) {
                    Some(f) => f.1 += 1,
                    None => self.facts.push((what, 1)),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.said.elapsed() >= REPORT_EVERY {
                self.said = Instant::now();
                self.say();
            }
        }
    }

    fn take(&mut self, mut set: Vec<Ended>) {
        set.sort_by_key(|e| e.place.part);
        let place = set[0].place;
        if self.times_only {
            for e in &set {
                self.times.add(place.phase, (place.parts, e.place.part), &e.times);
            }
            return;
        }
        let handed = settle(&set);
        for e in &mut set {
            e.watch.settle(&mut e.recorded);
        }
        if !handed {
            LOST.fetch_add(set.len() as u64, Ordering::Relaxed);
            record::give_back(set.into_iter().map(|e| e.recorded));
            return;
        }
        self.fills[place.phase].add(&self.cuts[place.phase], place.parts > 1, set.iter().flat_map(|e| e.fills.iter().copied()));
        let parts: Vec<&Recorded> = set.iter().map(|e| &*e.recorded).collect();
        self.tally.take(place.phase, place.parts > 1, place.block, &parts, &record::program_masks);
        record::give_back(set.into_iter().map(|e| e.recorded));
    }

    fn say(&mut self) {
        let lost = LOST.load(Ordering::Relaxed);
        for (phase, cuts) in self.cuts.iter().enumerate() {
            if self.times_only {
                for line in self.times.lines(phase, cuts) {
                    tracing::info!("split times, {}: {line}", cuts.phase);
                }
                continue;
            }
            let totals = self.tally.totals(phase);
            if totals.frames == [0; 2] {
                continue;
            }
            let rare = report::rare_in_parts(&totals);
            let findings = self.tally.findings(phase, &rare);
            let (verdict, right) = report::verdict(cuts, &totals, &findings, &rare, lost);
            if right {
                tracing::info!("split proof, {verdict}");
            } else {
                tracing::warn!("split proof, {verdict}");
            }
            if let Some(fills) = self.fills[phase].line() {
                tracing::info!("split proof, {}: {fills}", cuts.phase);
            }
            for line in report::lines(cuts, &findings) {
                tracing::warn!("split proof, {line}");
            }
        }
        for (what, n) in &self.facts {
            tracing::warn!("split proof, {what} ({n} times so far)");
        }
    }
}

fn settle(set: &[Ended]) -> bool {
    let Some(ended) = set.iter().map(|e| e.at).max() else { return true };
    let mut since = None;
    for e in set.iter().filter(|e| !e.recorded.commands.is_empty()) {
        let left = HANDED_WITHIN.saturating_sub(ended.elapsed());
        let Some(at) = e.watch.handed_within(left) else { return false };
        since = Some(since.map_or(at, |s: Instant| s.min(at)));
    }
    std::thread::sleep(SETTLES.saturating_sub(since.unwrap_or(ended).elapsed()));
    true
}

fn gathered(waiting: &mut Vec<Vec<Ended>>, ended: Ended) -> Option<Vec<Ended>> {
    let p = ended.place;
    if p.parts <= 1 {
        return Some(vec![ended]);
    }
    let same = |set: &Vec<Ended>| set[0].place.phase == p.phase && set[0].place.frame == p.frame;
    let at = match waiting.iter().position(same) {
        Some(at) => {
            waiting[at].push(ended);
            at
        }
        None => {
            if waiting.len() >= SETS_WAITING_MOST {
                waiting.remove(0);
                LOST.fetch_add(1, Ordering::Relaxed);
            }
            waiting.push(vec![ended]);
            waiting.len() - 1
        }
    };
    (waiting[at].len() == p.parts).then(|| waiting.remove(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIGHTING: Cuts = Cuts {
        phase: "lighting",
        first: 0x100,
        parts: &[(0x100, "A1"), (0x200, "A2"), (0x300, "B"), (0x400, "C")],
        end: 0x500,
        last: 0x540,
    };

    fn place(part: usize, parts: usize, frame: u32) -> Place {
        Place { phase: 0, part, parts, frame, block: 0, image: 0 }
    }

    fn ended(part: usize, parts: usize, frame: u32) -> Ended {
        Ended {
            place: place(part, parts, frame),
            recorded: Default::default(),
            watch: Default::default(),
            fills: Vec::new(),
            times: Vec::new(),
            at: Instant::now(),
        }
    }

    #[test]
    fn the_call_of_the_body_is_the_one_its_stack_names() {
        let image = 0x1_4000_0000usize;
        let mut stack = [0usize; 4];
        let body = &raw const stack[2] as usize;
        assert_eq!(call_of(&LIGHTING, image, body), None);
        for (from, call) in [(0x2A5, Some(0x2A5)), (0x540, Some(0x540)), (0x541, None), (0x100, None), (0x9000, None)] {
            unsafe { (&raw mut stack[1]).write_volatile(image + from) };
            assert_eq!(call_of(&LIGHTING, image, body), call);
        }
        assert_eq!(call_of(&LIGHTING, image, 0), None);
        let parts = [0x105, 0x200, 0x201, 0x2FF, 0x500, 0x501, 0x540].map(|c| LIGHTING.part_of(c));
        assert_eq!(parts, ["A1", "A1", "A2", "A2", "C", "end", "end"], "a call that ends where a part starts is the one before's");
    }

    #[test]
    fn what_a_part_does_again_ahead_of_its_own_start_is_told_apart() {
        assert_eq!(Scope::new(place(0, 1, 0), LIGHTING).call(), AT_START);
        assert_eq!(Scope::new(place(0, 4, 0), LIGHTING).call(), AT_START);
        assert_eq!([1, 2, 3].map(|part| Scope::new(place(part, 4, 0), LIGHTING).call()), [AT_START_AGAIN; 3]);
        assert_eq!([AT_START, AT_START_AGAIN].map(|c| LIGHTING.part_of(c)), ["start"; 2]);
    }

    #[test]
    fn a_frame_is_judged_once_all_its_parts_have_ended() {
        let mut waiting = Vec::new();
        assert_eq!(gathered(&mut waiting, ended(0, 1, 1)).map(|s| s.len()), Some(1));
        for part in [2, 0, 3] {
            assert!(gathered(&mut waiting, ended(part, 4, 2)).is_none());
        }
        assert!(gathered(&mut waiting, ended(0, 4, 3)).is_none());
        let set = gathered(&mut waiting, ended(1, 4, 2)).unwrap();
        assert!(set.len() == 4 && set.iter().all(|e| e.place.frame == 2));
        assert_eq!(waiting.len(), 1);
        for frame in 10..60 {
            assert!(gathered(&mut waiting, ended(0, 4, frame)).is_none());
        }
        assert_eq!(waiting.len(), SETS_WAITING_MOST, "sets that never end are let go");
    }

    #[test]
    fn a_frame_is_judged_some_time_after_the_first_of_its_lists_was_handed_over() {
        let with_a_command = |part, parts| {
            let mut e = ended(part, parts, 1);
            e.recorded.commands.push(tally::Command::named(0x110));
            e.watch.fill(Vec::new(), Vec::new(), 1);
            e
        };
        let set = [with_a_command(0, 2), with_a_command(1, 2)];
        set.iter().for_each(|e| e.watch.handed(0, Vec::new()));
        assert!(settle(&set));
        assert!(set[0].at.elapsed() >= SETTLES);
        let never = [with_a_command(0, 1)];
        assert!(!settle(&never), "a frame never handed over is not judged");
        assert!(never[0].at.elapsed() >= HANDED_WITHIN);
        assert!(settle(&[ended(0, 1, 2)]), "one with no command has nothing to hand over");
    }

    #[test]
    fn what_the_title_puts_between_two_lists_comes_ahead_of_the_second() {
        let state = |to| Move { texture: 0, shape: [1; 3], sub: [u32::MAX, 0, 0, 0, 0, 0], from: 0, to };
        let tos = |of: &OfPart| of.before.iter().map(|m| m.to).collect::<Vec<_>>();
        let mut lists = Lists::default();
        for (list, to) in [(1, 10), (2, 20), (3, 30), (4, 40), (6, 60)] {
            lists.moves.entry(list).or_default().push(state(to));
        }
        let watch = Arc::default();
        assert!(lists.is_of(2, place(0, 1, 7), 0, &watch));
        assert!(lists.is_of(4, place(0, 1, 7), 1, &watch));
        assert!(!lists.is_of(2, place(0, 1, 7), 2, &watch), "back to a list it had begun");
        lists.moves.entry(2).or_default().push(state(21));
        let said = |of: &OfPart| (of.nth, tos(of));
        assert_eq!(lists.handed([1, 2, 3].into_iter()).iter().map(said).collect::<Vec<_>>(), [(0, vec![10, 20])]);
        let handed = lists.handed([5, 4].into_iter());
        assert_eq!(handed.iter().map(said).collect::<Vec<_>>(), [(1, vec![21, 30, 40])], "with what the first one ended on");
        assert!(lists.parts.is_empty() && lists.since.is_empty() && lists.moves.len() == 1);
        assert!(lists.is_of(2, place(0, 1, 8), 0, &Arc::default()), "the same list begun again by another frame");
    }

    #[test]
    fn the_lists_of_a_frame_are_handed_over_in_the_order_of_its_parts() {
        let of = |parts: [usize; 3]| parts.map(|p| (0, 9, p));
        let mut last = [(0, 0); PHASES];
        assert_eq!(out_of_order(&of([0, 1, 2]), &mut last), None);
        assert_eq!(last[0], (9, 2));
        assert_eq!(out_of_order(&of([0, 2, 1]), &mut [(0, 0); PHASES]), Some((0, 2, 1)));
        assert_eq!(out_of_order(&[(0, 9, 0)], &mut [(8, 3); PHASES]), None, "another frame starts again");
    }

    #[test]
    fn an_error_of_the_proof_ends_the_proof_and_nothing_else() {
        caught(|| panic!("inside the proof"));
        assert!(!on());
    }

    #[test]
    fn the_end_of_the_phase_is_kept_from_its_last_part_only() {
        let scope = |part, parts| Scope::new(place(part, parts, 0), LIGHTING);
        assert!(scope(0, 1).keeps(0x520));
        assert!(!scope(0, 4).keeps(0x520));
        assert!(scope(3, 4).keeps(0x520));
        assert!(scope(0, 4).keeps(0x150) && scope(0, 4).keeps(0x500));
    }
}
