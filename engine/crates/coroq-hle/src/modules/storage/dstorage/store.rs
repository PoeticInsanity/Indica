// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::OpenOptions;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::ops::Range;
use std::os::windows::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};

use coroq_base::disk_stands::{self, Place};

use super::scratch::{RETAIN_CAP, Scratch};
use super::{OPT_BCPACK, OPT_MEMORY_SOURCE, OPT_ZLIB, Request};

pub(crate) fn check() -> bool {
    static CHECK: OnceLock<bool> = OnceLock::new();
    cfg!(feature = "diagnostics")
        && *CHECK.get_or_init(|| std::env::var_os("COROQ_DSTORAGE_CACHE_CHECK").is_some_and(|v| v == "1"))
}

const MAGIC: &[u8; 16] = b"kvrq dstorage\0\0\0";
const FORMAT: u32 = 1;
const HEADER: u64 = 48;
const KEY: usize = 48;
const INDEX_RECORD: usize = KEY + 8 + 4 + 4 + 4 + 4;
const RECORD_MAGIC: u32 = u32::from_le_bytes(*b"LDSR");
const RECORD_HEAD: usize = 4 + 4 + KEY;
const QUEUE_BYTES: u64 = 256 << 20;
const ZLIB_STORE_MIN_BYTES: u32 = 16 * 1024;
const DEFAULT_CAP_GB: u64 = 256;
const DEFAULT_ZLIB_CAP_MB: u64 = 8192;
const DISK_MARGIN: u64 = 4 << 20;
const WRITE_MERGE_MAX: usize = 64 << 10;
const WRITE_GROUP_BYTES: usize = 256 << 10;
const WRITE_BATCH_MAX: usize = 32;
const WRITE_BATCH_BYTES: usize = 16 << 20;
const INDEX_CHUNK_RECORDS: usize = (64 << 10) / INDEX_RECORD;

const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;

const LOADING: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;

static HITS: AtomicU64 = AtomicU64::new(0);
static HIT_BYTES: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
static BAD: AtomicU64 = AtomicU64::new(0);
static MEMORY: AtomicU64 = AtomicU64::new(0);
static UNREADY: AtomicU64 = AtomicU64::new(0);
static UNKNOWN_FILE: AtomicU64 = AtomicU64::new(0);
static STORED: AtomicU64 = AtomicU64::new(0);
static STORED_BYTES: AtomicU64 = AtomicU64::new(0);
static DUPLICATES: AtomicU64 = AtomicU64::new(0);
static AVOIDED_BYTES: AtomicU64 = AtomicU64::new(0);
static CHECKED: AtomicU64 = AtomicU64::new(0);
static DIFFERENT: AtomicU64 = AtomicU64::new(0);
static DATA_END: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

const SHARD_BITS: u32 = 4;
const INDEX_SHARDS: usize = 1 << SHARD_BITS;
type IndexMap = HashMap<Key, Loc, BuildHasherDefault<KeyHasher>>;

struct Store {
    data: PathBuf,
    bcpack_cap: u64,
    disk_kept_free: bool,
    zlib_cap: u64,
    bcpack_bytes: AtomicU64,
    zlib_bytes: AtomicU64,
    state: AtomicU8,
    index: [RwLock<IndexMap>; INDEX_SHARDS],
    entries: AtomicU64,
    #[cfg(test)]
    checksummed_bytes: AtomicU64,
    queue: Mutex<VecDeque<Entry>>,
    wake: Condvar,
    writing: AtomicBool,
    low_space_logged: AtomicBool,
    pending: AtomicU64,
    pending_keys: Mutex<HashSet<Key, BuildHasherDefault<KeyHasher>>>,
    dropped: AtomicU64,
    over_cap: AtomicU64,
}

impl Store {
    fn new(dir: &Path, cap: u64) -> Self {
        Self {
            data: dir.join("data.bin"),
            bcpack_cap: cap,
            disk_kept_free: false,
            zlib_cap: DEFAULT_ZLIB_CAP_MB << 20,
            bcpack_bytes: AtomicU64::new(HEADER),
            zlib_bytes: AtomicU64::new(0),
            state: AtomicU8::new(LOADING),
            index: std::array::from_fn(|_| RwLock::new(IndexMap::default())),
            entries: AtomicU64::new(0),
            #[cfg(test)]
            checksummed_bytes: AtomicU64::new(0),
            queue: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            writing: AtomicBool::new(true),
            low_space_logged: AtomicBool::new(false),
            pending: AtomicU64::new(0),
            pending_keys: Mutex::default(),
            dropped: AtomicU64::new(0),
            over_cap: AtomicU64::new(0),
        }
    }

    fn publish_usage(&self, data_end: u64, zlib_bytes: u64) {
        self.zlib_bytes.store(zlib_bytes, Relaxed);
        self.bcpack_bytes.store(data_end.saturating_sub(zlib_bytes), Relaxed);
        DATA_END.store(data_end, Relaxed);
    }

    fn shard(&self, key: &Key) -> &RwLock<IndexMap> {
        &self.index[key.shard()]
    }

    fn lookup(&self, key: &Key) -> Option<Loc> {
        self.shard(key)
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .copied()
    }

    fn evict(&self, key: &Key, bad: Loc) {
        let mut index = self.shard(key).write().unwrap_or_else(|e| e.into_inner());
        if index.get(key) == Some(&bad) {
            index.remove(key);
            self.entries.fetch_sub(1, Relaxed);
        }
    }

    fn payload_crc(&self, bytes: &[u8]) -> u32 {
        #[cfg(test)]
        self.checksummed_bytes.fetch_add(bytes.len() as u64, Relaxed);
        zlib_rs::crc32::crc32(0, bytes)
    }

    fn drain_queue(&self, stop: bool) {
        let discarded = {
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if stop {
                self.writing.store(false, Release);
            }
            std::mem::take(&mut *queue)
        };
        self.dropped.fetch_add(discarded.len() as u64, Relaxed);
        drop(discarded);
    }

    fn stop_writing(&self) {
        self.drain_queue(true);
    }

    fn fail_startup(&self) {
        self.stop_writing();
        self.state.store(FAILED, Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Loc {
    offset: u64,
    path_len: u32,
    len: u32,
    crc: u32,
}

impl Loc {
    fn record_len(&self) -> u64 {
        (RECORD_HEAD + self.path_len as usize + self.len as usize) as u64
    }
}

struct Entry {
    key: Key,
    path: Box<str>,
    bytes: Kept,
}

static STORE: OnceLock<Store> = OnceLock::new();

pub(super) fn discard_pending() {
    if let Some(store) = current_store() {
        store.drain_queue(false);
    }
}

fn current_store() -> Option<&'static Store> {
    #[cfg(test)]
    if let Some(store) = tests::LOCAL_STORE.get() {
        return Some(store);
    }
    STORE.get()
}

fn zlib_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn store_zlib_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    #[cfg(test)]
    if tests::LOCAL_STORE.get().is_some() {
        return true;
    }
    *ENABLED.get_or_init(|| zlib_on(std::env::var("COROQ_DSTORAGE_STORE_ZLIB").ok().as_deref()))
}

fn parse_cap_bytes(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_CAP_GB)
        .saturating_mul(1 << 30)
}

fn parse_zlib_cap_bytes(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_ZLIB_CAP_MB)
        .saturating_mul(1 << 20)
}

const RESERVE_LEAST: u64 = 12 << 30;
const RESERVE_MOST: u64 = 16 << 30;
const USUAL_BYTES: u64 = 24 << 30;

fn reserve_floor(total: u64) -> u64 {
    (total / 10).clamp(RESERVE_LEAST, RESERVE_MOST)
}

fn disk_budget(space: Option<(u64, u64)>, clean: bool, held: u64) -> u64 {
    let Some((free, total)) = space else { return 0 };
    let floor = match clean {
        true if held < USUAL_BYTES => reserve_floor(total),
        true => reserve_floor(total).max(total / 20),
        false => 0,
    };
    free.saturating_sub(floor).saturating_sub(DISK_MARGIN)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Excess {
    bcpack: u64,
    disk: u64,
}

fn launch_excess(bcpack: u64, cap: u64, space: Option<(u64, u64)>) -> Excess {
    let over = bcpack > cap - cap.div_ceil(8);
    Excess {
        bcpack: if over { bcpack - (cap - cap.div_ceil(4)) } else { 0 },
        disk: space.map_or(0, |(free, total)| (reserve_floor(total) + DISK_MARGIN).saturating_sub(free)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Record {
    offset: u64,
    len: u64,
    plain_zlib: bool,
}

fn launch_keep(records: &mut [Record], data: Range<u64>, excess: Excess, oldest_go: bool) -> Range<u64> {
    records.sort_unstable();
    let mut keep = data.clone();
    let mut bcpack = 0;
    let mut enough = |freed: u64, record: &Record| {
        let done = bcpack >= excess.bcpack && freed >= excess.disk;
        bcpack += if record.plain_zlib { 0 } else { record.len };
        done
    };
    if oldest_go {
        for record in records.iter() {
            keep.start = record.offset;
            if enough(record.offset - data.start, record) {
                return keep;
            }
        }
        keep.start = data.end;
    } else {
        for record in records.iter().rev() {
            if enough(data.end - keep.end, record) {
                return keep;
            }
            keep.end = record.offset;
        }
        keep.end = data.start;
    }
    keep
}

const FSCTL_SET_SPARSE: u32 = 0x0009_00c4;
const FSCTL_SET_ZERO_DATA: u32 = 0x0009_80c8;

fn file_control(file: &std::fs::File, code: u32, input: &[u64]) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let mut returned = 0;
    let ok = unsafe {
        windows_sys::Win32::System::IO::DeviceIoControl(
            file.as_raw_handle(),
            code,
            input.as_ptr().cast(),
            size_of_val(input) as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

fn set_sparse(file: &std::fs::File) -> std::io::Result<()> {
    file_control(file, FSCTL_SET_SPARSE, &[])
}

fn give_back(file: &std::fs::File, range: Range<u64>) -> std::io::Result<()> {
    file_control(file, FSCTL_SET_ZERO_DATA, &[range.start, range.end])
}

fn batch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn batching() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| batch_on(std::env::var("COROQ_STORE_BATCH").ok().as_deref()))
}

pub(crate) fn open(dir: PathBuf) {
    let asked = std::env::var("COROQ_DSTORAGE_CACHE_GB").ok();
    let mut store = Store::new(&dir, parse_cap_bytes(asked.as_deref()));
    store.disk_kept_free = asked.is_none() && coroq_base::bounded::on();
    store.zlib_cap = if store_zlib_enabled() {
        parse_zlib_cap_bytes(std::env::var("COROQ_DSTORAGE_ZLIB_CAP_MB").ok().as_deref())
    } else {
        0
    };
    tracing::info!(
        zlib = store_zlib_enabled(),
        cap_mb = store.zlib_cap >> 20,
        clean = coroq_base::bounded::on(),
        "dstorage store (COROQ_DSTORAGE_STORE_ZLIB, COROQ_DSTORAGE_ZLIB_CAP_MB, COROQ_STORE_CLEAN)"
    );
    if STORE.set(store).is_err() {
        return;
    }
    let Some(store) = STORE.get() else { return };
    let started = std::thread::Builder::new()
        .name("dstorage store".into())
        .spawn(move || match load(store, &dir) {
            Ok(mut files) => {
                store.state.store(READY, Release);
                if let Err(error) = files.settle() {
                    tracing::warn!(%error, "dstorage store: the space of the records let go at launch is not given back");
                }
                write(store, files);
            }
            Err(error) => {
                store.fail_startup();
                tracing::warn!(dir = %dir.display(), %error, "dstorage store: cannot be opened; nothing is stored or served");
            }
        });
    if started.is_err() {
        store.fail_startup();
    }
}

fn identity() -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(&FORMAT.to_le_bytes());
    for part in coroq_formats::bcpack::IDENTITY {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    *hash.finalize().as_bytes()
}

struct Files {
    data: std::fs::File,
    index: std::fs::File,
    data_end: u64,
    index_end: u64,
    hole: u64,
    let_go: bool,
}

impl Files {
    fn held(&self) -> u64 {
        self.data_end - self.hole
    }

    fn settle(&mut self) -> std::io::Result<()> {
        if std::mem::take(&mut self.let_go) {
            self.index_end = keep_index(&self.index, self.index_end, HEADER + self.hole..self.data_end)?;
        }
        if self.hole > 0 {
            set_sparse(&self.data)?;
            give_back(&self.data, HEADER..HEADER + self.hole)?;
        }
        Ok(())
    }
}

fn keep_index(index: &std::fs::File, end: u64, keep: Range<u64>) -> std::io::Result<u64> {
    let mut chunk = vec![0u8; INDEX_CHUNK_RECORDS * INDEX_RECORD];
    let mut kept = Vec::with_capacity(chunk.len());
    let (mut from, mut to) = (HEADER, HEADER);
    while from < end {
        let n = (end - from).min(chunk.len() as u64) as usize;
        read_all_at(index, &mut chunk[..n], from)?;
        from += n as u64;
        kept.clear();
        for record in chunk[..n].chunks_exact(INDEX_RECORD) {
            if keep.contains(&u64::from_le_bytes(record[KEY..KEY + 8].try_into().unwrap_or_default())) {
                kept.extend_from_slice(record);
            }
        }
        write_all_at(index, &kept, to)?;
        to += kept.len() as u64;
    }
    index.set_len(to)?;
    Ok(to)
}

fn read_all_at(file: &std::fs::File, out: &mut [u8], at: u64) -> std::io::Result<()> {
    disk_stands::here(Place::Reads);
    super::read_exact_at(file, out, at).map_err(|(_, hr)| {
        if hr == super::E_HANDLE_EOF {
            std::io::ErrorKind::UnexpectedEof.into()
        } else {
            std::io::Error::from_raw_os_error(hr & 0xffff)
        }
    })
}

fn write_all_at(file: &std::fs::File, mut bytes: &[u8], mut at: u64) -> std::io::Result<()> {
    disk_stands::here(Place::Store);
    while !bytes.is_empty() {
        match file.seek_write(bytes, at)? {
            0 => return Err(std::io::ErrorKind::WriteZero.into()),
            n => {
                bytes = &bytes[n..];
                at += n as u64;
            }
        }
    }
    Ok(())
}

fn load(store: &Store, dir: &Path) -> std::io::Result<Files> {
    let space = if store.disk_kept_free { crate::modules::storage::local::host_space(dir) } else { None };
    load_with(store, dir, space, set_sparse)
}

fn load_with(
    store: &Store,
    dir: &Path,
    space: Option<(u64, u64)>,
    sparse: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<Files> {
    let open = |name: &str| {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(FILE_SHARE_READ)
            .open(dir.join(name))
    };
    let (data, index) = (open("data.bin")?, open("index.bin")?);
    let mut header = [0u8; HEADER as usize];
    header[..16].copy_from_slice(MAGIC);
    header[16..].copy_from_slice(&identity());
    let ours = |file: &std::fs::File| {
        let mut found = [0u8; HEADER as usize];
        match read_all_at(file, &mut found, 0) {
            Ok(()) => Ok(found == header),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) => Err(e),
        }
    };
    let start_over = |data: std::fs::File, index: std::fs::File, why: &str| -> std::io::Result<Files> {
        let had = data.metadata()?.len();
        data.set_len(0)?;
        index.set_len(0)?;
        write_all_at(&data, &header, 0)?;
        write_all_at(&index, &header, 0)?;
        tracing::info!(dir = %dir.display(), emptied_mb = had >> 20, why, "dstorage store: new");
        store.publish_usage(HEADER, 0);
        Ok(Files {
            data,
            index,
            data_end: HEADER,
            index_end: HEADER,
            hole: 0,
            let_go: false,
        })
    };
    let valid_data = ours(&data)?;
    let valid_index = ours(&index)?;
    if !valid_data || !valid_index {
        return start_over(data, index, "another decoder, format or none before");
    }
    let data_len = data.metadata()?.len();
    let index_len = index.metadata()?.len();
    let whole = (index_len - HEADER) as usize / INDEX_RECORD;
    let mut maps: [IndexMap; INDEX_SHARDS] =
        std::array::from_fn(|_| IndexMap::with_capacity_and_hasher(whole / INDEX_SHARDS, Default::default()));
    let (mut data_end, mut bad) = (HEADER, 0u64);
    let mut zlib_bytes = 0u64;
    let mut chunk = vec![0u8; INDEX_CHUNK_RECORDS.min(whole.max(1)) * INDEX_RECORD];
    let mut remaining = whole;
    let mut at = HEADER;
    while remaining > 0 {
        let take = remaining.min(INDEX_CHUNK_RECORDS);
        let bytes = take * INDEX_RECORD;
        read_all_at(&index, &mut chunk[..bytes], at)?;
        for record in chunk[..bytes].chunks_exact(INDEX_RECORD) {
            let word = |off: usize| u32::from_le_bytes(record[off..off + 4].try_into().unwrap_or_default());
            let own = word(INDEX_RECORD - 4);
            let loc = Loc {
                offset: u64::from_le_bytes(record[KEY..KEY + 8].try_into().unwrap_or_default()),
                path_len: word(KEY + 8),
                len: word(KEY + 12),
                crc: word(KEY + 16),
            };
            if zlib_rs::crc32::crc32(0, &record[..INDEX_RECORD - 4]) != own
                || loc.offset < HEADER
                || loc.offset.saturating_add(loc.record_len()) > data_len
            {
                bad += 1;
                continue;
            }
            let key = Key(record[..KEY].try_into().unwrap_or([0; KEY]));
            if key.plain_zlib() {
                zlib_bytes = zlib_bytes.saturating_add(loc.record_len());
            }
            maps[key.shard()].insert(key, loc);
            data_end = data_end.max(loc.offset + loc.record_len());
        }
        remaining -= take;
        at += bytes as u64;
    }
    if zlib_bytes > 0 && store.zlib_cap == 0 {
        return start_over(data, index, "plain zlib results are no longer stored (COROQ_DSTORAGE_STORE_ZLIB)");
    }
    let index_end = HEADER + (whole * INDEX_RECORD) as u64;
    if index_len > index_end {
        index.set_len(index_end)?;
    }
    if data_len > data_end {
        data.set_len(data_end)?;
    }
    let locs = || maps.iter().flat_map(IndexMap::iter);
    let first = locs().map(|(_, loc)| loc.offset).min().unwrap_or(HEADER);
    let mut files = Files { data, index, data_end, index_end, hole: first - HEADER, let_go: false };
    let excess = launch_excess(files.held().saturating_sub(zlib_bytes + HEADER), store.bcpack_cap, space);
    if excess != Excess::default() && first < data_end {
        let mut records: Vec<_> = locs()
            .map(|(key, loc)| Record { offset: loc.offset, len: loc.record_len(), plain_zlib: key.plain_zlib() })
            .collect();
        let sparse = sparse(&files.data);
        let keep = launch_keep(&mut records, first..data_end, excess, sparse.is_ok());
        let before = records.len();
        zlib_bytes = 0;
        for map in &mut maps {
            map.retain(|key, loc| {
                let kept = keep.contains(&loc.offset);
                zlib_bytes += if kept && key.plain_zlib() { loc.record_len() } else { 0 };
                kept
            });
        }
        let kept = maps.iter().map(IndexMap::len).sum::<usize>();
        tracing::info!(
            let_go = before - kept,
            kept,
            freed_mb = (data_end - first - (keep.end - keep.start)) >> 20,
            bcpack_over_mb = excess.bcpack >> 20,
            disk_short_mb = excess.disk >> 20,
            newest = sparse.is_err(),
            "dstorage store: records let go at launch, for the budget or for the disk's free space (never while playing)"
        );
        if keep.is_empty() {
            (files.hole, files.data_end) = (0, HEADER);
        } else {
            (files.hole, files.data_end) = (keep.start - HEADER, keep.end);
        }
        if files.data_end < data_end {
            files.index_end = keep_index(&files.index, index_end, keep)?;
            files.data.set_len(files.data_end)?;
        } else {
            files.let_go = true;
        }
    }
    let entries: usize = maps.iter().map(IndexMap::len).sum();
    store.entries.store(entries as u64, Relaxed);
    store.publish_usage(files.held(), zlib_bytes);
    tracing::info!(
        dir = %dir.display(),
        entries,
        mb = files.held() >> 20,
        bcpack_cap_gb = store.bcpack_cap >> 30,
        zlib_mb = zlib_bytes >> 20,
        zlib_cap_mb = store.zlib_cap >> 20,
        bad_records = bad,
        torn_index_bytes = index_len - index_end,
        unindexed_data_bytes = data_len - data_end,
        "dstorage store: read"
    );
    for (shard, map) in store.index.iter().zip(maps) {
        *shard.write().unwrap_or_else(|e| e.into_inner()) = map;
    }
    Ok(files)
}

#[cfg(test)]
enum WriteOutcome {
    Stored,
    Duplicate,
}

#[cfg(test)]
fn append_entry(
    store: &Store,
    files: &mut Files,
    entry: &Entry,
    write_buf: &mut Vec<u8>,
) -> std::io::Result<WriteOutcome> {
    let before = files.index_end;
    append_batch(store, files, std::slice::from_ref(entry), write_buf, &mut Vec::new())?;
    assert!(store.lookup(&entry.key).is_some());
    Ok(if files.index_end == before {
        WriteOutcome::Duplicate
    } else {
        WriteOutcome::Stored
    })
}

fn append_batch(
    store: &Store,
    files: &mut Files,
    batch: &[Entry],
    write_buf: &mut Vec<u8>,
    index_buf: &mut Vec<u8>,
) -> std::io::Result<()> {
    let held = files.held();
    append_batch_with(
        store,
        files,
        batch,
        write_buf,
        index_buf,
        |dir| {
            if cfg!(test) {
                return u64::MAX;
            }
            disk_budget(
                crate::modules::storage::local::host_space(dir),
                coroq_base::bounded::on(),
                held,
            )
        },
        write_all_at,
    )
}

fn append_batch_with(
    store: &Store,
    files: &mut Files,
    batch: &[Entry],
    write_buf: &mut Vec<u8>,
    index_buf: &mut Vec<u8>,
    budget: impl FnOnce(&Path) -> u64,
    write_at: impl Fn(&std::fs::File, &[u8], u64) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let flush_data = |buf: &mut Vec<u8>, end: u64| -> std::io::Result<()> {
        if !buf.is_empty() {
            write_at(&files.data, buf, end - buf.len() as u64)?;
            buf.clear();
        }
        Ok(())
    };
    let mut duplicates = 0u64;
    let mut over_cap = 0u64;
    let mut oversized = 0u64;
    let mut pending: Vec<&Entry> = Vec::with_capacity(batch.len());
    for entry in batch {
        if store.lookup(&entry.key).is_some() || pending.iter().any(|earlier| earlier.key == entry.key) {
            duplicates += 1;
        } else {
            pending.push(entry);
        }
    }
    if duplicates > 0 {
        DUPLICATES.fetch_add(duplicates, Relaxed);
    }
    if pending.is_empty() {
        return Ok(());
    }

    write_buf.clear();
    index_buf.clear();
    index_buf.reserve(pending.len() * INDEX_RECORD);
    let mut committed: Vec<(Key, Loc)> = Vec::with_capacity(pending.len());
    let mut available = budget(store.data.parent().unwrap_or(Path::new(".")));
    let mut next_data_end = files.data_end;
    let mut zlib_bytes = store.zlib_bytes.load(Relaxed);
    let mut stored_bytes = 0u64;

    for entry in pending {
        let bytes = &entry.bytes.data;
        let (Ok(path_len), Ok(len)) = (u32::try_from(entry.path.len()), u32::try_from(bytes.len())) else {
            oversized += 1;
            continue;
        };
        let head_len = RECORD_HEAD + entry.path.len();
        let record_len = head_len as u64 + u64::from(len);
        let plain_zlib = entry.key.plain_zlib();
        let remaining = if plain_zlib {
            store.zlib_cap.saturating_sub(zlib_bytes)
        } else {
            store
                .bcpack_cap
                .saturating_sub((next_data_end - files.hole).saturating_sub(zlib_bytes))
        };
        if record_len > remaining {
            over_cap += 1;
            continue;
        }
        let growth = record_len + INDEX_RECORD as u64;
        if growth > available {
            if !store.low_space_logged.swap(true, Relaxed) {
                tracing::warn!("dstorage store: insufficient or unknown free space, skipping writes");
            }
            continue;
        }
        available -= growth;
        if plain_zlib {
            zlib_bytes += record_len;
        }
        let loc = Loc {
            offset: next_data_end,
            path_len,
            len,
            crc: store.payload_crc(bytes),
        };
        let merge = bytes.len() <= WRITE_MERGE_MAX;
        let buffered = if merge { head_len + bytes.len() } else { head_len };
        if write_buf.len() + buffered > WRITE_GROUP_BYTES {
            flush_data(write_buf, loc.offset)?;
        }
        write_buf.reserve(buffered);
        write_buf.extend_from_slice(&RECORD_MAGIC.to_le_bytes());
        write_buf.extend_from_slice(&loc.path_len.to_le_bytes());
        write_buf.extend_from_slice(&entry.key.0);
        write_buf.extend_from_slice(entry.path.as_bytes());
        if merge {
            write_buf.extend_from_slice(bytes);
        } else {
            let payload_at = loc.offset + head_len as u64;
            flush_data(write_buf, payload_at)?;
            write_at(&files.data, bytes, payload_at)?;
        }
        let mut record = [0u8; INDEX_RECORD];
        record[..KEY].copy_from_slice(&entry.key.0);
        record[KEY..KEY + 8].copy_from_slice(&loc.offset.to_le_bytes());
        record[KEY + 8..KEY + 12].copy_from_slice(&loc.path_len.to_le_bytes());
        record[KEY + 12..KEY + 16].copy_from_slice(&loc.len.to_le_bytes());
        record[KEY + 16..KEY + 20].copy_from_slice(&loc.crc.to_le_bytes());
        let own = zlib_rs::crc32::crc32(0, &record[..INDEX_RECORD - 4]);
        record[INDEX_RECORD - 4..].copy_from_slice(&own.to_le_bytes());
        index_buf.extend_from_slice(&record);
        next_data_end += loc.record_len();
        stored_bytes += u64::from(loc.len);
        committed.push((entry.key, loc));
    }

    flush_data(write_buf, next_data_end)?;
    if write_buf.capacity() > RETAIN_CAP {
        *write_buf = Vec::new();
    }
    if over_cap > 0 {
        store.over_cap.fetch_add(over_cap, Relaxed);
    }
    if oversized > 0 {
        store.dropped.fetch_add(oversized, Relaxed);
    }
    if committed.is_empty() {
        return Ok(());
    }

    write_at(&files.index, index_buf, files.index_end)?;
    files.data_end = next_data_end;
    files.index_end += index_buf.len() as u64;
    let stored_count = committed.len() as u64;
    committed.sort_unstable_by_key(|(key, _)| key.shard());
    for group in committed.chunk_by(|a, b| a.0.shard() == b.0.shard()) {
        let mut index = store.shard(&group[0].0).write().unwrap_or_else(|e| e.into_inner());
        let before = index.len();
        index.extend(group.iter().copied());
        store.entries.fetch_add((index.len() - before) as u64, Relaxed);
    }
    STORED.fetch_add(stored_count, Relaxed);
    STORED_BYTES.fetch_add(stored_bytes, Relaxed);
    store.publish_usage(files.held(), zlib_bytes);
    Ok(())
}

fn take_batch(queue: &mut VecDeque<Entry>, batch: &mut Vec<Entry>) {
    let mut bytes = 0;
    let mut count = 0;
    for entry in queue.iter().take(WRITE_BATCH_MAX) {
        let next = bytes + entry.bytes.data.len();
        if count != 0 && next > WRITE_BATCH_BYTES {
            break;
        }
        bytes = next;
        count += 1;
    }
    batch.extend(queue.drain(..count));
}

fn write(store: &Store, mut files: Files) {
    let mut write_buf = Vec::new();
    let mut index_buf = Vec::new();
    let mut batch = Vec::with_capacity(WRITE_BATCH_MAX);
    loop {
        batch.clear();
        {
            let mut queue = store.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if !store.writing.load(Acquire) {
                    return;
                }
                if !queue.is_empty() {
                    if batching() {
                        take_batch(&mut queue, &mut batch);
                    } else {
                        batch.extend(queue.pop_front());
                    }
                    break;
                }
                queue = store.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        }
        if let Err(error) = append_batch(store, &mut files, &batch, &mut write_buf, &mut index_buf) {
            tracing::warn!(%error, "dstorage store: a write failed; nothing more is stored in this run");
            store.stop_writing();
            return;
        }
    }
}

pub(crate) struct FileFingerprint {
    path: Box<str>,
    path_hash: u64,
    pub(super) size: u64,
    time: u64,
}

impl FileFingerprint {
    pub(super) fn basename(&self) -> Option<&str> {
        self.path.rsplit(['/', '\\']).next().filter(|name| !name.is_empty())
    }

    pub(crate) fn of(path: &str, file: &std::fs::File) -> Option<FileFingerprint> {
        let meta = file.metadata().ok()?;
        let path: Box<str> = path.to_lowercase().into();
        Some(FileFingerprint {
            path_hash: fnv(path.as_bytes()),
            path,
            size: meta.file_size(),
            time: meta.last_write_time(),
        })
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key([u8; KEY]);

impl Hash for Key {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        for chunk in self.0.chunks_exact(8) {
            state.write_u64(u64::from_le_bytes(chunk.try_into().unwrap_or_default()));
        }
    }
}

impl Key {
    fn plain_zlib(&self) -> bool {
        u32::from_le_bytes(self.0[44..].try_into().unwrap()) == OPT_ZLIB as u32
    }

    fn shard(&self) -> usize {
        let path = u64::from_le_bytes(self.0[..8].try_into().unwrap());
        let offset = u64::from_le_bytes(self.0[24..32].try_into().unwrap());
        ((path ^ offset).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - SHARD_BITS)) as usize
    }

    fn of(file: &FileFingerprint, request: &Request) -> Key {
        let mut key = [0u8; KEY];
        let decoding = request.options & (OPT_ZLIB | OPT_BCPACK);
        let intermediate = if decoding & OPT_ZLIB != 0 && decoding & OPT_BCPACK != 0 {
            request.intermediate_size
        } else {
            0
        };
        let words = [file.path_hash, file.size, file.time, request.offset];
        for (i, w) in words.iter().enumerate() {
            key[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes());
        }
        let small = [
            request.source_size,
            intermediate,
            request.destination_size,
            decoding as u32,
        ];
        for (i, w) in small.iter().enumerate() {
            key[32 + i * 4..36 + i * 4].copy_from_slice(&w.to_le_bytes());
        }
        Key(key)
    }
}

pub(crate) struct StoreQuery<'a> {
    key: Key,
    file: &'a FileFingerprint,
}

pub(crate) fn wanted<'a>(request: &Request, file: Option<&'a FileFingerprint>) -> Option<StoreQuery<'a>> {
    let store = current_store()?;
    let bcpack = request.options & OPT_BCPACK != 0;
    let plain_zlib = !bcpack
        && request.options & OPT_ZLIB != 0
        && request.destination_size >= ZLIB_STORE_MIN_BYTES
        && store.zlib_cap != 0
        && store_zlib_enabled();
    if !bcpack && !plain_zlib {
        return None;
    }
    match store.state.load(Acquire) {
        LOADING | READY => {}
        _ => return None,
    }
    if request.options & OPT_MEMORY_SOURCE != 0 {
        MEMORY.fetch_add(1, Relaxed);
        return None;
    }
    let Some(file) = file else {
        UNKNOWN_FILE.fetch_add(1, Relaxed);
        return None;
    };
    Some(StoreQuery {
        key: Key::of(file, request),
        file,
    })
}

struct Reader {
    open: Option<(PathBuf, std::fs::File)>,
}

impl Reader {
    const fn new() -> Self {
        Self { open: None }
    }

    fn file_for(&mut self, path: &Path) -> Option<&std::fs::File> {
        let matches = self.open.as_ref().is_some_and(|(p, _)| p == path);
        if !matches {
            self.open = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(path)
                .ok()
                .map(|file| (path.to_path_buf(), file));
        }
        self.open.as_ref().map(|(_, file)| file)
    }
}

thread_local! {
    static READER: RefCell<Reader> = const { RefCell::new(Reader::new()) };
}

pub(crate) struct Stored {
    record: Scratch,
    start: usize,
}

impl Stored {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.record[self.start..]
    }
}

enum Unread {
    NoReader,
    Bad,
}

struct PendingKey {
    store: &'static Store,
    key: Key,
}

impl PendingKey {
    fn reserve(store: &'static Store, key: Key, len: usize) -> Option<Self> {
        let mut keys = store.pending_keys.lock().unwrap_or_else(|e| e.into_inner());
        if keys.try_reserve(1).is_err() {
            store.dropped.fetch_add(1, Relaxed);
            return None;
        }
        if !keys.insert(key) {
            DUPLICATES.fetch_add(1, Relaxed);
            AVOIDED_BYTES.fetch_add(len as u64, Relaxed);
            return None;
        }
        Some(Self { store, key })
    }
}

impl Drop for PendingKey {
    fn drop(&mut self) {
        self.store.pending_keys.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
    }
}

enum Payload {
    Owned(Vec<u8>),
    Shared(Arc<Vec<u8>>),
}

impl std::ops::Deref for Payload {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(data) => data,
            Self::Shared(data) => data,
        }
    }
}

pub(crate) struct Kept {
    data: Payload,
    reservation: Reservation,
    pending: Option<PendingKey>,
}

struct Reservation {
    bytes: u64,
    store: &'static Store,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.store.pending.fetch_sub(self.bytes, Relaxed);
    }
}

impl Store {
    fn reserve(&'static self, n: u64) -> Option<Reservation> {
        if !self.writing.load(Acquire) {
            return None;
        }
        let reserved = self.pending.fetch_update(Relaxed, Relaxed, |used| {
            used.checked_add(n).filter(|&total| total <= QUEUE_BYTES)
        });
        if reserved.is_err() {
            self.dropped.fetch_add(1, Relaxed);
            return None;
        }
        Some(Reservation { bytes: n, store: self })
    }

    fn keep(&'static self, bytes: &[u8]) -> Option<Kept> {
        let reservation = self.reserve(bytes.len() as u64)?;
        let mut data = Vec::new();
        if data.try_reserve_exact(bytes.len()).is_err() {
            drop(reservation);
            self.dropped.fetch_add(1, Relaxed);
            super::scratch::release_idle();
            self.drain_queue(false);
            return None;
        }
        data.extend_from_slice(bytes);
        Some(Kept { data: Payload::Owned(data), reservation, pending: None })
    }
}

impl StoreQuery<'_> {
    pub(crate) fn get(&self) -> Option<Stored> {
        let store = current_store()?;
        if store.state.load(Acquire) != READY {
            UNREADY.fetch_add(1, Relaxed);
            return None;
        }
        self.get_from(store)
    }

    fn get_from(&self, store: &Store) -> Option<Stored> {
        let Some(loc) = store.lookup(&self.key) else {
            MISSES.fetch_add(1, Relaxed);
            return None;
        };
        match self.read(store, loc) {
            Ok(stored) => {
                HITS.fetch_add(1, Relaxed);
                HIT_BYTES.fetch_add(u64::from(loc.len), Relaxed);
                Some(stored)
            }
            Err(Unread::NoReader) => {
                UNREADY.fetch_add(1, Relaxed);
                None
            }
            Err(Unread::Bad) => {
                BAD.fetch_add(1, Relaxed);
                store.evict(&self.key, loc);
                None
            }
        }
    }

    fn read(&self, store: &Store, loc: Loc) -> Result<Stored, Unread> {
        let destination = u32::from_le_bytes(self.key.0[40..44].try_into().unwrap());
        if loc.len > destination || loc.path_len as usize != self.file.path.len() {
            return Err(Unread::Bad);
        }
        let need = loc.record_len() as usize;
        let record = READER.with(|cell| {
            let mut reader = cell.borrow_mut();
            let file = reader.file_for(&store.data).ok_or(Unread::NoReader)?;
            let mut record = Scratch::read(need).map_err(|_| Unread::NoReader)?;
            read_all_at(file, &mut record, loc.offset).map_err(|_| Unread::Bad)?;
            Ok(record)
        })?;
        let start = RECORD_HEAD + loc.path_len as usize;
        let slice = &record[..];
        let ok = slice[..4] == RECORD_MAGIC.to_le_bytes()
            && slice[4..8] == loc.path_len.to_le_bytes()
            && slice[8..RECORD_HEAD] == self.key.0
            && slice[RECORD_HEAD..start] == *self.file.path.as_bytes()
            && zlib_rs::crc32::crc32(0, &slice[start..]) == loc.crc;
        if ok {
            Ok(Stored { record, start })
        } else {
            Err(Unread::Bad)
        }
    }

    fn writable(&self, len: usize) -> Option<&'static Store> {
        let store = current_store()?;
        if !store.writing.load(Acquire) {
            return None;
        }
        let remaining = if self.key.plain_zlib() {
            store.zlib_cap.saturating_sub(store.zlib_bytes.load(Relaxed))
        } else {
            store.bcpack_cap.saturating_sub(store.bcpack_bytes.load(Relaxed))
        };
        if (RECORD_HEAD + self.file.path.len() + len) as u64 > remaining {
            store.over_cap.fetch_add(1, Relaxed);
            return None;
        }
        Some(store)
    }

    pub(crate) fn keep(&self, bytes: &[u8]) -> Option<Kept> {
        let store = self.writable(bytes.len())?;
        let pending = PendingKey::reserve(store, self.key, bytes.len())?;
        let mut kept = store.keep(bytes)?;
        kept.pending = Some(pending);
        Some(kept)
    }

    pub(crate) fn keep_shared(&self, bytes: &Arc<Vec<u8>>) -> Option<Kept> {
        let store = self.writable(bytes.len())?;
        let pending = PendingKey::reserve(store, self.key, bytes.len())?;
        let reservation = store.reserve(bytes.capacity() as u64)?;
        Some(Kept { data: Payload::Shared(bytes.clone()), reservation, pending: Some(pending) })
    }

    pub(crate) fn put(self, bytes: Kept) {
        let store = bytes.reservation.store;
        let entry = Entry {
            key: self.key,
            path: self.file.path.clone(),
            bytes,
        };
        let mut queue = store.queue.lock().unwrap_or_else(|e| e.into_inner());
        if !store.writing.load(Acquire) {
            return;
        }
        let was_empty = queue.is_empty();
        queue.push_back(entry);
        drop(queue);
        if was_empty {
            store.wake.notify_one();
        }
    }

    pub(crate) fn checked(&self, request: &Request, stored: &[u8], decoded: Option<&[u8]>) {
        CHECKED.fetch_add(1, Relaxed);
        if decoded == Some(stored) {
            return;
        }
        let n = DIFFERENT.fetch_add(1, Relaxed) + 1;
        if n <= 8 || n.is_power_of_two() {
            let first = decoded.map(|d| d.iter().zip(stored).position(|(a, b)| a != b));
            tracing::warn!(
                mismatches = n,
                path = &*self.file.path,
                offset = request.offset,
                source_size = request.source_size,
                destination_size = request.destination_size,
                options = format_args!("{:#x}", request.options),
                stored = stored.len(),
                decoded = ?decoded.map(<[u8]>::len),
                first_difference = ?first,
                "dstorage store: a stored result differs from its decode"
            );
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report() {
    let take = |a: &AtomicU64| a.swap(0, Relaxed);
    let store = STORE.get();
    let state = store.map_or("off", |s| match s.state.load(Acquire) {
        LOADING => "being read",
        READY if !s.writing.load(Acquire) => "on, not writing",
        READY => "on",
        _ => "failed",
    });
    let mb = |b: u64| b as f64 / 1e6;
    tracing::debug!(
        "dstorage store ({state}): BCPack and plain zlib requests served {} ({:.1} MB), not found {}, bad entries {}, \
         not looked up: memory source {}, store not read yet {}, file not known {}; stored {} ({:.1} MB), \
         duplicate writes {} ({:.1} MB of copies avoided), dropped {}, over the cap {}; in the store {} entries, \
         {:.2} GB; checked {}, different {}",
        take(&HITS),
        mb(take(&HIT_BYTES)),
        take(&MISSES),
        take(&BAD),
        take(&MEMORY),
        take(&UNREADY),
        take(&UNKNOWN_FILE),
        take(&STORED),
        mb(take(&STORED_BYTES)),
        take(&DUPLICATES),
        mb(take(&AVOIDED_BYTES)),
        store.map_or(0, |s| take(&s.dropped)),
        store.map_or(0, |s| take(&s.over_cap)),
        store.map_or(0, |s| s.entries.load(Relaxed)),
        DATA_END.load(Relaxed) as f64 / 1e9,
        take(&CHECKED),
        take(&DIFFERENT),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::LazyLock;

    thread_local! {
        pub(super) static LOCAL_STORE: std::cell::Cell<Option<&'static Store>> = const { std::cell::Cell::new(None) };
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Relaxed);
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "coroq-dstorage-store-{label}-{}-{stamp}-{n}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = READER.try_with(|cell| {
                if let Ok(mut reader) = cell.try_borrow_mut()
                    && reader.open.as_ref().is_some_and(|(p, _)| p.starts_with(&self.0))
                {
                    reader.open = None;
                }
            });
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fake_file(path: &str) -> FileFingerprint {
        let lower: Box<str> = path.to_lowercase().into();
        FileFingerprint {
            path_hash: fnv(lower.as_bytes()),
            path: lower,
            size: 123_456,
            time: 789_012,
        }
    }

    fn fake_request(offset: u64, len: u32) -> Request {
        Request {
            options: OPT_BCPACK,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: len,
            source: std::ptr::null(),
            offset,
            source_size: len / 2,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }
    }

    fn fake_key(file: &FileFingerprint, offset: u64, len: u32) -> Key {
        Key::of(file, &fake_request(offset, len))
    }

    #[test]
    fn plain_zlib_key_is_distinct_from_bcpack_and_ignores_intermediate_size() {
        let file = FileFingerprint {
            path: "test.rpf".into(),
            path_hash: 0x0807060504030201,
            size: 0x100f0e0d0c0b0a09,
            time: 0x1817161514131211,
        };
        let mut req = Request {
            options: OPT_ZLIB,
            source_size: 0x24232221,
            intermediate_size: 0x28272625,
            ..fake_request(0x201f1e1d1c1b1a19, 0x2c2b2a29)
        };
        let plain = Key::of(&file, &req).0;
        assert_eq!(
            plain,
            Key::of(
                &file,
                &Request {
                    intermediate_size: 0,
                    ..req
                }
            )
            .0
        );
        assert_eq!(FORMAT, 1);
        let mut golden = [
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29,
            30, 31, 32, 33, 34, 35, 36, 0, 0, 0, 0, 41, 42, 43, 44, 1, 0, 0, 0,
        ];
        assert_eq!(plain, golden);
        for format in 1..=15 {
            for zlib in [false, true] {
                req.options = (format << 1) | u64::from(zlib);
                golden[44] = req.options as u8;
                golden[36..40].copy_from_slice(if zlib { &[37, 38, 39, 40] } else { &[0; 4] });
                let key = Key::of(&file, &req).0;
                assert_eq!(key, golden);
                assert_ne!(key, plain);
            }
        }
    }

    #[test]
    fn plain_zlib_roundtrip_stores_serves_and_skips_small_and_memory() {
        use super::super::{Destination, FILE_METHODS, File, Instance, Object, Served, execute, inflate_cache};

        static LOCAL: OnceLock<Store> = OnceLock::new();
        let dir = TempDir::new("plain-zlib");
        let store = LOCAL.get_or_init(|| Store::new(&dir.0, 16 << 20));
        let mut files = load(store, &dir.0).unwrap();
        store.state.store(READY, Release);
        LOCAL_STORE.set(Some(store));
        let size = ZLIB_STORE_MIN_BYTES;
        let mut payload = vec![0x33; size as usize - 7];
        payload[..3].copy_from_slice(b"GFX");
        super::super::MOVIE_PROBE.set(Some(|out| {
            assert_eq!(out[3], 0x33);
            out[3] = 0x77;
        }));
        let mut buf = vec![0; zlib_rs::compress_bound(payload.len())];
        let (stream, status) = zlib_rs::compress_slice(&mut buf, &payload, Default::default());
        assert_eq!(status, zlib_rs::ReturnCode::Ok);
        let path = dir.0.join("test.rpf");
        std::fs::write(&path, &*stream).unwrap();
        let open = || {
            let handle = std::fs::File::open(&path).unwrap();
            let id = FileFingerprint::of("test.rpf", &handle).unwrap();
            Instance {
                base: Object::new("dstorage file", &FILE_METHODS),
                refs: std::sync::atomic::AtomicU32::new(1),
                state: File::new(handle, Some(id)),
            }
        };
        let first = open();
        let file = first.state.id.as_ref();
        let mut req = Request {
            options: OPT_ZLIB,
            source: std::ptr::from_ref(&first).cast(),
            source_size: stream.len() as u32,
            ..fake_request(0, size)
        };
        assert!(
            wanted(
                &Request {
                    destination_size: size - 1,
                    ..req
                },
                file
            )
            .is_none()
        );
        assert!(
            wanted(
                &Request {
                    options: OPT_ZLIB | OPT_MEMORY_SOURCE,
                    ..req
                },
                file
            )
            .is_none()
        );
        assert!(wanted(&req, None).is_none());
        assert!(wanted(&Request { options: 2, ..req }, file).is_some());
        let key = wanted(&req, file).unwrap().key;
        let run = |mut req: Request| {
            let mut out = vec![0xa5; req.destination_size as usize];
            req.destination = out.as_mut_ptr().cast();
            let served = execute(&req, Some(&Destination::Title)).unwrap();
            assert_eq!(out[3], 0x77);
            out[3] = 0x33;
            assert_eq!(&out[..payload.len()], payload);
            if req.destination_size == size {
                assert_eq!(&out[payload.len()..], &[0xa5; 7]);
            }
            served
        };
        let flush = |files: &mut Files| {
            let entry = store.queue.lock().unwrap().pop_front().unwrap();
            assert_eq!(&entry.bytes.data[..], payload);
            append_entry(store, files, &entry, &mut Vec::new()).unwrap();
        };
        assert!(matches!(run(req), Served::Decoded));
        flush(&mut files);
        drop(files);
        let mut files = load(store, &dir.0).unwrap();
        let second = open();
        req.source = std::ptr::from_ref(&second).cast();
        req.intermediate_size = u32::MAX;
        inflate_cache::tests::LIMIT.set(Some(1 << 20));
        assert!(matches!(run(req), Served::Stored));
        assert!(matches!(inflate_cache::lookup(&req), inflate_cache::Lookup::Hit(_)));
        assert!(matches!(run(req), Served::Decoded));
        assert!(store.queue.lock().unwrap().is_empty());

        inflate_cache::tests::LIMIT.set(Some(0));
        write_all_at(&files.data, &[0xff], files.data_end - 1).unwrap();
        assert!(matches!(run(req), Served::Decoded));
        inflate_cache::tests::LIMIT.set(None);
        assert!(store.lookup(&key).is_none());
        flush(&mut files);
        assert_eq!(wanted(&req, file).unwrap().get().unwrap().bytes(), payload);

        let large = Request {
            destination_size: (4 << 20) + 1,
            ..req
        };
        assert!(matches!(run(large), Served::Decoded));
        flush(&mut files);
        assert!(matches!(run(large), Served::Stored));

        let mut out = vec![0xa5; size as usize];
        req.destination = out.as_mut_ptr().cast();
        req.source_size -= 1;
        assert!(execute(&req, Some(&Destination::Title)).is_err());
        assert!(store.queue.lock().unwrap().is_empty());
        super::super::MOVIE_PROBE.set(None);
        LOCAL_STORE.set(None);
    }

    fn make_entry(file: &FileFingerprint, offset: u64, payload: &[u8]) -> Entry {
        static FIXTURE: LazyLock<Store> = LazyLock::new(|| Store::new(Path::new(""), u64::MAX));
        let key = fake_key(file, offset, payload.len() as u32);
        Entry {
            key,
            path: file.path.clone(),
            bytes: FIXTURE.keep(payload).expect("reserve fixture payload"),
        }
    }

    #[test]
    fn pending_copies_are_unique_and_reclaim_keeps_the_writer_live() {
        static LOCAL: LazyLock<Store> = LazyLock::new(|| Store::new(Path::new(""), u64::MAX));
        let store = &*LOCAL;
        LOCAL_STORE.set(Some(store));
        let file = fake_file("pending.rpf");
        let request = Request { options: OPT_ZLIB, ..fake_request(0, ZLIB_STORE_MIN_BYTES) };
        let query = || wanted(&request, Some(&file)).unwrap();
        let payload = vec![3; ZLIB_STORE_MIN_BYTES as usize];
        let kept = query().keep(&payload).unwrap();
        std::thread::scope(|scope| {
            let key = query().key;
            for _ in 0..8 {
                scope.spawn(move || assert!(PendingKey::reserve(store, key, 1).is_none()));
            }
        });
        query().put(kept);
        assert!(query().keep(&payload).is_none());
        assert_eq!(store.pending.load(Relaxed), payload.len() as u64);

        discard_pending();
        assert!(store.queue.lock().unwrap().is_empty());
        assert_eq!(store.pending.load(Relaxed), 0);
        assert!(store.writing.load(Acquire));
        query().put(query().keep(&payload).unwrap());
        let active = store.queue.lock().unwrap().pop_front().unwrap();
        discard_pending();
        assert_eq!(&active.bytes.data[..], payload);
        assert!(query().keep(&payload).is_none());
        drop(active);
        assert!(query().keep(&payload).is_some());
        assert_eq!(store.pending.load(Relaxed), 0);
        assert!(store.pending_keys.lock().unwrap().is_empty());
        LOCAL_STORE.set(None);
    }

    #[test]
    fn rejected_writer_copy_returns_the_key_reservation() {
        static LOCAL: LazyLock<Store> = LazyLock::new(|| Store::new(Path::new(""), u64::MAX));
        LOCAL_STORE.set(Some(&LOCAL));
        let file = fake_file("full.rpf");
        let query = StoreQuery { key: fake_key(&file, 128, 4), file: &file };
        LOCAL.pending.store(QUEUE_BYTES, Relaxed);
        assert!(query.keep(b"data").is_none());
        LOCAL.pending.store(0, Relaxed);
        assert!(query.keep(b"data").is_some());
        assert_eq!(LOCAL.pending.load(Relaxed), 0);
        LOCAL_STORE.set(None);
    }

    #[test]
    fn startup_failure_drains_queue_and_rejects_delayed_put() {
        static LOCAL: LazyLock<Store> = LazyLock::new(|| Store::new(Path::new(""), u64::MAX));
        let store = &*LOCAL;
        let file = fake_file("textures.rpf");
        let wanted = |offset| StoreQuery {
            key: fake_key(&file, offset, 4),
            file: &file,
        };
        assert_eq!(store.state.load(Acquire), LOADING);

        wanted(0).put(store.keep(&[1; 4]).expect("queued"));
        let delayed = store.keep(&[2; 4]).expect("still writing destination");
        assert_eq!(store.queue.lock().unwrap().len(), 1);
        assert_eq!(store.pending.load(Relaxed), 8);

        store.fail_startup();
        assert_eq!(store.state.load(Acquire), FAILED);
        assert!(!store.writing.load(Acquire));
        assert!(store.queue.lock().unwrap().is_empty());
        assert_eq!(store.pending.load(Relaxed), 4);
        assert!(store.keep(&[3; 4]).is_none());

        wanted(4).put(delayed);
        assert!(store.queue.lock().unwrap().is_empty());
        assert_eq!(store.pending.load(Relaxed), 0);
    }

    #[test]
    fn writer_refuses_full_queue_without_charging_bytes() {
        static LOCAL: LazyLock<Store> = LazyLock::new(|| Store::new(Path::new(""), u64::MAX));
        let store = &*LOCAL;
        store.pending.store(QUEUE_BYTES - 1, Relaxed);
        assert!(store.keep(&[0; 2]).is_none());
        assert_eq!(store.dropped.load(Relaxed), 1);
        assert_eq!(store.pending.load(Relaxed), QUEUE_BYTES - 1);
        let last = store.keep(&[0]).expect("exact fit");
        assert_eq!(store.pending.load(Relaxed), QUEUE_BYTES);
        drop(last);
        assert_eq!(store.pending.fetch_sub(QUEUE_BYTES - 1, Relaxed), QUEUE_BYTES - 1);

        assert_eq!(store.pending.load(Relaxed), 0);
    }

    #[test]
    fn cap_parsing_saturates_without_overflow() {
        assert_eq!(parse_cap_bytes(None), DEFAULT_CAP_GB << 30);
        assert_eq!(parse_cap_bytes(Some("0")), 0);
        assert_eq!(parse_cap_bytes(Some(" 64 ")), 64 << 30);
        assert_eq!(parse_cap_bytes(Some("not-a-number")), DEFAULT_CAP_GB << 30);
        assert_eq!(parse_cap_bytes(Some("18446744073709551615")), u64::MAX);
        assert_eq!(parse_zlib_cap_bytes(None), 8 << 30);
        assert_eq!(parse_zlib_cap_bytes(Some("0")), 0);
        assert_eq!(parse_zlib_cap_bytes(Some(" 64 ")), 64 << 20);
        assert_eq!(parse_zlib_cap_bytes(Some("18446744073709551615")), u64::MAX);
    }

    #[test]
    fn the_disk_s_free_space_bounds_growth_and_what_goes_at_launch() {
        const GB: u64 = 1 << 30;
        assert_eq!([64, 100, 140, 512, 4096].map(|total| reserve_floor(total * GB) / GB), [12, 12, 14, 16, 16]);
        assert_eq!(disk_budget(None, true, 0), 0);
        assert_eq!(disk_budget(Some((20 * GB, 400 * GB)), true, USUAL_BYTES), 0);
        assert_eq!(disk_budget(Some((20 * GB, 400 * GB)), true, USUAL_BYTES - 1), 4 * GB - DISK_MARGIN);
        assert_eq!(disk_budget(Some((20 * GB, 100 * GB)), true, USUAL_BYTES), 8 * GB - DISK_MARGIN);
        assert_eq!(disk_budget(Some((20 * GB, 100 * GB)), false, USUAL_BYTES), 20 * GB - DISK_MARGIN);

        let none = Excess::default();
        assert_eq!(launch_excess(224 * GB, 256 * GB, None), none);
        assert_eq!(launch_excess(224 * GB + 1, 256 * GB, None), Excess { bcpack: 32 * GB + 1, disk: 0 });
        assert_eq!(launch_excess(0, 0, None), none);
        assert_eq!(launch_excess(3 * GB, 0, None).bcpack, 3 * GB);
        assert_eq!(launch_excess(0, u64::MAX, Some((16 * GB + DISK_MARGIN, 512 * GB))), none);
        assert_eq!(launch_excess(0, u64::MAX, Some((6 * GB, 512 * GB))).disk, 10 * GB + DISK_MARGIN);
        for total in [64, 128, 256, 1024].map(|total| total * GB) {
            for held in [0, USUAL_BYTES] {
                let grown = disk_budget(Some((total, total)), true, held);
                assert!(grown > 0);
                assert_eq!(launch_excess(0, u64::MAX, Some((total - grown, total))).disk, 0, "given back what play let it write");
            }
        }
    }

    #[test]
    fn what_goes_at_launch_is_the_oldest_or_the_newest_without_sparse_files() {
        let record = |i: u64, plain_zlib| Record { offset: 100 + i * 10, len: 10, plain_zlib };
        let records = || [record(3, false), record(0, true), record(2, true), record(1, false)];
        let keep = |bcpack, disk, oldest| launch_keep(&mut records(), 100..140, Excess { bcpack, disk }, oldest);
        assert_eq!(keep(1, 0, true), 120..140);
        assert_eq!(keep(10, 0, true), 120..140);
        assert_eq!(keep(11, 0, true), 140..140);
        assert_eq!(keep(0, 1, true), 110..140);
        assert_eq!(keep(0, 30, true), 130..140);
        assert_eq!(keep(1, 0, false), 100..130);
        assert_eq!(keep(0, 11, false), 100..120);
        assert_eq!(keep(11, 0, false), 100..110);
        assert!(keep(0, 41, false).is_empty() && keep(0, 41, true).is_empty());
    }

    const LAUNCH_PAYLOAD: usize = 256 << 10;

    fn filled(dir: &TempDir, file: &FileFingerprint, records: u64, len: usize) -> Vec<Entry> {
        let store = Store::new(&dir.0, u64::MAX);
        let mut files = load(&store, &dir.0).unwrap();
        let batch: Vec<_> = (0..records)
            .map(|i| {
                let payload = vec![(i as u8).wrapping_add(1); len];
                if i % 4 == 1 { zlib_entry(file, i, &payload) } else { make_entry(file, i, &payload) }
            })
            .collect();
        append_batch(&store, &mut files, &batch, &mut Vec::new(), &mut Vec::new()).unwrap();
        batch
    }

    fn served(store: &Store, file: &FileFingerprint, batch: &[Entry]) -> Vec<bool> {
        batch
            .iter()
            .map(|entry| {
                let found = StoreQuery { key: entry.key, file }.get_from(store);
                assert!(found.as_ref().is_none_or(|found| found.bytes() == &entry.bytes.data[..]));
                found.is_some()
            })
            .collect()
    }

    fn on_disk(path: &Path) -> u64 {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut high = 0;
        let low = unsafe { windows_sys::Win32::Storage::FileSystem::GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        u64::from(high) << 32 | u64::from(low)
    }

    #[test]
    fn a_store_over_seven_eighths_lets_its_oldest_records_go_at_launch_and_grows_again() {
        let dir = TempDir::new("launch-trim");
        let file = fake_file("assets.rpf");
        let batch = filled(&dir, &file, 16, LAUNCH_PAYLOAD);
        let record = (RECORD_HEAD + file.path.len() + LAUNCH_PAYLOAD) as u64;
        let cap = 13 * record;
        let before = on_disk(&dir.0.join("data.bin"));

        let store = Store::new(&dir.0, cap);
        let mut files = load(&store, &dir.0).unwrap();
        let kept: Vec<_> = (0..16).map(|i| i >= 4).collect();
        assert_eq!(served(&store, &file, &batch), kept, "served before the disk is given anything back");
        assert_eq!(files.hole, 4 * record);
        assert_eq!(store.zlib_bytes.load(Relaxed), 3 * record);
        assert_eq!(store.bcpack_bytes.load(Relaxed), HEADER + 9 * record);
        files.settle().unwrap();
        assert_eq!(files.index_end, HEADER + 12 * INDEX_RECORD as u64);
        assert_eq!(served(&store, &file, &batch), kept);
        assert!(on_disk(&dir.0.join("data.bin")) + 3 * record < before);

        let more: Vec<_> = (100..105).map(|i| make_entry(&file, i, &vec![9; LAUNCH_PAYLOAD])).collect();
        append_batch(&store, &mut files, &more, &mut Vec::new(), &mut Vec::new()).unwrap();
        assert_eq!(store.over_cap.load(Relaxed), 2, "writing still stops at the limit while playing");
        assert_eq!(served(&store, &file, &more), [true, true, true, false, false]);
        assert_eq!(served(&store, &file, &batch), kept, "nothing goes while playing");
        drop(files);

        let again = Store::new(&dir.0, u64::MAX);
        let mut files = load(&again, &dir.0).unwrap();
        files.settle().unwrap();
        assert_eq!(files.hole, 4 * record);
        assert_eq!(again.bcpack_bytes.load(Relaxed), HEADER + 12 * record);
        assert_eq!(served(&again, &file, &batch), kept);
        assert_eq!(served(&again, &file, &more), [true, true, true, false, false]);
    }

    #[test]
    fn a_trim_cut_short_costs_no_record_that_was_kept() {
        let dir = TempDir::new("launch-cut");
        let file = fake_file("assets.rpf");
        let batch = filled(&dir, &file, 1100, 64);
        let index = dir.0.join("index.bin");
        let whole = std::fs::read(&index).unwrap();
        let store = Store::new(&dir.0, u64::MAX);
        let mut files = load(&store, &dir.0).unwrap();
        let first = store.lookup(&batch[600].key).unwrap().offset;
        (files.hole, files.let_go) = (first - HEADER, true);
        files.settle().unwrap();
        drop(files);
        let shifted = std::fs::read(&index).unwrap();
        assert_eq!(shifted.len(), HEADER as usize + 500 * INDEX_RECORD);
        for written in [0, INDEX_RECORD / 2, 400 * INDEX_RECORD + 7, 500 * INDEX_RECORD] {
            let mut torn = whole.clone();
            let end = HEADER as usize + written;
            torn[..end].copy_from_slice(&shifted[..end]);
            std::fs::write(&index, torn).unwrap();
            let store = Store::new(&dir.0, u64::MAX);
            let _files = load(&store, &dir.0).unwrap();
            let found = served(&store, &file, &batch);
            assert!(found[600..].iter().all(|&found| found), "{written} bytes of the index moved");
            assert!(found[..600].iter().all(|&found| !found));
        }
    }

    #[test]
    fn a_full_disk_gets_its_space_back_at_launch_and_a_volume_without_sparse_files_loses_the_newest() {
        let file = fake_file("assets.rpf");
        let record = (RECORD_HEAD + file.path.len() + LAUNCH_PAYLOAD) as u64;
        let floor = reserve_floor(100 << 30) + DISK_MARGIN;
        for sparse in [true, false] {
            let dir = TempDir::new("launch-disk");
            let batch = filled(&dir, &file, 8, LAUNCH_PAYLOAD);
            let open = |space, sparse: bool| {
                let store = Store::new(&dir.0, u64::MAX);
                let mut files = load_with(&store, &dir.0, space, |data| {
                    if sparse { set_sparse(data) } else { Err(std::io::ErrorKind::Unsupported.into()) }
                })
                .unwrap();
                if sparse {
                    files.settle().unwrap();
                }
                let end = files.data.metadata().unwrap().len();
                assert_eq!(end, files.data_end);
                (served(&store, &file, &batch), files.held())
            };
            assert_eq!(open(Some((floor, 100 << 30)), sparse).0, [true; 8]);
            let (left, held) = open(Some((floor - 2 * record - 1, 100 << 30)), sparse);
            assert_eq!(left, std::array::from_fn::<_, 8, _>(|i| if sparse { i >= 3 } else { i < 5 }));
            assert_eq!(held, HEADER + 5 * record);
            assert_eq!(open(None, sparse), (left, held));
            assert_eq!(open(Some((0, 100 << 30)), sparse), (vec![false; 8], HEADER));
        }
    }

    fn zlib_entry(file: &FileFingerprint, offset: u64, payload: &[u8]) -> Entry {
        let mut entry = make_entry(file, offset, payload);
        entry.key = Key::of(
            file,
            &Request {
                options: OPT_ZLIB,
                ..fake_request(offset, payload.len() as u32)
            },
        );
        entry
    }

    #[test]
    fn zlib_cap_survives_reload_and_leaves_the_entire_bcpack_budget_available() {
        let dir = TempDir::new("zlib-cap");
        let file = fake_file("assets.rpf");
        let payload = vec![7; ZLIB_STORE_MIN_BYTES as usize];
        let record = (RECORD_HEAD + file.path.len() + payload.len()) as u64;
        let new_store = || Store {
            zlib_cap: record,
            ..Store::new(&dir.0, HEADER + 2 * record)
        };
        let store = new_store();
        let mut files = load(&store, &dir.0).unwrap();
        let batch = [
            zlib_entry(&file, 1, &payload),
            zlib_entry(&file, 2, &payload),
            make_entry(&file, 3, &payload),
        ];
        append_batch(&store, &mut files, &batch, &mut Vec::new(), &mut Vec::new()).unwrap();
        assert_eq!(store.zlib_bytes.load(Relaxed), record);
        assert_eq!(store.bcpack_bytes.load(Relaxed), HEADER + record);
        assert_eq!(store.over_cap.load(Relaxed), 1);
        assert_eq!(store.checksummed_bytes.load(Relaxed), 2 * payload.len() as u64);
        drop(files);

        static REOPENED: OnceLock<Store> = OnceLock::new();
        let store = REOPENED.get_or_init(new_store);
        let mut files = load(store, &dir.0).unwrap();
        assert_eq!(store.zlib_bytes.load(Relaxed), record);
        let wanted = |key| StoreQuery { key, file: &file };
        LOCAL_STORE.set(Some(store));
        assert!(wanted(batch[1].key).keep(&payload).is_none());
        assert_eq!(store.pending.load(Relaxed), 0);
        let two_stage = Key::of(
            &file,
            &Request {
                options: OPT_ZLIB | 2,
                ..fake_request(4, payload.len() as u32)
            },
        );
        let kept = wanted(two_stage).keep(&payload).expect("BCPack still has room");
        wanted(two_stage).put(kept);
        LOCAL_STORE.set(None);
        let last = store.queue.lock().unwrap().pop_front().unwrap();
        let pending = [zlib_entry(&file, 2, &payload), last];
        append_batch(store, &mut files, &pending, &mut Vec::new(), &mut Vec::new()).unwrap();
        assert_eq!(files.data_end, HEADER + 3 * record);
        assert_eq!(store.zlib_bytes.load(Relaxed), record);
        assert_eq!(store.bcpack_bytes.load(Relaxed), store.bcpack_cap);
        assert!(store.lookup(&batch[1].key).is_none());
        for key in [batch[0].key, batch[2].key, two_stage] {
            assert_eq!(wanted(key).get_from(store).unwrap().bytes(), payload);
        }
    }

    #[test]
    fn a_store_whose_zlib_part_is_off_starts_over_once_then_keeps_its_records() {
        for (value, on) in [(None, false), (Some("0"), false), (Some("1"), true), (Some(" 1 "), true)] {
            assert_eq!(zlib_on(value), on, "{value:?}");
        }
        let dir = TempDir::new("zlib-off");
        let file = fake_file("update:\\off.rpf");
        let write = |store: &Store, batch: &[Entry]| {
            let mut files = load(store, &dir.0).unwrap();
            append_batch(store, &mut files, batch, &mut Vec::new(), &mut Vec::new()).unwrap();
        };
        let bcpack = [make_entry(&file, 0, &[1; 4096]), make_entry(&file, 1, &[2; 4096])];
        let mixed = Store::new(&dir.0, 1 << 30);
        write(&mixed, &bcpack);
        write(&mixed, &[zlib_entry(&file, 2, &[3; 1 << 20])]);
        assert!(on_disk(&dir.0.join("data.bin")) > 1 << 20);
        drop(mixed);

        let off = || {
            let mut store = Store::new(&dir.0, 1 << 30);
            store.zlib_cap = 0;
            store
        };
        let store = off();
        write(&store, &[]);
        assert_eq!(served(&store, &file, &bcpack), [false; 2]);
        assert_eq!(store.entries.load(Relaxed), 0);
        assert_eq!(std::fs::metadata(dir.0.join("data.bin")).unwrap().len(), HEADER);
        write(&store, &bcpack);
        drop(store);

        let store = off();
        write(&store, &[]);
        store.state.store(READY, Release);
        assert_eq!(served(&store, &file, &bcpack), [true; 2]);
        assert_eq!(store.entries.load(Relaxed), 2);
    }

    #[test]
    fn free_space_floor_skips_both_formats_preserves_reads_and_resumes() {
        let dir = TempDir::new("disk-floor");
        let store = Store::new(&dir.0, 16 << 20);
        let mut files = load(&store, &dir.0).unwrap();
        let file = fake_file("assets.rpf");
        let saved = make_entry(&file, 0, &[9; 32]);
        append_entry(&store, &mut files, &saved, &mut Vec::new()).unwrap();
        let ends = (files.data_end, files.index_end);
        let payload = vec![3; ZLIB_STORE_MIN_BYTES as usize];
        let pending = [zlib_entry(&file, 1, &payload), make_entry(&file, 2, &payload)];
        let growth = (RECORD_HEAD + file.path.len() + payload.len() + INDEX_RECORD) as u64;
        let floor = RESERVE_LEAST + DISK_MARGIN;
        let append = |files: &mut Files, free| {
            append_batch_with(
                &store,
                files,
                &pending,
                &mut Vec::new(),
                &mut Vec::new(),
                |path| {
                    assert_eq!(path, dir.0);
                    disk_budget((free != u64::MAX).then_some((free, 100 << 30)), true, 0)
                },
                write_all_at,
            )
            .unwrap();
        };
        for free in [0, u64::MAX, RESERVE_LEAST, floor + growth - 1] {
            append(&mut files, free);
            assert_eq!((files.data_end, files.index_end), ends);
            assert_eq!(
                (
                    files.data.metadata().unwrap().len(),
                    files.index.metadata().unwrap().len()
                ),
                ends
            );
            assert_eq!(store.zlib_bytes.load(Relaxed), 0);
            assert_eq!(store.checksummed_bytes.load(Relaxed), 32);
            assert!(pending.iter().all(|entry| store.lookup(&entry.key).is_none()));
            let hit = StoreQuery {
                key: saved.key,
                file: &file,
            };
            assert_eq!(hit.get_from(&store).unwrap().bytes(), &[9; 32]);
        }
        assert!(store.low_space_logged.load(Relaxed));
        append(&mut files, floor + 2 * growth - 1);
        assert!(store.lookup(&pending[0].key).is_some());
        assert!(store.lookup(&pending[1].key).is_none());
        append(&mut files, floor + growth);
        drop(files);
        let reopened = Store::new(&dir.0, store.bcpack_cap);
        let _files = load(&reopened, &dir.0).unwrap();
        for entry in [&saved, &pending[0], &pending[1]] {
            let hit = StoreQuery {
                key: entry.key,
                file: &file,
            };
            assert_eq!(hit.get_from(&reopened).unwrap().bytes(), &entry.bytes.data[..]);
        }
    }

    #[test]
    fn roundtrip_write_reload_and_read_small_and_large_entries() {
        let dir = TempDir::new("roundtrip");
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).expect("load new store");
        let file = fake_file("G:\\data\\textures.rpf");

        let small: Vec<u8> = (0..4096u32).map(|i| (i.wrapping_mul(31) & 0xff) as u8).collect();
        let large: Vec<u8> = (0..(WRITE_MERGE_MAX + 8192))
            .map(|i| ((i * 17 + 3) & 0xff) as u8)
            .collect();

        let e_small = make_entry(&file, 0x1000, &small);
        let e_large = make_entry(&file, 0x1000, &large);
        let mut write_buf = Vec::new();
        assert!(matches!(
            append_entry(&store, &mut files, &e_small, &mut write_buf).expect("write small"),
            WriteOutcome::Stored
        ));
        assert!(matches!(
            append_entry(&store, &mut files, &e_small, &mut write_buf).expect("dup small"),
            WriteOutcome::Duplicate
        ));
        assert!(matches!(
            append_entry(&store, &mut files, &e_large, &mut write_buf).expect("write large"),
            WriteOutcome::Stored
        ));

        let w_small = StoreQuery {
            key: e_small.key,
            file: &file,
        };
        let w_large = StoreQuery {
            key: e_large.key,
            file: &file,
        };
        assert_eq!(w_small.get_from(&store).expect("hit small").bytes(), small.as_slice());
        assert_eq!(w_large.get_from(&store).expect("hit large").bytes(), large.as_slice());

        write_all_at(&files.index, &[0xAB; 13], files.index_end).expect("torn index");
        write_all_at(&files.data, &[0xCD; 77], files.data_end).expect("unindexed data");
        let expected_index_end = files.index_end;
        let expected_data_end = files.data_end;
        drop(files);
        READER.with(|c| c.borrow_mut().open = None);

        let reloaded = Store::new(&dir.0, 64 << 20);
        let reloaded_files = load(&reloaded, &dir.0).expect("reload store");
        assert_eq!(reloaded_files.index_end, expected_index_end);
        assert_eq!(reloaded_files.data_end, expected_data_end);
        assert_eq!(
            w_small.get_from(&reloaded).expect("reloaded small").bytes(),
            small.as_slice()
        );
        assert_eq!(
            w_large.get_from(&reloaded).expect("reloaded large").bytes(),
            large.as_slice()
        );
    }

    #[test]
    fn reader_scratch_buffer_reused_and_outlier_not_retained() {
        let dir = TempDir::new("scratch");
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).expect("load store");
        let file = fake_file("G:\\data\\mips.rpf");

        let normal = vec![0x5Au8; 256 << 10];
        let outlier = vec![0xA5u8; RETAIN_CAP + 4096];
        let e_normal = make_entry(&file, 0x100, &normal);
        let e_outlier = make_entry(&file, 0x200, &outlier);
        let mut write_buf = Vec::new();
        append_entry(&store, &mut files, &e_normal, &mut write_buf).expect("write normal");
        append_entry(&store, &mut files, &e_outlier, &mut write_buf).expect("write outlier");

        let w_normal = StoreQuery {
            key: e_normal.key,
            file: &file,
        };
        let first_ptr = {
            let s = w_normal.get_from(&store).expect("first read");
            assert_eq!(s.bytes(), normal.as_slice());
            s.record.as_ptr() as usize
        };
        let second_ptr = {
            let s = w_normal.get_from(&store).expect("second read");
            assert_eq!(s.bytes(), normal.as_slice());
            s.record.as_ptr() as usize
        };
        assert_eq!(
            first_ptr, second_ptr,
            "steady-state cache hits must reuse the scratch buffer"
        );

        let w_outlier = StoreQuery {
            key: e_outlier.key,
            file: &file,
        };
        {
            let s = w_outlier.get_from(&store).expect("outlier read");
            assert_eq!(s.bytes(), outlier.as_slice());
            assert!(s.record.len() > RETAIN_CAP);
        }
        assert_eq!(Scratch::read(4096).unwrap().as_ptr() as usize, first_ptr);
    }

    #[test]
    fn reader_recovers_after_transient_open_failure() {
        let dir = TempDir::new("recover");
        let store = Store::new(&dir.0, 16 << 20);
        let file = fake_file("G:\\data\\transient.rpf");
        let payload = vec![0x33u8; 4096];
        let entry = make_entry(&file, 0x400, &payload);
        let wanted = StoreQuery {
            key: entry.key,
            file: &file,
        };

        let dummy_loc = Loc {
            offset: HEADER,
            path_len: file.path.len() as u32,
            len: payload.len() as u32,
            crc: zlib_rs::crc32::crc32(0, &payload),
        };
        assert!(matches!(wanted.read(&store, dummy_loc), Err(Unread::NoReader)));

        let mut files = load(&store, &dir.0).expect("load store");
        let mut write_buf = Vec::new();
        append_entry(&store, &mut files, &entry, &mut write_buf).expect("write entry");
        let stored = wanted.get_from(&store).expect("reader must recover and hit");
        assert_eq!(stored.bytes(), payload.as_slice());
    }

    #[test]
    fn corrupt_record_evicted_without_affecting_other_keys() {
        let dir = TempDir::new("corrupt");
        let store = Store::new(&dir.0, 16 << 20);
        let mut files = load(&store, &dir.0).expect("load store");
        let file = fake_file("G:\\data\\crc.rpf");

        let a = vec![0x11u8; 1024];
        let b = vec![0x22u8; 1024];
        let e_a = make_entry(&file, 0x10, &a);
        let e_b = make_entry(&file, 0x20, &b);
        let mut write_buf = Vec::new();
        append_entry(&store, &mut files, &e_a, &mut write_buf).expect("write a");
        append_entry(&store, &mut files, &e_b, &mut write_buf).expect("write b");

        let loc_a = store.lookup(&e_a.key).unwrap();
        let payload_at = loc_a.offset + (RECORD_HEAD + loc_a.path_len as usize) as u64;
        write_all_at(&files.data, &[0xFF], payload_at).expect("corrupt a");

        let w_a = StoreQuery {
            key: e_a.key,
            file: &file,
        };
        let w_b = StoreQuery {
            key: e_b.key,
            file: &file,
        };
        assert!(w_a.get_from(&store).is_none());
        assert!(store.lookup(&e_a.key).is_none());
        assert_eq!(w_b.get_from(&store).expect("b intact").bytes(), b.as_slice());
    }

    #[test]
    fn warm_store_recovers_damaged_entry_until_decoder_identity_changes() {
        let dir = TempDir::new("warm-recovery");
        let file = fake_file("G:\\data\\warm.rpf");
        let entry = make_entry(&file, 0x100, &[0x42; 64]);
        let wanted = StoreQuery {
            key: entry.key,
            file: &file,
        };
        let reopen = || {
            let store = Store::new(&dir.0, 16 << 20);
            let files = load(&store, &dir.0).expect("open store");
            (store, files)
        };
        let mut buf = Vec::new();
        {
            let (store, mut files) = reopen();
            append_entry(&store, &mut files, &entry, &mut buf).expect("seed entry");
            write_all_at(&files.data, &[0xff], files.data_end - 1).expect("damage payload");
        }
        {
            let (store, mut files) = reopen();
            assert!(store.lookup(&entry.key).is_some());
            assert!(wanted.get_from(&store).is_none());
            assert!(matches!(
                append_entry(&store, &mut files, &entry, &mut buf).expect("replace damaged entry"),
                WriteOutcome::Stored
            ));
        }
        READER.with(|c| c.borrow_mut().open = None);
        {
            let (store, files) = reopen();
            assert_eq!(wanted.get_from(&store).expect("replacement wins").bytes(), &[0x42; 64]);

            let mut stale = identity();
            stale[0] ^= 1;
            for handle in [&files.data, &files.index] {
                write_all_at(handle, &stale, MAGIC.len() as u64).expect("change decoder identity");
            }
        }
        READER.with(|c| c.borrow_mut().open = None);
        let (store, files) = reopen();
        assert!(wanted.get_from(&store).is_none());
        assert_eq!(files.data.metadata().unwrap().len(), HEADER);
        assert_eq!(files.index.metadata().unwrap().len(), HEADER);
    }

    #[test]
    fn over_cap_skips_payload_crc_and_keeps_later_exact_fit() {
        let dir = TempDir::new("batch-cap");
        let file = fake_file("batch.rpf");
        let batch = [make_entry(&file, 0x100, &[1; 4096]), make_entry(&file, 0x200, &[7; 64])];
        let cap = HEADER + (RECORD_HEAD + file.path.len() + 64) as u64;
        let store = Store::new(&dir.0, cap);
        let mut files = load(&store, &dir.0).unwrap();
        append_batch(&store, &mut files, &batch, &mut Vec::new(), &mut Vec::new()).unwrap();
        assert_eq!(files.data_end, cap);
        assert_eq!(store.over_cap.load(Relaxed), 1);
        assert_eq!(store.checksummed_bytes.load(Relaxed), 64);
        assert_eq!(store.entries.load(Relaxed), 1);
        assert!(store.lookup(&batch[0].key).is_none());
        let hit = StoreQuery {
            key: batch[1].key,
            file: &file,
        };
        assert_eq!(hit.get_from(&store).unwrap().bytes(), &[7; 64]);
    }

    #[test]
    fn reads_legacy_format_one_with_unchanged_decoder_identity() {
        assert_eq!(FORMAT, 1);
        let mut hash = blake3::Hasher::new();
        hash.update(&1u32.to_le_bytes());
        for part in coroq_formats::bcpack::IDENTITY {
            hash.update(&(part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let decoder = hash.finalize();
        assert_eq!(&identity(), decoder.as_bytes());

        let dir = TempDir::new("legacy");
        let file = fake_file("v1.rpf");
        let key = fake_key(&file, 0x1000, 4);
        let mut header = b"kvrq dstorage\0\0\0".to_vec();
        header.extend_from_slice(decoder.as_bytes());
        let mut data = header.clone();
        data.extend_from_slice(b"LDSR");
        data.extend_from_slice(&6u32.to_le_bytes());
        data.extend_from_slice(&key.0);
        data.extend_from_slice(b"v1.rpfabcd");
        let mut record = key.0.to_vec();
        record.extend_from_slice(&48u64.to_le_bytes());
        record.extend_from_slice(&6u32.to_le_bytes());
        record.extend_from_slice(&4u32.to_le_bytes());
        record.extend_from_slice(&zlib_rs::crc32::crc32(0, b"abcd").to_le_bytes());
        record.extend_from_slice(&zlib_rs::crc32::crc32(0, &record).to_le_bytes());
        header.extend_from_slice(&record);
        std::fs::write(dir.0.join("data.bin"), &data).unwrap();
        std::fs::write(dir.0.join("index.bin"), &header).unwrap();
        let store = Store::new(&dir.0, 1 << 20);
        let files = load(&store, &dir.0).unwrap();
        assert_eq!(files.data_end, data.len() as u64);
        assert_eq!(files.index_end, header.len() as u64);
        let wanted = StoreQuery { key, file: &file };
        assert_eq!(wanted.get_from(&store).unwrap().bytes(), b"abcd");
    }

    #[test]
    fn shard_writes_allow_unrelated_hits_and_stale_evictions_cannot_remove_replacements() {
        let dir = TempDir::new("shards");
        let file = fake_file("aligned.rpf");
        let store = Store::new(&dir.0, 1 << 20);
        let mut files = load(&store, &dir.0).unwrap();
        assert_eq!(store.index.len(), 16);
        let batch: Vec<_> = (0..16)
            .map(|shard| {
                let offset = (0..1024)
                    .map(|i| i * 65536)
                    .find(|&off| fake_key(&file, off, 64).shard() == shard)
                    .unwrap();
                make_entry(&file, offset, &[shard as u8; 64])
            })
            .collect();
        let mut write = Vec::new();
        let mut index = Vec::new();
        append_batch(&store, &mut files, &batch, &mut write, &mut index).unwrap();
        assert_eq!(store.entries.load(Relaxed), 16);
        let key = batch[1].key;
        let replacement = make_entry(&file, u64::from_le_bytes(key.0[24..32].try_into().unwrap()), &[9; 64]);
        let old = store.lookup(&key).unwrap();
        std::thread::scope(|scope| {
            let busy = store.index[0].write().unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let store = &store;
            let file = &file;
            let files = &mut files;
            scope.spawn(move || {
                let wanted = StoreQuery { key, file };
                assert_eq!(wanted.get_from(store).unwrap().bytes(), &[1; 64]);
                store.evict(&key, old);
                assert_eq!(store.entries.load(Relaxed), 15);
                append_batch(store, files, &[replacement], &mut write, &mut index).unwrap();
                tx.send(()).unwrap();
            });
            let progress = rx.recv_timeout(std::time::Duration::from_secs(5));
            drop(busy);
            progress.expect("unrelated shard blocked");
            store.evict(&key, old);
        });
        assert_eq!(store.entries.load(Relaxed), 16);
        let wanted = StoreQuery { key, file: &file };
        assert_eq!(wanted.get_from(&store).unwrap().bytes(), &[9; 64]);
    }

    #[test]
    fn batches_stop_before_crossing_16_mib_and_drain_an_oversized_entry_alone() {
        let file = fake_file("batch.rpf");
        let mib = 1 << 20;
        let payload = vec![0; 16 * mib + 1];
        let mut queue: VecDeque<_> = [15 * mib, mib + 1, 15 * mib - 1, 16 * mib + 1, 1]
            .into_iter()
            .enumerate()
            .map(|(i, len)| make_entry(&file, i as u64, &payload[..len]))
            .collect();
        let mut batch = Vec::new();
        for expected in [&[15 * mib][..], &[mib + 1, 15 * mib - 1], &[16 * mib + 1], &[1]] {
            batch.clear();
            take_batch(&mut queue, &mut batch);
            assert_eq!(
                batch.iter().map(|entry| entry.bytes.data.len()).collect::<Vec<_>>(),
                expected
            );
        }
        assert!(queue.is_empty());
    }

    fn legacy_files(batch: &[Entry]) -> (Vec<u8>, Vec<u8>) {
        let mut data = b"kvrq dstorage\0\0\0".to_vec();
        data.extend_from_slice(&identity());
        let mut index = data.clone();
        for entry in batch {
            let offset = data.len() as u64;
            let path_len = (entry.path.len() as u32).to_le_bytes();
            let bytes = &entry.bytes.data;
            data.extend_from_slice(b"LDSR");
            data.extend_from_slice(&path_len);
            data.extend_from_slice(&entry.key.0);
            data.extend_from_slice(entry.path.as_bytes());
            data.extend_from_slice(bytes);

            let mut record = entry.key.0.to_vec();
            record.extend_from_slice(&offset.to_le_bytes());
            record.extend_from_slice(&path_len);
            record.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            record.extend_from_slice(&zlib_rs::crc32::crc32(0, bytes).to_le_bytes());
            record.extend_from_slice(&zlib_rs::crc32::crc32(0, &record).to_le_bytes());
            index.extend_from_slice(&record);
        }
        (data, index)
    }

    #[test]
    fn grouped_records_match_single_writes_across_flushes() {
        let dir = TempDir::new("grouped");
        let single_dir = TempDir::new("single");
        let store = Store::new(&dir.0, 64 << 20);
        let single = Store::new(&single_dir.0, store.bcpack_cap);
        let mut files = load(&store, &dir.0).unwrap();
        let mut single_files = load(&single, &single_dir.0).unwrap();
        let file = fake_file("batch.rpf");
        let small = WRITE_MERGE_MAX;
        let batch: Vec<_> = [small, small, small, small, small + 1, 17, 99]
            .into_iter()
            .enumerate()
            .map(|(i, len)| make_entry(&file, i as u64, &vec![i as u8; len]))
            .collect();
        append_batch(&store, &mut files, &batch, &mut Vec::new(), &mut Vec::new()).unwrap();
        let mut buf = Vec::new();
        for entry in &batch {
            append_entry(&single, &mut single_files, entry, &mut buf).unwrap();
        }
        drop(files);
        drop(single_files);
        let (data, index) = legacy_files(&batch);
        for (name, expected) in [("data.bin", data), ("index.bin", index)] {
            let grouped = std::fs::read(dir.0.join(name)).unwrap();
            let individual = std::fs::read(single_dir.0.join(name)).unwrap();
            assert!(grouped == expected, "{name} differs from v1");
            assert!(grouped == individual, "{name} differs");
        }

        let reopened = Store::new(&dir.0, store.bcpack_cap);
        let _files = load(&reopened, &dir.0).unwrap();
        for entry in &batch {
            let hit = StoreQuery {
                key: entry.key,
                file: &file,
            };
            assert_eq!(hit.get_from(&reopened).unwrap().bytes(), &entry.bytes.data[..]);
        }
    }

    #[test]
    fn exact_group_limit_direct_payload_and_oversized_header_preserve_offsets() {
        let dir = TempDir::new("group-limits");
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).unwrap();
        let file = fake_file("limit.rpf");
        let head = RECORD_HEAD + file.path.len();
        let long = fake_file(&"a".repeat(256 << 10));
        let mut batch: Vec<_> = (0..4)
            .map(|i| make_entry(&file, i, &vec![1; (64 << 10) - head]))
            .collect();
        batch.push(make_entry(&file, 4, &vec![2; 64 << 10]));
        batch.push(make_entry(&file, 5, &vec![3; (64 << 10) + 1]));
        batch.push(make_entry(&long, 6, &[4]));
        batch.push(make_entry(&file, 7, &[5]));
        let writes = RefCell::new(Vec::new());
        append_batch_with(
            &store,
            &mut files,
            &batch,
            &mut vec![99; 42],
            &mut Vec::new(),
            |_| 8 << 30,
            |file, bytes, at| {
                writes.borrow_mut().push((at, bytes.len()));
                write_all_at(file, bytes, at)
            },
        )
        .unwrap();
        let mut offset = HEADER;
        let mut expected = Vec::new();
        for len in [
            256 << 10,
            2 * head + (64 << 10),
            (64 << 10) + 1,
            RECORD_HEAD + long.path.len() + 1,
            head + 1,
        ] {
            expected.push((offset, len));
            offset += len as u64;
        }
        expected.push((HEADER, batch.len() * INDEX_RECORD));
        assert_eq!(writes.into_inner(), expected);
        assert_eq!(files.data_end, offset);
        let (data, index) = legacy_files(&batch);
        assert_eq!(files.index_end, index.len() as u64);
        assert!(std::fs::read(dir.0.join("data.bin")).unwrap() == data);
        assert!(std::fs::read(dir.0.join("index.bin")).unwrap() == index);
        let mut queue = (0..33).map(|i| make_entry(&file, i, &[1])).collect();
        batch.clear();
        take_batch(&mut queue, &mut batch);
        assert_eq!((batch.len(), queue.len()), (32, 1));
    }

    #[test]
    fn partial_data_and_torn_index_writes_publish_nothing_and_reopen_only_complete_records() {
        let file = fake_file("failure.rpf");
        let batch: Vec<_> = [65536, 65536, 65536, 65536, 65537, 7]
            .into_iter()
            .enumerate()
            .map(|(i, len)| {
                let payload = vec![i as u8; len];
                if i == 0 {
                    zlib_entry(&file, 0, &payload)
                } else {
                    make_entry(&file, i as u64, &payload)
                }
            })
            .collect();
        for fail_at in 0..5 {
            let dir = TempDir::new("torn");
            let store = Store::new(&dir.0, 64 << 20);
            let mut files = load(&store, &dir.0).unwrap();
            let calls = std::cell::Cell::new(0);
            let result = append_batch_with(
                &store,
                &mut files,
                &batch,
                &mut Vec::new(),
                &mut Vec::new(),
                |_| 8 << 30,
                |f, bytes, at| {
                    let i = calls.get();
                    calls.set(i + 1);
                    if i == fail_at {
                        let partial = if i == 4 { INDEX_RECORD + 5 } else { bytes.len() / 2 };
                        write_all_at(f, &bytes[..partial], at)?;
                        return Err(std::io::ErrorKind::WriteZero.into());
                    }
                    write_all_at(f, bytes, at)
                },
            );
            assert!(result.is_err());
            assert_eq!(calls.get(), fail_at + 1);
            assert_eq!((files.data_end, files.index_end), (HEADER, HEADER));
            assert_eq!(store.zlib_bytes.load(Relaxed), 0);
            assert!(batch.iter().all(|entry| store.lookup(&entry.key).is_none()));
            drop(files);

            let reopened = Store::new(&dir.0, store.bcpack_cap);
            let files = load(&reopened, &dir.0).unwrap();
            let kept = usize::from(fail_at == 4);
            let (data, index) = legacy_files(&batch[..kept]);
            assert_eq!(reopened.zlib_bytes.load(Relaxed), data.len() as u64 - HEADER);
            assert_eq!(reopened.bcpack_bytes.load(Relaxed), HEADER);
            assert_eq!(
                (files.data_end, files.index_end),
                (data.len() as u64, index.len() as u64)
            );
            assert!(std::fs::read(dir.0.join("data.bin")).unwrap() == data);
            assert!(std::fs::read(dir.0.join("index.bin")).unwrap() == index);
            for (i, entry) in batch.iter().enumerate() {
                assert_eq!(reopened.lookup(&entry.key).is_some(), i < kept);
            }
        }
    }

    #[test]
    fn failed_group_write_leaves_the_index_untouched() {
        let dir = TempDir::new("group-error");
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).unwrap();
        files.data = std::fs::File::open(&store.data).unwrap();
        let file = fake_file("batch.rpf");
        let batch = [make_entry(&file, 1, &[1; 17]), make_entry(&file, 2, &[2; 99])];
        let mut buf = Vec::new();
        assert!(append_batch(&store, &mut files, &batch, &mut buf, &mut Vec::new()).is_err());
        assert_eq!(buf.len(), 2 * (RECORD_HEAD + file.path.len()) + 17 + 99);
        assert_eq!((files.data_end, files.index_end), (HEADER, HEADER));
        assert_eq!(files.index.metadata().unwrap().len(), HEADER);
        assert!(batch.iter().all(|entry| store.lookup(&entry.key).is_none()));
    }

    #[test]
    fn batched_write_deduplicates_and_reloads_cleanly() {
        let dir = TempDir::new("batch");
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).expect("load store");
        let file = fake_file("G:\\data\\batch.rpf");

        let a: Vec<u8> = (0..8192u32).map(|i| (i * 13 & 0xff) as u8).collect();
        let b: Vec<u8> = (0..(WRITE_MERGE_MAX + 4096)).map(|i| (i * 29 & 0xff) as u8).collect();
        let batch = vec![
            make_entry(&file, 0x100, &a),
            make_entry(&file, 0x100, &a),
            make_entry(&file, 0x200, &b),
        ];
        let mut write_buf = Vec::new();
        let mut index_buf = Vec::new();
        append_batch(&store, &mut files, &batch, &mut write_buf, &mut index_buf).expect("append batch");
        assert_eq!(store.entries.load(Relaxed), 2);
        assert_eq!(files.index_end, HEADER + 2 * INDEX_RECORD as u64);

        let w_a = StoreQuery {
            key: batch[0].key,
            file: &file,
        };
        let w_b = StoreQuery {
            key: batch[2].key,
            file: &file,
        };
        assert_eq!(w_a.get_from(&store).expect("hit a").bytes(), a.as_slice());
        assert_eq!(w_b.get_from(&store).expect("hit b").bytes(), b.as_slice());

        drop(files);
        READER.with(|c| c.borrow_mut().open = None);
        let reloaded = Store::new(&dir.0, 64 << 20);
        let reloaded_files = load(&reloaded, &dir.0).expect("reload batched store");
        assert_eq!(reloaded_files.index_end, HEADER + 2 * INDEX_RECORD as u64);
        assert_eq!(w_a.get_from(&reloaded).expect("reloaded a").bytes(), a.as_slice());
        assert_eq!(w_b.get_from(&reloaded).expect("reloaded b").bytes(), b.as_slice());
    }

    #[test]
    fn streaming_index_load_spans_multiple_chunks() {
        let dir = TempDir::new("chunks");
        let count = INDEX_CHUNK_RECORDS + 37;
        let store = Store::new(&dir.0, 64 << 20);
        let mut files = load(&store, &dir.0).expect("load store");
        let file = fake_file("G:\\data\\many.rpf");
        let mut write_buf = Vec::new();
        let mut keys = Vec::with_capacity(count);
        for i in 0..count {
            let payload = [(i & 0xff) as u8; 64];
            let entry = make_entry(&file, (i as u64) * 64, &payload);
            keys.push(entry.key);
            append_entry(&store, &mut files, &entry, &mut write_buf).expect("write");
        }
        drop(files);
        READER.with(|c| c.borrow_mut().open = None);

        let reloaded = Store::new(&dir.0, 64 << 20);
        let _files = load(&reloaded, &dir.0).expect("reload store");
        assert_eq!(reloaded.entries.load(Relaxed), count as u64);
        for &idx in &[0, INDEX_CHUNK_RECORDS - 1, INDEX_CHUNK_RECORDS, count - 1] {
            let w = StoreQuery {
                key: keys[idx],
                file: &file,
            };
            let got = w.get_from(&reloaded).expect("entry present");
            assert_eq!(got.bytes(), vec![(idx & 0xff) as u8; 64].as_slice());
        }
    }
}
