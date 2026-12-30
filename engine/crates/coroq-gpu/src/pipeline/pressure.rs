use crate::memory::commit::{self, MB_PER_WORKER};
use crate::submission::indirect::unwritten::Hold;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

mod paging;

const RESERVE_MB: u64 = 4096;
const IMMEDIATE_MB: u64 = 1536;
const POLL: Duration = Duration::from_millis(100);
const MAX_PAUSE: Duration = Duration::from_secs(5);
const FOR_BAKES_MB: u64 = 768;
const FOR_DRAWS_MOST: usize = 2;
const DRAWS_FLOOR_MB: u64 = 1024;

fn draws_floor_mb() -> u64 {
    static MB: OnceLock<u64> = OnceLock::new();
    *MB.get_or_init(|| floor_of(std::env::var("COROQ_COMPILE_FOR_DRAWS_FLOOR_MB").ok().as_deref()))
}

fn floor_of(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse().ok()).filter(|&mb| mb > 0).unwrap_or(DRAWS_FLOOR_MB)
}

fn draws_kept(margin: u64) -> usize {
    match margin.checked_sub(IMMEDIATE_MB) {
        None => 1,
        Some(over) => (1 + (over / MB_PER_WORKER) as usize).min(FOR_DRAWS_MOST),
    }
}

fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn for_draws_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled(std::env::var("COROQ_COMPILE_FOR_DRAWS").ok().as_deref());
        tracing::info!(
            target: coroq_base::logging::PRECOMPILE,
            on,
            "pipeline compilation memory: under {RESERVE_MB} MB of margin, one compile is kept for the pipelines a \
             draw or a dispatch waits for while the margin holds {} MB and {FOR_DRAWS_MOST} from {} MB, and one for a \
             one-time bake while it holds {FOR_BAKES_MB} MB (COROQ_COMPILE_FOR_DRAWS=0: none; \
             COROQ_COMPILE_FOR_DRAWS_FLOOR_MB: the first one's floor)",
            draws_floor_mb(),
            IMMEDIATE_MB + MB_PER_WORKER
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum For {
    Background,
    Draw,
    Bake,
}

pub(crate) fn page_file_growth_mb() -> u64 {
    paging::growth_mb()
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        enabled(
            std::env::var("COROQ_COMPILE_COMMIT_GUARD")
                .ok()
                .as_deref(),
        )
    })
}

const EIGHT_UP_TO_MB: u64 = 32 * 1024 + 512;

static PREPARING: AtomicBool = AtomicBool::new(false);

pub(super) fn for_preparation() {
    PREPARING.store(true, Ordering::Relaxed);
}

fn eight_up_to_mb() -> u64 {
    static MB: OnceLock<u64> = OnceLock::new();
    *MB.get_or_init(|| up_to_of(std::env::var("COROQ_COMPILE_EIGHT_UP_TO_MB").ok().as_deref()))
}

fn up_to_of(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(EIGHT_UP_TO_MB)
}

fn maximum(total_mb: u64) -> usize {
    maximum_up_to(total_mb, if PREPARING.load(Ordering::Relaxed) { 0 } else { eight_up_to_mb() })
}

fn maximum_up_to(total_mb: u64, held_up_to_mb: u64) -> usize {
    if total_mb <= held_up_to_mb { 8 } else { 32 }
}

pub(super) fn workers(count: usize) -> usize {
    if on() {
        count.min(maximum(commit::room().total_mb))
    } else {
        count
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    total: u64,
    ram: u64,
    ram_weight: u64,
    ram_measured: bool,
    address: u64,
    margin: u64,
    growth: u64,
}

impl Sample {
    fn read() -> Self {
        let (room, address, ceiling) = commit::compile_room();
        let sample = Self::from_room(room, super::make::ram_weight(), address, ceiling, paging::growth_mb);
        Self { ram_measured: super::offline::by_measure(), ..sample }
    }

    fn from_room(
        room: commit::Room,
        ram_weight: u64,
        address: u64,
        ceiling: u64,
        growth: impl FnOnce() -> u64,
    ) -> Self {
        let margin = room.margin_mb.min(ceiling);
        let growth = if (IMMEDIATE_MB..RESERVE_MB).contains(&margin) && ceiling >= RESERVE_MB {
            growth().min(ceiling.saturating_sub(margin))
        } else {
            0
        };
        Self {
            total: room.total_mb,
            ram: room.available_mb,
            ram_weight,
            ram_measured: false,
            address,
            margin,
            growth,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Deferred,
    Serial,
    Limited,
    Normal,
}

#[derive(Default)]
struct State {
    held: bool,
    paused: Option<Instant>,
    paused_draws: Option<Instant>,
    last: Option<(Instant, Mode, usize)>,
    for_draws: usize,
    for_bakes: usize,
    let_go: Duration,
    let_go_said: Option<Instant>,
}

impl State {
    fn step(&mut self, s: Sample, now: Instant) -> (Mode, usize) {
        if let (Some((before, _, _)), Some(at)) = (self.last, self.paused_draws) {
            self.let_go += now.saturating_duration_since(before.max(at + MAX_PAUSE));
        }
        let ram = s.ram.saturating_mul(s.ram_weight);
        let shared = if s.ram_measured { u64::MAX } else { ram };
        let free = s.address.min(shared).min(s.margin);
        self.held = if self.held { free <= 3072 } else { free < 2048 };
        let (mode, slots) = if s.total == 0
            || s.margin < IMMEDIATE_MB
            || s.margin.saturating_add(s.growth) < RESERVE_MB
        {
            (Mode::Deferred, 0)
        } else if ram < 1024 || s.address < 1024 || s.margin < RESERVE_MB {
            (Mode::Serial, 1)
        } else {
            let spare = s.margin.saturating_sub(RESERVE_MB);
            let slots = (spare.min(shared).min(s.address) / MB_PER_WORKER).max(1) as usize;
            let cap = maximum(s.total);
            if self.held || slots < cap {
                (Mode::Limited, slots.min(if self.held { 2 } else { cap }))
            } else {
                (Mode::Normal, cap)
            }
        };
        let room = s.total != 0 && ram >= 1024 && s.address >= 1024 && for_draws_on();
        let for_draws = if slots == 0 && room && s.margin >= draws_floor_mb().min(IMMEDIATE_MB) {
            draws_kept(s.margin)
        } else {
            slots
        };
        let for_bakes = if for_draws == 0 && room && s.margin >= FOR_BAKES_MB { 1 } else { for_draws };
        if slots == 0 {
            self.paused.get_or_insert(now);
        } else {
            self.paused = None;
        }
        if for_draws == 0 {
            self.paused_draws.get_or_insert(now);
        } else {
            self.paused_draws = None;
        }
        (self.for_draws, self.for_bakes) = (for_draws, for_bakes);
        self.last = Some((now, mode, slots));
        (mode, slots)
    }

    fn said_let_go(&mut self, now: Instant) -> Option<(Duration, Duration)> {
        let said = *self.let_go_said.get_or_insert(now);
        let over = now.saturating_duration_since(said);
        if over < Duration::from_secs(60) {
            return None;
        }
        let let_go = std::mem::take(&mut self.let_go);
        self.let_go_said = Some(now);
        (!let_go.is_zero()).then_some((let_go, over))
    }

    fn kept(&self, slots: usize, asked: For) -> usize {
        match asked {
            For::Background => slots,
            For::Draw => slots.max(self.for_draws),
            For::Bake => slots.max(self.for_bakes),
        }
    }

    fn expired(&self, now: Instant) -> bool {
        self.paused_draws
            .is_some_and(|at| now.saturating_duration_since(at) >= MAX_PAUSE)
    }

    fn background_expired(&self, now: Instant) -> bool {
        self.paused
            .is_some_and(|at| now.saturating_duration_since(at) >= MAX_PAUSE)
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    held: false,
    paused: None,
    paused_draws: None,
    last: None,
    for_draws: 0,
    for_bakes: 0,
    let_go: Duration::ZERO,
    let_go_said: None,
});

fn measure(fresh: bool) -> usize {
    let now = Instant::now();
    if !fresh && let Some(n) = recent(now) {
        return n;
    }
    let sample = Sample::read();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, _, slots)) = state.last
        && at > now
    {
        return slots;
    }
    let kept_before = (state.for_draws, state.for_bakes);
    let before = state.last.map(|(_, mode, slots)| (mode, kept_before.0 > slots || kept_before.1 > slots));
    let (mode, slots) = state.step(sample, now);
    let (for_draws, for_bakes) = (state.for_draws, state.for_bakes);
    let let_go = state.said_let_go(now);
    NONE_FOR_DRAWS.set(state.paused_draws.is_some());
    drop(state);
    if let Some((let_go, over)) = let_go {
        tracing::info!(
            target: coroq_base::logging::PRECOMPILE,
            let_go_s = let_go.as_secs_f32(),
            over_s = over.as_secs(),
            "pipeline compilation memory: draws and dispatches whose pipeline was not made were let go (the margin left \
             no compile for them for {} s or more)",
            MAX_PAUSE.as_secs()
        );
    }
    if before != Some((mode, for_draws > slots || for_bakes > slots)) {
        tracing::info!(target: coroq_base::logging::PRECOMPILE, ?mode, slots, for_draws, for_bakes, ?sample,
            "pipeline compilation memory");
    }
    slots
}

static NONE_FOR_DRAWS: Hold = Hold::new();

pub(super) fn look_again() {
    if NONE_FOR_DRAWS.held() {
        measure(false);
    }
}

fn recent(now: Instant) -> Option<usize> {
    let (at, _, slots) = STATE.lock().unwrap_or_else(|e| e.into_inner()).last?;
    (now.saturating_duration_since(at) < POLL).then_some(slots)
}

pub(super) fn limit() -> usize {
    if on() { measure(false) } else { usize::MAX }
}

#[cfg(test)]
thread_local! {
    static ROOM_FOR: Cell<Option<usize>> = const { Cell::new(None) };
}

#[cfg(test)]
pub(super) fn room_for(programs: Option<usize>) {
    ROOM_FOR.set(programs);
}

pub(super) fn driver_limit() -> Option<usize> {
    let asked = MADE_FOR.get();
    #[cfg(test)]
    if let Some(programs) = ROOM_FOR.get() {
        room_for(Some(programs.saturating_sub(1)));
        return Some(programs);
    }
    on().then(|| {
        let slots = measure(true);
        STATE.lock().unwrap_or_else(|e| e.into_inner()).kept(slots, asked)
    })
}

pub(super) fn limit_for(asked: For) -> usize {
    if !on() {
        return usize::MAX;
    }
    let slots = measure(false);
    STATE.lock().unwrap_or_else(|e| e.into_inner()).kept(slots, asked)
}

pub(super) fn bake_room() -> bool {
    limit_for(For::Bake) > 0
}

fn recent_for(now: Instant, asked: For) -> Option<usize> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (at, _, slots) = state.last?;
    (now.saturating_duration_since(at) < POLL).then(|| state.kept(slots, asked))
}

pub(super) fn take_for<T>(
    asked: For,
    allowed: usize,
    pop: impl FnOnce() -> Option<T>,
) -> Result<Option<(T, Permit<'static>)>, Blocked> {
    if !on() {
        return Ok(pop().map(|item| (item, Permit(None))));
    }
    let limit = allowed.min(recent_for(Instant::now(), asked).ok_or(Blocked::Refresh)?);
    reserve(&ACTIVE, limit, pop)
}

thread_local! {
    static MADE_FOR: Cell<For> = const { Cell::new(For::Background) };
}

pub(super) struct MadeFor(For);

impl MadeFor {
    pub(super) fn begin(asked: For) -> Self {
        MadeFor(MADE_FOR.replace(asked))
    }
}

impl Drop for MadeFor {
    fn drop(&mut self) {
        MADE_FOR.set(self.0);
    }
}

pub(super) fn set_made_for(asked: For) {
    MADE_FOR.set(asked);
}

pub(super) fn expired() -> bool {
    on() && STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .expired(Instant::now())
}

pub(super) fn background_expired() -> bool {
    on() && STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .background_expired(Instant::now())
}

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Permit<'a>(Option<&'a AtomicUsize>);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if let Some(active) = self.0 {
            active.fetch_sub(1, Ordering::Release);
        }
    }
}

#[derive(Debug)]
pub(super) enum Blocked {
    Refresh,
    Full,
}

fn reserve<T>(
    active: &AtomicUsize,
    allowed: usize,
    pop: impl FnOnce() -> Option<T>,
) -> Result<Option<(T, Permit<'_>)>, Blocked> {
    active
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |busy| {
            (busy < allowed).then_some(busy + 1)
        })
        .map_err(|_| Blocked::Full)?;
    let permit = Permit(Some(active));
    Ok(pop().map(|item| (item, permit)))
}

pub(super) fn take<T>(
    allowed: usize,
    pop: impl FnOnce() -> Option<T>,
) -> Result<Option<(T, Permit<'static>)>, Blocked> {
    if !on() {
        return Ok(pop().map(|item| (item, Permit(None))));
    }
    let limit = allowed.min(recent(Instant::now()).ok_or(Blocked::Refresh)?);
    reserve(&ACTIVE, limit, pop)
}

thread_local! {
    static DEFERRED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn defer() -> windows::core::Error {
    DEFERRED.set(true);
    super::guard::stop();
    windows::core::Error::from(windows::Win32::Foundation::E_ABORT)
}

pub(super) fn deferred() -> bool {
    DEFERRED.get()
}

pub(super) fn put_off(e: &windows::core::Error) -> bool {
    deferred() && e.code() == windows::Win32::Foundation::E_ABORT
}

pub(super) fn take_deferred() -> bool {
    DEFERRED.replace(false)
}

#[cfg(test)]
mod kept_for_draws {
    use super::*;

    fn sample(margin: u64, ram: u64) -> Sample {
        Sample { total: 48 * 1024, ram, ram_weight: 1, ram_measured: false, address: 1 << 30, margin, growth: 0 }
    }

    #[test]
    fn eight_compiles_are_the_most_up_to_the_memory_asked_for() {
        let most = |total_gb: u64, asked| maximum_up_to(total_gb * 1024, up_to_of(asked));
        assert_eq!([16, 24, 32, 48].map(|gb| most(gb, None)), [8, 8, 8, 32]);
        assert_eq!([16, 24, 32, 48].map(|gb| most(gb, Some(" 25088 "))), [8, 8, 32, 32]);
        assert_eq!([16, 32, 48].map(|gb| most(gb, Some("0"))), [32; 3]);
        assert_eq!(up_to_of(Some("some")), EIGHT_UP_TO_MB);
    }

    #[test]
    fn where_the_threads_follow_what_a_compile_takes_the_ram_only_stops_them_short_of_a_gigabyte() {
        let now = Instant::now();
        let slots = |ram, ram_measured| State::default().step(Sample { ram_measured, ..sample(15 * 1024, ram) }, now);
        assert_eq!(slots(4300, false), (Mode::Limited, 8));
        assert_eq!(slots(2500, false), (Mode::Limited, 4));
        assert_eq!(slots(1800, false), (Mode::Limited, 2));
        let by_margin = slots(30 * 1024, false);
        assert_eq!(by_margin, (Mode::Limited, 22));
        for ram in [4300, 2500, 1800, 1024] {
            assert_eq!(slots(ram, true), by_margin, "{ram} MB free");
        }
        for measured in [false, true] {
            assert_eq!(slots(1023, measured), (Mode::Serial, 1));
        }
        let short_of_commit = State::default().step(Sample { ram_measured: true, ..sample(5 * 1024, 4300) }, now);
        assert_eq!(short_of_commit, (Mode::Limited, 2));
    }

    #[test]
    fn under_the_reserve_without_growth_draws_keep_compiles() {
        let now = Instant::now();
        let mut state = State::default();
        let (mode, slots) = state.step(sample(4067, 30 * 1024), now);
        assert_eq!((mode, slots), (Mode::Deferred, 0));
        assert_eq!(state.kept(slots, For::Background), 0);
        assert_eq!(state.kept(slots, For::Draw), FOR_DRAWS_MOST);
        assert_eq!(state.kept(slots, For::Bake), FOR_DRAWS_MOST);
        assert!(!state.expired(now + MAX_PAUSE));
        let (_, slots) = state.step(sample(1600, 30 * 1024), now);
        assert_eq!(state.kept(slots, For::Draw), 1);
    }

    #[test]
    fn background_waits_keep_their_own_timer_while_draws_go_on() {
        let now = Instant::now();
        let mut state = State::default();
        let _ = state.step(sample(4067, 30 * 1024), now);
        assert!(state.background_expired(now + MAX_PAUSE));
        assert!(!state.expired(now + MAX_PAUSE));
        let _ = state.step(sample(8000, 30 * 1024), now + Duration::from_secs(6));
        assert!(!state.background_expired(now + Duration::from_secs(12)));
        assert!(!state.expired(now + Duration::from_secs(12)));
        let _ = state.step(sample(1000, 30 * 1024), now + Duration::from_secs(13));
        assert!(state.background_expired(now + Duration::from_secs(18)));
        assert!(state.expired(now + Duration::from_secs(18)));
    }

    #[test]
    fn a_draw_keeps_one_compile_from_a_gigabyte_of_margin() {
        let now = Instant::now();
        let mut state = State::default();
        let (_, slots) = state.step(sample(1362, 30 * 1024), now);
        assert_eq!(state.kept(slots, For::Draw), 1);
        assert_eq!(state.kept(slots, For::Background), 0);
        assert!(!state.expired(now + MAX_PAUSE));
        assert_eq!(draws_kept(1024), 1);
        assert_eq!(draws_kept(2048), FOR_DRAWS_MOST);
        assert_eq!(floor_of(None), DRAWS_FLOOR_MB);
        assert_eq!(floor_of(Some("1536")), 1536);
        assert_eq!(floor_of(Some("0")), DRAWS_FLOOR_MB);
    }

    #[test]
    fn under_the_immediate_floor_only_bakes_go_on_then_nothing() {
        let now = Instant::now();
        let mut state = State::default();
        let (_, slots) = state.step(sample(1000, 30 * 1024), now);
        assert_eq!(state.kept(slots, For::Draw), 0);
        assert_eq!(state.kept(slots, For::Bake), 1);
        assert!(state.expired(now + MAX_PAUSE));
        let (_, slots) = state.step(sample(700, 30 * 1024), now);
        assert_eq!(state.kept(slots, For::Bake), 0);
    }

    #[test]
    fn short_of_memory_nothing_is_kept() {
        let now = Instant::now();
        let mut state = State::default();
        let (_, slots) = state.step(sample(4067, 900), now);
        assert_eq!(state.kept(slots, For::Draw), 0);
        assert_eq!(state.kept(slots, For::Bake), 0);
        assert!(state.expired(now + MAX_PAUSE));
    }

    #[test]
    fn the_let_go_time_is_said_once_a_minute() {
        let now = Instant::now();
        let mut state = State::default();
        let _ = state.step(sample(1000, 30 * 1024), now);
        assert!(state.said_let_go(now).is_none());
        let _ = state.step(sample(1000, 30 * 1024), now + Duration::from_secs(20));
        let _ = state.step(sample(1000, 30 * 1024), now + Duration::from_secs(61));
        let (let_go, over) = state.said_let_go(now + Duration::from_secs(61)).expect("a minute with draws let go");
        assert_eq!((let_go, over), (Duration::from_secs(56), Duration::from_secs(61)));
        let _ = state.step(sample(4067, 30 * 1024), now + Duration::from_secs(62));
        let (let_go, _) = state.said_let_go(now + Duration::from_secs(125)).expect("let go until the margin came back");
        assert_eq!(let_go, Duration::from_secs(1));
        let _ = state.step(sample(4067, 30 * 1024), now + Duration::from_secs(130));
        assert!(state.said_let_go(now + Duration::from_secs(190)).is_none(), "nothing let go: nothing said");
    }

    #[test]
    fn over_the_reserve_draws_count_on_the_slots() {
        let now = Instant::now();
        let mut state = State::default();
        let (mode, slots) = state.step(sample(8000, 30 * 1024), now);
        assert_eq!(mode, Mode::Limited);
        assert_eq!(state.kept(slots, For::Draw), slots);
        assert_eq!(state.kept(slots, For::Bake), slots);
        assert!(!state.expired(now + MAX_PAUSE));
        assert!(!state.background_expired(now + MAX_PAUSE));
    }
}
