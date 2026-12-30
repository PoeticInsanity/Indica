// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use coroq_base::logging::PRECOMPILE;
use coroq_hle::modules::graphics::d3d12x::offline::{self, AtWork, Bound, Built, Plan};

use super::held::Held;
use super::room::Room;

pub(super) const WORKER_VAR: &str = "COROQ_PRECOMPILE_WORKER";
const PROCS_VAR: &str = "COROQ_PRECOMPILE_PROCS";
const MORE_PROCS_VAR: &str = "COROQ_PRECOMPILE_MORE_PROCS";
const DXCACHE_VAR: &str = "COROQ_PRECOMPILE_DISABLE_DXCACHE";
const SHARES_VAR: &str = "COROQ_PRECOMPILE_SHARES";
const HEADER: &str = "coroq precompile worker 3";
const FOLDER: &str = "precompile-workers";
const AT_WORK: &str = "precompile-at-work";
const JOBS_PER_WORKER: usize = 16;
const MOST_PROCS: usize = 16;
const LITTLE_RAM_GIB: u64 = 24;
const MUCH_RAM_GIB: u64 = 48;
const PROC_MB: u64 = 1024;
const REPORT_EVERY: Duration = Duration::from_millis(200);
const SAY_EVERY: Duration = Duration::from_secs(30);
const STOP_GRACE: Duration = Duration::from_secs(8);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Split {
    pub(super) procs: usize,
    pub(super) threads: usize,
}

impl Split {
    fn each(procs: usize, threads: usize) -> Self {
        Self { procs, threads: procs * threads }
    }
}

pub(super) fn default_split(logical: usize, ram_gib: Option<u64>) -> Split {
    match ram_gib {
        Some(ram) if ram <= 16 => Split::each(2, 4),
        Some(ram) if ram <= LITTLE_RAM_GIB => Split::each(3, 4),
        _ => {
            let procs = (logical / 4).clamp(2, 8);
            Split::each(procs, (logical / procs).clamp(2, 4))
        }
    }
}

fn split_by_twos(before: Split, logical: usize, ram_gib: Option<u64>, free_mb: u64) -> Split {
    let most = if ram_gib.is_none_or(|ram| ram >= MUCH_RAM_GIB) { MOST_PROCS } else { 8 };
    let held = usize::try_from(free_mb.saturating_sub(offline::KEPT_FREE_MB) / PROC_MB).unwrap_or(usize::MAX);
    let procs = (logical / 2).min(most).min(held);
    if procs <= before.procs { before } else { Split::each(procs, (logical / procs).clamp(2, 4)) }
}

fn more_procs_switch(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn by_twos() -> bool {
    more_procs_switch(std::env::var(MORE_PROCS_VAR).ok().as_deref()) && offline::maximum() && offline::driver_goes_on_behind()
}

fn whole_processor(default: Split, logical: usize, ram_gib: Option<u64>, exact: bool) -> usize {
    let logical = if exact { logical } else { logical / default.procs * default.procs };
    if ram_gib.is_some_and(|ram| ram <= LITTLE_RAM_GIB) { default.threads.max(logical) } else { 0 }
}

fn unbounded(default: Split, whole: usize, exact: bool) -> usize {
    if exact { whole.max(default.threads) } else { whole }
}

fn shares_switch(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn exact() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| shares_switch(std::env::var(SHARES_VAR).ok().as_deref()))
}

fn share_of(threads: usize, workers: usize, nth: usize, exact: bool) -> usize {
    let left = threads % workers;
    (threads / workers + usize::from(if exact { nth < left } else { left != 0 })).max(1)
}

fn within_the_pc(split: Split, most: Option<usize>) -> Split {
    most.map_or(split, |threads| Split { procs: 1, threads })
}

fn procs_switch(value: Option<&str>) -> Option<usize> {
    value.map(str::trim).and_then(|v| v.parse::<usize>().ok()).map(|n| n.clamp(1, MOST_PROCS))
}

fn shaped(procs: Option<usize>, default: Split, asked: usize) -> Option<Split> {
    let procs = procs.unwrap_or(default.procs);
    let split = if asked > 0 {
        Split { procs: procs.min(asked), threads: asked }
    } else {
        Split::each(procs, default.threads / default.procs)
    };
    (split.procs > 1).then_some(split)
}

fn total_ram_gib() -> Option<u64> {
    coroq_hle::platform::ram::total_bytes().filter(|&bytes| bytes > 0).map(|bytes| bytes >> 30)
}

pub(super) fn split(asked: usize) -> Option<Split> {
    let logical = coroq_hle::platform::processors::usable();
    let asked = asked.min(logical);
    let ram = total_ram_gib();
    let set = std::env::var(PROCS_VAR).ok();
    let most = offline::most_compiles_on_the_pc();
    let default = default_split(logical, ram);
    let default = if by_twos() { split_by_twos(default, logical, ram, offline::free_memory_mb()) } else { default };
    let default = within_the_pc(default, most);
    let whole = if offline::all_cores() && most.is_none() { whole_processor(default, logical, ram, exact()) } else { 0 };
    WHOLE.store(unbounded(default, whole, exact()), Ordering::Relaxed);
    let wanted = if asked == 0 { whole } else { asked };
    let set = procs_switch(set.as_deref());
    let room = Room::now();
    offline::keep_for_the_pc(room.map_or(0, |room| room.kept_mb));
    let held = |split: Split| match room {
        Some(room) if set.is_none() => room.held(split, split.threads.max(WHOLE.load(Ordering::Relaxed))),
        _ => split,
    };
    let chosen = shaped(set, default, wanted).map(held).filter(|split| split.procs > 1);
    match chosen {
        Some(s) => tracing::info!(
            target: PRECOMPILE,
            procs = s.procs,
            threads = s.threads,
            logical,
            ram_gib = ?ram,
            launcher_threads = asked,
            whole,
            "precompile: {} worker processes, {} threads together, make the pipelines, their blobs and translations \
             kept in shards the end merges (COROQ_PRECOMPILE_PROCS: unset the PC's split, 1 one process); with no \
             count from the launcher, up to {LITTLE_RAM_GIB} GB of memory, every thread of the processor \
             (COROQ_PRECOMPILE_ALL_CORES=0: 8 up to 16 GB, 12 above); a worker that ends leaves its threads to the \
             others ({SHARES_VAR}=0: kept, and the count rounded up in each)",
            s.procs,
            s.threads
        ),
        None => tracing::info!(
            target: PRECOMPILE,
            most_compiles_on_the_pc = most,
            "precompile: one process makes the pipelines (COROQ_PRECOMPILE_PROCS=1, the launcher's count of one \
             thread, a card whose driver leaves this PC's memory room for a few compiles only, or too little memory \
             free for two workers with COROQ_PRECOMPILE_ALONE=1)"
        ),
    }
    chosen
}

fn dxcache_switch(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(super) struct Worker {
    pub(super) slot: usize,
    pub(super) tag: String,
    pub(super) workers: usize,
    pub(super) all: bool,
    pub(super) kept_mb: u64,
    pub(super) disable_dxcache: bool,
    pub(super) keys: HashSet<String>,
}

fn worker_file(
    slot: usize,
    tag: &str,
    workers: usize,
    all: bool,
    kept_mb: u64,
    disable_dxcache: bool,
    keys: &[String],
) -> String {
    let mut text = format!(
        "{HEADER}\nslot {slot}\ntag {tag}\nworkers {workers}\nthreads {}\nkept {kept_mb}\ndxcache {}\nkeys\n",
        if all { "all" } else { "counted" },
        if disable_dxcache { "off" } else { "on" }
    );
    for key in keys {
        text.push_str(key);
        text.push('\n');
    }
    text
}

fn parse_worker(text: &str) -> Option<Worker> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let mut field = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(' ').map(str::to_owned);
    let slot = field("slot")?.parse().ok()?;
    let tag = field("tag")?;
    let workers = field("workers")?.parse::<usize>().ok()?.max(1);
    let all = match field("threads")?.as_str() {
        "all" => true,
        "counted" => false,
        _ => return None,
    };
    let kept_mb = field("kept")?.parse().ok()?;
    let disable_dxcache = match field("dxcache")?.as_str() {
        "off" => true,
        "on" => false,
        _ => return None,
    };
    if lines.next()? != "keys" || tag.is_empty() || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    let keys = lines.map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect();
    Some(Worker { slot, tag, workers, all, kept_mb, disable_dxcache, keys })
}

pub(super) fn is_worker() -> bool {
    std::env::var_os(WORKER_VAR).is_some_and(|v| !v.is_empty())
}

pub(super) fn worker() -> Result<Option<&'static Worker>> {
    static WORKER: OnceLock<Option<Worker>> = OnceLock::new();
    if let Some(worker) = WORKER.get() {
        return Ok(worker.as_ref());
    }
    let Some(path) = std::env::var_os(WORKER_VAR).filter(|v| !v.is_empty()) else {
        return Ok(WORKER.get_or_init(|| None).as_ref());
    };
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", Path::new(&path).display()))?;
    let Some(worker) = parse_worker(&text) else {
        bail!("{} is not a precompile worker's file", Path::new(&path).display());
    };
    Ok(WORKER.get_or_init(|| Some(worker)).as_ref())
}

pub(super) fn say_at_work(w: &AtWork) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{AT_WORK} {} {} {} {} {} {} {} {}",
        w.busy,
        w.allowed,
        w.memory,
        w.floor,
        w.cap,
        w.started,
        w.free_mb,
        w.bound.name()
    )?;
    out.flush()
}

fn bound_named(name: &str) -> Option<Bound> {
    [Bound::Memory, Bound::Cap, Bound::Floor, Bound::Cores, Bound::CardCap].into_iter().find(|b| b.name() == name)
}

fn parse_at_work(line: &str) -> Option<AtWork> {
    let mut words = line.strip_prefix(AT_WORK)?.split_ascii_whitespace();
    let mut n = || words.next()?.parse::<usize>().ok();
    let (busy, allowed, memory, floor, cap, started) = (n()?, n()?, n()?, n()?, n()?, n()?);
    let free_mb = words.next()?.parse().ok()?;
    let bound = bound_named(words.next()?)?;
    Some(AtWork {
        busy,
        allowed,
        memory,
        floor,
        cap,
        started,
        free_mb,
        bound,
        card_cap: 0,
        card_vendor: None,
        card_arch: None,
        card_cap_reason: None,
    })
}

fn together<'a>(each: impl IntoIterator<Item = &'a AtWork>) -> Option<AtWork> {
    each.into_iter().copied().reduce(|all, w| AtWork {
        busy: all.busy + w.busy,
        allowed: all.allowed + w.allowed,
        memory: all.memory + w.memory,
        floor: all.floor + w.floor,
        cap: all.cap + w.cap,
        started: all.started + w.started,
        free_mb: all.free_mb.min(w.free_mb),
        ..all
    })
}

static INPUTS: Mutex<Vec<(usize, ChildStdin)>> = Mutex::new(Vec::new());
static PROCS: AtomicUsize = AtomicUsize::new(0);
static THREADS: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);
static WHOLE: AtomicUsize = AtomicUsize::new(0);

fn forward(line: impl Fn(usize) -> String) {
    let mut inputs = INPUTS.lock().unwrap_or_else(|e| e.into_inner());
    let mut nth = 0;
    inputs.retain_mut(|(_, input)| {
        nth += 1;
        writeln!(input, "{}", line(nth - 1)).and_then(|()| input.flush()).is_ok()
    });
}

pub(super) fn forward_threads(n: usize) {
    ASKED.store(n, Ordering::Relaxed);
    share_the_threads();
}

fn share_the_threads() {
    let workers = PROCS.load(Ordering::Relaxed);
    if workers != 0 {
        let (n, unbounded) = (ASKED.load(Ordering::Relaxed), THREADS.load(Ordering::Relaxed));
        forward(|nth| threads_line(n, unbounded, workers, nth));
    }
}

fn threads_line(n: usize, unbounded: usize, workers: usize, nth: usize) -> String {
    if n == 0 {
        format!("threads {} all", share_of(unbounded, workers, nth, exact()))
    } else {
        format!("threads {}", share_of(n, workers, nth, exact()))
    }
}

fn one_worker_less(slot: usize) {
    INPUTS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(of, _)| *of != slot);
    if exact() {
        let _ = PROCS.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
        share_the_threads();
    }
}

pub(super) fn forward_quiet(on: bool) {
    if PROCS.load(Ordering::Relaxed) != 0 {
        forward(|_| (if on { "quiet 1" } else { "quiet 0" }).to_owned());
    }
}

pub(super) fn close_inputs() {
    INPUTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn worker_args(args: impl IntoIterator<Item = OsString>, threads: usize) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--threads" {
            args.next();
            continue;
        }
        if arg.to_str().is_some_and(|a| a.starts_with("--threads=")) {
            continue;
        }
        out.push(arg);
    }
    out.push("--threads".into());
    out.push(threads.to_string().into());
    out
}

enum Event {
    Counts(usize, usize),
    AtWork(AtWork),
    Final(String),
    Said(String),
    Ended,
}

fn event(line: &str) -> Option<Event> {
    let line = line.trim_end();
    if Built::is_worker_line(line) {
        return Some(Event::Final(line.to_owned()));
    }
    if line.starts_with(AT_WORK) {
        return parse_at_work(line).map(Event::AtWork);
    }
    if let Some((done, failed)) = super::counts(line) {
        return Some(Event::Counts(done, failed));
    }
    if line.starts_with("precompile-quiet ") || line.starts_with("precompile scope ") || line.is_empty() {
        return None;
    }
    Some(Event::Said(line.to_owned()))
}

struct Slot {
    jobs: usize,
    child: Option<Child>,
    done: usize,
    failed: usize,
    at_work: Option<AtWork>,
    last: Option<String>,
    ended: bool,
}

fn end_the_last(slots: &mut [Slot]) {
    for (slot, s) in slots.iter_mut().enumerate().filter(|(_, s)| !s.ended) {
        let ended = s.child.as_mut().map(|child| child.kill());
        tracing::warn!(target: PRECOMPILE, slot, ?ended, "precompile: a worker still there long after the stop, ended");
    }
}

fn spawn(keys: &Path, threads: usize) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(worker_args(std::env::args_os().skip(1), threads))
        .env(WORKER_VAR, keys)
        .env("COROQ_PRECOMPILE_PROGRESS", "0")
        .env("COROQ_PRECOMPILE_BATCH", "0")
        .env_remove(super::RELAUNCHED)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .creation_flags(CREATE_NO_WINDOW);
    super::quiet::for_copy(&mut command);
    command.spawn()
}

pub(super) fn run(
    plan: &Plan,
    split: Split,
    pipelines: &Path,
    total: usize,
    stop: &AtomicBool,
    report: &mut dyn FnMut(usize, usize, Option<AtWork>) -> io::Result<()>,
) -> Result<Built> {
    let began = Instant::now();
    let shares = plan.split(split.procs.min(total.div_ceil(JOBS_PER_WORKER)).max(1));
    let procs = shares.len();
    ensure!(procs > 0, "no job to hand to a worker");
    let folder = pipelines.join(FOLDER);
    std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
    let run = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
    );
    let disable_dxcache = dxcache_switch(std::env::var(DXCACHE_VAR).ok().as_deref());
    let (all, kept_mb) = (offline::maximum(), offline::kept_for_the_pc());
    tracing::info!(
        target: PRECOMPILE,
        procs,
        threads = split.threads,
        jobs = total,
        disable_dxcache,
        "precompile: the jobs handed to {procs} workers, those of the same first shader together; the NVIDIA \
         driver's own shader disk cache {} in each, the cache the game's program reads its compiled pipelines from \
         (COROQ_PRECOMPILE_DISABLE_DXCACHE: kept unless 1)",
        if disable_dxcache { "off" } else { "kept" }
    );
    PROCS.store(procs, Ordering::Relaxed);
    THREADS.store(split.threads.max(WHOLE.load(Ordering::Relaxed)), Ordering::Relaxed);
    let asked = offline::thread_cap();
    ASKED.store(asked, Ordering::Relaxed);
    struct Inputs;
    impl Drop for Inputs {
        fn drop(&mut self) {
            close_inputs();
            PROCS.store(0, Ordering::Relaxed);
        }
    }
    let _inputs = Inputs;
    let (send, events) = mpsc::channel::<(usize, Event)>();
    let mut slots = Vec::with_capacity(procs);
    let mut files = Vec::with_capacity(procs);
    for (slot, keys) in shares.iter().enumerate() {
        let path = folder.join(format!("worker-{slot}.keys"));
        let tag = format!("{run}-{slot}");
        let spawned = std::fs::write(&path, worker_file(slot, &tag, procs, all, kept_mb, disable_dxcache, keys))
            .and_then(|()| spawn(&path, share_of(split.threads, procs, slot, exact())));
        files.push(path);
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => {
                tracing::warn!(target: PRECOMPILE, slot, error = %e, "precompile: a worker did not start, its jobs are left");
                slots.push(Slot { jobs: keys.len(), child: None, done: 0, failed: 0, at_work: None, last: None, ended: true });
                one_worker_less(slot);
                continue;
            }
        };
        tracing::info!(target: PRECOMPILE, slot, pid = child.id(), jobs = keys.len(), "precompile: worker started");
        if let Some(input) = child.stdin.take() {
            INPUTS.lock().unwrap_or_else(|e| e.into_inner()).push((slot, input));
        }
        if let Some(out) = child.stdout.take() {
            let send = send.clone();
            std::thread::Builder::new().name(format!("precompile-worker-{slot}")).spawn(move || {
                for line in io::BufReader::new(out).lines() {
                    let Ok(line) = line else { break };
                    if let Some(event) = event(&line)
                        && send.send((slot, event)).is_err()
                    {
                        break;
                    }
                }
                let _ = send.send((slot, Event::Ended));
            })?;
        } else {
            let _ = send.send((slot, Event::Ended));
        }
        slots.push(Slot { jobs: keys.len(), child: Some(child), done: 0, failed: 0, at_work: None, last: None, ended: false });
    }
    drop(send);
    if ASKED.load(Ordering::Relaxed) != asked {
        share_the_threads();
    }
    if stop.load(Ordering::Acquire) {
        close_inputs();
    }
    let sum = |slots: &[Slot]| {
        (slots.iter().map(|s| s.done).sum::<usize>(), slots.iter().map(|s| s.failed).sum::<usize>())
    };
    let (mut reported, mut said) = (Instant::now(), Instant::now());
    let (mut held, mut looked) = (Held::default(), Instant::now());
    let mut changed = false;
    let (mut asked_to_stop, mut patience) = (None::<Instant>, offline::stop_wait().map(|wait| wait + STOP_GRACE));
    while slots.iter().any(|s| !s.ended) {
        match events.recv_timeout(REPORT_EVERY) {
            Ok((slot, event)) => {
                let s = &mut slots[slot];
                match event {
                    Event::Counts(done, failed) => {
                        (s.done, s.failed) = (done.min(s.jobs), failed);
                        changed = true;
                    }
                    Event::AtWork(w) => s.at_work = Some(w),
                    Event::Final(line) => s.last = Some(line),
                    Event::Said(line) => tracing::info!(target: PRECOMPILE, slot, "precompile: worker {slot}: {line}"),
                    Event::Ended => {
                        s.ended = true;
                        one_worker_less(slot);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if stop.load(Ordering::Acquire) {
            close_inputs();
            let since = asked_to_stop.get_or_insert_with(Instant::now).elapsed();
            if patience.is_some_and(|most| since >= most) {
                patience = None;
                end_the_last(&mut slots);
            }
        }
        if changed && reported.elapsed() >= REPORT_EVERY {
            let (done, failed) = sum(&slots);
            report(done, failed, together(slots.iter().filter_map(|s| s.at_work.as_ref())))?;
            (reported, changed) = (Instant::now(), false);
        }
        if looked.elapsed() >= REPORT_EVERY {
            let making = slots.iter().filter(|s| !s.ended && s.done < s.jobs);
            held.look(together(making.filter_map(|s| s.at_work.as_ref())))?;
            looked = Instant::now();
        }
        if said.elapsed() >= SAY_EVERY {
            if let Some(w) = together(slots.iter().filter_map(|s| s.at_work.as_ref())) {
                tracing::info!(
                    target: PRECOMPILE,
                    "{} (the {procs} workers together); this process holds {} MB",
                    offline::at_work_line(&w),
                    offline::private_memory_mb()
                );
            }
            said = Instant::now();
        }
    }
    close_inputs();
    PROCS.store(0, Ordering::Relaxed);
    held.over()?;
    let finals: Vec<&str> = slots.iter().filter_map(|s| s.last.as_deref()).collect();
    let mut built = Built::of_workers(total, split.threads, finals);
    for (slot, s) in slots.iter_mut().enumerate() {
        let code = s.child.as_mut().and_then(|c| c.wait().ok()).map(|status| status.code().unwrap_or(1));
        tracing::info!(target: PRECOMPILE, slot, code = ?code, done = s.done, failed = s.failed, "precompile: worker ended");
        if s.last.is_none() {
            let made = s.done.saturating_sub(s.failed);
            built.done += made;
            if offline::hurried(stop) {
                continue;
            }
            built.ended_early(
                s.jobs - made,
                match code {
                    Some(code) => format!("worker {slot} ended with exit code {code:#x} before it said how it fared"),
                    None => format!("worker {slot} did not start"),
                },
            );
        }
    }
    for file in files {
        let _ = std::fs::remove_file(file);
    }
    built.set_seconds(began.elapsed().as_secs_f64());
    let (done, failed) = (built.done, built.failed.saturating_sub(built.waiting_for_containers()));
    report(done, failed, None)?;
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_split_follows_the_memory_then_the_processors() {
        assert_eq!(default_split(16, Some(15)), Split::each(2, 4));
        assert_eq!(default_split(32, Some(23)), Split::each(3, 4));
        assert_eq!(default_split(16, Some(31)), Split::each(4, 4));
        assert_eq!(default_split(32, Some(63)), Split::each(8, 4));
        assert_eq!(default_split(64, None), Split::each(8, 4));
        assert_eq!(default_split(4, Some(64)), Split::each(2, 2));
    }

    #[test]
    fn a_process_for_every_two_threads_where_the_memory_free_holds_them() {
        for (logical, ram, free_mb, before, now) in [
            (12, Some(15), 3_900, (2, 4), (2, 4)),
            (12, Some(15), 5_200, (2, 4), (3, 4)),
            (16, Some(15), 7_200, (2, 4), (5, 3)),
            (16, Some(23), 9_000, (3, 4), (6, 2)),
            (8, Some(31), 18_000, (2, 4), (4, 2)),
            (12, Some(31), 18_000, (3, 4), (6, 2)),
            (16, Some(31), 6_000, (4, 4), (4, 4)),
            (16, Some(31), 18_000, (4, 4), (8, 2)),
            (24, Some(31), 18_000, (6, 4), (8, 3)),
            (32, Some(31), 24_000, (8, 4), (8, 4)),
            (32, Some(63), 14_000, (8, 4), (11, 2)),
            (32, Some(63), 40_000, (8, 4), (16, 2)),
            (4, Some(64), 40_000, (2, 2), (2, 2)),
            (64, None, u64::MAX >> 20, (8, 4), (16, 4)),
        ] {
            let old = default_split(logical, ram);
            assert_eq!(old, Split::each(before.0, before.1), "{logical} threads, {ram:?} GB, before");
            let new = split_by_twos(old, logical, ram, free_mb);
            assert_eq!(new, Split::each(now.0, now.1), "{logical} threads, {ram:?} GB, {free_mb} MB free");
        }
        assert!(more_procs_switch(Some(" 1 ")) && !more_procs_switch(None) && !more_procs_switch(Some("0")));
    }

    fn shares(threads: usize, workers: usize) -> Vec<usize> {
        (0..workers).map(|nth| share_of(threads, workers, nth, true)).collect()
    }

    fn made_at_once(logical: usize, ram: u64, asked: usize, whole: bool) -> usize {
        let default = default_split(logical, Some(ram));
        let whole = if whole { whole_processor(default, logical, Some(ram), true) } else { 0 };
        let split = shaped(None, default, if asked == 0 { whole } else { asked }).unwrap();
        shares(split.threads, split.procs).iter().sum()
    }

    #[test]
    fn every_thread_of_the_processor_works_where_the_launcher_sets_no_count() {
        for (logical, ram, before, now) in [
            (4, 15, 8, 8),
            (8, 15, 8, 8),
            (12, 15, 8, 12),
            (16, 15, 8, 16),
            (20, 15, 8, 20),
            (8, 23, 12, 12),
            (12, 23, 12, 12),
            (16, 23, 12, 16),
            (20, 23, 12, 20),
            (12, 31, 12, 12),
            (16, 31, 16, 16),
            (32, 63, 32, 32),
        ] {
            assert_eq!(made_at_once(logical, ram, 0, false), before, "{logical} threads, {ram} GB, before");
            assert_eq!(made_at_once(logical, ram, 0, true), now, "{logical} threads, {ram} GB");
        }
    }

    #[test]
    fn the_workers_shares_are_the_launcher_s_count_and_no_more() {
        assert_eq!(shares(14, 4), [4, 4, 3, 3]);
        assert_eq!(shares(16, 3), [6, 5, 5]);
        assert_eq!(shares(2, 4), [1, 1, 1, 1], "a worker that runs keeps a thread");
        assert_eq!([0, 1, 2, 3].map(|nth| share_of(14, 4, nth, false)), [4; 4], "rounded up in each, as before");
        assert!(shares_switch(None) && shares_switch(Some("1")) && !shares_switch(Some("0")));
        for logical in 4..=64 {
            for ram in [15, 23, 31, 63] {
                for asked in [logical - 2, (logical / 2).max(1), (logical - 2).min(24)] {
                    let Some(split) = shaped(None, default_split(logical, Some(ram)), asked) else { continue };
                    let shares = shares(split.threads, split.procs);
                    assert_eq!(shares.iter().sum::<usize>(), asked, "{logical} threads, {ram} GB, {asked} asked");
                    assert!(shares[0] - shares[split.procs - 1] <= 1);
                }
            }
        }
    }

    #[test]
    fn the_launcher_s_count_lifted_gives_the_workers_every_thread() {
        for (logical, ram, asked, each) in [
            (8, 15, 6, &[4, 4][..]),
            (16, 15, 14, &[8, 8]),
            (16, 23, 14, &[6, 5, 5]),
            (16, 31, 14, &[4, 4, 4, 4]),
            (32, 63, 24, &[4; 8]),
        ] {
            let default = default_split(logical, Some(ram));
            let split = shaped(None, default, asked).unwrap();
            let all = split.threads.max(unbounded(default, whole_processor(default, logical, Some(ram), true), true));
            assert_eq!(shares(all, split.procs), each, "{logical} threads, {ram} GB");
        }
    }

    #[test]
    fn a_worker_that_ends_leaves_its_threads_to_the_others() {
        let lines = |n, workers| (0..workers).map(|nth| threads_line(n, 16, workers, nth)).collect::<Vec<_>>();
        assert_eq!(lines(14, 4), ["threads 4", "threads 4", "threads 3", "threads 3"]);
        assert_eq!(lines(14, 3), ["threads 5", "threads 5", "threads 4"]);
        assert_eq!(lines(14, 1), ["threads 14"]);
        assert_eq!(lines(0, 3), ["threads 6 all", "threads 5 all", "threads 5 all"]);
    }

    #[test]
    fn one_process_where_the_card_s_driver_bounds_the_compiles_of_the_whole_pc() {
        for (logical, ram, most) in [(16, 15, 3), (32, 23, 4), (32, 63, 6)] {
            let default = default_split(logical, Some(ram));
            assert!(default.threads > most, "{default:?}");
            assert_eq!(within_the_pc(default, None), default);
            let bound = within_the_pc(default, Some(most));
            assert_eq!(bound, Split { procs: 1, threads: most });
            for asked in [0, 1, 8, 24] {
                assert_eq!(shaped(None, bound, asked), None);
            }
            assert_eq!(shaped(Some(2), bound, 0), Some(Split::each(2, most)), "a test's count of processes");
        }
    }

    #[test]
    fn one_process_when_asked_or_when_the_launcher_allows_one_thread() {
        let default = Split::each(4, 4);
        assert_eq!(shaped(procs_switch(Some("1")), default, 0), None);
        assert_eq!(shaped(procs_switch(None), default, 1), None);
        assert_eq!(shaped(procs_switch(Some("auto")), default, 0), Some(default));
        assert_eq!(shaped(procs_switch(Some("6")), default, 0), Some(Split::each(6, 4)));
        assert_eq!(shaped(procs_switch(Some("99")), default, 0), Some(Split::each(16, 4)));
        assert_eq!(shaped(None, default, 6), Some(Split { procs: 4, threads: 6 }));
        assert_eq!(shaped(None, default, 3), Some(Split { procs: 3, threads: 3 }));
    }

    #[test]
    fn a_worker_reads_back_what_its_parent_wrote() {
        let keys = vec!["0123456789abcdef0123456789abcdef".to_owned(), "fedcba9876543210fedcba9876543210".to_owned()];
        for (all, disable_dxcache) in [(true, false), (false, true)] {
            let kept_mb = if all { 4_069 } else { 0 };
            let text = worker_file(2, "77-1700000000000-2", 4, all, kept_mb, disable_dxcache, &keys);
            let worker = parse_worker(&text).unwrap();
            assert_eq!((worker.slot, worker.tag.as_str(), worker.workers), (2, "77-1700000000000-2", 4));
            assert_eq!((worker.all, worker.kept_mb, worker.disable_dxcache), (all, kept_mb, disable_dxcache));
            assert_eq!(worker.keys, keys.iter().cloned().collect::<HashSet<_>>());
        }
        assert!(parse_worker("something else\n").is_none());
        assert!(parse_worker(&worker_file(0, "bad tag", 1, false, 0, false, &[])).is_none());
    }

    #[test]
    fn a_worker_knows_maximum_from_a_count_of_as_many_threads() {
        let told = |n| crate::precompile::thread_line(threads_line(n, 16, 2, 0).as_bytes());
        assert_eq!(told(0), Some((8, true)));
        assert_eq!(told(16), Some((8, false)));
        assert_eq!(told(14), Some((7, false)));
        assert_eq!(crate::precompile::thread_line(b"threads 0\r"), Some((0, true)));
        assert_eq!(crate::precompile::thread_line(b"threads 14\r"), Some((14, false)));
        for other in ["threads", "threads x", "threads 8 some", "threads 8 all more", "quiet 1"] {
            assert_eq!(crate::precompile::thread_line(other.as_bytes()), None, "{other}");
        }
    }

    #[test]
    fn the_workers_count_of_threads_replaces_the_launchers() {
        let args = ["precompile", "--console", "series-x", "--threads", "24", "--threads=3", "--background"].map(OsString::from);
        let out = worker_args(args, 4);
        assert_eq!(out, ["precompile", "--console", "series-x", "--background", "--threads", "4"].map(OsString::from));
    }

    #[test]
    fn a_workers_lines_are_told_apart() {
        assert!(matches!(event("precompile 3 10 1"), Some(Event::Counts(3, 1))));
        assert!(matches!(event("precompile-quiet 1"), None));
        assert!(matches!(event("precompile scope essential 3 9"), None));
        assert!(matches!(event("precompile-at-work 2 4 4 2 4 4 9000 cores"), Some(Event::AtWork(w)) if w.busy == 2 && w.bound == Bound::Cores));
        assert!(matches!(event("precompile-worker 1 2 3"), Some(Event::Final(_))));
        assert!(matches!(event("anything"), Some(Event::Said(_))));
    }

    #[test]
    fn the_threads_at_work_add_up() {
        let w = parse_at_work("precompile-at-work 2 4 4 2 4 4 9000 cores").unwrap();
        let v = parse_at_work("precompile-at-work 1 3 3 1 4 4 7000 memory").unwrap();
        let all = together([&w, &v]).unwrap();
        assert_eq!((all.busy, all.allowed, all.started, all.free_mb, all.bound), (3, 7, 8, 7000, Bound::Cores));
    }
}
