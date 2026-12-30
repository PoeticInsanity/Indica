use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

use crate::diag::turns::Turns;
use crate::memory::shadow::Shadow;

#[inline]
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_BUFFER_AHEAD").is_none_or(|v| v.to_string_lossy().trim() != "0");
        tracing::info!(on, "buffer view copies made ahead of the draw on a worker thread (COROQ_BUFFER_AHEAD; 0 turns it off)");
        on
    })
}

const PER_ITEM: &str = "COROQ_CLOCK_PER_ITEM";

fn per_item() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(PER_ITEM);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(PER_ITEM).is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "buffer views: the clock is read {} ({PER_ITEM}=1: for each view)",
            if on { "for each view, as before" } else { "only where its answer is used" }
        );
        on
    });
    on && TURNS.on()
}

#[inline]
fn timed() -> bool {
    tracing::enabled!(tracing::Level::DEBUG) || per_item()
}

fn loading_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on() && std::env::var("COROQ_BUFFER_AHEAD_LOADING").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "buffer view copies made ahead while the title loads: {} (COROQ_BUFFER_AHEAD_LOADING=1 turns it on)",
            if on {
                format!(
                    "all of them, {LOADING_COPIES} every {} ms at most, up to {} MB before the first pass over the heap",
                    LOADING_TURN.as_millis(),
                    LOADING_BYTES_MOST >> 20
                )
            } else {
                format!("{FRAME_COPIES} a frame, the pass over the heap makes the others")
            }
        );
        on
    })
}

const REHAND_MS: u128 = 2_000;
const TICKS_OFF_MOST_MS: u64 = 100;
const MOST_NOTED: usize = 32_768;
const MOST_QUEUED: usize = 16_384;
const WORKER_BATCH: usize = 64;
const FRAME_BYTES: u64 = 64 << 20;
const FRAME_COPIES: u64 = 128;
const IDLE_BYTES_MOST: u64 = 128 << 20;
const AGE_FRAMES: u64 = 300;
const SLOW_NS: u64 = 1_000_000;
const LOADING_AFTER: u64 = 30;
const LOADING_TURN: Duration = Duration::from_millis(16);
const LOADING_COPIES: u64 = 64;
const LOADING_BYTES: u64 = 16 << 20;
const LOADING_BYTES_MOST: u64 = 256 << 20;

#[derive(Clone, Copy)]
enum C {
    Handed,
    HandedBytes,
    InHeap,
    QueueDrops,
    NotesCleared,
    Made,
    MadeBytes,
    MadeNs,
    FoundMade,
    NoCopy,
    SkipFrame,
    SkipIdle,
    Used,
    NeverAged,
    NeverLetGo,
    SlowFetch,
    SlowFetchNs,
}
const N: usize = C::SlowFetchNs as usize + 1;
static COUNTS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static MADE_LONGEST: AtomicU64 = AtomicU64::new(0);

#[inline]
fn add(c: C, n: u64) {
    COUNTS[c as usize].fetch_add(n, Relaxed);
}

struct Note {
    end: u64,
    first: Instant,
    ticks: u64,
    copy: Option<Weak<Shadow>>,
}

fn ticks_now() -> u64 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }
}

fn lately_for_sure(age: u64) -> Option<bool> {
    const REHAND: u64 = REHAND_MS as u64;
    if age + TICKS_OFF_MOST_MS <= REHAND {
        Some(true)
    } else if age >= REHAND + TICKS_OFF_MOST_MS {
        Some(false)
    } else {
        None
    }
}

impl Note {
    fn lately(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.first).as_millis() < REHAND_MS
    }

    fn lately_at(&self, ticks: u64) -> bool {
        lately_for_sure(ticks.saturating_sub(self.ticks)).unwrap_or_else(|| self.lately(Instant::now()))
    }

    fn alive(&self, now: Instant) -> bool {
        self.copy.as_ref().is_some_and(|w| w.strong_count() > 0) || self.lately(now)
    }
}

static NOTED: RwLock<BTreeMap<u64, Note>> = RwLock::new(BTreeMap::new());

struct Ahead {
    copy: Weak<Shadow>,
    bytes: u64,
    frame: u64,
}
static AHEAD: Mutex<Option<HashMap<usize, Ahead>>> = Mutex::new(None);
static AHEAD_N: AtomicU64 = AtomicU64::new(0);
static IDLE_BYTES: AtomicU64 = AtomicU64::new(0);

static QUEUE: Mutex<VecDeque<(u64, u64)>> = Mutex::new(VecDeque::new());
static WAKE: Condvar = Condvar::new();

thread_local! {
    static CREATED: Cell<bool> = const { Cell::new(false) };
}

#[inline]
pub(crate) fn creating() {
    CREATED.set(true);
}

pub(crate) fn written(address: u64, len: u64) {
    if address == 0 || len == 0 || crate::tape::replaying() {
        return;
    }
    let Some(end) = address.checked_add(len) else { return };
    let asked = per_item().then(Instant::now);
    let ticks = if asked.is_none() { ticks_now() } else { 0 };
    let lately = |n: &Note| asked.map_or_else(|| n.lately_at(ticks), |now| n.lately(now));
    if NOTED.read().unwrap_or_else(|e| e.into_inner()).get(&address).is_some_and(|n| n.end == end && lately(n)) {
        return;
    }
    let (now, ticks) = (asked.unwrap_or_else(Instant::now), ticks_now());
    {
        let mut noted = NOTED.write().unwrap_or_else(|e| e.into_inner());
        if noted.get(&address).is_some_and(|n| n.end == end && n.lately(now)) {
            return;
        }
        if noted.len() >= MOST_NOTED {
            noted.retain(|_, n| n.alive(now));
            if noted.len() >= MOST_NOTED {
                noted.clear();
                add(C::NotesCleared, 1);
            }
        }
        noted.insert(address, Note { end, first: now, ticks, copy: None });
    }
    if crate::memory::regions::in_graphics_heap(address as usize, end as usize) {
        add(C::InHeap, 1);
        return;
    }
    add(C::Handed, 1);
    add(C::HandedBytes, len);
    start_worker();
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() >= MOST_QUEUED {
        add(C::QueueDrops, 1);
        return;
    }
    let was_empty = q.is_empty();
    q.push_back((address, len));
    drop(q);
    if was_empty {
        WAKE.notify_one();
    }
}

fn noted_copy(address: u64, copy: &Arc<Shadow>) {
    if let Some(n) = NOTED.write().unwrap_or_else(|e| e.into_inner()).get_mut(&address) {
        n.copy = Some(Arc::downgrade(copy));
    }
}

fn start_worker() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let spawned = std::thread::Builder::new().name("coroq-buffer-ahead".into()).spawn(worker);
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "COROQ_BUFFER_AHEAD: the worker was not started (nothing is made ahead)");
        }
    });
}

static LAST_PASS: AtomicU64 = AtomicU64::new(0);
static LOADED_BYTES: AtomicU64 = AtomicU64::new(0);
static LOADED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn loads(frame: u64, last_pass: u64) -> bool {
    last_pass == 0 || frame >= last_pass + LOADING_AFTER
}

fn turn_over(copies: u64, bytes: u64, len: u64) -> bool {
    copies >= LOADING_COPIES || bytes + len > LOADING_BYTES
}

fn fits(ahead: u64, len: u64) -> bool {
    ahead + len <= LOADING_BYTES_MOST
}

fn room() -> bool {
    use crate::memory::card_budget::{figures, pressure};
    !pressure::shedding() && figures().is_none_or(|f| f.budget == 0 || f.used + LOADING_BYTES <= f.optional_target())
}

struct Beat {
    began: Option<Instant>,
    copies: u64,
    bytes: u64,
    room: bool,
}

impl Beat {
    fn admits(&mut self, len: u64) -> bool {
        let spent = self.began.map_or(LOADING_TURN, |began| began.elapsed());
        if spent < LOADING_TURN && turn_over(self.copies, self.bytes, len) {
            std::thread::sleep(LOADING_TURN - spent);
        }
        if self.began.is_none_or(|began| began.elapsed() >= LOADING_TURN) {
            *self = Beat { began: Some(Instant::now()), copies: 0, bytes: 0, room: room() };
        }
        let admitted = self.room && fits(LOADED_BYTES.load(Relaxed), len);
        if admitted {
            self.copies += 1;
            self.bytes += len;
        }
        admitted
    }
}

pub(crate) fn passed(slots: usize) {
    if !loading_on() {
        return;
    }
    let frame = crate::submission::frame::current();
    if !loads(frame, LAST_PASS.swap(frame + 1, Relaxed)) {
        return;
    }
    let [copies, ns, left] = LOADED.each_ref().map(|c| c.swap(0, Relaxed));
    let bytes = LOADED_BYTES.swap(0, Relaxed);
    let queued = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).len();
    tracing::info!(
        slots,
        copies,
        mb = bytes >> 20,
        ms = ns as f64 / 1e6,
        left,
        queued,
        "buffer view copies made ahead while the title loaded, before the end of the first pass over its heap; left to \
         the pass for want of room; still in line (COROQ_BUFFER_AHEAD_LOADING)"
    );
}

fn worker() {
    crate::platform::ahead_pace::keep("buffer view copies", "COROQ_BUFFER_AHEAD_PACE");
    let mut frame = 0u64;
    let (mut frame_bytes, mut frame_count) = (0u64, 0u64);
    let mut batch: VecDeque<(u64, u64)> = VecDeque::with_capacity(WORKER_BATCH);
    let mut beat = Beat { began: None, copies: 0, bytes: 0, room: false };
    loop {
        let (address, len) = if let Some(item) = batch.pop_front() {
            item
        } else {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(first) = q.pop_front() {
                    let extra = q.len().min(WORKER_BATCH - 1);
                    batch.extend(q.drain(..extra));
                    break first;
                }
                q = WAKE.wait_timeout(q, Duration::from_millis(500)).map(|r| r.0).unwrap_or_else(|e| e.into_inner().0);
            }
        };
        let now_frame = crate::submission::frame::current();
        if now_frame != frame {
            (frame, frame_bytes, frame_count) = (now_frame, 0, 0);
        }
        age(now_frame);
        let loading = loading_on() && loads(now_frame, LAST_PASS.load(Relaxed));
        if loading {
            if !beat.admits(len) {
                LOADED[2].fetch_add(1, Relaxed);
                continue;
            }
        } else if frame_bytes + len > FRAME_BYTES || frame_count >= FRAME_COPIES {
            add(C::SkipFrame, 1);
            continue;
        } else if IDLE_BYTES.load(Relaxed) > IDLE_BYTES_MOST {
            add(C::SkipIdle, 1);
            continue;
        }
        let began = Instant::now();
        CREATED.set(false);
        let copy = crate::memory::shadow::find(address, len);
        let made = CREATED.get();
        let ns = began.elapsed().as_nanos() as u64;
        let Some(copy) = copy else {
            add(C::NoCopy, 1);
            continue;
        };
        noted_copy(address, &copy);
        if !made {
            add(C::FoundMade, 1);
            continue;
        }
        add(C::Made, 1);
        add(C::MadeBytes, len);
        add(C::MadeNs, ns);
        MADE_LONGEST.fetch_max(ns, Relaxed);
        if loading {
            LOADED[0].fetch_add(1, Relaxed);
            LOADED[1].fetch_add(ns, Relaxed);
            LOADED_BYTES.fetch_add(len, Relaxed);
            continue;
        }
        frame_bytes += len;
        frame_count += 1;
        let mut g = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        let id = Arc::as_ptr(&copy) as usize;
        if map.insert(id, Ahead { copy: Arc::downgrade(&copy), bytes: len, frame: now_frame }).is_none() {
            IDLE_BYTES.fetch_add(len, Relaxed);
        }
        AHEAD_N.store(map.len() as u64, Relaxed);
    }
}

fn age(frame: u64) {
    let mut g = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
    let Some(map) = g.as_mut() else { return };
    map.retain(|_, a| {
        let gone = a.copy.strong_count() == 0;
        let old = frame.saturating_sub(a.frame) > AGE_FRAMES;
        if gone || old {
            add(if gone { C::NeverLetGo } else { C::NeverAged }, 1);
            idle_less(a.bytes);
            return false;
        }
        true
    });
    AHEAD_N.store(map.len() as u64, Relaxed);
}

fn idle_less(bytes: u64) {
    let _ = IDLE_BYTES.fetch_update(Relaxed, Relaxed, |b| Some(b.saturating_sub(bytes)));
}

#[inline]
pub(crate) fn fetch_begin() -> Option<Instant> {
    (on() && timed()).then(Instant::now)
}

pub(crate) fn fetch_end(began: Option<Instant>, copy: usize) {
    if !on() {
        return;
    }
    let ns = began.map_or(0, |began| began.elapsed().as_nanos() as u64);
    if copy != 0 && AHEAD_N.load(Relaxed) != 0 {
        let mut g = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = g.as_mut()
            && let Some(a) = map.remove(&copy)
        {
            add(C::Used, 1);
            idle_less(a.bytes);
            AHEAD_N.store(map.len() as u64, Relaxed);
        }
    }
    if ns >= SLOW_NS {
        add(C::SlowFetch, 1);
        add(C::SlowFetchNs, ns);
    }
}

#[inline]
pub(crate) fn copy_id(copy: Option<&Arc<Shadow>>) -> usize {
    copy.map_or(0, |c| Arc::as_ptr(c) as usize)
}

pub(crate) fn line() {
    if !on() {
        return;
    }
    let c: [u64; N] = COUNTS.each_ref().map(|a| a.swap(0, Relaxed));
    let g = |x: C| c[x as usize];
    let ms = |ns: u64| ns as f64 / 1e6;
    let mb = |b: u64| b as f64 / 1048576.0;
    let (idle_n, idle_b) = AHEAD
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or((0, 0), |m| (m.len(), m.values().map(|a| a.bytes).sum::<u64>()));
    tracing::debug!(
        "buffer ahead (COROQ_BUFFER_AHEAD) since the last line: buffer view writes handed over {} ({:.1} MB), in the \
         fed heap (not handed) {}, queue drops {}, notes cleared {}; made ahead {} ({:.1} MB, {:.3} ms, longest {:.3} ms), \
         found made already {}, no copy {}, skipped for the frame cap {} / the idle cap {}; made ahead and drawn {}, never \
         drawn: aged {} / let go {}; not drawn yet now {} ({:.1} MB); draw fetches of 1 ms+ {} ({:.3} ms)",
        g(C::Handed),
        mb(g(C::HandedBytes)),
        g(C::InHeap),
        g(C::QueueDrops),
        g(C::NotesCleared),
        g(C::Made),
        mb(g(C::MadeBytes)),
        ms(g(C::MadeNs)),
        ms(MADE_LONGEST.swap(0, Relaxed)),
        g(C::FoundMade),
        g(C::NoCopy),
        g(C::SkipFrame),
        g(C::SkipIdle),
        g(C::Used),
        g(C::NeverAged),
        g(C::NeverLetGo),
        idle_n,
        mb(idle_b),
        g(C::SlowFetch),
        ms(g(C::SlowFetchNs)),
    );
}

#[cfg(test)]
mod tests {
    use super::{
        AHEAD, AHEAD_N, Ahead, LOADING_AFTER, LOADING_BYTES, LOADING_BYTES_MOST, LOADING_COPIES, Note, REHAND_MS, fetch_end, fits,
        lately_for_sure, loads, ticks_now, turn_over,
    };
    use std::collections::HashMap;
    use std::sync::Weak;
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::{Duration, Instant};

    #[test]
    fn a_full_table_keeps_only_notes_with_a_live_copy_or_handed_lately() {
        let now = Instant::now();
        let old = now.checked_sub(Duration::from_millis(REHAND_MS as u64 + 1)).unwrap();
        let note = |first, copy| Note { end: 1, first, ticks: 0, copy };
        assert!(!note(old, None).alive(now), "old, never made");
        assert!(!note(old, Some(Weak::new())).alive(now), "old, its copy let go");
        assert!(note(now, None).alive(now), "handed lately");
        assert!(note(now, Some(Weak::new())).alive(now), "handed lately, its copy let go");
        assert!(!note(old, None).lately(now));
    }

    #[test]
    fn a_copy_that_is_drawn_leaves_the_list_of_those_made_ahead_with_or_without_a_time() {
        for (id, began) in [(1, None), (2, Some(Instant::now()))] {
            {
                let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
                let ahead = ahead.get_or_insert_with(HashMap::new);
                ahead.insert(id, Ahead { copy: Weak::new(), bytes: 0, frame: u64::MAX });
                AHEAD_N.store(ahead.len() as u64, Relaxed);
            }
            fetch_end(began, id);
            let ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
            assert!(ahead.as_ref().is_some_and(|ahead| !ahead.contains_key(&id)), "{began:?}");
        }
    }

    #[test]
    fn the_coarse_clock_answers_as_the_fine_one_or_leaves_it_to_it() {
        let mut asked = 0;
        for age in 0..5_000u64 {
            for off in -32i64..=32 {
                match lately_for_sure(age.saturating_add_signed(off)) {
                    Some(lately) => assert_eq!(lately, u128::from(age) < REHAND_MS, "{age} ms, off by {off}"),
                    None => asked += 1,
                }
            }
        }
        assert!(asked > 0 && asked < 5_000 * 65 / 20, "the fine clock is read only near the limit: {asked}");
    }

    #[test]
    fn a_note_near_the_limit_is_judged_by_the_fine_clock() {
        let (now, ticks) = (Instant::now(), ticks_now());
        let aged = |ms| Note {
            end: 1,
            first: now.checked_sub(Duration::from_millis(ms)).unwrap(),
            ticks: ticks.saturating_sub(REHAND_MS as u64),
            copy: None,
        };
        assert!(aged(1_000).lately_at(ticks), "the coarse clock is at the limit, the fine one well before");
        assert!(!aged(3_000).lately_at(ticks), "the coarse clock is at the limit, the fine one well past");
    }

    #[test]
    fn the_title_loads_until_its_first_pass_over_the_heap_and_again_once_they_stop() {
        assert!(loads(0, 0));
        assert!(loads(5_000, 0), "no pass since the start");
        let pass = 5_000 + 1;
        assert!(!loads(5_000, pass));
        assert!(!loads(5_001, pass));
        assert!(!loads(pass + LOADING_AFTER - 1, pass), "a few frames without a pass are not a loading");
        assert!(loads(pass + LOADING_AFTER, pass));
    }

    #[test]
    fn copies_made_while_the_title_loads_go_a_few_at_a_time_and_never_past_what_a_world_takes() {
        assert!(!turn_over(0, 0, 64 << 10));
        assert!(!turn_over(LOADING_COPIES - 1, 0, 64 << 10));
        assert!(turn_over(LOADING_COPIES, 0, 64 << 10));
        assert!(!turn_over(1, LOADING_BYTES - 1, 1));
        assert!(turn_over(1, LOADING_BYTES, 1));
        assert!(fits(0, LOADING_BYTES_MOST));
        assert!(fits(LOADING_BYTES_MOST - 1, 1));
        assert!(!fits(LOADING_BYTES_MOST, 1));
    }
}
