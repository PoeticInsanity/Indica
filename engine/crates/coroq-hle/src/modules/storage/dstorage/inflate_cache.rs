use super::{HRESULT, OPT_MEMORY_SOURCE, OPT_ZLIB, Request, Scratch, SourceBytes};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

const SHARDS: usize = 16;
const MIB: usize = 1 << 20;
const MAX_ENTRIES: usize = 4096;
const MAX_RECORD_BYTES: usize = 4 * MIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    File { generation: u64, offset: u64, bytes: u32 },
    Memory([u8; 32]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    source: Source,
    size: u32,
}

#[derive(Default)]
struct Shard {
    used: usize,
    order: VecDeque<Key>,
    data: HashMap<Key, (Arc<Vec<u8>>, bool)>,
}

impl Shard {
    fn get(&mut self, key: &Key) -> Option<Arc<Vec<u8>>> {
        let (value, used) = self.data.get_mut(key)?;
        *used = true;
        Some(value.clone())
    }

    fn insert(&mut self, key: Key, value: Arc<Vec<u8>>, budget: usize, retired: &mut Vec<Arc<Vec<u8>>>) {
        let cost = value.capacity();
        if cost > budget || self.data.contains_key(&key) {
            return;
        }
        while self.used + cost > budget || self.order.len() >= MAX_ENTRIES {
            let Some(old) = self.order.pop_front() else {
                return;
            };
            if let Some((_, referenced)) = self.data.get_mut(&old)
                && std::mem::take(referenced)
            {
                self.order.push_back(old);
                continue;
            }
            if let Some((old, _)) = self.data.remove(&old) {
                self.used -= old.capacity();
                if retired.len() < retired.capacity() {
                    retired.push(old);
                }
            }
        }
        self.order.push_back(key);
        self.used += cost;
        self.data.insert(key, (value, false));
    }
}

const SPARE_BYTES: usize = MIB;
const SPARE_COUNT: usize = 64;

struct Spares {
    idle: Vec<Vec<u8>>,
    bytes: usize,
}

static SPARE_TOTAL: AtomicUsize = AtomicUsize::new(0);
static RELEASES: AtomicU64 = AtomicU64::new(0);
static WORKER_SPARES: Mutex<Vec<Weak<Mutex<Spares>>>> = Mutex::new(Vec::new());

impl Spares {
    const fn new() -> Self {
        Self { idle: Vec::new(), bytes: 0 }
    }

    fn remove(&mut self, at: usize) -> Vec<u8> {
        let data = self.idle.remove(at);
        self.bytes -= data.capacity();
        SPARE_TOTAL.fetch_sub(data.capacity(), Relaxed);
        data
    }

    fn take(&mut self, size: usize) -> Option<Vec<u8>> {
        let (at, _) = self
            .idle
            .iter()
            .enumerate()
            .filter(|(_, data)| (size..=size + size / 8).contains(&data.capacity()))
            .min_by_key(|(_, data)| data.capacity())?;
        Some(self.remove(at))
    }

    fn put(&mut self, mut data: Vec<u8>) {
        let capacity = data.capacity();
        if !(1..=SPARE_BYTES).contains(&capacity) {
            return;
        }
        while self.bytes + capacity > SPARE_BYTES || self.idle.len() == SPARE_COUNT {
            drop(self.remove(0));
        }
        data.clear();
        self.bytes += capacity;
        SPARE_TOTAL.fetch_add(capacity, Relaxed);
        self.idle.push(data);
    }
}

impl Drop for Spares {
    fn drop(&mut self) {
        SPARE_TOTAL.fetch_sub(self.bytes, Relaxed);
    }
}

thread_local! {
    static RETIRED: RefCell<Vec<Arc<Vec<u8>>>> = const { RefCell::new(Vec::new()) };
    static SPARES: Arc<Mutex<Spares>> = {
        let spares = Arc::new(Mutex::new(Spares::new()));
        let mut workers = WORKER_SPARES.lock().unwrap_or_else(|e| e.into_inner());
        workers.retain(|worker| worker.strong_count() != 0);
        workers.push(Arc::downgrade(&spares));
        spares
    };
}

fn lock_spares(spares: &Mutex<Spares>) -> MutexGuard<'_, Spares> {
    spares.lock().unwrap_or_else(|e| e.into_inner())
}

fn reuse_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::switch_on(std::env::var("COROQ_INFLATE_REUSE").ok().as_deref());
        tracing::info!(
            on,
            "dstorage: {} (COROQ_INFLATE_REUSE: on unless 0)",
            if on {
                "a block the decoded zlib working set lets go of is decoded into again by the same storage worker, up \
                 to 1 MB each, taken from the working set's own budget"
            } else {
                "every decoded zlib block is a new allocation"
            }
        );
        on
    })
}

fn take_spare(size: usize, limit: usize) -> Option<Vec<u8>> {
    if !reuse_on() {
        return None;
    }
    let data = SPARES.with(|spares| lock_spares(spares).take(size))?;
    (data.capacity() <= limit).then_some(data)
}

fn keep_spares(releases: u64, buffers: impl Iterator<Item = Vec<u8>>) {
    if !reuse_on() || is_low_ram() {
        return;
    }
    SPARES.with(|spares| {
        let mut spares = lock_spares(spares);
        if RELEASES.load(Relaxed) == releases {
            buffers.for_each(|data| spares.put(data));
        }
    });
}

fn release_spares() -> usize {
    RELEASES.fetch_add(1, Relaxed);
    let workers = WORKER_SPARES.lock().unwrap_or_else(|e| e.into_inner());
    workers
        .iter()
        .filter_map(Weak::upgrade)
        .map(|spares| std::mem::replace(&mut *lock_spares(&spares), Spares::new()).bytes)
        .sum()
}

fn beside_spares(budget: usize, spare: usize) -> usize {
    budget.saturating_sub(spare.div_ceil(SHARDS))
}

fn insert_and_collect(
    bucket: &Mutex<Shard>,
    key: Key,
    decoded: &Arc<Vec<u8>>,
    limit: usize,
    retired: &mut Vec<Arc<Vec<u8>>>,
) -> (usize, usize) {
    debug_assert!(retired.is_empty());
    let _ = retired.try_reserve_exact(MAX_ENTRIES);
    let mut guard = bucket.lock().unwrap_or_else(|e| e.into_inner());
    let before = guard.used;
    if is_low_ram() {
        return (before, before);
    }
    guard.insert(key, decoded.clone(), limit, retired);
    (before, guard.used)
}

fn record_cached_delta(before: usize, after: usize) {
    if after > before {
        CACHED_BYTES.fetch_add(after - before, Relaxed);
    } else if before > after {
        let diff = before - after;
        let _ = CACHED_BYTES.fetch_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(diff)));
    }
}

pub(super) fn reclaim_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_INFLATE_RECLAIM").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "dstorage: the decoded zlib working set {} (COROQ_INFLATE_RECLAIM: on unless 0)",
            if on {
                "stands aside and is given back by a storage worker while memory is short"
            } else {
                "is given back only when an allocation fails"
            }
        );
        on
    })
}

fn is_low_ram() -> bool {
    #[cfg(test)]
    if let Some(low) = tests::LOW_RAM.get() {
        return low;
    }
    reclaim_on() && coroq_gpu::memory::commit::low_ram::low_ram()
}

fn effective_limit(configured: usize, low_ram: bool) -> usize {
    if low_ram { 0 } else { configured }
}

fn allocate_output(
    request: &Request,
    mut reserve: impl FnMut(&mut Vec<u8>, usize) -> Result<(), std::collections::TryReserveError>,
    release: impl FnOnce(),
) -> Result<Vec<u8>, HRESULT> {
    let size = request.destination_size as usize;
    let mut data = Vec::new();
    if reserve(&mut data, size).is_err() {
        release();
        reserve(&mut data, size).map_err(|_| super::fail(request, super::E_OUTOFMEMORY, "allocating zlib output"))?;
    }
    Ok(data)
}

fn inflate_uninit(source: &[u8], data: &mut Vec<u8>, size: usize) -> Result<(), HRESULT> {
    let _zone = coroq_telemetry::zone!("dstorage: inflate");
    super::stats::timed(super::Phase::Inflate, || {
        debug_assert!(data.is_empty());
        if super::use_libdeflate()
            && let Some(result) = super::DECOMP.with_borrow_mut(|slot| {
                let decoder = slot.as_mut()?;
                Some(decoder.zlib_uninit(source, &mut data.spare_capacity_mut()[..size]))
            })
        {
            let written = result.map_err(|_| super::E_INVALID_DATA)?;
            assert!(written <= size);
            unsafe { data.set_len(written) };
            return Ok(());
        }
        data.resize(size, 0);
        let result = super::inflate_zlib(source, data);
        data.truncate(result.unwrap_or(0));
        result.map(|_| ()).map_err(|_| super::E_INVALID_DATA)
    })
}

fn budget_mb(ram: Option<u64>) -> usize {
    match ram {
        Some(48..) => 768,
        Some(24..) => 512,
        Some(15..) => 192,
        _ => 0,
    }
}

fn budget() -> usize {
    #[cfg(test)]
    if let Some(limit) = tests::LIMIT.get() {
        return limit;
    }
    static BYTES: OnceLock<usize> = OnceLock::new();
    let whole = *BYTES.get_or_init(|| {
        let mb = std::env::var("COROQ_INFLATE_CACHE_MB")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or_else(|| {
                let mb = budget_mb(super::physical_gib());
                let told = if mb == 0 { "off".to_owned() } else { mb.to_string() };
                coroq_gpu::diag::in_use::chose("zlib_cache_mb", told);
                mb
            })
            .min(2048);
        tracing::info!(mb, "dstorage: decoded zlib working set (COROQ_INFLATE_CACHE_MB)");
        mb * MIB / SHARDS
    });
    beside_spares(whole, SPARE_TOTAL.load(Relaxed))
}

static CACHE: OnceLock<[Mutex<Shard>; SHARDS]> = OnceLock::new();
static CACHED_BYTES: AtomicUsize = AtomicUsize::new(0);
static RELEASE_PENDING: AtomicBool = AtomicBool::new(false);

pub(super) fn has_cached_bytes() -> bool {
    CACHED_BYTES.load(Relaxed) > 0 || SPARE_TOTAL.load(Relaxed) > 0
}

pub(super) fn request_release() {
    RELEASE_PENDING.store(true, Release);
}

pub(super) fn release_requested() -> bool {
    RELEASE_PENDING.load(Acquire)
}

pub(super) fn take_release_request() -> bool {
    RELEASE_PENDING.swap(false, AcqRel)
}

#[cold]
fn release_decoded_bytes() -> usize {
    let spare = release_spares();
    let Some(shards) = CACHE.get() else {
        return spare;
    };
    let mut released = 0usize;
    for shard in shards {
        let mut guard = shard.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::mem::take(&mut *guard);
        drop(guard);
        released += old.used;
        drop(old);
    }
    if released > 0 {
        let _ = CACHED_BYTES.fetch_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(released)));
    }
    released + spare
}

#[cold]
pub(super) fn release_decoded() {
    let _ = release_decoded_bytes();
}

#[cold]
pub(super) fn release_under_pressure() {
    let released = release_decoded_bytes();
    if released > 0 {
        tracing::info!(released_mb = released >> 20, "dstorage: decoded zlib working set given back under RAM pressure");
    }
}

fn shard(key: &Key) -> &'static Mutex<Shard> {
    let shards = CACHE.get_or_init(|| std::array::from_fn(|_| Mutex::default()));
    let seed = match key.source {
        Source::File { generation, offset, .. } => offset ^ generation.wrapping_mul(0x9e3779b97f4a7c15),
        Source::Memory(bytes) => u64::from_le_bytes(bytes[..8].try_into().unwrap()),
    };
    &shards[(seed.wrapping_mul(0x9e3779b97f4a7c15) >> 60) as usize]
}

fn count(hit: bool, size: usize, memory: bool) {
    static REPORT: OnceLock<bool> = OnceLock::new();
    if !*REPORT.get_or_init(|| {
        let on = std::env::var("COROQ_INFLATE_STATS").as_deref() == Ok("1");
        tracing::info!(on, "storage: decoded block counters (COROQ_INFLATE_STATS)");
        on
    }) {
        return;
    }
    static REQUESTS: AtomicU64 = AtomicU64::new(0);
    static MEMORY: AtomicU64 = AtomicU64::new(0);
    static HITS: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    if hit {
        HITS.fetch_add(1, Relaxed);
        BYTES.fetch_add(size as u64, Relaxed);
    }
    if memory {
        MEMORY.fetch_add(1, Relaxed);
    }
    let requests = REQUESTS.fetch_add(1, Relaxed) + 1;
    if requests % 1024 == 0 {
        tracing::info!(
            requests,
            memory = MEMORY.load(Relaxed),
            hits = HITS.load(Relaxed),
            reused_mb = BYTES.load(Relaxed) >> 20,
            "dstorage: zlib reuse (COROQ_INFLATE_STATS)"
        );
    }
}

pub(super) enum Entry<'a> {
    Decoded(Arc<Vec<u8>>),
    Uncached(Scratch),
    Replay(SourceBytes<'a>),
}

impl Entry<'_> {
    pub(super) fn fill(&self, request: &Request, out: &mut [u8]) -> Result<usize, HRESULT> {
        let bytes: &[u8] = match self {
            Self::Decoded(bytes) => bytes,
            Self::Uncached(bytes) => bytes,
            Self::Replay(source) => {
                return recover(request, source, out)
                    .or_else(|_| super::inflate(source, out).map_err(|error| error.report(request, source)));
            }
        };
        out[..bytes.len()].copy_from_slice(bytes);
        Ok(bytes.len())
    }
}

pub(super) enum Lookup {
    Hit(Arc<Vec<u8>>),
    Miss(Miss),
    Direct,
}

pub(super) struct Miss(Option<(Key, usize)>);

pub(super) fn lookup(request: &Request) -> Lookup {
    lookup_with_limit(request, effective_limit(budget(), is_low_ram()))
}

fn lookup_with_limit(request: &Request, limit: usize) -> Lookup {
    if request.options != OPT_ZLIB && request.options != (OPT_ZLIB | OPT_MEMORY_SOURCE) {
        return Lookup::Direct;
    }
    let size = request.destination_size;
    if size as usize > MAX_RECORD_BYTES || request.source_size == 0 || request.source.is_null() {
        return Lookup::Direct;
    }
    if size < 4096 || size as usize > limit {
        return Lookup::Miss(Miss(None));
    }
    let memory = request.options & OPT_MEMORY_SOURCE != 0;
    let source = if memory {
        let bytes = unsafe { std::slice::from_raw_parts(request.source.cast::<u8>(), request.source_size as usize) };
        Source::Memory(*blake3::hash(bytes).as_bytes())
    } else {
        let file = unsafe { &*request.source.cast::<super::Instance<super::File>>() };
        Source::File {
            generation: file.state.generation,
            offset: request.offset,
            bytes: request.source_size,
        }
    };
    let key = Key { source, size };
    let bucket = shard(&key);
    let hit = bucket.lock().unwrap_or_else(|e| e.into_inner()).get(&key);
    count(hit.is_some(), size as usize, memory);
    match hit {
        Some(data) => Lookup::Hit(data),
        None => Lookup::Miss(Miss(Some((key, limit)))),
    }
}

impl Miss {
    pub(super) fn remember_stored(self, bytes: &[u8]) {
        if is_low_ram() {
            return;
        }
        let Some((key, limit)) = self.0 else { return };
        let size = key.size as usize;
        if bytes.len() > size {
            return;
        }
        let mut data = take_spare(size, limit).unwrap_or_default();
        if data.try_reserve_exact(size).is_err() {
            return;
        }
        data.extend_from_slice(bytes);
        Self::remember(key, limit, data);
    }

    pub(super) fn serve<'a>(self, request: &Request, compressed: SourceBytes<'a>) -> Result<Entry<'a>, HRESULT> {
        let size = request.destination_size as usize;
        let Some((key, limit)) = self.0 else {
            let mut data = Scratch::intermediate(size)
                .map_err(|_| super::fail(request, super::E_OUTOFMEMORY, "allocating zlib output"))?;
            let Ok(n) = super::inflate(&compressed, &mut data) else {
                return Ok(Entry::Replay(compressed));
            };
            data.truncate(n);
            return Ok(Entry::Uncached(data));
        };
        let releases = RELEASES.load(Relaxed);
        let mut data = match take_spare(size, limit) {
            Some(data) => data,
            None => allocate_output(request, Vec::try_reserve_exact, super::reclaim_memory)?,
        };
        if inflate_uninit(&compressed, &mut data, size).is_err() {
            keep_spares(releases, std::iter::once(data));
            return Ok(Entry::Replay(compressed));
        }

        Ok(Entry::Decoded(Self::remember(key, limit, data)))
    }

    fn remember(key: Key, limit: usize, data: Vec<u8>) -> Arc<Vec<u8>> {
        let decoded = Arc::new(data);
        if is_low_ram() {
            return decoded;
        }
        RETIRED.with_borrow_mut(|retired| {
            let releases = RELEASES.load(Relaxed);
            let (before, after) = insert_and_collect(shard(&key), key, &decoded, limit, retired);
            record_cached_delta(before, after);
            keep_spares(releases, retired.drain(..).filter_map(Arc::into_inner));
            retired.clear();
        });
        decoded
    }
}

fn uncached_retry() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_DSTORAGE_UNCACHED_RETRY").is_none_or(|v| v != "0");
        if on {
            tracing::info!(
                "dstorage: a zlib record that fails to decode is read again past the Windows file cache before the \
                 buffered retry (COROQ_DSTORAGE_UNCACHED_RETRY)"
            );
        }
        on
    })
}

#[cold]
fn reopen_uncached(file: &std::fs::File) -> Option<std::fs::File> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_SHARE_READ, ReOpenFile};

    let handle = unsafe { ReOpenFile(file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ, FILE_FLAG_NO_BUFFERING) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    Some(unsafe { std::fs::File::from_raw_handle(handle) })
}

#[cold]
fn read_aligned(reader: &std::fs::File, out: &mut [u8], offset: u64) -> Option<()> {
    use std::os::windows::fs::FileExt;

    const ALIGN: usize = 4096;
    if out.is_empty() || out.len() > MAX_RECORD_BYTES {
        return None;
    }
    let skip = (offset % ALIGN as u64) as usize;
    let start = offset - skip as u64;
    let end = skip.checked_add(out.len())?;
    let span = end.checked_next_multiple_of(ALIGN)?;
    if start.checked_add(span as u64)? > i64::MAX as u64 {
        return None;
    }
    let size = span.checked_add(ALIGN - 1)?;
    let mut bytes = Vec::<u8>::new();
    bytes.try_reserve_exact(size).ok()?;
    bytes.resize(size, 0);
    let pad = bytes.as_ptr().align_offset(ALIGN);
    let aligned = bytes.get_mut(pad..pad.checked_add(span)?)?;
    if reader.seek_read(aligned, start).ok()? < end {
        return None;
    }
    out.copy_from_slice(&aligned[skip..end]);
    Some(())
}

#[cold]
fn read_retry(file: &std::fs::File, out: &mut [u8], offset: u64) -> Result<(), (usize, HRESULT)> {
    if uncached_retry()
        && let Some(reader) = reopen_uncached(file)
        && read_aligned(&reader, out, offset).is_some()
    {
        return Ok(());
    }
    super::read_exact_at(file, out, offset)
}

#[cold]
pub(super) fn recover(request: &Request, source: &[u8], out: &mut [u8]) -> Result<usize, &'static str> {
    if request.options != OPT_ZLIB {
        return Err("no archive retry for a memory source");
    }
    let file = request.source.cast::<super::Instance<super::File>>();
    if file.is_null() {
        return Err("no file for archive retry");
    }
    let entry = unsafe { &(*file).state };
    retry_archive(
        source,
        out,
        entry.id.as_ref().and_then(super::store::FileFingerprint::basename),
        request.offset,
        entry
            .id
            .as_ref()
            .map(|id| id.size)
            .or_else(|| entry.file.metadata().ok().map(|m| m.len())),
        |buf, at| read_retry(&entry.file, buf, at),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum RetryError {
    Decode(&'static str),
    Other(&'static str),
}

impl From<&'static str> for RetryError {
    fn from(why: &'static str) -> Self {
        Self::Other(why)
    }
}

impl RetryError {
    fn reason(&self) -> &'static str {
        match *self {
            Self::Decode(why) | Self::Other(why) => why,
        }
    }
}

const PAGE_TAIL_MOST: usize = 4096;

fn page_tail_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_DSTORAGE_PAGE_TAIL").is_none_or(|v| v != "0");
        tracing::info!(
            "dstorage: a cut zlib record of a .rpf page up to 1 MiB is retried with up to 4096 bytes past it, a 64 KiB \
             chunk with 4 ({})",
            if on { "COROQ_DSTORAGE_PAGE_TAIL" } else { "COROQ_DSTORAGE_PAGE_TAIL=0: 64 KiB chunks only" }
        );
        on
    })
}

fn tail_most(output: usize, rpf: bool, pages: impl FnOnce() -> bool) -> usize {
    match output {
        _ if !rpf => 0,
        65536 => 4,
        n if n <= MIB && pages() => PAGE_TAIL_MOST,
        _ => 0,
    }
}

fn finish_record(source: &mut Vec<u8>, out: &mut [u8], tail: &[u8], most: usize) -> Result<usize, RetryError> {
    let tail = &tail[..tail.len().min(most)];
    if source.len() > MAX_RECORD_BYTES - tail.len() {
        return Err(RetryError::Other("record size outside archive retry limits"));
    }
    source
        .try_reserve_exact(tail.len())
        .map_err(|_| "no memory for retry")?;
    source.extend_from_slice(tail);
    let n = super::inflate_zlib(source, out).map_err(RetryError::Decode)?;
    if n != out.len() {
        return Err(RetryError::Other("completed record did not fill destination"));
    }
    Ok(n)
}

#[cold]
fn retry_archive(
    source: &[u8],
    output: &mut [u8],
    archive: Option<&str>,
    offset: u64,
    length: Option<u64>,
    mut read: impl FnMut(&mut [u8], u64) -> Result<(), (usize, HRESULT)>,
) -> Result<usize, &'static str> {
    if source.is_empty() || source.len() > MAX_RECORD_BYTES || output.len() > MAX_RECORD_BYTES {
        return Err("record size outside archive retry limits");
    }
    let mut fresh = Vec::new();
    fresh
        .try_reserve_exact(source.len())
        .map_err(|_| "no memory for retry")?;
    fresh.resize(source.len(), 0);
    let mut read_part = |buf: &mut [u8], at, part| {
        read(buf, at).map_err(|(done, hr)| {
            tracing::warn!(
                archive,
                offset,
                part,
                at,
                requested = buf.len(),
                read = done,
                retry_hr = format_args!("{:#010x}", hr as u32),
                "dstorage: archive retry read failed"
            );
            "archive retry read failed"
        })
    };
    read_part(&mut fresh, offset, "record")?;
    let read_len = fresh.len();
    let digest = blake3::hash(&fresh);
    let changed = source != fresh;
    let mut decoded = Vec::new();
    decoded
        .try_reserve_exact(output.len())
        .map_err(|_| "no memory for retry")?;
    decoded.resize(output.len(), 0);
    let mut trailer_read = 0;
    let result = super::inflate_zlib(&fresh, &mut decoded).or_else(|why| {
        let most = tail_most(output.len(), archive.is_some_and(|name| name.ends_with(".rpf")), page_tail_on);
        if most == 0 {
            return Err(RetryError::Decode(why));
        }
        let at = offset
            .checked_add(source.len() as u64)
            .ok_or("record offset overflow")?;
        let available = length.ok_or("archive length unknown")?.saturating_sub(at);
        let tail = available.min(most as u64) as usize;
        if tail == 0 {
            return Err(RetryError::Decode(why));
        }
        let mut extra = [0; PAGE_TAIL_MOST];
        read_part(&mut extra[..tail], at, "trailer")?;
        trailer_read = tail;
        finish_record(&mut fresh, &mut decoded, &extra[..tail], most)
    });
    tracing::warn!(
        archive, offset, requested = source.len(), read = read_len, trailer_read,
        digest = %digest, changed, written = result.as_ref().ok().copied(),
        recovered = result.is_ok(), reason = result.as_ref().err().map(RetryError::reason),
        "dstorage: retried archive read with zlib-rs"
    );
    let n = result.map_err(|error| match error {
        RetryError::Decode(_) if !changed && source.iter().all(|&byte| byte == 0) => {
            "archive record was all zeros on both reads"
        }
        _ => error.reason(),
    })?;
    output[..n].copy_from_slice(&decoded[..n]);
    Ok(n)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{Destination, E_INVALID_DATA, FILE_METHODS, File, Instance, Object, execute, store};
    use super::*;
    use std::cell::Cell;

    thread_local! {
        pub(in super::super) static NOTIFIED: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
        pub(in super::super) static LIMIT: Cell<Option<usize>> = const { Cell::new(None) };
        pub(in super::super) static LOW_RAM: Cell<Option<bool>> = const { Cell::new(None) };
    }

    #[test]
    fn low_ram_bypasses_the_working_set_until_it_is_over() {
        assert_eq!(effective_limit(MIB, false), MIB);
        assert_eq!(effective_limit(MIB, true), 0);
        assert_eq!(effective_limit(0, false), 0);
        let racing = Key { size: 4096, ..key(u64::MAX - 7) };
        LOW_RAM.set(Some(true));
        Miss(Some((racing, MIB))).remember_stored(&[0x55; 4096]);
        assert!(!shard(&racing).lock().unwrap().data.contains_key(&racing));
        let _ = Miss::remember(racing, MIB, vec![0x55; 4096]);
        assert!(!shard(&racing).lock().unwrap().data.contains_key(&racing));
        LOW_RAM.set(Some(false));
        let _ = Miss::remember(racing, MIB, vec![0x55; 4096]);
        assert!(shard(&racing).lock().unwrap().data.contains_key(&racing));
        assert!(has_cached_bytes());
        LOW_RAM.set(None);
    }

    fn compressed(len: usize) -> Vec<u8> {
        packed(&vec![0x33; len])
    }

    fn compare(request: Request, key: Key, expected: Result<(), HRESULT>, cacheable: bool) -> Vec<u8> {
        let mut baseline = Vec::new();
        let size = request.destination_size as usize;
        for limit in [0, MIB, MIB] {
            let mut out = vec![0xa5; size];
            let request = Request {
                destination: out.as_mut_ptr().cast(),
                ..request
            };
            NOTIFIED.set(None);
            LIMIT.set(Some(limit));
            let result = execute(&request, Some(&Destination::Title)).map(drop);
            LIMIT.set(None);
            assert_eq!(result, expected, "{key:?} limit={limit}");
            assert_eq!(NOTIFIED.take(), Some((request.destination as usize, size)));
            if limit == 0 {
                baseline = out;
            } else {
                assert!(out == baseline, "cached output differed from direct output");
                assert_eq!(shard(&key).lock().unwrap().data.contains_key(&key), cacheable);
            }
        }
        baseline
    }

    fn memory_request(source: &[u8], size: usize) -> (Request, Key) {
        let request = Request {
            options: OPT_ZLIB | OPT_MEMORY_SOURCE,
            source: source.as_ptr().cast(),
            offset: 0,
            source_size: source.len() as u32,
            destination_size: size as u32,
            intermediate_size: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let key = Key {
            source: Source::Memory(*blake3::hash(source).as_bytes()),
            size: size as u32,
        };
        (request, key)
    }

    fn archive(source: &[u8], missing: usize, size: usize, expected: Result<(), HRESULT>) -> Vec<u8> {
        archive_with_first_read(source, missing, size, expected, None)
    }

    fn archive_with_first_read(
        source: &[u8],
        missing: usize,
        size: usize,
        expected: Result<(), HRESULT>,
        first_read: Option<&[u8]>,
    ) -> Vec<u8> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Relaxed);
        let path = std::env::temp_dir().join(format!("coroq-zlib-{}-{id}.rpf", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let handle = std::fs::File::open(&path).unwrap();
        let id = store::FileFingerprint::of(path.to_str().unwrap(), &handle);
        let mut file = Instance {
            base: Object::new("dstorage file", &FILE_METHODS),
            refs: std::sync::atomic::AtomicU32::new(1),
            state: File::new(handle, id),
        };
        let alternate = path.with_extension("first");
        if let Some(bytes) = first_read {
            assert_eq!(bytes.len(), source.len());
            std::fs::write(&alternate, bytes).unwrap();
            let reader = std::fs::File::open(&alternate).unwrap();
            file.state.others = Box::new([OnceLock::from(Some(reader))]);
        }
        let (mut request, mut key) = memory_request(source, size);
        request.source = std::ptr::from_ref(&file).cast();
        request.options = OPT_ZLIB;
        request.source_size -= missing as u32;
        key.source = Source::File {
            generation: file.state.generation,
            offset: 0,
            bytes: request.source_size,
        };
        let cacheable = expected.is_ok() && missing == 0 && first_read.is_none();
        let out = compare(request, key, expected, cacheable);
        drop(file);
        if first_read.is_some() {
            std::fs::remove_file(alternate).unwrap();
        }
        std::fs::remove_file(path).unwrap();
        out
    }

    #[test]
    fn shorter_verified_reread_cannot_publish_the_failed_decoders_tail() {
        let mut bad = compressed(8192);
        *bad.last_mut().unwrap() ^= 1;
        let mut good = compressed(4096);
        assert!(good.len() <= bad.len());
        good.resize(bad.len(), 0);

        let mut partial = vec![0xa5; 8192];
        assert!(super::super::inflate(&bad, &mut partial).is_err());
        assert_eq!(partial[4096], 0x33);
        Scratch::intermediate(8192).unwrap().fill(0xcc);
        let out = archive_with_first_read(&good, 0, 8192, Ok(()), Some(&bad));
        assert_eq!(&out[..4096], &[0x33; 4096]);
        assert_eq!(&out[4096..], &[0xa5; 4096]);
    }

    #[test]
    fn padded_short_stream_publishes_only_the_returned_prefix() {
        let mut stream = vec![0x78, 0x9c, 0x73, 0x04, 0, 0, 0x42, 0, 0x42];
        stream.extend_from_slice(&[0; 64]);
        let (request, key) = memory_request(&stream, 4096);
        let out = compare(request, key, Ok(()), true);
        assert_eq!(out[0], b'A');
        assert!(out[1..].iter().all(|&byte| byte == 0xa5));
    }

    #[test]
    fn zlib_before_bcpack_exposes_only_the_inflated_bytes_on_reuse() {
        let mut retained = super::super::Scratch::intermediate(16384).unwrap();
        retained.fill(0xa5);
        let at = retained.as_ptr();
        drop(retained);
        let compressed = compressed(4096);
        let (mut request, _) = memory_request(&compressed, 8192);
        request.options |= 1 << 1;
        request.intermediate_size = 8192;
        let packed = super::super::unpacked_source(&request, 1).unwrap();
        assert_eq!(packed.as_ptr(), at);
        assert_eq!(&*packed, &[0x33; 4096]);
    }

    #[test]
    fn damaged_streams_preserve_partial_writes_error_and_untouched_tail() {
        for (size, payload) in [(65536, 65536), (393216, 393216), (393216, 393216 - 4096)] {
            let mut source = compressed(payload);
            *source.last_mut().unwrap() ^= 1;
            let out = archive(&source, 0, size, Err(E_INVALID_DATA));
            assert!(out[..payload].iter().all(|&b| b == 0x33));
            assert!(out[payload..].iter().rev().take(64).all(|&b| b == 0xa5));
            let (request, key) = memory_request(&source, size);
            let out = compare(request, key, Err(E_INVALID_DATA), false);
            assert!(out[..payload].iter().all(|&b| b == 0x33));
        }
        let (request, key) = memory_request(b"not a zlib stream", 65536);
        assert!(
            compare(request, key, Err(E_INVALID_DATA), false)
                .iter()
                .all(|&b| b == 0xa5)
        );
    }

    #[test]
    fn complete_short_and_truncated_records_use_the_same_destination_contract() {
        let full = compressed(65536);
        for missing in 0..=4 {
            let out = archive(&full, missing, 65536, Ok(()));
            assert!(out.iter().all(|&b| b == 0x33));
        }
        archive(&full, 5, 65536, Err(E_INVALID_DATA));
        archive(&full, 1, 131072, Err(E_INVALID_DATA));
        let (request, key) = memory_request(&full[..full.len() - 1], 65536);
        compare(request, key, Err(E_INVALID_DATA), false);
        let (request, key) = memory_request(&full, 4 * MIB + 1);
        let out = compare(request, key, Ok(()), false);
        assert_eq!(out[65536], 0xa5);
        let short = compressed(61440);
        let out = archive(&short, 0, 65536, Ok(()));
        assert!(out[..61440].iter().all(|&b| b == 0x33));
        assert!(out[61440..].iter().all(|&b| b == 0xa5));
    }

    fn key(i: u64) -> Key {
        Key {
            source: Source::File {
                generation: i,
                offset: 0,
                bytes: 4,
            },
            size: 8,
        }
    }

    #[test]
    fn stored_result_respects_ram_admission_and_keeps_only_the_verified_prefix() {
        let key = Key {
            size: 16384,
            ..key(u64::MAX)
        };
        let cached = || shard(&key).lock().unwrap().get(&key);
        let payload = vec![0x31; key.size as usize - 7];
        Miss(None).remember_stored(&payload);
        assert!(cached().is_none());
        Miss(Some((key, MIB))).remember_stored(&vec![0; key.size as usize + 1]);
        assert!(cached().is_none());
        Miss(Some((key, MIB))).remember_stored(&payload);
        let hit = cached().expect("disk hit retained for the next read");
        assert_eq!(hit.as_slice(), payload);
        assert_eq!(hit.capacity(), key.size as usize);
    }

    #[test]
    fn only_verified_bytes_become_visible_in_reserved_output() {
        let mut input = compressed(4096);
        let mut data = Vec::with_capacity(8192);
        *input.last_mut().unwrap() ^= 1;
        assert_eq!(inflate_uninit(&input, &mut data, 8192), Err(E_INVALID_DATA));
        assert!(data.is_empty());
        *input.last_mut().unwrap() ^= 1;
        inflate_uninit(&input, &mut data, 8192).unwrap();
        assert_eq!(data, [0x33; 4096]);
    }

    #[test]
    fn allocation_releases_once_and_retries_once_or_returns_oom() {
        let (request, _) = memory_request(b"test", 4096);
        for fail_again in [false, true] {
            let mut attempts = 0;
            let releases = std::cell::Cell::new(0);
            let result = allocate_output(
                &request,
                |data, size| {
                    assert_eq!(releases.get(), attempts);
                    attempts += 1;
                    let fail = attempts == 1 || fail_again;
                    data.try_reserve_exact(if fail { usize::MAX } else { size })
                },
                || releases.set(releases.get() + 1),
            );
            assert_eq!((attempts, releases.get()), (2, 1));
            if fail_again {
                assert_eq!(result.unwrap_err(), super::super::E_OUTOFMEMORY);
            } else {
                let data = result.unwrap();
                assert!(data.is_empty() && data.capacity() >= 4096);
            }
        }
        let data = allocate_output(&request, Vec::try_reserve_exact, || panic!("unneeded release")).unwrap();
        assert!(data.is_empty() && data.capacity() >= 4096);
    }

    #[test]
    fn full_referenced_sweep_releases_last_arcs_after_unlock_and_charges_capacity() {
        let bucket = Mutex::new(Shard::default());
        let mut retired = Vec::new();
        let mut weak = Vec::new();
        let budget = MAX_ENTRIES * 8;
        for i in 0..MAX_ENTRIES as u64 {
            let value = Arc::new(vec![3; 8]);
            weak.push(Arc::downgrade(&value));
            insert_and_collect(&bucket, key(i), &value, budget, &mut retired);
            bucket.lock().unwrap().get(&key(i)).unwrap();
        }
        let active = weak[1].upgrade().unwrap();
        let mut bytes = Vec::with_capacity(budget);
        bytes.push(7);
        let decoded = Arc::new(bytes);
        insert_and_collect(&bucket, key(9000), &decoded, budget, &mut retired);
        assert_eq!(retired.len(), MAX_ENTRIES);
        assert_eq!(Arc::strong_count(&retired[0]), 1);
        assert!(weak.iter().all(|w| w.upgrade().is_some()));
        {
            let shard = bucket.try_lock().expect("shard unlocked before releasing evictions");
            assert_eq!((shard.used, shard.order.len(), shard.data.len()), (budget, 1, 1));
        }
        retired.clear();
        assert!(weak[0].upgrade().is_none());
        assert_eq!(Arc::strong_count(&active), 1);
        assert_eq!(active.as_slice(), &[3; 8]);
        drop(active);
        assert!(weak.iter().all(|w| w.upgrade().is_none()));
        insert_and_collect(&bucket, key(9000), &Arc::new(vec![9; 8]), budget, &mut retired);
        assert!(retired.is_empty());
        assert!(Arc::ptr_eq(&bucket.lock().unwrap().get(&key(9000)).unwrap(), &decoded));
    }

    #[test]
    fn racing_decodes_publish_only_one_value() {
        let bucket = Mutex::new(Shard::default());
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for i in 0..4 {
                let (bucket, start) = (&bucket, &start);
                scope.spawn(move || {
                    let value = Arc::new(vec![i; 8]);
                    start.wait();
                    insert_and_collect(bucket, key(0), &value, 8, &mut Vec::new());
                    assert_eq!(value.as_slice(), &[i; 8]);
                });
            }
        });
        let shard = bucket.lock().unwrap();
        assert_eq!((shard.used, shard.order.len(), shard.data.len()), (8, 1, 1));
    }

    fn alone(child: &str) -> bool {
        if std::env::var_os(child).is_some() {
            return true;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
            .env(child, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed;"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        false
    }

    fn spare() -> (usize, usize) {
        SPARES.with(|spares| {
            let spares = lock_spares(spares);
            assert_eq!(spares.bytes, spares.idle.iter().map(Vec::capacity).sum::<usize>());
            assert!(spares.bytes <= SPARE_BYTES && spares.idle.len() <= SPARE_COUNT);
            assert!(spares.idle.iter().all(Vec::is_empty));
            (spares.idle.len(), spares.bytes)
        })
    }

    fn packed(bytes: &[u8]) -> Vec<u8> {
        let mut output = vec![0; zlib_rs::compress_bound(bytes.len())];
        let (stream, code) = zlib_rs::compress_slice(&mut output, bytes, Default::default());
        assert_eq!(code, zlib_rs::ReturnCode::Ok);
        stream.to_vec()
    }

    fn decode(source: &[u8], size: usize, limit: usize) -> Arc<Vec<u8>> {
        let (request, key) = memory_request(source, size);
        match Miss(Some((key, limit))).serve(&request, SourceBytes::Memory(source)).unwrap() {
            Entry::Decoded(data) => data,
            _ => panic!("a valid stream is kept"),
        }
    }

    #[test]
    fn spare_buffers_fit_closely_and_stay_within_a_worker_s_bound() {
        let mut spares = Spares::new();
        let buffer = |capacity| {
            let data = vec![0xa5; capacity];
            assert_eq!(data.capacity(), capacity);
            data
        };
        for capacity in [73_728, 65_536, 73_729] {
            spares.put(buffer(capacity));
        }
        assert_eq!(spares.take(65_536).map(|d| (d.len(), d.capacity())), Some((0, 65_536)));
        assert_eq!(spares.take(65_536).map(|d| d.capacity()), Some(73_728));
        assert_eq!(spares.take(65_536), None);
        assert_eq!(spares.take(73_730), None);
        spares.put(buffer(SPARE_BYTES + 1));
        spares.put(Vec::new());
        assert_eq!((spares.idle.len(), spares.bytes), (1, 73_729));
        for capacity in [4096, SPARE_BYTES - 4096, 8192] {
            spares.put(buffer(capacity));
        }
        assert_eq!((spares.idle.len(), spares.bytes), (1, 8192));
        for _ in 0..2 * SPARE_COUNT {
            spares.put(buffer(4096));
        }
        assert_eq!((spares.idle.len(), spares.bytes), (SPARE_COUNT, SPARE_COUNT * 4096));
    }

    #[test]
    fn spare_buffers_come_out_of_the_working_set_s_budget() {
        for mb in [192, 512, 768] {
            let shard = mb * MIB / SHARDS;
            for spare in [0, 1, 65_536, MIB, 8 * MIB, 24 * MIB] {
                let all = beside_spares(shard, spare) * SHARDS + spare;
                assert!(all <= mb * MIB && all + SHARDS > mb * MIB, "{mb} MB with {spare} spare bytes: {all}");
            }
        }
        assert_eq!(beside_spares(0, MIB), 0);
    }

    #[test]
    fn blocks_let_go_are_decoded_into_again_without_changing_what_is_read() {
        if !alone("COROQ_TEST_INFLATE_REUSED") {
            return;
        }
        let size = 65_536;
        let payload = |i: usize| -> Vec<u8> {
            (0..if i % 3 == 2 { size / 2 } else { size }).map(|at| (at * 7 + at / 251 + i) as u8).collect()
        };
        let mut reused = 0;
        for i in 0..96 {
            let expected = payload(i);
            let next = SPARES.with(|spares| lock_spares(spares).idle.first().map(|data| data.as_ptr()));
            let data = decode(&packed(&expected), size, size);
            assert_eq!(*data, expected);
            assert_eq!(data.capacity(), size);
            if let Some(next) = next {
                assert_eq!(data.as_ptr(), next);
                reused += 1;
            }
            drop(data);
            assert!(spare().0 <= 1);
            assert_eq!(SPARE_TOTAL.load(Relaxed), spare().1);
        }
        assert!(reused >= 95 - SHARDS, "{reused}");

        let before = spare().0;
        let mut bad = compressed(size);
        *bad.last_mut().unwrap() ^= 1;
        let (request, bad_key) = memory_request(&bad, size);
        let entry = Miss(Some((bad_key, size))).serve(&request, SourceBytes::Memory(&bad)).unwrap();
        assert!(matches!(entry, Entry::Replay(_)));
        assert_eq!(spare().0, before.max(1));

        let short = Key { size: size as u32, ..key(u64::MAX - 1) };
        Miss(Some((short, size))).remember_stored(&[0x31; 100]);
        assert_eq!(shard(&short).lock().unwrap().get(&short).unwrap().as_slice(), [0x31; 100]);

        assert!(has_cached_bytes());
        assert!(release_decoded_bytes() >= size);
        assert_eq!((spare(), SPARE_TOTAL.load(Relaxed)), ((0, 0), 0));
        assert!(!has_cached_bytes());
    }

    #[test]
    fn a_block_still_being_copied_is_never_decoded_into() {
        if !alone("COROQ_TEST_INFLATE_SHARED") {
            return;
        }
        let size = 8192;
        let held: Vec<_> = (0..64u8).map(|i| decode(&packed(&vec![i; size]), size, size)).collect();
        assert_eq!(spare(), (0, 0));
        for (i, data) in held.iter().enumerate() {
            assert_eq!(data.as_slice(), vec![i as u8; size]);
        }
    }

    #[test]
    fn pressure_frees_the_buffers_of_parked_workers_at_once() {
        if !alone("COROQ_TEST_INFLATE_PARKED") {
            return;
        }
        let size = 65_536;
        let one = || std::iter::once(Vec::with_capacity(size));
        let (parked, resume) = (std::sync::Barrier::new(4), std::sync::Barrier::new(4));
        std::thread::scope(|scope| {
            let workers = [1, 2, 3usize].map(|count| {
                let (parked, resume) = (&parked, &resume);
                scope.spawn(move || {
                    let releases = RELEASES.load(Relaxed);
                    keep_spares(releases, (0..count).map(|_| Vec::with_capacity(size)));
                    assert_eq!(spare(), (count, count * size));
                    parked.wait();
                    resume.wait();
                    assert!(take_spare(size, size).is_none());
                    keep_spares(releases, one());
                    assert_eq!(spare(), (0, 0), "in use when memory was given back");
                    LOW_RAM.set(Some(true));
                    keep_spares(RELEASES.load(Relaxed), one());
                    assert_eq!(spare(), (0, 0), "nothing is kept while RAM is low");
                    LOW_RAM.set(Some(false));
                    keep_spares(RELEASES.load(Relaxed), one());
                    assert_eq!(spare(), (1, size));
                    assert!(take_spare(size, size - 1).is_none(), "the working set would refuse it");
                    keep_spares(RELEASES.load(Relaxed), one());
                })
            });
            parked.wait();
            let before = SPARE_TOTAL.load(Relaxed);
            let released = release_decoded_bytes();
            let after = SPARE_TOTAL.load(Relaxed);
            resume.wait();
            assert_eq!((before, released, after), (6 * size, 6 * size, 0));
            for worker in workers {
                worker.join().unwrap();
            }
        });
        assert_eq!(SPARE_TOTAL.load(Relaxed), 0, "a worker that ended takes its buffers along");
    }

    #[test]
    fn pressure_releases_cache_ownership_but_keeps_active_copies() {
        if !alone("COROQ_TEST_DSTORAGE_PRESSURE") {
            return;
        }

        let bucket = shard(&key(0));
        let mut cache = bucket.lock().unwrap();
        cache.insert(key(0), Arc::new(vec![7; 8]), 16, &mut Vec::new());
        cache.insert(key(1), Arc::new(vec![9; 8]), 16, &mut Vec::new());
        let active = cache.get(&key(0)).unwrap();
        let idle = Arc::downgrade(&cache.get(&key(1)).unwrap());
        drop(cache);

        release_decoded();
        assert!(idle.upgrade().is_none());
        assert_eq!(Arc::strong_count(&active), 1);
        assert_eq!(active.as_slice(), &[7; 8]);
        let mut cache = bucket.lock().unwrap();
        assert_eq!((cache.used, cache.order.len(), cache.data.len()), (0, 0, 0));
        cache.insert(key(0), Arc::new(vec![3; 8]), 8, &mut Vec::new());
        assert_eq!(cache.get(&key(0)).unwrap().as_slice(), &[3; 8]);
    }

    #[test]
    fn clock_keeps_hot_entries_and_active_copies_survive_eviction() {
        let mut cache = Shard::default();
        for i in 0..2 {
            cache.insert(key(i), Arc::new(vec![i as u8; 8]), 16, &mut Vec::new());
        }
        let hold = cache.get(&key(0)).unwrap();
        cache.insert(key(2), Arc::new(vec![2; 8]), 16, &mut Vec::new());
        assert!(cache.get(&key(1)).is_none());
        assert!(cache.get(&key(0)).is_some());
        for i in 3..9 {
            cache.insert(key(i), Arc::new(vec![i as u8; 8]), 16, &mut Vec::new());
        }
        assert_eq!(hold.as_slice(), &[0; 8]);
        assert_eq!(cache.used, 16);
    }
    #[test]
    fn concurrent_misses_cannot_double_charge_or_override_a_value() {
        let mut cache = Shard::default();
        for _ in 0..4 {
            cache.insert(key(1), Arc::new(vec![3; 8]), 8, &mut Vec::new());
        }
        assert_eq!((cache.used, cache.order.len()), (8, 1));
        assert!(cache.get(&key(2)).is_none());
        assert!(cache.get(&Key { size: 7, ..key(1) }).is_none());
        cache.insert(key(3), Arc::new(vec![0; 9]), 8, &mut Vec::new());
        assert!(cache.get(&key(1)).is_some());
    }

    #[test]
    fn ram_budget_includes_the_16_gib_tier() {
        for (gib, mb) in [
            (14, 0),
            (15, 192),
            (16, 192),
            (23, 192),
            (24, 512),
            (47, 512),
            (48, 768),
        ] {
            assert_eq!(budget_mb(Some(gib)), mb);
        }
        assert_eq!(budget_mb(None), 0);
    }

    #[test]
    fn short_archive_trailer_requires_checksum_and_exact_length() {
        let data = [
            120, 156, 237, 193, 1, 13, 0, 0, 0, 194, 160, 108, 239, 95, 202, 30, 14, 40, 0, 0, 0, 160, 115, 3, 255,
            173, 16, 61,
        ];
        for missing in 1..=5 {
            let (head, tail) = data.split_at(data.len() - missing);
            let mut out = vec![0; 4096];
            let result = finish_record(&mut head.to_vec(), &mut out, tail, 4);
            if missing == 5 {
                assert!(result.is_err());
            } else {
                assert_eq!(result.unwrap(), 4096);
                assert!(out.iter().all(|&b| b == b'A'));
            }
            assert!(finish_record(&mut head.to_vec(), &mut out, &[0; 4], 4).is_err());
            assert!(finish_record(&mut head.to_vec(), &mut [0; 4097], tail, 4).is_err());
        }
    }

    #[test]
    fn oversized_retry_is_skipped_before_rereading_or_writing() {
        let mut oversized = vec![0xa5; MAX_RECORD_BYTES + 1];
        let mut small = [0x33; 16];
        assert_eq!(
            retry_archive(&small, &mut oversized, None, 0, None, |_, _| panic!(
                "unexpected reread"
            )),
            Err("record size outside archive retry limits")
        );
        assert_eq!(
            retry_archive(&oversized, &mut small, None, 0, None, |_, _| panic!(
                "unexpected reread"
            )),
            Err("record size outside archive retry limits")
        );
        assert!(oversized.iter().all(|&b| b == 0xa5));
        assert_eq!(small, [0x33; 16]);

        oversized.truncate(MAX_RECORD_BYTES);
        assert_eq!(
            finish_record(&mut oversized, &mut small, &[0; 4], 4),
            Err(RetryError::Other("record size outside archive retry limits"))
        );
        assert_eq!(oversized.len(), MAX_RECORD_BYTES);
    }

    #[test]
    fn file_retry_requires_a_complete_valid_stream() {
        let good = [
            120, 156, 237, 193, 1, 13, 0, 0, 0, 194, 160, 108, 239, 95, 202, 30, 14, 40, 0, 0, 0, 160, 115, 3, 255,
            173, 16, 61,
        ];
        let mut bad = good;
        bad[27] ^= 1;
        let mut output = vec![0; 8192];
        assert!(super::super::inflate(&bad, &mut output).is_err());
        let retry = retry_archive(&bad, &mut output, None, 123, None, |buf, _| {
            buf.copy_from_slice(&bad);
            Ok(())
        });
        assert_eq!(retry, Err("incorrect data check"));
        output.fill(0xa5);
        let n = retry_archive(&bad, &mut output, Some("test.rpf"), 123, None, |buf, _| {
            buf.copy_from_slice(&good);
            Ok(())
        })
        .unwrap();
        assert_eq!(n, 4096);
        assert_eq!(&output[..n], &[0x41; 4096]);
        assert!(output[n..].iter().all(|&b| b == 0xa5));
    }

    #[test]
    fn zero_record_diagnosis_requires_two_complete_identical_reads() {
        let zeros = [0; 32];
        let mut damaged = zeros;
        damaged[31] = 1;
        let mut out = [0xa5; 4096];
        let raw = |bytes: &[u8]| super::super::inflate_zlib(bytes, &mut [0; 4096]).unwrap_err();
        for (first, second, expected) in [
            (zeros, zeros, "archive record was all zeros on both reads"),
            (damaged, zeros, raw(&zeros)),
            (zeros, damaged, raw(&damaged)),
            (damaged, damaged, raw(&damaged)),
        ] {
            let result = retry_archive(&first, &mut out, None, 0, None, |buf, _| {
                buf.copy_from_slice(&second);
                Ok(())
            });
            assert_eq!(result, Err(expected));
            assert_eq!(out, [0xa5; 4096]);
        }
        assert_eq!(
            retry_archive(&[], &mut out, None, 0, None, |_, _| panic!("unexpected reread")),
            Err("record size outside archive retry limits")
        );
        assert_eq!(
            retry_archive(&zeros, &mut out, None, 0, None, |_, _| Err((8, E_INVALID_DATA))),
            Err("archive retry read failed")
        );
        archive(&zeros, 0, 4096, Err(E_INVALID_DATA));
    }

    #[test]
    fn zero_record_diagnosis_excludes_trailer_bytes_and_preserves_io_errors() {
        let mut out = vec![0xa5; 65536];
        for fail_trailer in [false, true] {
            let read = |buf: &mut [u8], at| {
                if at == 0 {
                    buf.fill(0);
                } else {
                    assert_eq!(at, 32);
                    if fail_trailer {
                        return Err((0, E_INVALID_DATA));
                    }
                    buf.fill(1);
                }
                Ok(())
            };
            let result = retry_archive(&[0; 32], &mut out, Some("test.rpf"), 0, Some(36), read);
            let why = if fail_trailer {
                "archive retry read failed"
            } else {
                "archive record was all zeros on both reads"
            };
            assert_eq!(result, Err(why));
            assert!(out.iter().all(|&b| b == 0xa5));
        }
    }

    #[test]
    fn failed_reread_never_uses_a_partial_record_or_replaces_the_first_writes() {
        let mut record = compressed(65536);
        let mut out = vec![0xa5; 65536];
        let mut calls = 0;
        let result = retry_archive(&record, &mut out, Some("test.rpf"), 123, Some(4096), |buf, at| {
            calls += 1;
            assert_eq!(at, 123);
            buf[..8].copy_from_slice(&record[..8]);
            Err((8, E_INVALID_DATA))
        });
        assert_eq!(result, Err("archive retry read failed"));
        assert_eq!(calls, 1);
        assert!(out.iter().all(|&b| b == 0xa5));

        *record.last_mut().unwrap() ^= 1;
        let result = retry_archive(
            &vec![0; record.len()],
            &mut out,
            Some("test.rpf"),
            123,
            Some(4096),
            |buf, at| {
                if at == 123 {
                    buf.copy_from_slice(&record);
                } else {
                    assert_eq!(at, 123 + record.len() as u64);
                    buf.fill(0);
                }
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(out.iter().all(|&b| b == 0xa5));
    }

    #[test]
    fn repeated_decode_matches_bytes_and_never_reuses_a_mutated_memory_source() {
        fn serve_with_limit(request: &Request, limit: usize) -> Option<Result<Entry<'_>, HRESULT>> {
            match lookup_with_limit(request, limit) {
                Lookup::Hit(bytes) => Some(Ok(Entry::Decoded(bytes))),
                Lookup::Miss(miss) => {
                    Some(super::super::unpacked_source(request, 0).and_then(|source| miss.serve(request, source)))
                }
                Lookup::Direct => None,
            }
        }

        let mut src: [u8; 28] = [
            120, 156, 237, 193, 1, 13, 0, 0, 0, 194, 160, 108, 239, 95, 202, 30, 14, 40, 0, 0, 0, 160, 115, 3, 255,
            173, 16, 61,
        ];
        let mut req = Request {
            options: OPT_ZLIB | OPT_MEMORY_SOURCE,
            source: src.as_ptr().cast(),
            offset: 0,
            source_size: src.len() as u32,
            destination_size: 8192,
            intermediate_size: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        assert!(matches!(serve_with_limit(&req, 0), Some(Ok(Entry::Uncached(_)))));
        let decoded = |r: &Request| match serve_with_limit(r, MIB).unwrap().unwrap() {
            Entry::Decoded(bytes) => bytes,
            Entry::Uncached(_) => panic!("cacheable stream unexpectedly bypassed the cache"),
            Entry::Replay(_) => panic!("valid stream unexpectedly failed"),
        };
        let first = decoded(&req);
        let again = decoded(&req);
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(first.as_slice(), &[0x41; 4096]);
        src.copy_from_slice(&[
            120, 156, 237, 193, 1, 13, 0, 0, 0, 194, 160, 110, 239, 31, 202, 30, 14, 40, 0, 0, 0, 160, 115, 3, 15, 60,
            32, 61,
        ]);
        req.source = src.as_ptr().cast();
        let changed = decoded(&req);
        assert_eq!(changed.as_slice(), &[0x42; 4096]);
        req.options |= super::super::OPT_BCPACK;
        assert!(serve_with_limit(&req, MIB).is_none());
    }

    #[test]
    fn source_ranges_and_output_limits_distinguish_entries() {
        let original = key(1);
        let mut other = original;
        if let Source::File { ref mut offset, .. } = other.source {
            *offset = 65536;
        }
        assert_ne!(original, other);
        if let Source::File {
            ref mut offset,
            ref mut bytes,
            ..
        } = other.source
        {
            *offset = 0;
            *bytes += 1;
        }
        assert_ne!(original, other);
        assert_ne!(original, key(2));
    }
}

#[cfg(test)]
mod page_tail_tests {
    use super::*;

    #[test]
    fn only_rpf_chunks_and_pages_get_a_tail() {
        assert_eq!(tail_most(65536, true, || true), 4);
        assert_eq!(tail_most(65536, true, || false), 4);
        assert_eq!(tail_most(2400, true, || true), PAGE_TAIL_MOST);
        assert_eq!(tail_most(MIB, true, || true), PAGE_TAIL_MOST);
        assert_eq!(tail_most(MIB + 1, true, || true), 0);
        assert_eq!(tail_most(2400, true, || false), 0);
        assert_eq!(tail_most(2400, false, || true), 0);
    }

    #[test]
    fn a_short_stream_in_a_small_rpf_page_is_recovered() {
        let mut bytes = vec![0u8; 2400];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = ((i as u32).wrapping_mul(2_654_435_761) >> 13) as u8;
        }
        let mut compressed = vec![0; zlib_rs::compress_bound(bytes.len())];
        let (encoded, code) = zlib_rs::compress_slice(&mut compressed, &bytes, Default::default());
        assert_eq!(code, zlib_rs::ReturnCode::Ok);
        let disk = encoded.to_vec();
        let lost = &disk[..disk.len() - 5];
        let read = |buf: &mut [u8], at: u64| {
            let start = (at - 40) as usize;
            let from = disk.get(start..start + buf.len()).ok_or((0, super::super::E_INVALID_DATA))?;
            buf.copy_from_slice(from);
            Ok(())
        };
        let mut out = vec![0xa5; bytes.len()];
        assert!(super::super::inflate_zlib(lost, &mut out).is_err());
        assert_eq!(retry_archive(lost, &mut out, Some("packs.rpf"), 40, Some(40 + disk.len() as u64), read), Ok(2400));
        assert_eq!(out, bytes);
        let mut other = vec![0xa5; bytes.len()];
        assert!(retry_archive(lost, &mut other, Some("other.bin"), 40, Some(40 + disk.len() as u64), read).is_err());
        assert!(other.iter().all(|&b| b == 0xa5));
    }
}
