// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use super::sampler_table::{self, Naming};

mod credit;
mod marks;
mod mesh;
mod pack;
mod work;

pub(super) type Merged = (coroq_pipeline::OpenStats, bool, Option<coroq_pipeline::CompactStats>);
pub(super) use credit::on_compiler_thread;
pub(crate) use work::{DriverWork, driver_work, take_longest_us};

static DIR: OnceLock<PathBuf> = OnceLock::new();

static SHARED: OnceLock<PathBuf> = OnceLock::new();

pub fn use_pipeline_cache(dir: PathBuf) {
    let _ = DIR.set(dir);
    crate::host::ask_sampler_places();
    credit::credit();
}

pub fn use_shared_store(dir: PathBuf) {
    let _ = SHARED.set(dir);
}

pub(crate) fn dir() -> Option<&'static PathBuf> {
    DIR.get()
}

pub(super) fn shared() -> Option<&'static PathBuf> {
    SHARED.get()
}

pub(super) fn store() -> Option<&'static PathBuf> {
    DIR.get()?;
    SHARED.get().or(DIR.get())
}

pub(super) fn containers_file() -> Option<PathBuf> {
    store().map(|dir| dir.join(coroq_base::store::CONTAINERS))
}

pub(super) fn entries() -> Option<PathBuf> {
    static ENTRIES: OnceLock<PathBuf> = OnceLock::new();
    let dir = store()?;
    Some(
        ENTRIES
            .get_or_init(|| {
                if crate::diag::pix::is_gpu_capturer_loaded() {
                    dir.join("blobs-pix")
                } else {
                    dir.join(coroq_base::store::BLOBS)
                }
            })
            .clone(),
    )
}

pub(crate) fn append_creation_list() {
    said_creation_list(super::created::save());
}

fn said_creation_list(saved: Option<std::io::Result<(usize, usize)>>) {
    match saved {
        Some(Ok((new, listed))) if new > 0 => {
            tracing::debug!(new, listed, "pipeline creations: listed for the next start")
        }
        Some(Err(e)) => tracing::warn!(error = %e, "pipeline creations: the list for the next start is not saved"),
        _ => {}
    }
}

fn exit_save_limit() -> Option<Duration> {
    static MS: OnceLock<u64> = OnceLock::new();
    let ms = *MS.get_or_init(|| {
        let ms = std::env::var("COROQ_CREATED_SAVE_EXIT_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(2000);
        tracing::info!(
            ms,
            "pipeline creations: at the end, the save of the list waits at most this long for a save of it still \
             being written, so a stalled write never holds the exit (COROQ_CREATED_SAVE_EXIT_MS, 0: waits for it)"
        );
        ms
    });
    (ms > 0).then(|| Duration::from_millis(ms))
}

pub(crate) fn append_creation_list_at_exit() {
    let Some(limit) = exit_save_limit() else {
        return append_creation_list();
    };
    match super::created::save_within(limit) {
        Ok(saved) => said_creation_list(saved),
        Err(waited_ms) => tracing::warn!(
            waited_ms,
            "pipeline creations: the end's save of the list gave up waiting for the one still being written; the \
             creations not yet listed are noted again when the title makes them at the next start"
        ),
    }
}

pub(crate) static MADE: AtomicU64 = AtomicU64::new(0);
pub(crate) static LOADED: AtomicU64 = AtomicU64::new(0);

static CALLS: Mutex<Vec<(u32, &'static str, String, u64)>> = Mutex::new(Vec::new());

thread_local! {
    static BUILDING: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

pub(crate) fn label(text: String) {
    BUILDING.with(|l| *l.borrow_mut() = text);
}

fn read_label() -> String {
    BUILDING.with(|l| l.borrow().clone())
}

pub(super) struct Call(u32, u64, #[allow(dead_code)] coroq_telemetry::Zone);

pub(super) fn call(what: &'static str, name: &str) -> Call {
    super::guard::journal_line(name, true);
    let (thread, since) = (crate::host::thread_id(), crate::host::now_us());
    let label = BUILDING.with(|l| l.borrow().clone());
    let zone = coroq_telemetry::Zone::at(match what {
        "load" => coroq_telemetry::location!("pipeline: load"),
        _ => coroq_telemetry::location!("pipeline: create"),
    });
    zone.text(format_args!("{label}"));
    CALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((thread, what, format!("{name} {label}"), since));
    Call(thread, since, zone)
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = calls.iter().position(|c| (c.0, c.3) == (self.0, self.1)) {
            let (_, _, name, _) = calls.remove(at);
            drop(calls);
            if let Some(name) = name.split(' ').next() {
                super::guard::journal_line(name, false);
            }
        }
    }
}

pub(super) fn name_alone(make: impl FnOnce()) -> Option<String> {
    NAMED.take();
    NAME_ALONE.set(true);
    make();
    NAME_ALONE.set(false);
    NAMED.take()
}

pub(super) fn last_name() -> Option<String> {
    NAMED.with(|n| n.borrow().clone())
}

#[cfg_attr(test, allow(dead_code))]
pub(super) fn longest_call() -> Option<(u64, String)> {
    let now = crate::host::now_us();
    let calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
    calls
        .iter()
        .map(|(thread, what, name, since)| (now.saturating_sub(*since), format!("the {what} of {name} on thread {thread}")))
        .max_by_key(|c| c.0)
}

pub(super) fn oldest_call() -> Option<(u64, String)> {
    let calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
    let (_, _, name, since) = calls.iter().min_by_key(|c| c.3)?;
    Some((*since, name.split(' ').next()?.to_owned()))
}

pub(crate) fn removal_note() -> String {
    use std::fmt::Write;
    let now = crate::host::now_us();
    let mut text = String::from("pipelines: ");
    let Some(calls) = crate::host::try_snapshot(&CALLS, Clone::clone) else {
        return "pipelines: unavailable".into();
    };
    if calls.is_empty() {
        text.push_str("no creation running");
    }
    for (i, (thread, what, name, since)) in calls.iter().enumerate() {
        let _ = write!(
            text,
            "{}{what} of {name} running for {:.1} ms on thread {thread}",
            if i == 0 { "" } else { ", " },
            now.saturating_sub(*since) as f64 / 1000.0
        );
    }
    text
}

pub(crate) fn name(kind: &str, root: &[u8], code: &[&[u8]], state: &str) -> String {
    named_by(kind, root, code, state, super::sampler_order::naming_of(root))
}

fn named_by(kind: &str, root: &[u8], code: &[&[u8]], state: &str, naming: Naming) -> String {
    let mut h = blake3::Hasher::new();
    for part in [kind.as_bytes(), root].into_iter().chain(code.iter().copied()).chain([state.as_bytes()]) {
        h.update(&(part.len() as u64).to_le_bytes());
        h.update(part);
    }
    let naming = match naming {
        Naming::Table if super::driver_cache::places::lost() => Naming::NoBlob(Vec::new()),
        naming => naming,
    };
    let samplers = match naming {
        Naming::AsBefore => None,
        Naming::Table => {
            Some(format!("static samplers of the table {}{}", sampler_table::version(), super::driver_cache::places::mark()))
        }
        Naming::NoBlob(_) => Some("static samplers outside the table made first: no blob".to_owned()),
    };
    if let Some(samplers) = samplers {
        h.update(&(samplers.len() as u64).to_le_bytes());
        h.update(samplers.as_bytes());
    }
    let name = h.finalize().to_hex()[..32].to_owned();
    marks::named(&name, matches!(naming, Naming::Table));
    match naming {
        Naming::AsBefore => {}
        Naming::Table => {
            NAMED_WITH_TABLE.fetch_add(1, Relaxed);
        }
        Naming::NoBlob(_) => {
            WITHOUT_BLOB.lock().unwrap_or_else(|e| e.into_inner()).insert(name.clone());
            ANY_WITHOUT_BLOB.store(true, Relaxed);
        }
    }
    name
}

static WITHOUT_BLOB: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static ANY_WITHOUT_BLOB: AtomicBool = AtomicBool::new(false);

pub(super) fn without_blob(name: &str) -> bool {
    ANY_WITHOUT_BLOB.load(Relaxed) && WITHOUT_BLOB.lock().unwrap_or_else(|e| e.into_inner()).contains(name)
}

static NAMED_WITH_TABLE: AtomicU64 = AtomicU64::new(0);
static MADE_WITHOUT_BLOB: AtomicU64 = AtomicU64::new(0);

pub(super) fn path_of(dir: &Path, name: &str) -> PathBuf {
    let split = name.len().min(2);
    dir.join(&name[..split]).join(&name[split..])
}

pub(super) const TAG: &[u8; 8] = b"VICBLOB1";
const HEADER: usize = 8 + 8 + 16;

fn header(blob: &[u8]) -> [u8; HEADER] {
    let mut header = [0u8; HEADER];
    header[..8].copy_from_slice(TAG);
    header[8..16].copy_from_slice(&(blob.len() as u64).to_le_bytes());
    header[16..].copy_from_slice(&blake3::hash(blob).as_bytes()[..16]);
    header
}

thread_local! {
    static WARMING: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
    static NAMED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static NAME_ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static HOW: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn unless_on_disk<T>(warming: bool, make: impl FnOnce() -> T) -> (T, bool) {
    NAMED.take();
    WARMING.set((warming, false));
    let made = make();
    let (_, passed) = WARMING.replace((false, false));
    (made, passed)
}

pub(super) fn named() -> Option<String> {
    NAMED.take()
}

pub(super) fn how() -> Option<String> {
    HOW.take()
}

pub(crate) fn passed_over() -> bool {
    WARMING.get().1
}

pub(super) fn beside<T>(make: impl FnOnce() -> T) -> T {
    let named = NAMED.take();
    let how = HOW.take();
    let receipt = RECEIPT.take();
    let size = LAST_SIZE.get();
    let made = make();
    NAMED.replace(named);
    HOW.replace(how);
    RECEIPT.replace(receipt);
    LAST_SIZE.set(size + LAST_SIZE.get());
    made
}

fn on_disk(name: &str) -> bool {
    entries().is_some_and(|dir| on_disk_at(name, &path_of(&dir, name)))
}

pub(super) fn on_disk_at(name: &str, path: &Path) -> bool {
    if QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|q| q.contains_key(name)) {
        return true;
    }
    pack::contains(name) || std::fs::metadata(path).is_ok_and(|m| m.len() > HEADER as u64)
}

pub(super) fn stamp(name: &str, path: &Path) -> Option<String> {
    pack::stamp(name).or_else(|| coroq_base::store::file_stamp(path))
}

pub(super) fn stamp_matches(name: &str, path: &Path, stamp: &str) -> bool {
    if pack::is_stamp(stamp) {
        pack::stamp(name).as_deref() == Some(stamp)
    } else {
        coroq_base::store::file_stamp(path).as_deref() == Some(stamp)
    }
}

pub(super) fn merge_shards(tidy: bool) -> [Option<anyhow::Result<Merged>>; 2] {
    let blobs = entries().and_then(|dir| pack::merge_shards(&dir, tidy).transpose());
    [blobs, super::shader_cache::merge_own_shards(tidy)]
}

pub(super) fn tidy_packs() -> [Option<anyhow::Result<coroq_pipeline::CompactStats>>; 2] {
    [pack::tidy(), super::shader_cache::tidy()]
}

enum Found {
    Blob(Arc<[u8]>),
    Absent,
    Damaged,
    Elsewhere,
}

fn read(name: &str) -> Found {
    if let Some(blob) = QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|q| q.get(name)) {
        return Found::Blob(blob.clone());
    }
    let Some(dir) = entries() else { return Found::Absent };
    let _zone = coroq_telemetry::zone!("pipeline blob: read");
    let began = Instant::now();
    coroq_base::disk_stands::here(coroq_base::disk_stands::Place::Blobs);
    match pack::read(name) {
        Some(coroq_pipeline::ReadOutcome::Hit(blob)) => {
            COUNTS.read.add(began.elapsed());
            return Found::Blob(Arc::from(blob));
        }
        Some(_) => {
            COUNTS.read.add(began.elapsed());
            return Found::Damaged;
        }
        None => {}
    }
    let bytes = std::fs::read(path_of(&dir, name));
    let found = match bytes {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Found::Absent,
        Err(_) => Found::Damaged,
        Ok(bytes) => {
            let whole = bytes.len() >= HEADER
                && &bytes[..8] == TAG
                && u64::from_le_bytes(bytes[8..16].try_into().unwrap_or_default()) == (bytes.len() - HEADER) as u64
                && bytes[16..HEADER] == blake3::hash(&bytes[HEADER..]).as_bytes()[..16];
            if whole { Found::Blob(Arc::from(&bytes[HEADER..])) } else { Found::Damaged }
        }
    };
    COUNTS.read.add(began.elapsed());
    found
}

struct Timed([AtomicU64; 4]);

impl Timed {
    const fn new() -> Timed {
        Timed([const { AtomicU64::new(0) }; 4])
    }

    fn add(&self, took: Duration) {
        let us = took.as_micros() as u64;
        self.0[0].fetch_add(1, Relaxed);
        self.0[1].fetch_add(us, Relaxed);
        self.0[2].fetch_max(us, Relaxed);
        self.0[3].fetch_max(us, Relaxed);
    }

    fn n(&self) -> u64 {
        self.0[0].load(Relaxed)
    }

    fn text(&self) -> String {
        let ms = |i: usize| self.0[i].load(Relaxed) as f64 / 1e3;
        format!("{} in {:.1} ms, longest {:.1} ms", self.n(), ms(1), ms(2))
    }
}

const KINDS: [&str; 3] = ["compute", "graphics", "mesh"];

pub(crate) struct KindCounts {
    pub(crate) loaded: [[u64; 3]; 3],
    pub(crate) compiled: [[u64; 3]; 3],
    pub(crate) absent: u64,
    pub(crate) damaged: u64,
}

pub(crate) fn bench_counts() -> KindCounts {
    let take = |t: &Timed| [t.0[0].load(Relaxed), t.0[1].load(Relaxed), t.0[3].swap(0, Relaxed)];
    KindCounts {
        loaded: COUNTS.with_blob.each_ref().map(take),
        compiled: COUNTS.without.each_ref().map(take),
        absent: COUNTS.absent.load(Relaxed),
        damaged: COUNTS.damaged.load(Relaxed),
    }
}

pub(crate) fn compiled_total() -> u64 {
    COUNTS.without.iter().map(|t| t.0[0].load(Relaxed)).sum()
}

struct Counts {
    absent: AtomicU64,
    damaged: AtomicU64,
    elsewhere: AtomicU64,
    written: AtomicU64,
    written_bytes: AtomicU64,
    write_failed: AtomicU64,
    blob_failed: AtomicU64,
    queue: AtomicU64,
    queue_peak: AtomicU64,
    write: Timed,
    get_blob: Timed,
    read: Timed,
    with_blob: [Timed; 3],
    without: [Timed; 3],
    blob_bytes: [AtomicU64; 3],
}

static COUNTS: Counts = Counts {
    absent: AtomicU64::new(0),
    damaged: AtomicU64::new(0),
    elsewhere: AtomicU64::new(0),
    written: AtomicU64::new(0),
    written_bytes: AtomicU64::new(0),
    write_failed: AtomicU64::new(0),
    blob_failed: AtomicU64::new(0),
    queue: AtomicU64::new(0),
    queue_peak: AtomicU64::new(0),
    write: Timed::new(),
    get_blob: Timed::new(),
    read: Timed::new(),
    with_blob: [const { Timed::new() }; 3],
    without: [const { Timed::new() }; 3],
    blob_bytes: [const { AtomicU64::new(0) }; 3],
};

static REFUSED: Mutex<BTreeMap<i32, u64>> = Mutex::new(BTreeMap::new());

pub(crate) static PASSED_OVER: AtomicU64 = AtomicU64::new(0);

static QUEUED: Mutex<Option<HashMap<String, Arc<[u8]>>>> = Mutex::new(None);

thread_local! {
    static LAST_SIZE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(super) fn compute_pipeline(
    name: &str,
    create: impl Fn(Option<&[u8]>) -> windows::core::Result<ID3D12PipelineState>,
) -> windows::core::Result<ID3D12PipelineState> {
    if without_blob(name) {
        return pipeline(name, "compute", create);
    }
    type Entry = Arc<Mutex<Option<(ID3D12PipelineState, Option<u64>)>>>;
    static COMPUTE: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    let entry = {
        let mut entries = COMPUTE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        entries.entry(name.to_owned()).or_default().clone()
    };
    let make = || pipeline(name, "compute", &create).map(|made| (made, KEPT_IN.get()));
    let ((made, start), reused) = resident_or_create(&entry, on_disk(name), make)?;
    if reused {
        KEPT_IN.set(start);
        COMPUTE_REUSED.fetch_add(1, Relaxed);
        LAST_SIZE.set(0);
        HOW.replace(Some("already made under the same name (a resident compute pipeline)".to_owned()));
        if OFFLINE.get() {
            leave_shared(name, on_disk(name));
        }
    }
    Ok(made)
}

fn leave_shared(name: &str, kept: bool) {
    if kept {
        receipt(name);
    } else {
        MISSED.replace(Some("shares a compute pipeline whose entry was not written".to_owned()));
    }
}

pub(super) fn resident_or_create<T: Clone, E>(
    entry: &Mutex<Option<T>>,
    coalesce: bool,
    create: impl FnOnce() -> Result<T, E>,
) -> Result<(T, bool), E> {
    let lock = || entry.lock().unwrap_or_else(|e| e.into_inner());
    let mut slot = lock();
    if let Some(value) = slot.as_ref() {
        return Ok((value.clone(), true));
    }
    let value = if coalesce {
        create()?
    } else {
        drop(slot);
        let made = create()?;
        slot = lock();
        made
    };
    Ok((slot.get_or_insert(value).clone(), false))
}

static COMPUTE_REUSED: AtomicU64 = AtomicU64::new(0);
static MESH_SHARED: AtomicU64 = AtomicU64::new(0);

pub(super) fn last_size() -> u64 {
    LAST_SIZE.get()
}

pub(crate) fn pipeline(
    name: &str,
    kind: &str,
    create: impl Fn(Option<&[u8]>) -> windows::core::Result<ID3D12PipelineState>,
) -> windows::core::Result<ID3D12PipelineState> {
    LAST_SIZE.set(0);
    let before = NAMED.replace(Some(name.to_owned()));
    if NAME_ALONE.get() {
        NAMED.replace(Some(before.map_or(String::new(), |before| before + "+") + name));
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_ABORT));
    }
    super::guard::begin();
    super::make::retry::begin();
    let sampled_elsewhere = |stored: &[u8]| {
        let at_leisure = OFFLINE.get() || (credit::compiler_thread() && !super::make::DEMAND_WORKER.get());
        let Some(sampling) = at_leisure.then(|| marks::sampling(name, stored)).flatten() else { return false };
        let Some(_slot) = super::make::retry::slot_to_spare(name) else { return false };
        let _shared = if OFFLINE.get() { None } else { super::shader_gate::hold() };
        let elsewhere = sampling.found_elsewhere(name, stored, || {
            let _call = call("make", name);
            let pso = create(None).ok()?;
            let blob = super::driver_cache::places::blob_of(&pso).ok();
            crate::host::release_warm_pipeline(pso);
            blob
        });
        super::guard::begin();
        elsewhere
    };
    let create = |cached: Option<&[u8]>| {
        let _slot = super::make::retry::driver_slot(name)?;
        let _shared = if OFFLINE.get() { None } else { super::shader_gate::hold() };
        match super::make::retry::injected() {
            Some(e) => Err(e),
            None => work::call(|| create(cached)),
        }
    };
    if without_blob(name) {
        return made_without_blob(name, kind, create);
    }
    if WARMING.get().0 && kind != "compute" && on_disk(name) {
        WARMING.set((true, true));
        PASSED_OVER.fetch_add(1, Relaxed);
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_ABORT));
    }
    if let Some(e) = super::guard::listed(name) {
        return Err(e);
    }
    let _gate = super::guard::gate(name);
    let kind = KINDS.iter().position(|&k| k == kind).unwrap_or(KINDS.len() - 1);
    let began = Instant::now();
    let fresh = OFFLINE.get() && work::fresh_for_driver();
    let stored = match if fresh { Found::Absent } else { read(name) } {
        Found::Blob(stored) if marks::made_elsewhere(name, &stored) || sampled_elsewhere(&stored) => Found::Elsewhere,
        stored => stored,
    };
    let (found, replace, cause) = match stored {
        Found::Blob(stored) => {
            let blob = marks::blob(&stored);
            let created = Instant::now();
            let load = || {
                let _call = call("load", name);
                crate::diag::start_memory::watch(
                    crate::diag::start_memory::Made::TitleFromBlob,
                    || format!("a title pipeline ({}) from its blob {name}", KINDS[kind]),
                    || create(Some(blob)),
                )
            };
            let (made, shared) = match mesh::for_demand(name, KINDS[kind], OFFLINE.get()) {
                Some(flight) => match flight.load(load) {
                    Ok((pso, shared)) => (Ok(pso), shared),
                    Err(e) => (Err(e), false),
                },
                None => (load(), false),
            };
            if shared {
                MESH_SHARED.fetch_add(1, Relaxed);
                HOW.replace(Some("shared with a mesh pipeline of the same name being loaded".to_owned()));
                return made;
            }
            if let Some(e) = super::guard::faulted(name, KINDS[kind], &read_label()) {
                return Err(e);
            }
            match made {
                Ok(pso) => {
                    LAST_SIZE.set(blob.len() as u64);
                    COUNTS.with_blob[kind].add(created.elapsed());
                    COUNTS.blob_bytes[kind].fetch_add(blob.len() as u64, Relaxed);
                    LOADED.fetch_add(1, Relaxed);
                    work::loaded(&pso, blob);
                    crate::diag::hitch::note_us(crate::diag::hitch::Activity::BlobLoads, created.elapsed().as_micros() as u64);
                    crate::host::trail(|| {
                        format!(
                            "pipeline blobs: created {} from its blob in {:.1} ms",
                            read_label(),
                            began.elapsed().as_secs_f64() * 1e3
                        )
                    });
                    KEPT_IN.set(marks::start_of(name, &stored));
                    if OFFLINE.get() { receipt(name); }
                    HOW.replace(Some(format!("from its blob, the host's call {:.0} ms", created.elapsed().as_secs_f64() * 1e3)));
                    return Ok(pso);
                }
                Err(e) => {
                    if super::pressure::deferred() {
                        return Err(e);
                    }
                    if !OFFLINE.get() && super::make::retry::for_memory(&e) {
                        return Err(e);
                    }
                    let first = {
                        let mut refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
                        let first = refused.is_empty();
                        *refused.entry(e.code().0).or_default() += 1;
                        first
                    };
                    if first {
                        tracing::debug!(
                            error = %e,
                            "pipeline blobs: the host refused a cached blob (another driver or adapter, or a \
                             damaged blob), the pipeline is made without it and its entry replaced; the \
                             counts line has them by code"
                        );
                    }
                    (format!("its blob refused: {e}"), true, driver::REFUSED)
                }
            }
        }
        Found::Absent if fresh => ("made again for the driver's own cache".to_owned(), true, driver::ABSENT),
        Found::Absent => {
            COUNTS.absent.fetch_add(1, Relaxed);
            ("no blob".to_owned(), false, driver::ABSENT)
        }
        Found::Damaged => {
            COUNTS.damaged.fetch_add(1, Relaxed);
            ("its blob damaged".to_owned(), true, driver::DAMAGED)
        }
        Found::Elsewhere => {
            COUNTS.elsewhere.fetch_add(1, Relaxed);
            (marks::ELSEWHERE.to_owned(), true, driver::REFUSED)
        }
    };
    let created = Instant::now();
    let pso = {
        let _call = call("make", name);
        crate::diag::start_memory::watch(
            crate::diag::start_memory::Made::TitleCompiled,
            || format!("a title pipeline ({}) compiled ({found}) {name}", KINDS[kind]),
            || create(None),
        )
    };
    if let Some(e) = super::guard::faulted(name, KINDS[kind], &read_label()) {
        return Err(e);
    }
    if let Err(e) = &pso
        && !OFFLINE.get()
    {
        super::make::retry::for_memory(e);
    }
    let pso = pso?;
    KEPT_IN.set(super::driver_cache::places::today());
    driver::note(cause, created.elapsed());
    COUNTS.without[kind].add(created.elapsed());
    MADE.fetch_add(1, Relaxed);
    work::compiled();
    crate::diag::hitch::note_us(crate::diag::hitch::Activity::HostCompiles, created.elapsed().as_micros() as u64);
    super::driver_cache::uncached_pipeline_created();
    HOW.replace(Some(format!("compiled ({found}), the host's call {:.0} ms", created.elapsed().as_secs_f64() * 1e3)));
    crate::host::trail(|| {
        format!(
            "pipeline blobs: made {} in {:.1} ms ({found})",
            read_label(),
            began.elapsed().as_secs_f64() * 1e3
        )
    });
    if DIR.get().is_none() {
        if OFFLINE.get() {
            MISSED.replace(Some("no cache folder".to_owned()));
        }
        return Ok(pso);
    }
    let asked = Instant::now();
    let getting = coroq_telemetry::zone!("pipeline blob: get from the host");
    let cached = unsafe { pso.GetCachedBlob() };
    drop(getting);
    COUNTS.get_blob.add(asked.elapsed());
    let bytes = cached.as_ref().map(|blob| {
        unsafe {
            let len = blob.GetBufferSize();
            if len == 0 { &[][..] } else { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), len) }
        }
    });
    match bytes {
        Ok(bytes) if !bytes.is_empty() && OFFLINE.get() => match write(name, &marks::marked(name, bytes), replace) {
            Ok(()) => receipt(name),
            Err(e) => {
                MISSED.replace(Some(format!("its entry was not written: {e}")));
            }
        },
        Ok(bytes) if !bytes.is_empty() => {
            LAST_SIZE.set(bytes.len() as u64);
            if !queue(name, bytes.len(), replace, || marks::marked(name, bytes)) {
                NAMED.take();
            }
        }
        Ok(_) => {
            COUNTS.blob_failed.fetch_add(1, Relaxed);
            if OFFLINE.get() {
                MISSED.replace(Some("the host gave an empty cached blob".to_owned()));
            }
        }
        Err(e) => {
            if OFFLINE.get() {
                MISSED.replace(Some(format!("the host gave no cached blob: {e}")));
            }
            if COUNTS.blob_failed.fetch_add(1, Relaxed) == 0 {
                tracing::warn!(error = %e, "pipeline blobs: the host gave none for a pipeline, it is compiled again by the next run");
            }
        }
    }
    Ok(pso)
}

fn made_without_blob(
    name: &str,
    kind: &str,
    create: impl Fn(Option<&[u8]>) -> windows::core::Result<ID3D12PipelineState>,
) -> windows::core::Result<ID3D12PipelineState> {
    NAMED.take();
    if WARMING.get().0 && kind != "compute" {
        WARMING.set((true, true));
        PASSED_OVER.fetch_add(1, Relaxed);
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_ABORT));
    }
    if let Some(e) = super::guard::listed(name) {
        return Err(e);
    }
    let _gate = super::guard::gate(name);
    let kind = KINDS.iter().position(|&k| k == kind).unwrap_or(KINDS.len() - 1);
    let created = Instant::now();
    let pso = {
        let _call = call("make", name);
        create(None)
    };
    if let Some(e) = super::guard::faulted(name, KINDS[kind], &read_label()) {
        return Err(e);
    }
    if let Err(e) = &pso
        && !OFFLINE.get()
    {
        super::make::retry::for_memory(e);
    }
    let pso = pso?;
    COUNTS.without[kind].add(created.elapsed());
    MADE.fetch_add(1, Relaxed);
    work::compiled();
    crate::diag::hitch::note_us(crate::diag::hitch::Activity::HostCompiles, created.elapsed().as_micros() as u64);
    super::driver_cache::uncached_pipeline_created();
    MADE_WITHOUT_BLOB.fetch_add(1, Relaxed);
    HOW.replace(Some(format!(
        "compiled (no blob: a static sampler outside the table), the host's call {:.0} ms",
        created.elapsed().as_secs_f64() * 1e3
    )));
    if OFFLINE.get() {
        NO_BLOB.set(true);
    }
    Ok(pso)
}

thread_local! {
    static OFFLINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static KEPT_IN: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static RECEIPT: std::cell::RefCell<Option<Left>> = const { std::cell::RefCell::new(None) };
    static MISSED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    static NO_BLOB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Left {
    Entry { name: String, start: Option<u64> },
    NoBlob,
}

fn receipt(name: &str) {
    RECEIPT.replace(Some(Left::Entry { name: name.to_owned(), start: KEPT_IN.get() }));
}

fn left(receipt: Option<Left>, missed: Option<String>, no_blob: bool) -> Result<Left, String> {
    match (receipt, no_blob) {
        (Some(entry), _) => Ok(entry),
        (None, true) => Ok(Left::NoBlob),
        (None, false) => Err(missed.unwrap_or_else(|| "no receipt and no reason given".to_owned())),
    }
}

pub(super) fn offline(make: impl FnOnce() -> bool) -> Option<Result<Left, String>> {
    OFFLINE.set(true);
    RECEIPT.take();
    MISSED.take();
    NO_BLOB.set(false);
    let made = make();
    OFFLINE.set(false);
    let (receipt, missed, no_blob) = (RECEIPT.take(), MISSED.take(), NO_BLOB.replace(false));
    made.then(|| left(receipt, missed, no_blob))
}

enum Job {
    Zones,
    Entry {
        name: String,
        blob: Arc<[u8]>,
        replace: bool,
        held: credit::Held,
    },
    Created,
    Aside(Box<dyn FnOnce() + Send>),
    Flush(Sender<()>),
}

pub(super) static ASIDE: AtomicU64 = AtomicU64::new(0);

pub(super) fn aside(work: impl FnOnce() + Send + 'static) -> bool {
    ASIDE.fetch_add(1, Relaxed);
    let sent = send(Job::Aside(Box::new(work)));
    if !sent {
        ASIDE.fetch_sub(1, Relaxed);
    }
    sent
}

fn queue(name: &str, len: usize, replace: bool, copy: impl FnOnce() -> Arc<[u8]>) -> bool {
    let credit = credit::credit();
    let Some(held) = credit.take(len as u64) else {
        credit::kept_back(credit, len as u64);
        return false;
    };
    let blob = copy();
    QUEUED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(name.to_owned(), blob.clone());
    COUNTS.queue_peak.fetch_max(COUNTS.queue.fetch_add(1, Relaxed) + 1, Relaxed);
    if !send(Job::Entry {
        name: name.to_owned(),
        blob,
        replace,
        held,
    }) {
        forget(name);
        return false;
    }
    true
}

fn forget(name: &str) {
    if let Some(queued) = QUEUED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        queued.remove(name);
    }
    COUNTS.queue.fetch_sub(1, Relaxed);
}

fn send(job: Job) -> bool {
    static WRITER: OnceLock<Option<Mutex<Sender<Job>>>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (sender, jobs) = channel::<Job>();
        let spawned = std::thread::Builder::new().name("coroq-pipeline-blobs".into()).spawn(move || {
            unsafe {
                use windows::Win32::System::Threading::*;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            for job in jobs {
                match job {
                    Job::Entry { name, blob, replace, held } => {
                        let _ = write(&name, &blob, replace);
                        forget(&name);
                        drop(blob);
                        drop(held);
                    }
                    Job::Zones => super::zones::save(),
                    Job::Created => {
                        append_creation_list();
                        say("a save of the list");
                    }
                    Job::Aside(work) => {
                        work();
                        ASIDE.fetch_sub(1, Relaxed);
                    }
                    Job::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        match spawned {
            Ok(_) => Some(Mutex::new(sender)),
            Err(e) => {
                tracing::warn!(error = %e, "pipeline blobs: no thread to write them, pipelines are not kept");
                None
            }
        }
    });
    writer
        .as_ref()
        .is_some_and(|sender| sender.lock().unwrap_or_else(|e| e.into_inner()).send(job).is_ok())
}

fn write(name: &str, blob: &[u8], replace: bool) -> std::io::Result<()> {
    let Some(dir) = entries() else { return Err(std::io::Error::other("no cache folder")) };
    let _zone = coroq_telemetry::zone!("pipeline blob: write");
    let began = Instant::now();
    if let Some(kept) = pack::write(name, blob, replace) {
        COUNTS.write.add(began.elapsed());
        return match kept {
            Ok(()) => {
                COUNTS.written.fetch_add(1, Relaxed);
                COUNTS.written_bytes.fetch_add(blob.len() as u64, Relaxed);
                Ok(())
            }
            Err(e) => {
                if COUNTS.write_failed.fetch_add(1, Relaxed) == 0 {
                    tracing::warn!(error = %e, "pipeline blobs: an entry was not kept in the packfile");
                }
                Err(e)
            }
        };
    }
    let path = path_of(&dir, name);
    if !replace && path.is_file() {
        return Ok(());
    }
    static TEMP: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("{}-{}.tmp", std::process::id(), TEMP.fetch_add(1, Relaxed)));
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            use std::io::Write;
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(&header(blob))?;
            file.write_all(blob)
        })
        .and_then(|()| place(&tmp, &path, replace));
    COUNTS.write.add(began.elapsed());
    match written {
        Ok(()) => {
            COUNTS.written.fetch_add(1, Relaxed);
            COUNTS.written_bytes.fetch_add((HEADER + blob.len()) as u64, Relaxed);
            Ok(())
        }
        Err(_) if !replace && std::fs::metadata(&path).is_ok_and(|m| m.len() > HEADER as u64) => {
            let _ = std::fs::remove_file(&tmp);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            if COUNTS.write_failed.fetch_add(1, Relaxed) == 0 {
                tracing::warn!(error = %e, path = %path.display(), "pipeline blobs: an entry was not written");
            }
            Err(e)
        }
    }
}

pub(super) fn flush_packs(timeout: Duration) -> bool {
    let blobs = pack::flush(timeout);
    let shaders = super::shader_cache::flush(timeout);
    if !(blobs && shaders) {
        tracing::info!(blobs, shaders, "caches: the packfiles' queues not all written in time, the rest is made again later");
    }
    blobs && shaders
}

pub(crate) fn request_list_save() {
    driver::say_soon();
    super::make::retry::say_soon();
    super::pressure::look_again();
    static LAST: AtomicU64 = AtomicU64::new(0);
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    if now < LAST.load(Relaxed) + 20_000 {
        return;
    }
    let written = COUNTS.written.load(Relaxed);
    if !super::created::waiting() && WRITTEN.load(Relaxed) == written {
        return;
    }
    LAST.store(now, Relaxed);
    WRITTEN.store(written, Relaxed);
    send(Job::Created);
}

pub(super) fn save_zones() -> bool {
    send(Job::Zones)
}

pub(crate) fn end() {
    let flush_zones = super::zones::flush() && save_zones();
    if flush_zones || COUNTS.queue.load(Relaxed) != 0 || ASIDE.load(Relaxed) != 0 {
        let (done, written) = channel();
        if send(Job::Flush(done)) {
            let _ = written.recv_timeout(Duration::from_secs(10));
        }
    }
    flush_packs(Duration::from_secs(2));
    say("the end");
    driver::say(true);
}

pub(super) mod driver {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Duration;

    pub(super) const ABSENT: usize = 0;
    pub(super) const REFUSED: usize = 1;
    pub(super) const DAMAGED: usize = 2;
    const WHY: [&str; 3] = ["no blob", "a blob refused", "a blob damaged"];

    type First = (u64, u64, usize, u64);

    struct Compiled {
        first: Option<First>,
        then: [(u64, u64, u64); 3],
        said: u64,
    }

    impl Compiled {
        fn by_cause(&self) -> [u64; 3] {
            let mut counts = self.then.map(|entry| entry.0);
            if let Some((_, _, cause, _)) = self.first {
                counts[cause] += 1;
            }
            counts
        }
    }

    pub(in crate::pipeline) fn pressure_counts() -> [u64; 3] {
        let c = COMPILED.lock().unwrap_or_else(|e| e.into_inner());
        let counts = c.by_cause();
        [counts[ABSENT], counts[REFUSED], counts[DAMAGED]]
    }

    #[test]
    fn page_probe_counts_the_first_cold_build_once_without_touching_timings() {
        let mut c = Compiled { first: None, then: [(0, 0, 0); 3], said: 0 };
        assert_eq!(c.by_cause(), [0; 3]);
        c.then[ABSENT] = (7, 240, 60);
        c.then[DAMAGED] = (1, 20, 20);
        for cause in [ABSENT, REFUSED, DAMAGED] {
            c.first = Some((11, 45, cause, 128));
            let mut expected = [7, 0, 1];
            expected[cause] += 1;
            assert_eq!(c.by_cause(), expected);
            assert_eq!(c.by_cause(), expected);
            assert_eq!(c.said, 0);
        }
    }

    static COMPILED: Mutex<Compiled> = Mutex::new(Compiled { first: None, then: [(0, 0, 0); 3], said: 0 });
    static LAST: AtomicU64 = AtomicU64::new(0);

    fn working_set_mb() -> u64 {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        (c.WorkingSetSize >> 20) as u64
    }

    pub(super) fn note(cause: usize, took: Duration) {
        let us = took.as_micros() as u64;
        let mut c = COMPILED.lock().unwrap_or_else(|e| e.into_inner());
        if c.first.is_none() {
            c.first = Some((crate::host::now_ms(), us, cause, 0));
            drop(c);
            let mb = working_set_mb();
            let mut c = COMPILED.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(first) = c.first.as_mut() {
                first.3 = mb;
            }
            return;
        }
        let t = &mut c.then[cause.min(2)];
        t.0 += 1;
        t.1 += us;
        t.2 = t.2.max(us);
    }

    pub(super) fn say_soon() {
        let now = crate::host::now_ms();
        if now < LAST.load(Relaxed) + 60_000 {
            return;
        }
        say(false);
    }

    pub(super) fn say(end: bool) {
        let (first, then) = {
            let mut c = COMPILED.lock().unwrap_or_else(|e| e.into_inner());
            let n = u64::from(c.first.is_some()) + c.then.iter().map(|t| t.0).sum::<u64>();
            if n == c.said {
                return;
            }
            c.said = n;
            (c.first, c.then)
        };
        LAST.store(crate::host::now_ms(), Relaxed);
        let Some((at, us, why, first_mb)) = first else { return };
        let credit = super::credit::credit();
        let (kept_back, kept_back_mb, largest_kb) = super::credit::kept_back_counts();
        let count: u64 = then.iter().map(|t| t.0).sum();
        let total_us: u64 = then.iter().map(|t| t.1).sum();
        let longest_us = then.iter().map(|t| t.2).max().unwrap_or(0);
        tracing::info!(
            end,
            first_at_s = format_args!("{:.1}", at as f64 / 1e3),
            first_ms = format_args!("{:.1}", us as f64 / 1e3),
            first_why = WHY[why.min(2)],
            working_set_mb_after_first = first_mb,
            then = count,
            then_no_blob = then[ABSENT].0,
            then_refused = then[REFUSED].0,
            then_damaged = then[DAMAGED].0,
            then_ms = format_args!("{:.0}", total_us as f64 / 1e3),
            then_longest_ms = format_args!("{:.1}", longest_us as f64 / 1e3),
            working_set_mb = working_set_mb(),
            blob_queue_mb = format_args!("{:.1}", credit.pending() as f64 / f64::from(1 << 20)),
            blob_queue_peak_mb = format_args!("{:.1}", credit.peak() as f64 / f64::from(1 << 20)),
            blobs_kept_back = kept_back,
            blobs_kept_back_mb = kept_back_mb,
            blobs_kept_back_largest_kb = largest_kb,
            "pipeline blobs: compiled by the driver itself (no blob, or a blob refused or damaged): the first (when, \
             how long, why, the working set after it), then the others since the start by cause, their time and the \
             longest; the working set now; the blobs waiting for the disk now and at most, and those the full queue \
             kept back"
        );
    }
}

fn say(at: &str) {
    let refused = {
        let refused = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
        let n: u64 = refused.values().sum();
        let codes: Vec<String> = refused.iter().map(|(code, n)| format!("{n} with {:#x}", *code as u32)).collect();
        if codes.is_empty() { "0".to_owned() } else { format!("{n} ({})", codes.join(", ")) }
    };
    let by_kind = |timed: &[Timed; 3]| {
        KINDS.iter().zip(timed).map(|(kind, t)| format!("{kind} {}", t.text())).collect::<Vec<_>>().join("; ")
    };
    let blob_mb = KINDS
        .iter()
        .zip(&COUNTS.blob_bytes)
        .map(|(kind, b)| format!("{kind} {:.0}", b.load(Relaxed) as f64 / 1e6))
        .collect::<Vec<_>>()
        .join("; ");
    let loaded: u64 = COUNTS.with_blob.iter().map(Timed::n).sum();
    let made: u64 = COUNTS.without.iter().map(Timed::n).sum();
    let (set_aside, passed_over_set_aside) = super::guard::counts();
    tracing::debug!(
        at,
        loaded_with_blob = loaded,
        made_without = made,
        no_entry = COUNTS.absent.load(Relaxed),
        damaged = COUNTS.damaged.load(Relaxed),
        of_other_places = COUNTS.elsewhere.load(Relaxed),
        refused = %refused,
        written = COUNTS.written.load(Relaxed),
        written_mb = format_args!("{:.1}", COUNTS.written_bytes.load(Relaxed) as f64 / 1e6),
        write_failed = COUNTS.write_failed.load(Relaxed),
        no_blob_from_host = COUNTS.blob_failed.load(Relaxed),
        queue_now = COUNTS.queue.load(Relaxed),
        queue_peak = COUNTS.queue_peak.load(Relaxed),
        writes = %COUNTS.write.text(),
        get_cached_blob = %COUNTS.get_blob.text(),
        reads = %COUNTS.read.text(),
        create_with_blob = %by_kind(&COUNTS.with_blob),
        create_without = %by_kind(&COUNTS.without),
        blob_mb = %blob_mb,
        set_aside,
        passed_over_set_aside,
        named_with_sampler_table = NAMED_WITH_TABLE.load(Relaxed),
        made_without_blob_for_a_sampler = MADE_WITHOUT_BLOB.load(Relaxed),
        "pipeline blobs since the start: pipelines created with their blob and made without one (no entry \
         on disk, a damaged entry, one whose static samplers stood at other places when it was kept, or a blob the \
         host refused, by result code), entries written by the writer \
         thread and their MB, its queue now and at most, and the times: writes, GetCachedBlob, reads, creation \
         with a blob and without by kind, and the MB of the blobs created with by kind; pipelines the driver's \
         compiler faulted on, set aside by the compiler guard, and creations passed over as set aside; names \
         given with the table of static samplers, and pipelines made with no blob for a static sampler outside it"
    );
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    say("the diagnostics report");
}

fn place(tmp: &Path, path: &Path, replace: bool) -> std::io::Result<()> {
    if replace {
        return std::fs::rename(tmp, path);
    }
    match std::fs::hard_link(tmp, path) {
        Ok(()) => {
            let _ = std::fs::remove_file(tmp);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => std::fs::rename(tmp, path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_compute_pipeline_leaves_the_entry_of_the_first_one() {
        let shared = |kept| offline(|| {
            KEPT_IN.set(Some(7));
            leave_shared("name", kept);
            true
        });
        assert_eq!(shared(true), Some(Ok(Left::Entry { name: "name".to_owned(), start: Some(7) })));
        assert!(matches!(shared(false), Some(Err(why)) if why.contains("not written")));
        assert!(matches!(offline(|| true), Some(Err(why)) if why.contains("no reason given")));
    }

    #[test]
    fn what_is_made_beside_a_program_leaves_the_entry_of_the_program() {
        let left = offline(|| {
            receipt("the program");
            beside(|| receipt("its lighter form"));
            true
        });
        assert!(matches!(&left, Some(Ok(Left::Entry { name, .. })) if name == "the program"), "{left:?}");
    }
}
