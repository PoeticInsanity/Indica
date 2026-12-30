// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod again;
mod calls;
pub(crate) mod counts;
mod ends;
#[cfg(test)]
pub(crate) mod for_test;
mod live;
mod tape;
mod translators;

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering::Acquire, Ordering::Relaxed, Ordering::SeqCst, fence};
use std::sync::{Arc, Once, OnceLock};
use std::time::Instant;

use super::List;
use crate::device::object::This;
use crate::diag::frame_chain;
use crate::diag::turns::Turns;
use crate::host::frame_time::clock_us;
use crate::platform::processors;
use crate::presentation::middle_image;
use counts::{N, add};
pub(crate) use ends::Place;
use tape::Tape;

pub(super) use calls::{LIST_FUNCTIONS, NEWER_LIST_FUNCTIONS};

const FREE: u32 = 0;
const ASKED: u32 = 1;
const TAKEN: u32 = 2;
const SPINS: u32 = 2000;
const LOOK_AGAIN_MS: u32 = 1;
const NO_FLAGS: u32 = !0x3F;
const LIGHTING: u32 = 1;
const NEXT_LONGEST: [u32; 2] = [11, 69];
const ROOM_FROM: usize = 12;
const ROOM_FOR_MORE_FROM: [usize; 2] = [16, 24];
const REST: [u32; 25] = [13, 14, 15, 17, 21, 24, 25, 26, 36, 42, 62, 64, 65, 67, 68, 70, 71, 73, 74, 75, 76, 77, 78, 83, 84];
const ROOM_FOR_THE_REST_FROM: u32 = 16;
const REST_SWITCH: &str = "COROQ_LISTS_NOTED_REST";
const REST_BY_DEFAULT: &str = "auto";
const BACK_AFTER_US: i64 = 10_000_000;

#[derive(Debug, PartialEq, Eq)]
enum Which {
    None,
    Phases(Vec<u32>),
    Every,
}

impl Which {
    fn asked(value: &str, fast: usize) -> Which {
        match value.trim() {
            "" if fast >= ROOM_FROM => Which::Phases(vec![LIGHTING]),
            "" | "0" => Which::None,
            "all" => Which::Every,
            phases => phases.split(',').map(|phase| phase.trim().parse()).collect::<Result<_, _>>().map_or(Which::None, Which::Phases),
        }
    }

    fn and(&self, value: &str) -> Vec<u32> {
        match (self, Which::asked(value, 0)) {
            (Which::Phases(first), Which::Phases(more)) => more.into_iter().filter(|id| !first.contains(id)).collect(),
            _ => Vec::new(),
        }
    }
}

struct Asked {
    which: Which,
    more: Vec<u32>,
    by_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    Noted,
    AskedFor,
    AskedNot,
    NotAsked,
    LongestNot,
    PhasesNamed,
    NoDomain,
    RecordersStay,
}

impl Rest {
    fn of(value: &str, asked: &Asked, [carriers, recorders]: [u32; 2]) -> Rest {
        let value = match value.trim() {
            "" => REST_BY_DEFAULT,
            value => value,
        };
        match value {
            "0" => Rest::AskedNot,
            "1" | "auto" if asked.more.is_empty() => Rest::LongestNot,
            "1" => Rest::AskedFor,
            "auto" if !asked.by_default => Rest::PhasesNamed,
            "auto" if carriers < ROOM_FOR_THE_REST_FROM => Rest::NoDomain,
            "auto" if recorders == 0 => Rest::RecordersStay,
            "auto" => Rest::Noted,
            _ => Rest::NotAsked,
        }
    }

    fn noted(self) -> bool {
        matches!(self, Rest::Noted | Rest::AskedFor)
    }

    fn stands_aside(self, beside: &BesideFlow, shown: impl FnOnce() -> bool, now_us: impl FnOnce() -> i64) -> bool {
        self == Rest::Noted && beside.draws(shown(), now_us)
    }

    fn why(self) -> &'static str {
        match self {
            Rest::Noted => "noted too, as the threads that carry them out, and those that record, have an L3 domain the title leaves",
            Rest::AskedFor => "noted too, as the switch says 1",
            Rest::AskedNot => "not noted, as the switch says 0",
            Rest::NotAsked => "not noted, as the switch says neither 1 nor auto",
            Rest::LongestNot => "not noted, as those of COROQ_LISTS_NOTED_MORE are not either",
            Rest::PhasesNamed => "not noted, as the phases to note are named",
            Rest::NoDomain => "not noted, as the threads that carry them out have no L3 domain with room that the title leaves",
            Rest::RecordersStay => "not noted, as the threads that record stay beside the title's others (COROQ_RECORDER_PLACE)",
        }
    }
}

impl Asked {
    fn of([first, more]: [&str; 2], fast: usize, all: usize) -> Asked {
        let which = Which::asked(first, fast);
        let by_default = [first, more].iter().all(|value| value.trim().is_empty());
        let room = [fast, all].iter().zip(ROOM_FOR_MORE_FROM).all(|(&has, needs)| has >= needs);
        let more = match by_default && which != Which::None && room {
            true => NEXT_LONGEST.to_vec(),
            false => which.and(more),
        };
        Asked { which, more, by_default }
    }

    fn many(&self) -> bool {
        self.which == Which::Every || !self.more.is_empty()
    }

    fn noted(&self, id: u32, on: impl Fn(&Turns) -> bool) -> Option<bool> {
        let Which::Phases(first) = &self.which else { return None };
        if first.contains(&id) { Some(on(&TURNS)) } else { self.more.contains(&id).then(|| on(&MORE_TURNS)) }
    }
}

fn asked() -> &'static Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    ASKED.get_or_init(|| {
        let (fast, all) = (processors::fast(), processors::usable());
        let given = ["COROQ_LISTS_NOTED", "COROQ_LISTS_NOTED_MORE"].map(|name| std::env::var(name).unwrap_or_default());
        let asked = Asked::of(given.each_ref().map(String::as_str), fast, all);
        let on = asked.which != Which::None;
        tracing::info!(
            on,
            which = ?asked.which,
            more = ?asked.more,
            fast,
            all,
            translators = if on { translators::count_for(asked.many()) } else { 0 },
            each = translators::each(),
            few = translators::few(),
            "command lists: the title's calls are {} (COROQ_LISTS_NOTED: 0 none noted, 1 those of the lighting, which is phase 1, \
             the default where the fast cores have {ROOM_FROM} logical processors or more, 1,11 those of these phases, all every list; \
             COROQ_LISTS_NOTED_MORE: those of these phases too, beside the lighting {NEXT_LONGEST:?} by default where the \
             fast cores and all of them have {ROOM_FOR_MORE_FROM:?} logical processors or more, 0 none)",
            if on { "noted by the thread that makes them and carried out by others" } else { "carried out by the thread that makes them" }
        );
        asked
    })
}

fn which() -> &'static Which {
    &asked().which
}

pub(crate) fn on() -> bool {
    *which() != Which::None
}

static TURNS: Turns = Turns::of("COROQ_LISTS_NOTED");
static MORE_TURNS: Turns = Turns::of("COROQ_LISTS_NOTED_MORE");
static REST_TURNS: Turns = Turns::of(REST_SWITCH);

static RECORDERS_ON: AtomicU64 = AtomicU64::new(0);
static REST_IS: OnceLock<Rest> = OnceLock::new();

pub fn recorders_go_to(processors: usize) {
    RECORDERS_ON.store(processors as u64, Relaxed);
    if REST_IS.get().is_some() {
        tracing::warn!("command lists: whether {} more render phases are noted was settled before the recording threads were placed", REST.len());
    }
}

fn on_what_is_left(places: [u64; 2], left: u64) -> [u32; 2] {
    places.map(|on| (on & left).count_ones())
}

fn rest() -> Rest {
    *REST_IS.get_or_init(|| {
        let places = [translators::place(), RECORDERS_ON.load(Relaxed)];
        let [carriers, recorders] = on_what_is_left(places, processors::offload());
        let rest = Rest::of(&std::env::var(REST_SWITCH).unwrap_or_default(), asked(), [carriers, recorders]);
        tracing::info!(
            on = rest.noted(),
            carriers,
            recorders,
            "command lists: the calls of {} more render phases are {} ({REST_SWITCH}: 0 never; 1 wherever those of \
             COROQ_LISTS_NOTED_MORE are; auto, the default, while Indica Flow draws no image, where the threads that carry \
             them out have {ROOM_FOR_THE_REST_FROM} logical processors or more of an L3 domain the title leaves, those \
             that record go there too, and no phase is named)",
            REST.len(),
            rest.why()
        );
        rest
    })
}

fn of_the_rest(phase: u32) -> bool {
    REST.contains(&phase) && rest().noted()
}

struct BesideFlow {
    seen_us: AtomicI64,
}

static BESIDE_FLOW: BesideFlow = BesideFlow::new();
static SAID_ASIDE: Once = Once::new();

impl BesideFlow {
    const fn new() -> BesideFlow {
        BesideFlow { seen_us: AtomicI64::new(0) }
    }

    fn draws(&self, shown: bool, now_us: impl FnOnce() -> i64) -> bool {
        if shown {
            self.seen_us.store(now_us().max(1), Relaxed);
            return true;
        }
        match self.seen_us.load(Relaxed) {
            0 => false,
            seen => now_us() - seen < BACK_AFTER_US,
        }
    }
}

fn rest_stands_aside() -> bool {
    let aside = rest().stands_aside(&BESIDE_FLOW, middle_image::on_the_screen, clock_us);
    if aside {
        SAID_ASIDE.call_once(|| {
            tracing::info!(
                "command lists: the calls of the {} more render phases are not noted while Indica Flow draws, as beside it no gain \
                 was shown: the threads that record them make them; they are noted again once it has shown no image for about \
                 {} s ({REST_SWITCH}=1 notes them beside it too; said once, not at each change)",
                REST.len(),
                BACK_AFTER_US / 1_000_000
            );
        });
    }
    aside
}

pub fn by_phase() -> bool {
    matches!(which(), Which::Phases(_))
}

fn noted(phase: u32) -> Option<bool> {
    asked().noted(phase, Turns::on).or_else(|| of_the_rest(phase).then(|| REST_TURNS.on() && !rest_stands_aside()))
}

pub fn noted_now(phase: u32) -> bool {
    noted(phase) == Some(true)
}

static INSIDE: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

pub struct Phase {
    before: bool,
    timed: Option<(bool, Instant)>,
}

pub fn phase(id: u32) -> Phase {
    let noted = noted(id);
    if asked().more.contains(&id) || of_the_rest(id) {
        return Phase { before: HERE.replace(noted == Some(true)), timed: None };
    }
    Phase::of(noted)
}

impl Phase {
    fn of(noted: Option<bool>) -> Phase {
        if let Some(noted) = noted {
            INSIDE[usize::from(noted)].fetch_add(1, Relaxed);
            INSIDE_HERE.set(true);
        }
        Phase { before: HERE.replace(noted == Some(true)), timed: noted.map(|noted| (noted, Instant::now())) }
    }
}

impl Drop for Phase {
    fn drop(&mut self) {
        HERE.set(self.before);
        if let Some((noted, from)) = self.timed {
            INSIDE[usize::from(noted)].fetch_sub(1, Relaxed);
            INSIDE_HERE.set(false);
            counts::phase(noted, from.elapsed());
        }
    }
}

fn number(phase: Option<&str>) -> Option<u32> {
    phase?.strip_prefix("phase ")?.split(':').next()?.parse().ok()
}

pub(crate) fn recorded_in(phase: Option<&str>) {
    HERE.set(number(phase).is_some_and(noted_now));
}

fn noted_here() -> bool {
    HERE.get() || (*which() == Which::Every && TURNS.on())
}

fn allowed() -> bool {
    on() && !crate::submission::split_proof::on() && !crate::tape::on()
}

#[cfg(not(test))]
pub(super) fn wanted() -> bool {
    allowed()
}

#[cfg(test)]
pub(super) fn wanted() -> bool {
    for_test::asked().unwrap_or_else(allowed)
}

#[derive(Clone, Copy, Default)]
struct Around {
    phase: Option<&'static str>,
    skinning: bool,
}

impl Around {
    fn now() -> Around {
        Around { phase: crate::diag::card_time::guest_phase(), skinning: crate::host::arc::overlap::within_skinning() }
    }

    fn is(&self, other: &Around) -> bool {
        self.skinning == other.skinning && self.phase.map(str::as_ptr) == other.phase.map(str::as_ptr)
    }

    fn set(self) {
        crate::diag::card_time::name_guest_phase(self.phase);
        crate::host::arc::overlap::in_skinning(self.skinning);
    }
}

fn float_mode() -> u32 {
    let mut csr = 0u32;
    unsafe { std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut csr, options(nostack, preserves_flags)) };
    csr & NO_FLAGS
}

fn set_float_mode(csr: u32) {
    unsafe { std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const csr, options(nostack, readonly, preserves_flags)) };
}

#[repr(align(64))]
struct Title {
    open: Cell<bool>,
    owed: Cell<bool>,
    works: Cell<u32>,
    around: Cell<Option<Around>>,
}

#[repr(align(64))]
struct Turn {
    now: AtomicU32,
    by: AtomicU32,
    waited: AtomicU32,
    bell: AtomicU32,
    wanted: AtomicU64,
}

#[repr(align(64))]
struct Player {
    live: Cell<bool>,
    around: Cell<Around>,
    float: Cell<u32>,
    closed: Cell<bool>,
    looks: RefCell<Vec<again::Look>>,
    phase: Cell<Option<frame_chain::Name>>,
}

pub(super) struct Notes {
    tape: Tape,
    title: Title,
    turn: Turn,
    player: Player,
    list: AtomicUsize,
}

unsafe impl Send for Notes {}
unsafe impl Sync for Notes {}

thread_local! {
    static PLAYED: Cell<*const Notes> = const { Cell::new(std::ptr::null()) };
    static HERE: Cell<bool> = const { Cell::new(false) };
    static INSIDE_HERE: Cell<bool> = const { Cell::new(false) };
}

struct Playing {
    before: *const Notes,
    around: Around,
    fill: (u64, u64),
    float: u32,
}

impl Playing {
    fn enter(notes: &Notes) -> Playing {
        let was = Playing {
            before: PLAYED.replace(notes),
            around: Around::now(),
            fill: crate::submission::tablefill::last(),
            float: float_mode(),
        };
        crate::submission::descriptor::recorded::kept_views_cleared_here();
        notes.player.around.get().set();
        let float = notes.player.float.get();
        if float != 0 && float != was.float {
            set_float_mode(float);
        }
        was
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        if float_mode() != self.float {
            set_float_mode(self.float);
        }
        crate::submission::tablefill::recall(self.fill);
        self.around.set();
        PLAYED.set(self.before);
    }
}

pub(super) fn of<'a>(this: This) -> Option<&'a Arc<Notes>> {
    unsafe { (*(&raw const (*this.cast::<List>()).notes)).as_ref() }
}

pub(super) fn made() -> Option<Arc<Notes>> {
    (wanted() && translators::there_are()).then(|| Arc::new(Notes::new()))
}

pub(super) fn belongs(list: &List) {
    if let Some(notes) = &list.notes {
        notes.list.store(std::ptr::from_ref(list) as usize, Relaxed);
    }
}

pub(super) fn gone(this: This) {
    if let Some(notes) = of(this) {
        notes.finish();
        notes.end();
    }
}

#[inline]
pub(super) fn done(this: This) {
    if !this.is_null()
        && let Some(notes) = of(this)
        && !std::ptr::eq(PLAYED.get(), &**notes)
        && notes.title.owed.get()
    {
        notes.go_on_at_once();
    }
}

#[cfg(any(test, feature = "diagnostics"))]
pub(super) fn check(this: This) {
    if let Some(notes) = of(this) {
        assert!(
            std::ptr::eq(PLAYED.get(), &**notes) || !notes.title.owed.get(),
            "a command list is used while calls on it are still to be carried out"
        );
    }
}

pub(crate) fn done_all(lists: &[This]) {
    let noted = || lists.iter().filter(|l| !l.is_null()).filter_map(|&l| of(l)).filter(|n| n.title.owed.get());
    if noted().next().is_none() {
        return;
    }
    for notes in noted() {
        if notes.finished_here() {
            notes.title.owed.set(false);
        }
    }
    if noted().next().is_some() {
        let from = Instant::now();
        noted().for_each(|notes| notes.goes_first());
        noted().for_each(|notes| notes.finish());
        counts::waited(N::SubmitWaits, from);
    }
}

pub(crate) fn all_done() -> bool {
    let owing = if PLAYED.get().is_null() { live::owing() } else { Vec::new() };
    owing.iter().for_each(|(notes, _)| notes.ask());
    owing.iter().for_each(|(notes, upto)| notes.catch_up(*upto));
    if PLAYED.get().is_null() {
        while ends::look() {}
    }
    !owing.is_empty()
}

pub(crate) fn puts_off_an_end(object: This, end: unsafe fn(This), leave: impl FnOnce() -> Place) -> bool {
    for noted in [false, true] {
        if INSIDE[usize::from(noted)].load(Relaxed) != 0 {
            counts::ended(noted, INSIDE_HERE.get());
        }
    }
    if !live::any() || !PLAYED.get().is_null() {
        return false;
    }
    if ends::later() {
        return ends::put_off(object, end, leave);
    }
    before_an_end();
    false
}

fn before_an_end() {
    let from = Instant::now();
    if all_done() {
        counts::waited(N::Ends, from);
    }
}

pub(crate) fn looked_for_at(address: u64) {
    ends::missed_at(address);
}

pub(crate) fn another_buffer_over(start: u64, bytes: u64) {
    ends::another_buffer_over(start, start.saturating_add(bytes));
}

impl Turn {
    fn passed(&self, played: u64) {
        let wanted = self.wanted.load(Relaxed);
        if played >= wanted && self.wanted.compare_exchange(wanted, u64::MAX, SeqCst, Relaxed).is_ok() {
            frame_chain::wakes(self.key());
            self.ring();
        }
        #[cfg(test)]
        for_test::between();
    }

    fn ring(&self) {
        self.bell.fetch_add(1, SeqCst);
        wake(&self.bell);
    }

    fn key(&self) -> u64 {
        std::ptr::from_ref(self) as u64
    }
}

impl Notes {
    fn new() -> Self {
        Notes {
            tape: Tape::new(),
            title: Title {
                open: Cell::new(false),
                owed: Cell::new(false),
                works: Cell::new(0),
                around: Cell::new(None),
            },
            turn: Turn {
                now: AtomicU32::new(FREE),
                by: AtomicU32::new(0),
                waited: AtomicU32::new(0),
                bell: AtomicU32::new(0),
                wanted: AtomicU64::new(u64::MAX),
            },
            player: Player {
                live: Cell::new(false),
                around: Cell::new(Around { phase: None, skinning: false }),
                float: Cell::new(0),
                closed: Cell::new(false),
                looks: RefCell::new(Vec::new()),
                phase: Cell::new(None),
            },
            list: AtomicUsize::new(0),
        }
    }

    fn owes(&self) -> bool {
        self.tape.owes()
    }

    fn asked_key(&self) -> u64 {
        self.turn.key() | 1
    }

    fn begin(self: &Arc<Self>) {
        self.hold();
        self.over();
        self.tape.begin();
        live::begin(self);
        self.player.live.set(true);
        self.player.closed.set(false);
        self.player.looks.borrow_mut().clear();
        self.player.around.set(Around::default());
        self.player.phase.set(frame_chain::phase_here());
        self.let_go();
        self.title.around.set(None);
        self.title.works.set(0);
        self.title.owed.set(true);
        self.title.open.set(true);
        add(N::Lists, 1);
    }

    fn leave(&self) {
        self.title.open.set(false);
        self.end();
    }

    fn end(&self) {
        self.hold();
        self.over();
        self.let_go();
    }

    fn over(&self) {
        if self.player.live.replace(false) {
            self.tape.end();
            live::end(self);
        }
    }

    fn hold(&self) {
        loop {
            match self.turn.now.load(Acquire) {
                TAKEN => self.while_taken(),
                now if self.take(now) => return,
                _ => {}
            }
        }
    }

    fn let_go(&self) {
        frame_chain::wakes(self.turn.key());
        self.turn.now.swap(FREE, SeqCst);
        if self.turn.waited.load(SeqCst) != 0 {
            self.turn.ring();
        }
    }

    fn works(self: &Arc<Self>) {
        let works = self.title.works.get() + 1;
        self.title.works.set(works);
        if works.is_multiple_of(translators::each()) && self.turn.now.load(Relaxed) == FREE {
            self.ask();
        }
    }

    fn ask(self: &Arc<Self>) {
        if self.turn.now.compare_exchange(FREE, ASKED, SeqCst, SeqCst).is_ok() {
            translators::ask(Arc::clone(self));
            add(N::Asked, 1);
        }
    }

    fn closed(self: &Arc<Self>) {
        self.title.open.set(false);
        let works = self.title.works.get();
        counts::recorded(works);
        if works < translators::few() && self.finished_here() {
            self.title.owed.set(false);
            add(N::Few, 1);
            return;
        }
        self.ask();
    }

    fn take(&self, from: u32) -> bool {
        let taken = self.turn.now.compare_exchange(from, TAKEN, SeqCst, SeqCst).is_ok();
        if taken {
            self.turn.by.store(translators::here(), Relaxed);
        }
        taken
    }

    fn goes_first(&self) {
        if self.turn.now.load(SeqCst) == TAKEN {
            translators::goes_first(self.turn.by.load(Relaxed));
        }
    }

    fn carry_out(&self) {
        while self.play() && self.take(FREE) {}
    }

    fn play(&self) -> bool {
        let this = self.list.load(Relaxed) as This;
        let _zone = coroq_telemetry::zone!("list: carry out the title's calls");
        let _chained = frame_chain::noted(self.player.phase.get());
        let playing = Playing::enter(self);
        while unsafe { self.tape.play(this, |played| self.turn.passed(played)) } {}
        drop(playing);
        if self.player.closed.get() {
            self.over();
        }
        self.let_go();
        fence(SeqCst);
        if ends::waiting() {
            translators::look_at_the_ends();
        }
        self.owes()
    }

    fn finished_here(&self) -> bool {
        loop {
            match self.turn.now.load(Acquire) {
                TAKEN => return false,
                FREE if !self.owes() => return true,
                now => {
                    if self.take(now) {
                        counts::stack();
                        self.carry_out();
                    }
                }
            }
        }
    }

    fn finish(&self) {
        while !self.finished_here() {
            self.while_taken();
        }
        self.title.owed.set(false);
    }

    fn catch_up(self: &Arc<Self>, upto: u64) {
        let chained = frame_chain::mark();
        while self.tape.played() < upto {
            if self.turn.now.load(Acquire) == FREE {
                self.ask();
            }
            self.wait_while(upto, |now| now != FREE);
        }
        frame_chain::waited(chained, self.turn.key());
    }

    fn while_taken(&self) {
        let chained = frame_chain::mark();
        while self.turn.now.load(SeqCst) == TAKEN {
            self.wait_while(u64::MAX, |now| now == TAKEN);
        }
        frame_chain::waited(chained, self.turn.key());
    }

    fn wait_while(&self, upto: u64, busy: impl Fn(u32) -> bool) {
        let still = || busy(self.turn.now.load(SeqCst)) && self.tape.played() < upto;
        for _ in 0..SPINS {
            if !still() {
                return;
            }
            std::hint::spin_loop();
        }
        let bell = self.turn.bell.load(SeqCst);
        self.turn.waited.fetch_add(1, SeqCst);
        self.turn.wanted.fetch_min(upto, SeqCst);
        if still() {
            self.goes_first();
            wait(&self.turn.bell, bell);
        }
        self.turn.waited.fetch_sub(1, SeqCst);
    }

    fn go_on(&self) {
        let from = Instant::now();
        self.finish();
        counts::waited(N::TitleWaits, from);
    }

    fn at_once(&self, call: impl FnOnce()) {
        self.go_on();
        call();
        self.title.owed.set(true);
    }

    #[cold]
    fn go_on_at_once(&self) {
        self.go_on();
        if self.title.open.replace(false) {
            self.end();
            add(N::AtOnce, 1);
        }
    }

    fn around(&self) {
        let now = Around::now();
        if self.title.around.get().is_none_or(|was| !was.is(&now)) {
            self.title.around.set(Some(now));
            self.tape.write(set_around, now);
        }
    }
}

unsafe fn set_around(_: This, at: *const u8) -> usize {
    let around: Around = unsafe { tape::read(at) };
    around.set();
    playing().player.around.set(around);
    tape::one::<Around>()
}

fn playing<'a>() -> &'a Notes {
    unsafe { &*PLAYED.get() }
}

fn wait(at: &AtomicU32, value: u32) {
    use windows_sys::Win32::System::Threading::WaitOnAddress;
    unsafe { WaitOnAddress(at.as_ptr().cast(), (&raw const value).cast(), size_of::<u32>(), LOOK_AGAIN_MS) };
}

fn wake(at: &AtomicU32) {
    unsafe { windows_sys::Win32::System::Threading::WakeByAddressAll(at.as_ptr().cast()) };
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::for_test::until;
    use super::*;

    const NOTHING: This = std::ptr::null();

    fn made(make: impl FnOnce(*mut This) -> i32) -> This {
        let mut made = NOTHING;
        assert_eq!(make(&mut made), 0);
        made
    }

    fn method<F: Copy>(object: This, slot: usize) -> F {
        unsafe { (*object).table().add(slot).cast::<F>().read() }
    }

    fn let_go_nothing() {
        unsafe fn end(_: This) {}
        puts_off_an_end(std::ptr::null(), end, || Place::None);
    }

    #[test]
    fn the_phases_whose_lists_are_noted_are_read_from_the_switch() {
        for fast in [12, 16] {
            assert_eq!(["0", " 0 ", "off", "yes", "1,"].map(|value| Which::asked(value, fast)), [const { Which::None }; 5]);
            assert_eq!(Which::asked("1", fast), Which::Phases(vec![LIGHTING]));
            assert_eq!(Which::asked("1, 11", fast), Which::Phases(vec![1, 11]));
            assert_eq!(Which::asked("all", fast), Which::Every);
        }
    }

    #[test]
    fn the_lighting_is_noted_by_default_where_the_fast_cores_have_twelve_processors() {
        let noted = |fast| Which::asked(" ", fast) == Which::Phases(vec![LIGHTING]);
        assert_eq!([1, 6, 8, 11, 12, 16, 24, 32].map(noted), [false, false, false, false, true, true, true, true]);
    }

    #[test]
    fn the_longest_phases_after_the_lighting_are_noted_too_by_default_where_processors_are_left() {
        let more = |given, fast, all| Asked::of(given, fast, all).more;
        assert_eq!([(16, 24), (16, 32), (24, 24)].map(|(fast, all)| more(["", " "], fast, all)), [[11, 69]; 3]);
        assert!([(16, 16), (16, 23), (12, 24), (8, 32)].into_iter().all(|(fast, all)| more(["", ""], fast, all).is_empty()));
        let given = [["", "0"], ["1", ""], ["0", ""], ["all", ""], ["0", "11"], ["", "11,x"]];
        assert!(given.into_iter().all(|given| more(given, 16, 32).is_empty()));
        assert_eq!([["", "25"], ["1", "25"], ["1,11", "11,25"]].map(|given| more(given, 16, 32)), [[25]; 3]);
    }

    #[test]
    fn the_rest_is_noted_where_those_that_carry_it_out_and_those_that_record_have_an_l3_domain_of_eight_cores() {
        let rest = |value, given, [fast, all]: [usize; 2], on| Rest::of(value, &Asked::of(given, fast, all), on);
        let (unasked, eight_cores) = (["", ""], [16, 16]);
        assert_eq!(["on", "yes", "2"].map(|value| rest(value, unasked, [32, 32], eight_cores)), [Rest::NotAsked; 3]);
        assert_eq!(rest("auto", unasked, [32, 32], eight_cores), Rest::Noted);
        assert_eq!([[0, 0], [12, 12], [0, 16]].map(|on| rest(" auto", unasked, [32, 32], on)), [Rest::NoDomain; 3]);
        assert_eq!([[16, 0], [32, 0]].map(|on| rest("auto", unasked, [32, 32], on)), [Rest::RecordersStay; 2]);
        assert_eq!([[12, 12], [16, 16], [8, 32]].map(|has| rest("auto", unasked, has, eight_cores)), [Rest::LongestNot; 3]);
        assert_eq!([unasked, ["1", "11"]].map(|given| rest(" 0", given, [32, 32], eight_cores)), [Rest::AskedNot; 2]);
        assert_eq!([["1", "11"], ["", "11,69"]].map(|given| rest("auto", given, [32, 32], eight_cores)), [Rest::PhasesNamed; 2]);
        let without = [["1", ""], ["", "0"], ["0", ""], ["all", ""]];
        assert_eq!(without.map(|given| rest("1", given, [32, 32], eight_cores)), [Rest::LongestNot; 4]);
        assert_eq!([unasked, ["1", "11"]].map(|given| rest(" 1", given, [24, 24], [0, 0])), [Rest::AskedFor; 2]);
        let noted = [Rest::Noted, Rest::AskedFor];
        let not = [Rest::AskedNot, Rest::NotAsked, Rest::LongestNot, Rest::PhasesNamed, Rest::NoDomain, Rest::RecordersStay];
        let mut each = noted.into_iter().chain(not);
        assert!(each.all(|rest| rest.why().starts_with(if rest.noted() { "noted too, as " } else { "not noted, as " })));
    }

    #[test]
    fn unasked_the_rest_is_noted_only_beside_a_second_l3_domain_of_eight_cores() {
        let rest = |value, [fast, all]: [usize; 2], left| {
            Rest::of(value, &Asked::of(["", ""], fast, all), on_what_is_left([left; 2], left))
        };
        for (pc, processors, left, unasked) in [
            ("two domains of eight cores", [32, 32], 0xFFFF_0000, Rest::Noted),
            ("two domains of eight cores, the title on the second", [32, 32], 0xFFFF, Rest::Noted),
            ("two domains of eight cores, none left to others", [32, 32], 0, Rest::NoDomain),
            ("two domains of six cores", [24, 24], 0xFF_F000, Rest::NoDomain),
            ("one domain of twelve cores", [24, 24], 0, Rest::NoDomain),
            ("one domain of eight cores", [16, 16], 0, Rest::LongestNot),
            ("Intel, 8 P-cores and 16 E-cores", [16, 32], 0, Rest::NoDomain),
            ("Intel, 8 P-cores and 8 E-cores", [16, 24], 0, Rest::NoDomain),
            ("Intel, 6 P-cores and 8 E-cores", [12, 20], 0, Rest::LongestNot),
        ] {
            assert_eq!(["", "  ", "auto"].map(|value| rest(value, processors, left)), [unasked; 3], "{pc}");
            assert_eq!(rest("0", processors, left), Rest::AskedNot, "{pc}");
        }
    }

    #[test]
    fn the_rest_stays_as_it_was_where_the_recording_threads_stay_or_phases_are_named() {
        let left = 0xFFFF_0000;
        let unasked = |given, places| Rest::of("", &Asked::of(given, 32, 32), on_what_is_left(places, left));
        assert_eq!(unasked(["", ""], [left, 0]), Rest::RecordersStay);
        assert_eq!(unasked(["", ""], [0xFFFF, left]), Rest::NoDomain);
        assert_eq!(unasked(["", "11,69"], [left; 2]), Rest::PhasesNamed);
        assert_eq!([["0", ""], ["1", ""], ["all", ""], ["", "0"]].map(|given| unasked(given, [left; 2])), [Rest::LongestNot; 4]);
    }

    #[test]
    fn the_rest_stands_aside_when_coroq_flow_begins_in_mid_game_and_a_list_begun_before_ends_as_it_began() {
        use super::super::{ALLOCATOR_IIDS, LIST_IIDS, create_allocator, create_list};
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        const NAME: &str = "the_rest_stands_aside_when_coroq_flow_begins_in_mid_game_and_a_list_begun_before_ends_as_it_began";
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, false, &[("COROQ_HOST_DEVICE", "0")]);
        }
        assert!(REST_IS.set(Rest::Noted).is_ok());
        let all = |is: bool| REST.iter().all(|&id| noted(id) == Some(is));
        let first = || [1, 11, 69].map(noted);
        let others = first();
        assert!(all(true), "Indica Flow has shown no image yet");

        let running = phase(REST[0]);
        let allocator = made(|out| create_allocator(NOTHING, 0, &ALLOCATOR_IIDS[0], out));
        let list = for_test::made_as(true, || made(|out| create_list(NOTHING, 0, 0, allocator, NOTHING, &LIST_IIDS[0], out)));
        let notes = Arc::clone(of(list).expect("a list whose calls can be noted"));
        let opens = || assert_eq!(method::<extern "system" fn(This, This, This) -> i32>(list, 10)(list, allocator, NOTHING), 0);
        let calls = || (0..20).for_each(|call| method::<extern "system" fn(This, u32)>(list, 20)(list, 1 + call % 5));
        let closes = || assert_eq!(method::<extern "system" fn(This) -> i32>(list, 9)(list), 0);
        let lists = for_test::begun;
        let before = lists();
        opens();
        calls();
        assert_eq!(lists(), before + 1);

        middle_image::answered(Ok(()));
        assert!(all(false), "Indica Flow has shown its first image");
        assert_eq!(first(), others, "the lighting and the longest ones do not depend on it");
        let written = notes.tape.written();
        calls();
        assert!(notes.tape.written() > written, "a list whose calls are noted stays so until it is closed");
        closes();
        notes.finish();
        assert!(!notes.owes());
        opens();
        closes();
        assert_eq!(lists(), before + 2, "a phase ends as it began, the lists it begins afterwards too");
        drop(running);

        let running = phase(REST[0]);
        opens();
        assert_eq!(lists(), before + 2, "the calls of a phase begun while Indica Flow draws are made at once");
        assert!(until(|| !middle_image::on_the_screen()));
        assert!(all(false), "Indica Flow has only just gone");
        BESIDE_FLOW.seen_us.fetch_sub(BACK_AFTER_US, SeqCst);
        assert!(all(true) && first() == others, "Indica Flow has been gone for long enough");
        calls();
        closes();
        assert!(!notes.owes() && lists() == before + 2, "and the list begun meanwhile ends as it began");
        drop(running);

        let running = phase(REST[0]);
        opens();
        calls();
        closes();
        assert_eq!(lists(), before + 3);
        drop(running);
        notes.finish();
        assert!(!notes.owes() && SAID_ASIDE.is_completed());
    }

    #[test]
    fn the_rest_is_noted_as_before_where_coroq_flow_is_set_to_off() {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        const NAME: &str = "the_rest_is_noted_as_before_where_coroq_flow_is_set_to_off";
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, false, &[("COROQ_MIDDLE_IMAGE", "0")]);
        }
        assert!(REST_IS.set(Rest::Noted).is_ok());
        for _ in 0..100 {
            assert!(REST.iter().all(|&id| noted(id) == Some(true) && noted_now(id)));
        }
        assert!(BESIDE_FLOW.seen_us.load(SeqCst) == 0 && !SAID_ASIDE.is_completed());
        let off = BesideFlow::new();
        assert!((0..100_000).all(|second| !Rest::Noted.stands_aside(&off, || false, || second * 1_000_000)));
    }

    #[test]
    fn coroq_flow_that_comes_and_goes_every_second_moves_the_rest_once_and_asked_for_it_never_moves() {
        const SECOND: i64 = 1_000_000;
        let changes = |rest: Rest, shown: fn(i64) -> bool| {
            let beside = BesideFlow::new();
            let at = |tenth: i64| rest.stands_aside(&beside, || shown(tenth), || SECOND + tenth * SECOND / 10);
            let aside: Vec<bool> = (0..600).map(at).collect();
            (aside.windows(2).filter(|two| two[0] != two[1]).count(), aside[599])
        };
        let every_second: fn(i64) -> bool = |tenth| tenth >= 20 && tenth / 10 % 2 == 0;
        let every_nine_seconds: fn(i64) -> bool = |tenth| tenth / 90 % 2 == 1;
        let gone_after_ten_seconds: fn(i64) -> bool = |tenth| (20..100).contains(&tenth);
        assert_eq!(changes(Rest::Noted, every_second), (1, true));
        assert_eq!(changes(Rest::Noted, every_nine_seconds), (1, true));
        assert_eq!(changes(Rest::Noted, gone_after_ten_seconds), (2, false));
        assert_eq!(changes(Rest::Noted, |_| false), (0, false));
        assert!([every_second, every_nine_seconds].map(|shown| changes(Rest::AskedFor, shown)) == [(0, false); 2]);
    }

    #[test]
    fn no_phase_of_the_rest_is_noted_already_by_another_switch() {
        let first = Asked::of(["", ""], 32, 32);
        assert!(REST.iter().all(|&id| first.noted(id, |_| true).is_none()) && REST.is_sorted());
        assert_eq!([1, 11, 69].map(|id| first.noted(id, |_| true)), [Some(true); 3]);
    }

    #[test]
    fn an_object_that_ends_waits_for_the_calls_noted_before_it_and_for_no_more() {
        static ENDED: AtomicU32 = AtomicU32::new(0);
        const LATE: u32 = 2;
        unsafe fn before(_: This, _: *const u8) -> usize {
            assert!(until(|| playing().turn.waited.load(SeqCst) != 0));
            tape::one::<u64>()
        }
        unsafe fn between(_: This, _: *const u8) -> usize {
            tape::one::<u64>()
        }
        unsafe fn after(_: This, _: *const u8) -> usize {
            if !until(|| ENDED.load(SeqCst) != 0) {
                ENDED.store(LATE, SeqCst);
            }
            tape::one::<u64>()
        }
        let notes = Arc::new(Notes::new());
        notes.tape.begin();
        notes.tape.write(before, 0u64);
        let upto = notes.tape.written();
        (0..64).for_each(|_| notes.tape.write(between, 0u64));
        notes.tape.write(after, 0u64);
        let other = std::thread::spawn({
            let notes = Arc::clone(&notes);
            move || notes.take(FREE) && !notes.play()
        });
        assert!(until(|| notes.turn.now.load(SeqCst) == TAKEN));
        notes.catch_up(upto);
        assert!(notes.tape.played() >= upto && notes.owes());
        assert!(ENDED.compare_exchange(0, 1, SeqCst, SeqCst).is_ok(), "it waited for the calls noted after it too");
        assert!(other.join().unwrap() && !notes.owes());
        notes.finish();
    }

    #[test]
    fn a_thread_nobody_wakes_sees_by_itself_that_the_calls_before_are_carried_out() {
        unsafe fn play(_: This, _: *const u8) -> usize {
            tape::one::<u64>()
        }
        let notes = Arc::new(Notes::new());
        notes.tape.begin();
        notes.tape.write(play, 0u64);
        assert!(notes.take(FREE));
        let waits = std::thread::spawn({
            let notes = Arc::clone(&notes);
            move || notes.catch_up(notes.tape.written())
        });
        assert!(until(|| notes.turn.waited.load(SeqCst) != 0));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waits.is_finished() && unsafe { notes.tape.play(std::ptr::null(), |_| ()) });
        let alone = until(|| waits.is_finished());
        notes.let_go();
        waits.join().unwrap();
        assert!(alone, "it slept until it was woken, long after the calls it waited for");
    }

    #[test]
    fn the_chain_goes_back_from_a_submission_to_the_phase_that_noted_its_calls() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const NOTES: Duration = Duration::from_millis(30);
        const CARRIES_OUT: Duration = Duration::from_millis(20);
        static BEGUN: AtomicU32 = AtomicU32::new(0);
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_chain_goes_back_from_a_submission_to_the_phase_that_noted_its_calls", false);
        }
        unsafe fn play(_: This, _: *const u8) -> usize {
            BEGUN.store(1, SeqCst);
            until(|| playing().turn.waited.load(SeqCst) != 0);
            std::thread::sleep(CARRIES_OUT);
            tape::one::<u64>()
        }
        unsafe { std::env::set_var("COROQ_FRAME_CHAIN", "1") };
        assert!(translators::there_are());
        let notes = Arc::new(Notes::new());
        let scene = || {
            BEGUN.store(0, SeqCst);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let _phase = frame_chain::phase(1, 0);
                    notes.begin();
                    std::thread::sleep(NOTES);
                    notes.tape.write(play, 0u64);
                    notes.ask();
                });
                assert!(until(|| BEGUN.load(SeqCst) != 0));
                notes.finish();
            });
        };
        frame_chain::chain_for_test(scene, &[("noted calls of phase 1", 19.0), ("phase 1", 29.0)]);
    }

    #[test]
    fn a_slow_thread_that_ends_objects_carries_out_no_call_and_holds_no_submission_back() {
        const LISTS: u32 = 400;
        const ENDS: u32 = 40;
        const ASIDE: Duration = Duration::from_secs(4);
        static BY_THE_SLOW: AtomicU32 = AtomicU32::new(0);
        thread_local!(static SLOW: Cell<bool> = const { Cell::new(false) });
        unsafe fn play(_: This, _: *const u8) -> usize {
            if SLOW.get() && BY_THE_SLOW.fetch_add(1, SeqCst) == 0 {
                std::thread::sleep(ASIDE);
            }
            (0..200).for_each(|_| std::hint::spin_loop());
            tape::one::<u64>()
        }
        unsafe fn last(this: This, at: *const u8) -> usize {
            playing().player.closed.set(true);
            unsafe { play(this, at) }
        }
        assert!(translators::there_are());
        let (notes, over, ends) = (Arc::new(Notes::new()), AtomicU32::new(0), AtomicU32::new(0));
        let (start, mut list, mut longest) = (Instant::now(), 0, Duration::ZERO);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                SLOW.set(true);
                while over.load(SeqCst) == 0 {
                    let (seen, written) = (counts::of(N::Ends), notes.tape.written());
                    before_an_end();
                    assert!(notes.tape.played() >= written, "an object ended before the calls that were noted by then");
                    ends.fetch_add(u32::from(counts::of(N::Ends) > seen), SeqCst);
                }
            });
            while (list < LISTS || ends.load(SeqCst) < ENDS) && start.elapsed() < Duration::from_secs(60) {
                notes.begin();
                for note in 0..list % 97 {
                    notes.tape.write(play, 0u64);
                    if note % 16 == list % 16 {
                        notes.ask();
                    }
                }
                notes.tape.write(last, 0u64);
                let from = Instant::now();
                notes.finish();
                longest = longest.max(from.elapsed());
                list += 1;
            }
            over.store(1, SeqCst);
        });
        println!("{list} lists, the longest wait of a submission {longest:?}; {ends:?} ends waited for noted calls");
        assert_eq!(BY_THE_SLOW.load(SeqCst), 0, "the slow thread carried calls out itself; a submission waited {longest:?}");
        assert!(longest < ASIDE / 2 && ends.load(SeqCst) >= ENDS, "a submission waited {longest:?}; {ends:?} ends waited");
        assert!(!notes.owes() && notes.turn.now.load(SeqCst) == FREE);
    }

    #[test]
    fn a_list_begins_and_ends_while_another_thread_looks_at_those_there_are() {
        let notes = Arc::new(Notes::new());
        let among = |lists: &[Arc<Notes>]| lists.iter().any(|of| Arc::ptr_eq(of, &notes));
        let before = live::now();
        notes.begin();
        let during = live::now();
        notes.end();
        assert_eq!([&before, &during, &live::now()].map(|lists| among(lists)), [false, true, false]);
    }

    #[test]
    fn a_list_let_go_by_two_threads_at_once_leaves_no_call_behind() {
        use super::super::{ALLOCATOR_IIDS, LIST_IIDS, create_allocator, create_list};
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const LISTS: usize = 1000;
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_list_let_go_by_two_threads_at_once_leaves_no_call_behind", false);
        }
        fn let_go(list: usize, at: Instant) {
            while Instant::now() < at {
                std::hint::spin_loop();
            }
            method::<extern "system" fn(This) -> u32>(list as This, 2)(list as This);
        }
        for (name, value) in [("COROQ_HOST_DEVICE", "0"), ("COROQ_LIST_NOTES_FEW", "0")] {
            unsafe { std::env::set_var(name, value) };
        }
        for_test::here(true);
        let allocator = made(|out| create_allocator(NOTHING, 0, &ALLOCATOR_IIDS[0], out));
        let (to_the_other, lists) = std::sync::mpsc::channel();
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || lists.iter().for_each(|(list, at)| {
            let_go(list, at);
            tell.send(()).unwrap();
        }));
        let mut owed = 0;
        for number in 1..=LISTS {
            let list = for_test::made_as(true, || made(|out| create_list(NOTHING, 0, 0, allocator, NOTHING, &LIST_IIDS[0], out)));
            assert_eq!(method::<extern "system" fn(This, This, This) -> i32>(list, 10)(list, allocator, NOTHING), 0);
            for call in 0..40 {
                method::<extern "system" fn(This, u32)>(list, 20)(list, 1 + call % 5);
            }
            assert_eq!(method::<extern "system" fn(This) -> i32>(list, 9)(list), 0);
            let notes = Arc::clone(of(list).expect("a list whose calls are noted"));
            crate::device::object::add_ref(list);
            let at = Instant::now() + Duration::from_micros(50);
            to_the_other.send((list as usize, at)).unwrap();
            owed += usize::from(notes.owes());
            let_go(list as usize, at);
            told.recv().unwrap();
            let live = live::now().iter().any(|of| Arc::ptr_eq(of, &notes));
            assert!(!live && !notes.owes(), "list {number} of {LISTS} is gone, and calls noted on it are still to be carried out");
        }
        println!("{owed} of {LISTS} lists still had noted calls to be carried out when they were let go");
        assert!(owed > LISTS / 4);
    }

    #[test]
    fn what_is_left_of_a_stack_is_less_than_the_whole() {
        let [left, whole] = std::thread::Builder::new().stack_size(1 << 20).spawn(counts::stack_left).unwrap().join().unwrap();
        assert!(left > whole / 2 && left < whole && whole >= 1 << 20, "{left} of {whole}");
    }

    #[test]
    fn a_list_is_begun_again_only_while_no_other_thread_has_its_turn() {
        const LISTS: u64 = 20_000;
        static NEXT: AtomicU64 = AtomicU64::new(0);
        unsafe fn play(_: This, at: *const u8) -> usize {
            let number: u64 = unsafe { tape::read(at) };
            NEXT.compare_exchange(number, number + 1, SeqCst, SeqCst).expect("each call once, in the order of the title");
            tape::one::<u64>()
        }
        unsafe fn last(this: This, at: *const u8) -> usize {
            playing().player.closed.set(true);
            unsafe { play(this, at) }
        }
        let (notes, over, mut number) = (Arc::new(Notes::new()), AtomicU32::new(0), 0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while over.load(SeqCst) == 0 {
                    if notes.take(FREE) {
                        notes.play();
                    }
                }
            });
            for list in 0..LISTS {
                notes.begin();
                for _ in 0..list % 4 {
                    notes.tape.write(play, number);
                    number += 1;
                }
                notes.tape.write(last, number);
                number += 1;
                notes.finish();
                assert_eq!(NEXT.load(SeqCst), number);
            }
            over.store(1, SeqCst);
        });
        assert!(!notes.owes() && notes.turn.now.load(SeqCst) == FREE);
    }

    #[test]
    fn a_wait_longer_than_five_milliseconds_is_counted_with_those_of_who_waited() {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        let counted = |who, long| {
            let before = counts::of(long);
            counts::waited(who, Instant::now() - Duration::from_millis(6));
            counts::of(long) > before
        };
        for (who, long) in [(N::SubmitWaits, N::SubmitLong), (N::TitleWaits, N::TitleLong), (N::Ends, N::EndLong)] {
            assert!(counted(who, long));
        }
        let below = move || {
            assert!(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) } != 0);
            counted(N::Ends, N::EndBelowLong) && counted(N::SubmitWaits, N::SubmitLong)
        };
        assert!(std::thread::spawn(below).join().unwrap());
    }

    #[test]
    fn a_phase_is_found_by_the_name_it_was_recorded_with() {
        let names = ["phase 1: lighting", "phase 11", "phase 12: hair", "phase x", "lighting", "phase 1"];
        assert_eq!(names.map(|name| number(Some(name))), [Some(1), Some(11), Some(12), None, None, Some(1)]);
        assert_eq!(number(None), None);
    }

    #[test]
    fn more_phases_are_noted_beside_the_first_ones_by_turns_of_their_own() {
        let asked = |which: &str, more: &str| Asked::of([which, more], 0, 0);
        let of = |asked: &Asked, first: bool, more: bool| {
            let on = |turns: &Turns| if std::ptr::eq(turns, &TURNS) { first } else { more };
            [1, 11, 69, 25].map(|id| asked.noted(id, on))
        };
        let both = asked("1", " 11, 69,1");
        assert_eq!(both.more, [11, 69]);
        assert_eq!(of(&both, true, true), [Some(true), Some(true), Some(true), None]);
        assert_eq!(of(&both, true, false), [Some(true), Some(false), Some(false), None]);
        assert_eq!(of(&both, false, true), [Some(false), Some(true), Some(true), None]);
        assert!(both.many() && asked("all", "").many() && !asked("1", "").many());
        let alone = ["0", "all"].map(|which| asked(which, "11")).into_iter().chain(["", "0", "all", "x"].map(|more| asked("1", more)));
        assert!(alone.into_iter().all(|asked| asked.more.is_empty() && of(&asked, true, true)[1].is_none()));
    }

    #[test]
    fn objects_that_end_are_counted_while_a_chosen_phase_runs_and_only_then() {
        let counted = || [N::EndedNotedHere, N::EndedDirectHere].map(counts::of);
        let mut seen = counted();
        for (phase, noted, direct) in [(None, 0, 0), (Some(true), 1, 0), (Some(false), 0, 1), (None, 0, 0)] {
            let running = Phase::of(phase);
            assert_eq!(HERE.get(), phase == Some(true));
            let_go_nothing();
            drop(running);
            let_go_nothing();
            seen = [seen[0] + noted, seen[1] + direct];
            assert_eq!(counted(), seen);
        }
        assert!(!HERE.get() && INSIDE.iter().all(|inside| inside.load(Relaxed) == 0));
    }
}
