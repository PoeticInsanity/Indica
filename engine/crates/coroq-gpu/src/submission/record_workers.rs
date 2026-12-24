use std::collections::{HashMap, VecDeque};
use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::Instant;

use crate::diag::turns::{Turns, taken};
use crate::platform::processors::apart;

mod seat;

type Job = Box<dyn FnOnce() + Send>;

pub(crate) struct Workers {
    queue: mpsc::SyncSender<Job>,
}

pub(crate) enum Ticket<T> {
    Ready(T),
    Pending(mpsc::Receiver<T>),
}

impl<T> Ticket<T> {
    pub(crate) fn join(self) -> T {
        match self {
            Self::Ready(result) => result,
            Self::Pending(receiver) => receiver
                .recv()
                .expect("recording worker exited before completion"),
        }
    }

    pub(crate) fn join_measured(self) -> T {
        let start = Instant::now();
        let result = self.join();
        waited(start);
        result
    }
}

impl Workers {
    fn new(count: usize) -> Self {
        let (queue, receiver) = mpsc::sync_channel::<Job>(8);
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..count {
            let receiver = Arc::clone(&receiver);
            let thread = std::thread::Builder::new().name(format!("coroq-record-{index}"));
            if thread
                .spawn(move || {
                    loop {
                        let next = receiver.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        let Ok(job) = next else { break };
                        job();
                    }
                })
                .is_err()
            {
                break;
            }
        }
        Self { queue }
    }

    pub(crate) fn record<T: Send + 'static>(
        &self,
        record: impl FnOnce() -> T + Send + 'static,
    ) -> Ticket<T> {
        let (send, receive) = mpsc::sync_channel(1);
        let job: Job = Box::new(move || {
            let _ = send.send(record());
        });
        if let Err(mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job)) =
            self.queue.try_send(job)
        {
            INLINE.fetch_add(1, Relaxed);
            job();
        }
        Ticket::Pending(receive)
    }
}

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| chosen(std::env::var("COROQ_DEFERRED_RECORD").ok().as_deref()))
}

fn chosen(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn wide() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DEFERRED_WIDE").map_or(true, |v| v.trim() != "0"))
}

pub(crate) fn keep_objects() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DEFERRED_KEEP_OBJECTS").map_or(true, |v| v.trim() != "0"))
}

pub(crate) fn resume_after_external() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DEFERRED_EXTERNAL_RESUME").is_ok_and(|v| v.trim() == "1"))
}

pub(crate) fn chunk() -> usize {
    static CHUNK: OnceLock<usize> = OnceLock::new();
    *CHUNK.get_or_init(|| {
        std::env::var("COROQ_DEFERRED_CHUNK")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map_or(256, |n| n.clamp(16, 4096))
    })
}

const WAKE: &str = "COROQ_DEFERRED_WAKE";

#[cfg(test)]
thread_local! {
    pub(crate) static PACKETS_FORCED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn packets_to_wake() -> usize {
    #[cfg(test)]
    if let Some(packets) = PACKETS_FORCED.get() {
        return packets;
    }
    static ASKED: OnceLock<usize> = OnceLock::new();
    static TURNS: Turns = Turns::of(WAKE);
    let packets = *ASKED.get_or_init(|| {
        let packets = packets_for(std::env::var(WAKE).ok().as_deref(), chunk());
        tracing::info!(
            target: "coroq_gpu::host",
            packets,
            chunk = chunk(),
            "deferred list recording: a stream worker is woken {} ({WAKE}: how many calls wait first; 0, none)",
            if packets > 1 { "once that many packets of a list wait, or the list ends" } else { "for each packet of calls" }
        );
        packets
    });
    if packets > 1 && TURNS.on() { packets } else { 1 }
}

fn packets_for(asked: Option<&str>, chunk: usize) -> usize {
    let calls = asked.and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    calls.min(1 << 14).div_ceil(chunk).max(1)
}

struct Entry {
    tag: usize,
    rank: u8,
    job: Job,
}

struct Ready {
    jobs: VecDeque<Entry>,
    idle: usize,
    working: usize,
}

struct Shared {
    ready: Mutex<Ready>,
    wake: Condvar,
    rest: Condvar,
    working: fn() -> usize,
}

impl Shared {
    fn ready(&self) -> std::sync::MutexGuard<'_, Ready> {
        self.ready.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn job_for(&self, worker: usize) -> Job {
        let mut ready = self.ready();
        loop {
            if worker >= ready.working {
                if !ready.jobs.is_empty() {
                    self.wake.notify_one();
                }
                ready = self.rest.wait(ready).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if let Some(entry) = ready.jobs.pop_front() {
                return entry.job;
            }
            ready.idle += 1;
            ready = self.wake.wait(ready).unwrap_or_else(|e| e.into_inner());
            ready.idle -= 1;
        }
    }
}

pub(crate) struct Pool {
    shared: Option<Arc<Shared>>,
}

impl Pool {
    fn new(count: usize, working: fn() -> usize) -> Self {
        if count == 0 {
            return Self { shared: None };
        }
        let ready = Ready { jobs: VecDeque::new(), idle: 0, working: working().max(1) };
        let shared = Arc::new(Shared { ready: Mutex::new(ready), wake: Condvar::new(), rest: Condvar::new(), working });
        let mut started = 0;
        for index in 0..count {
            let shared = Arc::clone(&shared);
            let thread = std::thread::Builder::new().name(format!("coroq-stream-{index}"));
            let spawned = thread.spawn(move || {
                ON_WORKER.set(true);
                register(index);
                loop {
                    let job = shared.job_for(index);
                    apart::settle();
                    seated(index, seat::settle());
                    BEGAN[usize::from(apart::beside_the_title())].fetch_add(1, Relaxed);
                    job();
                }
            });
            started += usize::from(spawned.is_ok());
        }
        Self { shared: (started > 0).then_some(shared) }
    }

    pub(crate) fn run_tagged(&self, tag: usize, job: impl FnOnce() + Send + 'static) {
        let job: Job = Box::new(job);
        match &self.shared {
            Some(shared) => {
                let working = (shared.working)().max(1);
                let more = {
                    let mut ready = shared.ready();
                    ready.jobs.push_back(Entry { tag, rank: 0, job });
                    working > std::mem::replace(&mut ready.working, working)
                };
                shared.wake.notify_one();
                if more {
                    shared.rest.notify_all();
                }
            }
            None => {
                INLINE.fetch_add(1, Relaxed);
                job();
            }
        }
    }

    pub(crate) fn promote(&self, tags: &[usize], rank: u8) -> usize {
        let Some(shared) = &self.shared else { return 0 };
        let (moved, wake) = {
            let mut ready = shared.ready();
            let moved = promote_in(&mut ready.jobs, tags, rank.max(1));
            (moved, moved.min(ready.idle))
        };
        for _ in 0..wake {
            shared.wake.notify_one();
        }
        PROMOTED.fetch_add(moved as u64, Relaxed);
        moved
    }
}

fn promote_in(jobs: &mut VecDeque<Entry>, tags: &[usize], rank: u8) -> usize {
    if jobs.is_empty() || tags.is_empty() {
        return 0;
    }
    let mut slots: Vec<Option<Entry>> = std::iter::repeat_with(|| None).take(tags.len()).collect();
    if tags.len() >= 16 {
        let mut ranks: HashMap<usize, usize> = HashMap::with_capacity(tags.len());
        for (at, &tag) in tags.iter().enumerate() {
            if tag != 0 {
                ranks.entry(tag).or_insert(at);
            }
        }
        for _ in 0..jobs.len() {
            let Some(entry) = jobs.pop_front() else { break };
            match ranks.get(&entry.tag) {
                Some(&at) if slots[at].is_none() => slots[at] = Some(entry),
                _ => jobs.push_back(entry),
            }
        }
    } else {
        for (at, &tag) in tags.iter().enumerate() {
            if tag == 0 || tags[..at].contains(&tag) {
                continue;
            }
            if let Some(pos) = jobs.iter().position(|e| e.tag == tag) {
                slots[at] = jobs.remove(pos);
            }
        }
    }
    let at = jobs.iter().position(|e| e.rank < rank).unwrap_or(jobs.len());
    let mut moved = 0;
    for mut entry in slots.into_iter().flatten().rev() {
        entry.rank = rank;
        jobs.insert(at, entry);
        moved += 1;
    }
    moved
}

pub(crate) fn promote_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = chosen(std::env::var("COROQ_RECORD_PROMOTE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "deferred list recording: a submission moves the recordings it waits for ahead of the stream workers' \
             other work, those of the compute queue first, then the largest, and wakes idle workers for them \
             (COROQ_RECORD_PROMOTE=0: in the order they were handed, as before)"
        );
        on
    })
}

pub(crate) fn work_key(compute: bool, remaining: usize) -> (bool, usize) {
    (compute, remaining)
}

thread_local! {
    static ON_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SLOT: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

const RAISABLE: usize = 16;

struct Raise {
    handle: AtomicUsize,
    base: AtomicI32,
    raised: AtomicBool,
}

static RAISES: [Raise; RAISABLE] = [const {
    Raise { handle: AtomicUsize::new(0), base: AtomicI32::new(0), raised: AtomicBool::new(false) }
}; RAISABLE];

static RAISED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn demand_priority() -> bool {
    seat::raises()
}

fn register(index: usize) {
    use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetThreadPriority};
    if index >= RAISABLE || !demand_priority() {
        return;
    }
    let mut handle: HANDLE = std::ptr::null_mut();
    let made = unsafe {
        let process = GetCurrentProcess();
        DuplicateHandle(process, GetCurrentThread(), process, &mut handle, 0, 0, DUPLICATE_SAME_ACCESS)
    };
    if made == 0 || handle.is_null() {
        return;
    }
    let slot = &RAISES[index];
    slot.base.store(unsafe { GetThreadPriority(GetCurrentThread()) }, Relaxed);
    slot.handle.store(handle as usize, std::sync::atomic::Ordering::Release);
    SLOT.set(index);
}

fn seated(index: usize, seat: Option<i32>) {
    if let (Some(slot), Some(seat)) = (RAISES.get(index), seat) {
        slot.base.store(seat, Relaxed);
    }
}

pub(crate) fn worker_slot() -> Option<usize> {
    let slot = SLOT.get();
    (slot < RAISABLE).then_some(slot)
}

pub(crate) fn raise_drainer(slot: usize) {
    if let Some(level) = seat::waited_for() {
        raise_to(slot, level);
    }
}

fn raise_to(slot: usize, level: i32) {
    use windows_sys::Win32::System::Threading::SetThreadPriority;
    let Some(r) = RAISES.get(slot) else { return };
    let handle = r.handle.load(std::sync::atomic::Ordering::Acquire);
    if handle == 0 || r.base.load(Relaxed) >= level || r.raised.swap(true, Relaxed) {
        return;
    }
    if unsafe { SetThreadPriority(handle as windows_sys::Win32::Foundation::HANDLE, level) } != 0 {
        RAISED.fetch_add(1, Relaxed);
    } else {
        r.raised.store(false, Relaxed);
    }
}

pub(crate) fn drain_ended() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    let Some(r) = worker_slot().map(|slot| &RAISES[slot]) else { return };
    if r.raised.swap(false, Relaxed) {
        unsafe { SetThreadPriority(GetCurrentThread(), r.base.load(Relaxed)) };
    }
}

pub(crate) fn on_stream_worker() -> bool {
    ON_WORKER.get()
}

const WORKERS: &str = "COROQ_DEFERRED_WORKERS";

pub(crate) fn streams() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let (processors, pc) = stream_processors();
        let [own, asked] = stream_counts();
        let working = streams_working();
        let turns = own != asked && taken(WORKERS);
        let count = if turns { own.max(asked) } else { working };
        tracing::info!(target: "coroq_gpu::host", workers = count, own, turns, processors, pc, chunk = chunk(), wide = wide(),
            "deferred list recording: stream workers, a third of the processors this process may run on ({WORKERS})");
        Pool::new(count, streams_working)
    })
}

fn stream_processors() -> (usize, usize) {
    let pc = crate::platform::processors::on_this_pc().unwrap_or(4);
    (sized_on(crate::platform::processors::usable(), pc), pc)
}

fn stream_counts() -> [usize; 2] {
    static COUNTS: OnceLock<[usize; 2]> = OnceLock::new();
    *COUNTS.get_or_init(|| {
        let (processors, _) = stream_processors();
        let asked = std::env::var(WORKERS).ok();
        [stream_count(None, processors), stream_count(asked.as_deref(), processors)]
    })
}

fn streams_working() -> usize {
    static TURNS: Turns = Turns::of(WORKERS);
    let [own, asked] = stream_counts();
    if own == asked || TURNS.on() { asked } else { own }
}

fn sized_on(usable: usize, pc: usize) -> usize {
    usable.min(pc.max(1))
}

fn stream_count(asked: Option<&str>, processors: usize) -> usize {
    asked.and_then(|v| v.trim().parse::<usize>().ok()).map_or((processors / 3).clamp(2, 6), |n| n.min(16))
}

pub(crate) fn workers() -> &'static Workers {
    static WORKERS: OnceLock<Workers> = OnceLock::new();
    WORKERS.get_or_init(|| Workers::new(2))
}

static RECORDED: AtomicU64 = AtomicU64::new(0);
static MIXED: AtomicU64 = AtomicU64::new(0);
static RECORD_NS: AtomicU64 = AtomicU64::new(0);
static BEGAN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static JOIN_NS: AtomicU64 = AtomicU64::new(0);
static INLINE: AtomicU64 = AtomicU64::new(0);
static BEGUN: AtomicU64 = AtomicU64::new(0);
static CLOSED: AtomicU64 = AtomicU64::new(0);
static DIRECT_FIRST: AtomicU64 = AtomicU64::new(0);
static SECTIONS: AtomicU64 = AtomicU64::new(0);
static WORKER_COMMANDS: AtomicU64 = AtomicU64::new(0);
static INLINE_COMMANDS: AtomicU64 = AtomicU64::new(0);
static SYNC_NS: AtomicU64 = AtomicU64::new(0);
static HELPED: AtomicU64 = AtomicU64::new(0);
static PROMOTED: AtomicU64 = AtomicU64::new(0);
static KEPT_ON_TITLE: AtomicU64 = AtomicU64::new(0);
static CANDIDATES_DIRECT: AtomicU64 = AtomicU64::new(0);
static CANDIDATES_COMPUTE: AtomicU64 = AtomicU64::new(0);

type Sites = Mutex<Option<HashMap<(&'static str, u32), u64>>>;
static FALLBACK_SITES: Sites = Mutex::new(None);
static SECTION_SITES: Sites = Mutex::new(None);

fn note_site(sites: &Sites, site: &'static Location<'static>, what: &str) {
    static SEEN: Mutex<Option<std::collections::HashSet<(&'static str, u32)>>> = Mutex::new(None);
    let key = (site.file(), site.line());
    *sites.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(key).or_insert(0) += 1;
    if SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert(key) {
        tracing::info!(target: "coroq_gpu::host", site = format_args!("{}:{}", site.file(), site.line()),
            "deferred list recording: first {what}");
    }
}

fn take_sites(sites: &Sites, frames: f64) -> String {
    let Some(mut taken) = sites.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return String::new();
    };
    let mut sorted: Vec<_> = taken.drain().collect();
    sorted.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    sorted
        .iter()
        .take(4)
        .map(|((file, line), n)| {
            let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
            format!("{file}:{line} {:.2}", *n as f64 / frames)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn waited(started: Instant) {
    JOIN_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
}
pub(crate) fn begun() {
    BEGUN.fetch_add(1, Relaxed);
}
pub(crate) fn closed_deferred() {
    CLOSED.fetch_add(1, Relaxed);
    RECORDED.fetch_add(1, Relaxed);
}
pub(crate) fn fallback(site: &'static Location<'static>, captured: u64) {
    if captured > 0 {
        MIXED.fetch_add(1, Relaxed);
    } else {
        DIRECT_FIRST.fetch_add(1, Relaxed);
    }
    note_site(&FALLBACK_SITES, site, "end of a capture at a raw borrow");
}
pub(crate) fn native_section(site: &'static Location<'static>) {
    SECTIONS.fetch_add(1, Relaxed);
    note_site(&SECTION_SITES, site, "native section");
}
pub(crate) fn issued(commands: usize, started: Instant) {
    WORKER_COMMANDS.fetch_add(commands as u64, Relaxed);
    RECORD_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
}
pub(crate) fn inline(commands: usize) {
    INLINE_COMMANDS.fetch_add(commands as u64, Relaxed);
}
pub(crate) fn kept_on_title() {
    KEPT_ON_TITLE.fetch_add(1, Relaxed);
}
pub(crate) fn candidate_closed(compute: bool) {
    let counter = if compute { &CANDIDATES_COMPUTE } else { &CANDIDATES_DIRECT };
    counter.fetch_add(1, Relaxed);
}
pub(crate) fn helped() {
    HELPED.fetch_add(1, Relaxed);
}
pub(crate) fn synced(started: Instant) {
    SYNC_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
}

pub(crate) fn log(frames: f64) {
    if enabled() {
        let per = |n: &AtomicU64| n.swap(0, Relaxed) as f64 / frames;
        let ms = |n: &AtomicU64| n.swap(0, Relaxed) as f64 / frames / 1e6;
        let begun = BEGUN.swap(0, Relaxed);
        let closed = CLOSED.swap(0, Relaxed);
        let worker = WORKER_COMMANDS.swap(0, Relaxed);
        let inline = INLINE_COMMANDS.swap(0, Relaxed);
        let [elsewhere, beside] = BEGAN.each_ref().map(|n| n.swap(0, Relaxed));
        let share = |part: u64, whole: u64| if whole == 0 { 0.0 } else { part as f64 / whole as f64 };
        let (lock_waits, lock_ms, lock_outside) = crate::host::queue_lock::take(frames);
        tracing::info!(target: "coroq_gpu::host",
            lists_per_frame = per(&RECORDED),
            mixed_per_frame = per(&MIXED),
            begun_per_frame = begun as f64 / frames,
            deferred_per_frame = closed as f64 / frames,
            deferred_share = share(closed, begun),
            direct_first_per_frame = per(&DIRECT_FIRST),
            native_sections_per_frame = per(&SECTIONS),
            worker_commands_per_frame = worker as f64 / frames,
            inline_commands_per_frame = inline as f64 / frames,
            command_share = share(worker, worker + inline),
            inline_jobs_per_frame = per(&INLINE),
            record_ms_per_frame = ms(&RECORD_NS),
            jobs_per_frame = (elsewhere + beside) as f64 / frames,
            beside_the_title = share(beside, elsewhere + beside),
            sync_ms_per_frame = ms(&SYNC_NS),
            submit_join_ms_per_frame = ms(&JOIN_NS),
            helped_per_frame = per(&HELPED),
            promoted_per_frame = per(&PROMOTED),
            raised_per_frame = per(&RAISED),
            kept_on_title_per_frame = per(&KEPT_ON_TITLE),
            candidates_direct_per_frame = per(&CANDIDATES_DIRECT),
            candidates_compute_per_frame = per(&CANDIDATES_COMPUTE),
            queue_lock_waits_per_frame = lock_waits,
            queue_lock_wait_ms_per_frame = lock_ms,
            queue_lock_outside_per_frame = lock_outside,
            fallback_sites = take_sites(&FALLBACK_SITES, frames),
            native_sites = take_sites(&SECTION_SITES, frames),
            "deferred list recording");
    }
}

#[cfg(test)]
mod wake_tests {
    use super::packets_for;

    #[test]
    fn a_worker_is_woken_for_each_packet_unless_more_calls_are_asked_for() {
        assert_eq!([None, Some("0"), Some("off"), Some("1"), Some("256")].map(|asked| packets_for(asked, 256)), [1; 5]);
        assert_eq!([Some("257"), Some(" 1024 "), Some("99999999")].map(|asked| packets_for(asked, 256)), [2, 4, 64]);
        assert_eq!(packets_for(Some("1024"), 4096), 1);
    }
}

#[cfg(test)]
mod pool_tests {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, Barrier, mpsc::channel};
    use std::time::Duration;

    use super::Pool;

    const LONG: Duration = Duration::from_secs(20);

    fn together(pool: &Pool, count: usize) -> bool {
        let (met, all) = (Arc::new(Barrier::new(count)), channel());
        for _ in 0..count {
            let (met, done) = (Arc::clone(&met), all.0.clone());
            pool.run_tagged(0, move || {
                met.wait();
                let _ = done.send(());
            });
        }
        (0..count).all(|_| all.1.recv_timeout(LONG).is_ok())
    }

    fn most_at_once(pool: &Pool, jobs: usize) -> usize {
        static HERE: AtomicUsize = AtomicUsize::new(0);
        let (most, done) = (Arc::new(AtomicUsize::new(0)), channel());
        for _ in 0..jobs {
            let (most, done) = (Arc::clone(&most), done.0.clone());
            pool.run_tagged(0, move || {
                most.fetch_max(HERE.fetch_add(1, SeqCst) + 1, SeqCst);
                std::thread::sleep(Duration::from_millis(1));
                HERE.fetch_sub(1, SeqCst);
                let _ = done.send(());
            });
        }
        assert!((0..jobs).all(|_| done.1.recv_timeout(LONG).is_ok()), "a job no worker took");
        most.load(SeqCst)
    }

    #[test]
    fn the_workers_that_rest_come_back_with_their_turn() {
        static WORKING: AtomicUsize = AtomicUsize::new(4);
        let pool = Pool::new(4, || WORKING.load(SeqCst));
        assert!(together(&pool, 4));
        for _ in 0..10 {
            WORKING.store(2, SeqCst);
            assert!(most_at_once(&pool, 1) == 1 && together(&pool, 2));
            assert!(most_at_once(&pool, 8) <= 2, "a worker that rests took a job");
            WORKING.store(4, SeqCst);
            assert!(together(&pool, 4), "a worker that rested stayed asleep");
        }
        WORKING.store(0, SeqCst);
        most_at_once(&pool, 6);
    }
}

#[cfg(test)]
mod promote_tests {
    use super::{Entry, VecDeque, promote_in};

    fn jobs(tags: &[(usize, u8)]) -> VecDeque<Entry> {
        tags.iter().map(|&(tag, rank)| Entry { tag, rank, job: Box::new(|| {}) }).collect()
    }

    fn order(jobs: &VecDeque<Entry>) -> Vec<(usize, u8)> {
        jobs.iter().map(|e| (e.tag, e.rank)).collect()
    }

    #[test]
    fn promoted_jobs_go_ahead_in_the_order_asked() {
        let mut queue = jobs(&[(1, 0), (2, 0), (3, 0), (4, 0), (0, 0)]);
        assert_eq!(promote_in(&mut queue, &[4, 9, 2, 0], 1), 2);
        assert_eq!(order(&queue), [(4, 1), (2, 1), (1, 0), (3, 0), (0, 0)]);
        assert_eq!(promote_in(&mut VecDeque::new(), &[1], 1), 0);
    }

    #[test]
    fn compute_work_stays_ahead_of_later_direct_work() {
        let mut queue = jobs(&[(1, 0), (2, 0), (3, 0), (4, 0)]);
        promote_in(&mut queue, &[3], 2);
        promote_in(&mut queue, &[4, 1], 1);
        assert_eq!(order(&queue), [(3, 2), (4, 1), (1, 1), (2, 0)]);
        promote_in(&mut queue, &[2], 2);
        assert_eq!(order(&queue), [(3, 2), (2, 2), (4, 1), (1, 1)]);
    }

    #[test]
    fn the_map_path_ranks_a_tag_named_twice_at_its_first_place() {
        let tags: Vec<usize> = (1..=20).rev().chain([20, 5]).collect();
        let mut queue = jobs(&(1..=24).map(|t| (t, 0)).collect::<Vec<_>>());
        assert_eq!(promote_in(&mut queue, &tags, 1), 20);
        let promoted: Vec<usize> = queue.iter().take(20).map(|e| e.tag).collect();
        assert_eq!(promoted, (1..=20).rev().collect::<Vec<_>>());
        assert_eq!(order(&queue)[20..], [(21, 0), (22, 0), (23, 0), (24, 0)]);
    }
}
