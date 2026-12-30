// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, c_char, c_void};
use std::os::windows::fs::FileExt;
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use coroq_base::disk_stands::{self, Place};
use coroq_formats::bcpack::{self, Tables};
use coroq_gpu::diag::lock_waits::{self, Lock};
use coroq_gpu::diag::turns::Turns;
use coroq_gpu::textures::mips::Destination;

mod ahead;
mod cached_pages;
#[cfg(test)]
mod crew;
mod inflate_cache;
mod lost_disk;
mod read;
mod record;
#[cfg(test)]
mod replay;
mod scratch;
use scratch::Scratch;
mod stats;
mod store;
mod stream_error;
pub mod watch;

use read::QueuedRead;
use stats::{Phase, Served, SubmitTime};

use crate::modules::system::xasync::{E_INVALIDARG, E_NOTIMPL, E_PENDING};
use crate::modules::system::xgameruntime::{Guid, HRESULT, Methods, Object, S_OK, add_ref, missing, put};
use crate::{HleModule, hle_export};

const FACTORY: Guid = Guid::new(
    0x6295_9d11,
    0xd45f,
    0x4884,
    [0xa0, 0xa3, 0xf7, 0x86, 0x2e, 0xa2, 0x43, 0xae],
);
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
const E_HANDLE_EOF: HRESULT = 0x8007_0026_u32 as i32;
const E_INVALID_DATA: HRESULT = 0x8007_000D_u32 as i32;
const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;

type Out = *mut *mut c_void;

static FACTORY_OBJECT: Object = Object::new("dstorage factory", &FACTORY_METHODS);

pub extern "system" fn DStorageGetFactory(iid: *const Guid, out: Out) -> HRESULT {
    match unsafe { iid.as_ref() } {
        Some(&iid) if iid == FACTORY => put(out, std::ptr::from_ref(&FACTORY_OBJECT).cast_mut().cast()),
        iid => {
            tracing::warn!(iid = ?iid.map(Guid::to_string), "DStorageGetFactory: unknown interface");
            E_NOINTERFACE
        }
    }
}

#[repr(C)]
struct Instance<T> {
    base: Object,
    refs: AtomicU32,
    state: T,
}

impl<T> Instance<T> {
    fn create(base: Object, state: T) -> *mut c_void {
        Box::into_raw(Box::new(Instance {
            base,
            refs: AtomicU32::new(1),
            state,
        }))
        .cast()
    }
}

extern "system" fn add_object_ref<T>(this: *const Instance<T>) -> u32 {
    unsafe { &*this }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

extern "system" fn release<T>(this: *mut Instance<T>) -> u32 {
    let left = unsafe { &*this }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn format_iid(iid: *const Guid) -> String {
    unsafe { iid.as_ref() }.map_or_else(|| "null".into(), Guid::to_string)
}

fn hresult_from_io(error: &std::io::Error) -> HRESULT {
    error
        .raw_os_error()
        .map_or(E_INVALIDARG, |e| (0x8007_0000 | (e as u32 & 0xffff)) as i32)
}

type FactoryPtr = *const Object;

fn open_to_read(path: *const u16) -> std::io::Result<std::fs::File> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    let handle = crate::modules::storage::files::CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ,
        std::ptr::null(),
        OPEN_EXISTING,
        0,
        std::ptr::null_mut(),
    );
    if handle as isize == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { std::fs::File::from_raw_handle(handle) })
}

extern "system" fn open_file(_: FactoryPtr, path: *const u16, iid: *const Guid, out: Out) -> HRESULT {
    if path.is_null() {
        return E_INVALIDARG;
    }
    let opened = open_to_read(path);
    let wide = unsafe {
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        std::slice::from_raw_parts(path, len + 1)
    };
    let name = String::from_utf16_lossy(&wide[..wide.len() - 1]);
    let file = match opened {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(path = name, %error, "dstorage: opening a file failed");
            return hresult_from_io(&error);
        }
    };
    tracing::debug!(path = name, iid = format_iid(iid), "dstorage: file opened");
    let id = store::FileFingerprint::of(&name, &file);
    let back = lost_disk::Back::at(wide, id.as_ref().map(|id| id.size));
    let file = Instance::create(Object::new("dstorage file", &FILE_METHODS), File { back, ..File::new(file, id) });
    put(out, file)
}

extern "system" fn create_status_array(
    _: FactoryPtr,
    capacity: u32,
    name: *const c_char,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    tracing::debug!(
        capacity,
        name = text(name),
        iid = format_iid(iid),
        "dstorage: status array"
    );
    let array = Instance::create(
        Object::new("dstorage status array", &STATUS_ARRAY_METHODS),
        StatusArray::new(capacity as usize, barrier_first()),
    );
    put(out, array)
}

#[repr(C)]
struct QueueDesc {
    source_type: u64,
    capacity: u16,
    priority: i8,
    name: *const c_char,
    unknown: u64,
}

extern "system" fn create_queue(
    _: FactoryPtr,
    desc: *const QueueDesc,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let name = text(desc.name);
    tracing::debug!(
        source = desc.source_type,
        capacity = desc.capacity,
        priority = desc.priority,
        name,
        unknown = desc.unknown,
        iid = format_iid(iid),
        "dstorage: queue"
    );
    let Some(scheduler) = scheduler() else {
        return E_OUTOFMEMORY;
    };
    let mut lanes = scheduler.lock();
    let id = lanes.next_id;
    lanes.next_id += 1;
    let lane = Lane::new(desc.priority, desc.capacity, lanes.realtime);
    let queue = Queue {
        id,
        held: Arc::clone(&lane.held),
    };
    record::queue(id, lane.class, (desc.capacity, desc.priority, desc.source_type), &name);
    lanes.lanes.insert(id, lane);
    drop(lanes);
    put(
        out,
        Instance::create(Object::new("dstorage queue", &QUEUE_METHODS), queue),
    )
}

extern "system" fn set_staging_buffer_size(_: FactoryPtr, size: u32) -> HRESULT {
    let staging = staging_for(u64::from(size), staging_floor_on(), physical_gib());
    tracing::debug!(size, staging, "dstorage: staging buffer size");
    if let Some(scheduler) = scheduler() {
        scheduler.lock().staging = staging;
    }
    S_OK
}

fn physical_gib() -> Option<u64> {
    static GIB: OnceLock<Option<u64>> = OnceLock::new();
    *GIB.get_or_init(|| crate::platform::ram::total_bytes().map(|bytes| bytes >> 30))
}

fn staging_floor(ram_gib: Option<u64>) -> u64 {
    match ram_gib {
        Some(gib) if gib >= LARGE_RAM_GIB => STAGING_FLOOR_LARGE,
        Some(gib) if gib >= MEDIUM_RAM_GIB => STAGING_FLOOR_MEDIUM,
        _ => STAGING,
    }
}

fn staging_for(asked: u64, floor_on: bool, ram_gib: Option<u64>) -> u64 {
    if floor_on {
        asked.max(staging_floor(ram_gib))
    } else {
        asked
    }
}

fn text(name: *const c_char) -> String {
    if name.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

static FACTORY_METHODS: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),
    open_file as *const (),
    create_status_array as *const (),
    missing::<6> as *const (),
    missing::<7> as *const (),
    set_staging_buffer_size as *const (),
    missing::<9> as *const (),
    create_queue as *const (),
    missing::<11> as *const (),
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

struct File {
    generation: u64,
    file: std::fs::File,
    id: Option<store::FileFingerprint>,
    others: Box<[OnceLock<Option<std::fs::File>>]>,
    back: lost_disk::Back,
    ahead: ahead::Archive,
}

fn on_unless_zero(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

fn handles() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var_os("COROQ_DSTORAGE_HANDLES").as_deref());
        if on {
            tracing::info!("dstorage: each worker reads a file through a handle of its own (COROQ_DSTORAGE_HANDLES)");
        }
        on
    })
}

fn shared_store() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var_os("COROQ_DSTORAGE_SHARED_STORE").as_deref());
        if on {
            tracing::info!(
                "dstorage: the disk cache writer shares a decoded zlib result with the memory cache instead of a copy \
                 (COROQ_DSTORAGE_SHARED_STORE)"
            );
        }
        on
    })
}

impl File {
    fn new(file: std::fs::File, id: Option<store::FileFingerprint>) -> File {
        let readers = if handles() {
            coroq_gpu::platform::processors::usable()
        } else {
            0
        };
        let others = if low_io_priority() { readers.max(1) * 2 } else { readers };
        static NEXT_OPEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let generation = NEXT_OPEN.fetch_add(1, Ordering::Relaxed);
        File {
            file,
            id,
            generation,
            others: (0..others).map(|_| OnceLock::new()).collect(),
            back: lost_disk::Back::default(),
            ahead: ahead::Archive::default(),
        }
    }

    fn for_this_thread(&self) -> &std::fs::File {
        let n = self.others.len();
        if n == 0 {
            return &self.file;
        }
        let (at, low) = if low_io_priority() {
            let foreground = READ_FOREGROUND.get();
            (reader_index(this_thread(), n, foreground), !foreground)
        } else {
            (this_thread() % n, false)
        };
        self.others[at]
            .get_or_init(|| {
                let reader = reopen(&self.file)?;
                if low {
                    hint_low_io_priority(&reader);
                }
                Some(reader)
            })
            .as_ref()
            .unwrap_or(&self.file)
    }
}

thread_local! {
    static READ_FOREGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn low_io_priority_of(value: Option<&str>) -> bool {
    value
        .map(|v| v.trim().to_ascii_lowercase())
        .is_some_and(|v| !matches!(v.as_str(), "" | "0" | "off" | "false" | "no"))
}

fn on_wine() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    static WINE: OnceLock<bool> = OnceLock::new();
    *WINE.get_or_init(|| {
        let ntdll = unsafe { GetModuleHandleA(c"ntdll.dll".as_ptr().cast()) };
        !ntdll.is_null() && unsafe { GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()) }.is_some()
    })
}

fn low_io_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = low_io_priority_of(std::env::var("COROQ_DSTORAGE_LOW_IO_PRIO").ok().as_deref()) && !on_wine();
        if on {
            tracing::info!(
                mips_at_normal_priority = mip_normal_priority(),
                "dstorage: background reads go through handles of low I/O priority, texture mips and high or real-time \
                 requests through handles of normal priority (COROQ_DSTORAGE_LOW_IO_PRIO=1; unset or 0: every read at \
                 normal priority; COROQ_DSTORAGE_MIP_NORMAL_PRIO=0: mips and urgent requests at low priority too)"
            );
        }
        on
    })
}

fn mip_normal_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_unless_zero(std::env::var_os("COROQ_DSTORAGE_MIP_NORMAL_PRIO").as_deref()))
}

fn read_is_foreground(mip_normal: bool, urgent: bool, into: Option<&Destination>) -> bool {
    mip_normal && (urgent || matches!(into, Some(Destination::Buffer(_))))
}

fn reader_index(thread: usize, slots: usize, foreground: bool) -> usize {
    (thread % (slots / 2).max(1)) * 2 + usize::from(foreground)
}

#[repr(C, align(8))]
struct AlignedHint(windows_sys::Win32::Storage::FileSystem::FILE_IO_PRIORITY_HINT_INFO);

fn hint_low_io_priority(reader: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_IO_PRIORITY_HINT_INFO, FileIoPriorityHintInfo, IoPriorityHintLow, SetFileInformationByHandle,
    };
    let hint = AlignedHint(FILE_IO_PRIORITY_HINT_INFO { PriorityHint: IoPriorityHintLow });
    let accepted = unsafe {
        SetFileInformationByHandle(
            reader.as_raw_handle(),
            FileIoPriorityHintInfo,
            (&raw const hint.0).cast(),
            size_of::<FILE_IO_PRIORITY_HINT_INFO>() as u32,
        )
    } != 0;
    let error = (!accepted).then(std::io::Error::last_os_error);
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        tracing::info!(
            accepted,
            error = error.map(|e| e.to_string()),
            "dstorage: the first background reader's low I/O priority (COROQ_DSTORAGE_LOW_IO_PRIO; refused: it reads at \
             normal priority)"
        );
    });
}

fn this_thread() -> usize {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    thread_local! {
        static NUMBER: usize = NEXT.fetch_add(1, Ordering::Relaxed) as usize;
    }
    NUMBER.with(|n| *n)
}

fn reopen(file: &std::fs::File) -> Option<std::fs::File> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, ReOpenFile};
    let handle = unsafe { ReOpenFile(file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = %std::io::Error::last_os_error(), "dstorage: a file could not be opened again for a worker; it reads through the title's handle (said once)");
        });
        return None;
    }
    Some(unsafe { std::fs::File::from_raw_handle(handle) })
}

static FILE_METHODS: Methods<8> = Methods([
    missing::<0> as *const (),
    add_object_ref::<File> as *const (),
    release::<File> as *const (),
    missing::<3> as *const (),
    missing::<4> as *const (),
    missing::<5> as *const (),
    missing::<6> as *const (),
    missing::<7> as *const (),
]);

struct StatusArray {
    entries: Box<[AtomicI32]>,
    first_poll: Box<[AtomicU64]>,
}

impl StatusArray {
    fn new(capacity: usize, timed: bool) -> StatusArray {
        StatusArray {
            entries: (0..capacity).map(|_| AtomicI32::new(S_OK)).collect(),
            first_poll: (0..if timed { capacity } else { 0 }).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    fn begin(&self, index: usize) -> bool {
        static NEXT_UNPOLLED: AtomicU64 = AtomicU64::new(1);
        let Some(entry) = self.entries.get(index) else { return false };
        if let Some(first) = self.first_poll.get(index) {
            first.store(NEXT_UNPOLLED.fetch_add(2, Ordering::Relaxed), Ordering::Release);
        }
        entry.store(E_PENDING, Ordering::Release);
        true
    }

    fn result(&self, index: usize, now: impl FnOnce() -> u64) -> HRESULT {
        let Some(entry) = self.entries.get(index) else { return E_INVALIDARG };
        let Some(first) = self.first_poll.get(index) else { return entry.load(Ordering::Acquire) };
        let unpolled = first.load(Ordering::Acquire);
        let result = entry.load(Ordering::Acquire);
        if result == E_PENDING && unpolled & 1 != 0 {
            let _ = first.compare_exchange(unpolled, now() << 1, Ordering::Relaxed, Ordering::Relaxed);
        }
        result
    }

    fn first_poll(&self, index: usize) -> Option<u64> {
        let at = self.first_poll.get(index)?.load(Ordering::Relaxed);
        (at != 0 && at & 1 == 0).then_some(at >> 1)
    }
}

fn poll_clock_us() -> u64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
}

fn right_now() -> std::time::Instant {
    #[cfg(test)]
    if let Some(now) = replay::NOW.get() {
        return now;
    }
    std::time::Instant::now()
}

type Array = *mut Instance<StatusArray>;

extern "system" fn get_hresult(this: Array, index: u32) -> HRESULT {
    let result = unsafe { &*this }.state.result(index as usize, poll_clock_us);
    record::polled(this as u64, index, result == E_PENDING);
    result
}

extern "system" fn is_complete(this: Array, index: u32) -> bool {
    get_hresult(this, index) != E_PENDING
}

static STATUS_ARRAY_METHODS: Methods<5> = Methods([
    missing::<0> as *const (),
    add_object_ref::<StatusArray> as *const (),
    release::<StatusArray> as *const (),
    is_complete as *const (),
    get_hresult as *const (),
]);

struct Queue {
    id: u64,
    held: Arc<Mutex<Held>>,
}

impl Held {
    fn push(&mut self, command: Command) {
        self.destinations.push(match &command {
            Command::Read(read) => read.request.written_range(),
            Command::Status(_) => None,
        });
        self.commands.push(command);
    }
}

struct Held {
    destinations: Destinations,
    commands: Vec<Command>,
    room: usize,
    closed: bool,
}

unsafe impl Send for Held {}

impl Drop for Queue {
    fn drop(&mut self) {
        remove_lane(self.id);
    }
}

type QueuePtr = *const Instance<Queue>;

struct WorkerPool {
    lanes: Mutex<Lanes>,
    work: Condvar,
    burst_work: Condvar,
    finished: Condvar,
}

#[derive(Debug, PartialEq, Eq)]
enum Wake {
    All,
    Reads { primary: usize, burst: usize },
}

const BYTE_WEIGHT: [u64; 3] = [100, 10, 1];
const BYTE_WEIGHT_REALTIME: [u64; 4] = [1000, 100, 10, 1];

fn direct_mip_reads() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var_os("COROQ_DSTORAGE_DIRECT_MIPS").as_deref());
        if on {
            tracing::info!(
                "dstorage: plain file reads into a held mip buffer go straight into it, with no bounce buffer \
                 (COROQ_DSTORAGE_DIRECT_MIPS)"
            );
        }
        on
    })
}

fn realtime_class() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var_os("COROQ_DSTORAGE_REALTIME").as_deref());
        if on {
            tracing::info!("dstorage: real-time requests form a class of their own (COROQ_DSTORAGE_REALTIME)");
        }
        on
    })
}

fn class_of(priority: i8, realtime: bool) -> usize {
    priority.clamp(-1, if realtime { 2 } else { 1 }).wrapping_add(1) as usize
}
const URGENT_CLASS: usize = 2;
const REALTIME_CLASS: usize = 3;
const STAGING: u64 = 32 << 20;
const STAGING_FLOOR_MEDIUM: u64 = 64 << 20;
const STAGING_FLOOR_LARGE: u64 = 96 << 20;
const MEDIUM_RAM_GIB: u64 = 14;
const LARGE_RAM_GIB: u64 = 20;
const PLAIN_UNCOUNTED: u64 = 8 << 20;

const GROUP_SIZE: usize = 32;

struct DestinationGroup {
    count: usize,
    min_start: usize,
    max_end: usize,
}

#[derive(Default)]
struct Destinations {
    groups: VecDeque<DestinationGroup>,
    len: usize,
    tail_room: usize,
}

impl Destinations {
    fn push(&mut self, destination: Option<(usize, usize)>) {
        if self.tail_room == 0 || self.groups.is_empty() {
            self.tail_room = GROUP_SIZE;
            self.groups.push_back(DestinationGroup {
                count: 0,
                min_start: usize::MAX,
                max_end: 0,
            });
        }
        self.tail_room -= 1;
        let group = self.groups.back_mut().unwrap();
        group.count += 1;
        self.len += 1;
        if let Some((at, len)) = destination {
            group.min_start = group.min_start.min(at);
            group.max_end = group.max_end.max(at.saturating_add(len.max(1)));
        }
    }

    fn pop_front(&mut self) {
        let first = self.groups.front_mut().unwrap();
        first.count -= 1;
        self.len -= 1;
        if first.count == 0 {
            self.groups.pop_front();
        }
    }

    fn clear(&mut self) {
        self.groups.clear();
        self.len = 0;
        self.tail_room = 0;
    }

    fn any(&self, len: usize, at: usize, end: usize, mut scan: impl FnMut(std::ops::Range<usize>) -> bool) -> bool {
        if len < GROUP_SIZE || len != self.len {
            return scan(0..len);
        }
        let mut start = 0;
        for group in &self.groups {
            let next = start + group.count;
            if group.min_start < end && at < group.max_end && scan(start..next) {
                return true;
            }
            start = next;
        }
        false
    }
}

const MAX_HOL_BYPASS: usize = 4;
const BARRIER_AGE_US: u64 = 50_000;
const BARRIER_TAIL: usize = 32;
const MAX_BARRIER_TURNS: u8 = 3;

fn off_by_hand(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

const ORDER: &str = "COROQ_DSTORAGE_FIFO";
const ORDERED_THREADS: std::ops::RangeInclusive<usize> = 1..=12;
const ORDERED_READERS: usize = 8;

fn in_order_for(asked: Option<&str>, parallelism: usize, readers: usize) -> bool {
    let few = ORDERED_THREADS.contains(&parallelism) && readers <= ORDERED_READERS;
    asked_for(asked) || few && !off_by_hand(asked)
}

fn barrier_first() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !off_by_hand(std::env::var("COROQ_DSTORAGE_BARRIER_PRIO").ok().as_deref());
        tracing::info!(
            on,
            "storage: the last reads before a real-time status the title has polled for 50 ms run ahead of the other \
             real-time queues, three turns out of four at most (COROQ_DSTORAGE_BARRIER_PRIO: on unless 0)"
        );
        on
    })
}

fn protected_landing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !off_by_hand(std::env::var("COROQ_DSTORAGE_LAND_PROTECT").ok().as_deref());
        tracing::info!(
            on,
            "storage: the first worker keeps the priority it was raised to for a late read until that read's texture \
             levels are handed over (COROQ_DSTORAGE_LAND_PROTECT: on unless 0)"
        );
        on
    })
}

struct Lanes {
    allow_bypass: bool,
    barrier_first: bool,
    in_order: bool,
    barrier_turns: u8,
    lanes: HashMap<u64, Lane>,
    next_id: u64,
    next_seq: u64,
    staged: u64,
    staging: u64,
    large_plain: bool,
    starved: bool,
    clock: [u64; 4],
    now: u64,
    lane_now: [u64; 4],
    realtime: bool,
    busy_primaries: usize,
    primary_workers: usize,
    burst_threshold: Option<usize>,
    limit: DecodeLimit,
    inflating: usize,
    deferred: Option<u64>,
    hold_ends: bool,
    #[cfg(test)]
    frame: Option<Option<u64>>,
}

struct Lane {
    bypasses: usize,
    destinations: Destinations,
    class: usize,
    capacity: usize,
    clock: u64,
    held: Arc<Mutex<Held>>,
    reads: VecDeque<(u64, QueuedRead, SubmitTime, std::time::Instant)>,
    statuses: VecDeque<(u64, Status)>,
    running: BTreeMap<u64, Option<(usize, usize)>>,
    failures: BTreeMap<u64, HRESULT>,
    limited: Option<Limited>,
    held_since: Option<u64>,
    waiting: bool,
}

unsafe impl Send for Lane {}

struct Job {
    lane: u64,
    seq: u64,
    read: QueuedRead,
    staging: u64,
    queued: SubmitTime,
    burst: bool,
    pressed: bool,
    urgent: bool,
    urgent_class: bool,
    compressed: bool,
}

unsafe impl Send for Job {}

fn scheduler() -> Option<&'static WorkerPool> {
    static WORKER_POOL: OnceLock<Option<WorkerPool>> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let scheduler = WORKER_POOL
        .get_or_init(|| {
            let mut lanes = Lanes::new(realtime_class());
            let floor = staging_floor_on();
            lanes.staging = staging_for(STAGING, floor, physical_gib());
            lanes.large_plain = floor;
            lanes.barrier_first = barrier_first();
            lanes.hold_ends = hold_ends();
            lanes.allow_bypass = std::env::var("COROQ_STORAGE_BYPASS").as_deref() != Ok("0");
            tracing::info!(
                on = lanes.allow_bypass,
                "storage: bounded staging bypass (COROQ_STORAGE_BYPASS)"
            );
            Some(WorkerPool {
                lanes: Mutex::new(lanes),
                work: Condvar::new(),
                burst_work: Condvar::new(),
                finished: Condvar::new(),
            })
        })
        .as_ref()?;
    STARTED.call_once(|| {
        record::start();
        use coroq_gpu::platform::processors::{
            Worker, efficient_for, select_for_current_thread,
        };
        let every = coroq_gpu::platform::processors::usable();
        let asked = std::env::var("COROQ_STORAGE_WORKERS").ok();
        let cores = crate::modules::system::placement::process_cores();
        let workers = workers_for(asked.as_deref(), every, cores).unwrap_or_else(|why| {
            tracing::warn!(
                "storage: COROQ_STORAGE_WORKERS={} {why}; one worker per host thread",
                asked.as_deref().unwrap_or("")
            );
            every
        });
        let asked_priority = std::env::var("COROQ_STORAGE_PRIORITY").ok();
        let priority = priority_for(asked_priority.as_deref(), cores, normal_first()).unwrap_or_else(|why| {
            tracing::warn!(
                "storage: COROQ_STORAGE_PRIORITY={} {why}; normal priority",
                asked_priority.as_deref().unwrap_or("")
            );
            0
        });
        let efficient = efficient_for(Worker::Storage);
        let burst_enabled = burst_on(std::env::var("COROQ_STORAGE_BURST").ok().as_deref());
        let tiered = std::env::var("COROQ_STORAGE_TIERED").as_deref() != Ok("0");
        let (workers, burst, helpers) = if workers_asked(asked.as_deref()) {
            (workers, 0, 0)
        } else if !tiered {
            let extra = if burst_enabled && efficient.is_none() && every <= 12 {
                every.saturating_sub(workers).min(2)
            } else {
                0
            };
            (workers, extra, 0)
        } else {
            let ecores = efficient.map_or(0, |sets| sets.len());
            let asked = if burst_enabled { std::env::var(HELPERS).ok() } else { Some("0".into()) };
            let (primary, extra, helpers) = helped_crew(asked.as_deref(), physical_gib(), every, ecores);
            (primary, if burst_enabled { extra } else { 0 }, helpers)
        };
        let (boost, by_hand) = (boost_on(), priority_by_hand(asked_priority.as_deref()));
        let many_threads = every > ABOVE_NORMAL_PAST;
        let guard = starvation_guard(
            std::env::var(STARVATION_GUARD).ok().as_deref(),
            every,
            efficient.map_or(0, |sets| sets.len()),
            workers_asked(asked.as_deref()),
        );
        let (mut leading, mut slot) = (0, 0);
        let (started, extra) = spawn_split(workers, burst, |i, overflow| {
            let lead = !overflow && leading < LEADING_WORKERS;
            let pace = Pace {
                base: if overflow { BURST_PRIORITY } else { priority },
                overflow,
                adaptive: adapts(boost, by_hand, overflow, lead),
                many_threads,
                guard: guard && guard_reader(overflow, slot, workers),
            };
            let helper = is_helper(slot, workers + burst, helpers);
            let helped = overflow && helpers > 0;
            let name = if overflow {
                format!("dstorage burst {i}")
            } else {
                format!("dstorage {i}")
            };
            let spawned = std::thread::Builder::new()
                .name(name)
                .spawn(move || {
                    if pace.base != 0 {
                        set_priority(pace.base);
                    }
                    if let Some(sets) = efficient {
                        select_for_current_thread(Some(sets));
                    }
                    work(scheduler, pace, helper, helped)
                })
                .is_ok();
            slot += usize::from(spawned);
            if spawned && lead {
                leading += 1;
            }
            spawned
        });
        let limit = decode_limit((started + extra).saturating_sub(helpers));
        let in_order = in_order_for(std::env::var(ORDER).ok().as_deref(), every, started + extra);
        {
            let mut lanes = scheduler.lock();
            lanes.limit = limit;
            lanes.in_order = in_order;
            lanes.primary_workers = started;
            lanes.burst_threshold = if extra > 0 {
                Some((2 * started).max(4))
            } else {
                None
            };
        }
        WORKERS.store(started as u32, Ordering::Relaxed);
        PRIORITY.store(priority, Ordering::Relaxed);
        tracing::info!(
            workers = started,
            tiered,
            burst = extra,
            helpers,
            host_threads = every,
            cores = cores.unwrap_or(0),
            priority = if priority == 0 {
                "normal"
            } else {
                "below normal"
            },
            boost = boost && !by_hand,
            above_normal = boost && !by_hand && many_threads,
            starvation_guard = guard && boost && !by_hand,
            "storage: workers started (COROQ_STORAGE_WORKERS, COROQ_STORAGE_PRIORITY, \
             COROQ_STORAGE_BURST, COROQ_STORAGE_HELPERS, COROQ_STORAGE_BOOST, COROQ_STORAGE_TIERED, \
             COROQ_DSTORAGE_STARVATION_GUARD)"
        );
        tracing::info!(
            on = in_order,
            "storage: real-time queues are served in the order the title filled them, and the one whose status it asks \
             about goes first, three turns out of four at most ({ORDER}: 1 always, 0 never, unset on a processor of \
             {} threads at most, with {ORDERED_READERS} readers at most)",
            ORDERED_THREADS.end()
        );
        coroq_gpu::diag::teleport::set_storage_source(gauge);
        if inflate_cache::reclaim_on() {
            coroq_gpu::memory::commit::low_ram::on_low_ram(reclaim_on_low_ram);
        }
        #[cfg(feature = "diagnostics")]
        coroq_gpu::on_report(stats::report);
    });
    Some(scheduler)
}

fn reclaim_on_low_ram() {
    if !inflate_cache::has_cached_bytes() {
        return;
    }
    inflate_cache::request_release();
    let Some(scheduler) = scheduler() else { return };
    if let Ok(lanes) = scheduler.lanes.try_lock() {
        drop(lanes);
        scheduler.work.notify_one();
    } else {
        scheduler.work.notify_all();
    }
}

impl WorkerPool {
    #[track_caller]
    fn lock(&self) -> lock_waits::Held<'_, Lanes> {
        lock_waits::hold(Lock::Storage, &self.lanes)
    }

    #[track_caller]
    fn lock_as_worker(&self) -> lock_waits::Held<'_, Lanes> {
        lock_waits::hold(Lock::StorageWorkers, &self.lanes)
    }

    fn wake_all(&self) {
        self.work.notify_all();
        self.burst_work.notify_all();
    }

    fn wake_reads(&self, wake: Wake) {
        let Wake::Reads { primary, burst } = wake else {
            return self.wake_all();
        };
        for _ in 0..primary {
            self.work.notify_one();
        }
        for _ in 0..burst {
            self.burst_work.notify_one();
        }
    }

    fn rest<'a>(&'a self, lanes: lock_waits::Held<'a, Lanes>, turn: impl Fn() -> bool) -> lock_waits::Held<'a, Lanes> {
        if turn() {
            return lanes;
        }
        drop(lanes);
        self.burst_work.notify_one();
        while !turn() {
            std::thread::sleep(HELPER_RESTS);
        }
        self.lock_as_worker()
    }
}

pub fn use_cache(dir: std::path::PathBuf) {
    stream_error::enabled();
    stream_error::zero_reads_named();
    store::open(dir);
}

#[cfg(feature = "diagnostics")]
fn count_requests() -> (usize, usize) {
    let Some(scheduler) = scheduler() else {
        return (0, 0);
    };
    let lanes = scheduler.lock();
    lanes
        .lanes
        .values()
        .fold((0, 0), |(w, r), l| (w + l.reads.len(), r + l.running.len()))
}

static WAITED: Mutex<VecDeque<(std::time::Instant, std::time::Duration)>> = Mutex::new(VecDeque::new());
const WAITED_KEPT: usize = 256;

pub(super) fn recent_status_delay() -> Option<std::time::Duration> {
    let waited = WAITED.try_lock().ok()?;
    recent_delay(&waited, std::time::Instant::now())
}

fn recent_delay(
    waited: &VecDeque<(std::time::Instant, std::time::Duration)>,
    now: std::time::Instant,
) -> Option<std::time::Duration> {
    waited
        .iter()
        .filter(|(at, _)| now.duration_since(*at) <= std::time::Duration::from_secs(2))
        .map(|(_, delay)| *delay)
        .max()
}

fn waited(at: std::time::Instant) {
    let now = std::time::Instant::now();
    let mut waited = WAITED.lock().unwrap_or_else(|e| e.into_inner());
    if waited.len() == WAITED_KEPT {
        waited.pop_front();
    }
    waited.push_back((now, now.saturating_duration_since(at)));
}

fn gauge() -> String {
    let Some(scheduler) = scheduler() else {
        return "no workers".to_owned();
    };
    let now = std::time::Instant::now();
    let (waiting, running, pending, oldest) = {
        let lanes = scheduler.lock();
        lanes.lanes.values().fold((0, 0, 0, std::time::Duration::ZERO), |(w, r, p, o), l| {
            let oldest = l.statuses.front().map_or(o, |(_, s)| o.max(now.saturating_duration_since(s.at)));
            (w + l.reads.len(), r + l.running.len(), p + l.statuses.len(), oldest)
        })
    };
    let (written, longest) = WAITED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(at, _)| now.saturating_duration_since(*at) <= std::time::Duration::from_secs(2))
        .fold((0, std::time::Duration::ZERO), |(n, l), (_, w)| (n + 1, l.max(*w)));
    format!(
        "{waiting} reads waiting, {running} running, {pending} status entries pending (the oldest {} ms), {written}          written in the last 2 s (the longest wait {} ms){}",
        oldest.as_millis(),
        longest.as_millis(),
        io_delay().map_or(String::new(), |d| format!(", {} ms added to each read (COROQ_IO_DELAY_MS)", d.as_millis()))
    )
}

pub(crate) fn io_delay() -> Option<std::time::Duration> {
    static DELAY: OnceLock<Option<std::time::Duration>> = OnceLock::new();
    *DELAY.get_or_init(|| {
        let asked = std::env::var("COROQ_IO_DELAY_MS").ok()?;
        match asked.trim().parse::<u64>() {
            Ok(0) => None,
            Ok(ms) => {
                tracing::warn!(
                    "storage: COROQ_IO_DELAY_MS={ms}: each storage request read from a file and each of the title's                      ReadFile calls wait {ms} ms more (a slow disk, for tests)"
                );
                Some(std::time::Duration::from_millis(ms))
            }
            Err(_) => {
                tracing::warn!("storage: COROQ_IO_DELAY_MS={asked} is not a number of milliseconds; no wait is added");
                None
            }
        }
    })
}

fn memory_cap(ram_gib: Option<u64>) -> usize {
    match ram_gib {
        Some(gb) if gb <= 16 => 4,
        Some(gb) if gb <= 24 => 6,
        Some(gb) if gb <= 32 => 12,
        Some(gb) if gb <= 64 => 16,
        Some(_) => 24,
        None => 8,
    }
}

fn dstorage_workers_for(ram_gib: Option<u64>, parallelism: usize) -> usize {
    parallelism.max(1).min(memory_cap(ram_gib))
}

fn streaming_workers(base: usize, parallelism: usize, ecores: usize) -> usize {
    if ecores >= 4 {
        base.min(ecores)
    } else if parallelism <= 12 {
        base.min(2)
    } else {
        base
    }
}

fn burst_workers_for(base: usize, primary: usize, ecores: usize) -> usize {
    if ecores >= 4 {
        0
    } else {
        base.saturating_sub(primary).min(2)
    }
}

const HELPERS: &str = "COROQ_STORAGE_HELPERS";
const HELPERS_MOST: usize = 4;
const HELPER_RESTS: std::time::Duration = std::time::Duration::from_millis(20);

fn helped_crew(asked: Option<&str>, ram_gib: Option<u64>, parallelism: usize, ecores: usize) -> (usize, usize, usize) {
    let helped = asked.is_some_and(|v| v.trim() != "0");
    let [(primary, alone), (_, burst)] = [false, helped].map(|h| crew_for(ram_gib, parallelism, ecores, h));
    (primary, burst, burst - alone)
}

fn asked_for(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn helpers_for(primary: usize, parallelism: usize, ecores: usize) -> usize {
    if ecores >= 4 { 0 } else { (parallelism / 2).saturating_sub(primary).min(HELPERS_MOST) }
}

fn lock_priority(base: i32, helped: bool) -> i32 {
    if helped { base.max(NORMAL_PRIORITY) } else { base }
}

fn is_helper(slot: usize, crew: usize, helpers: usize) -> bool {
    slot + helpers >= crew
}

fn crew_for(ram_gib: Option<u64>, parallelism: usize, ecores: usize, helped: bool) -> (usize, usize) {
    let base = dstorage_workers_for(ram_gib, parallelism);
    let primary = streaming_workers(base, parallelism, ecores);
    let helpers = if helped { helpers_for(primary, parallelism, ecores) } else { 0 };
    (primary, burst_workers_for(base, primary, ecores).max(helpers))
}

fn workers_for(asked: Option<&str>, every: usize, cores: Option<usize>) -> Result<usize, &'static str> {
    let every = every.max(1);
    let fewer = |cores: Option<usize>| {
        let fewer = cores.map_or(every / 2, |c| c.saturating_sub(2));
        fewer.clamp(2, every.max(2))
    };
    match asked.map(str::trim) {
        Some("all") => Ok(every),
        Some("cores") => Ok(fewer(cores)),
        None | Some("" | "auto") if is_small(cores) => Ok(fewer(cores)),
        None | Some("" | "auto") => Ok(every),
        Some(n) => match n.parse::<usize>() {
            Ok(n) if (1..=64).contains(&n) => Ok(n),
            _ => Err("is not all, cores, auto or a number from 1 to 64"),
        },
    }
}

const SMALL_PROCESSOR: usize = 8;

fn is_small(cores: Option<usize>) -> bool {
    cores.is_some_and(|c| c <= SMALL_PROCESSOR)
}

fn priority_for(asked: Option<&str>, cores: Option<usize>, normal_first: bool) -> Result<i32, &'static str> {
    match asked.map(str::trim) {
        Some("normal") => Ok(0),
        Some("below") => Ok(-1),
        None | Some("" | "auto") => Ok(if !normal_first && is_small(cores) { -1 } else { 0 }),
        Some(_) => Err("is not normal, below or auto"),
    }
}

fn normal_first() -> bool {
    on_unless_zero(std::env::var_os("COROQ_STORAGE_PRIORITY_NORMAL").as_deref())
}

const BURST_PRIORITY: i32 = -1;

fn burst_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn workers_asked(asked: Option<&str>) -> bool {
    !matches!(asked.map(str::trim), None | Some("" | "auto"))
}

fn priority_by_hand(asked: Option<&str>) -> bool {
    !matches!(asked.map(str::trim), None | Some("" | "auto"))
}

const ENQUEUE_LOCAL: &str = "COROQ_STORAGE_ENQUEUE_LOCAL";
const BOOST: &str = "COROQ_STORAGE_BOOST";
const STAGING_FLOOR: &str = "COROQ_STORAGE_STAGING_FLOOR";
const HOLD_ENDS: &str = "COROQ_DSTORAGE_HOLD_ENDS";

fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn read_switch(name: &str, what: &str) -> bool {
    let on = switch_on(std::env::var(name).ok().as_deref());
    if on {
        tracing::info!("dstorage: {what} ({name})");
    } else {
        tracing::info!("dstorage: {name}=0: as in the 44");
    }
    on
}

fn enqueue_local() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read_switch(ENQUEUE_LOCAL, "enqueues take their queue's lock alone"))
}

fn boost_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| read_switch(BOOST, "workers raise their priority for pressed reads"))
}

fn staging_floor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        read_switch(
            STAGING_FLOOR,
            "the staging cap is at least 64 MiB from 14 GiB of RAM and 96 MiB from 20 GiB; plain \
             reads above 8 MiB count against it",
        )
    })
}

fn hold_ends() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var(HOLD_ENDS).ok().as_deref());
        tracing::info!(
            on,
            "storage: reads held back are looked at again as soon as one may start, and after {} ms at most, even if the \
             title's frame never ends ({HOLD_ENDS}: on unless 0)",
            LIMITED_MOST_US / 1000
        );
        on
    })
}

const PRESSED_WAITING: usize = 8;
const PRESSED_AGE: std::time::Duration = std::time::Duration::from_millis(4);
const LEADING_WORKERS: usize = 2;
const ABOVE_NORMAL_PAST: usize = 16;
const NORMAL_PRIORITY: i32 = 0;
const ABOVE_NORMAL_PRIORITY: i32 = 1;
const STARVATION_GUARD: &str = "COROQ_DSTORAGE_STARVATION_GUARD";
const GUARDED_THREADS: usize = 12;
const URGENT_AGE: std::time::Duration = std::time::Duration::from_millis(25);
const URGENT_CLASS_AGE: std::time::Duration = std::time::Duration::from_millis(8);

fn is_pressed(overflow: bool, waiting: usize, age: std::time::Duration) -> bool {
    overflow || waiting >= PRESSED_WAITING || age >= PRESSED_AGE
}

fn is_urgent(class: usize, age: std::time::Duration) -> bool {
    age >= URGENT_AGE || (class >= URGENT_CLASS && age >= URGENT_CLASS_AGE)
}

fn starvation_guard(value: Option<&str>, threads: usize, ecores: usize, by_hand: bool) -> bool {
    !by_hand
        && threads <= GUARDED_THREADS
        && ecores == 0
        && !off_by_hand(value)
}

fn guard_reader(overflow: bool, slot: usize, primaries: usize) -> bool {
    slot == if overflow { primaries } else { 0 }
}

fn adapts(switch: bool, by_hand: bool, overflow: bool, leading: bool) -> bool {
    switch && !by_hand && (overflow || leading)
}

#[derive(Clone, Copy)]
struct Pace {
    base: i32,
    overflow: bool,
    adaptive: bool,
    many_threads: bool,
    guard: bool,
}

impl Pace {
    fn for_read(self, pressed: bool, urgent: bool) -> i32 {
        let escape = self.guard && urgent;
        if !(self.adaptive && (pressed || escape)) || (self.overflow && !self.many_threads && !escape) {
            return self.base;
        }
        let raised = if !self.overflow && (self.many_threads || escape) {
            ABOVE_NORMAL_PRIORITY
        } else {
            NORMAL_PRIORITY
        };
        self.base.max(raised)
    }

    fn holds_escape(self, current: i32) -> bool {
        self.guard && !self.many_threads && current > self.base.max(NORMAL_PRIORITY)
    }

    fn before_landing(
        self,
        current: i32,
        keep: bool,
        staged: bool,
        mut set: impl FnMut(i32) -> bool,
        give_back: impl FnOnce(),
    ) -> i32 {
        let lowered = self.holds_escape(current) && (staged || !keep) && set(self.base);
        if staged {
            give_back();
        }
        if lowered && !(keep && set(current)) { self.base } else { current }
    }
}

fn gives_its_place(priority: i32, helped: bool) -> bool {
    helped && priority < NORMAL_PRIORITY
}

fn set_back(priority: i32, helped: bool) -> bool {
    let done = set_priority(priority);
    if done && gives_its_place(priority, helped) {
        unsafe { windows_sys::Win32::System::Threading::SwitchToThread() };
    }
    done
}

fn set_priority(priority: i32) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    let done = unsafe { SetThreadPriority(GetCurrentThread(), priority) } != 0;
    if !done {
        let error = std::io::Error::last_os_error();
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                priority,
                %error,
                "dstorage: the system refused a storage worker's priority (said once)"
            );
        });
    }
    done
}

fn spawn_split(primary: usize, burst: usize, mut spawn: impl FnMut(usize, bool) -> bool) -> (usize, usize) {
    let (mut primaries, mut overflow) = (0, 0);
    for i in 0..primary + burst {
        let is_overflow = primaries + overflow >= primary;
        if spawn(i, is_overflow) {
            if is_overflow {
                overflow += 1;
            } else {
                primaries += 1;
            }
        }
    }
    (primaries, overflow)
}

fn bcpack_fast() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_unless_zero(std::env::var_os("COROQ_BCPACK_FAST").as_deref()))
}

static WORKERS: AtomicU32 = AtomicU32::new(0);
static PRIORITY: AtomicI32 = AtomicI32::new(0);

static RUN: [std::sync::atomic::AtomicU64; 10] = [const { std::sync::atomic::AtomicU64::new(0) }; 10];

static RUN_LINE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn run_line() {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    let last = RUN_LINE_MS.load(Ordering::Relaxed);
    if now < last + 30_000 || RUN_LINE_MS.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    let [runs, bytes, us, longest, waiting, held, held_us, queued_us, read, left] =
        RUN.each_ref().map(|c: &AtomicU64| c.swap(0, Ordering::Relaxed));
    tracing::info!(
        "storage over the last {} s: workers={} priority={} requests={runs} written_mb={:.1} run_ms_average={:.2} \
         run_ms_longest={:.1} waiting_most={waiting} queued_ms_longest={:.1} held_while_simulating={held} \
         held_ms_longest={:.1} read_mb={:.1} held_left={left}",
        (now - last) / 1000,
        WORKERS.load(Ordering::Relaxed),
        if PRIORITY.load(Ordering::Relaxed) == 0 { "normal" } else { "below" },
        bytes as f64 / 1e6,
        if runs == 0 { 0.0 } else { us as f64 / 1e3 / runs as f64 },
        longest as f64 / 1e3,
        queued_us as f64 / 1e3,
        held_us as f64 / 1e3,
        read as f64 / 1e6,
    );
    ahead::line();
}

fn read_left() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    RUN[9].fetch_add(1, Ordering::Relaxed);
    if !TOLD.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "storage: reads held back could start with no worker left to take them; one is called (counted as \
             held_left; {HOLD_ENDS}=0: they wait for the end of the title's frame)"
        );
    }
}

fn panic_guard_on(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

fn panic_guard() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = panic_guard_on(std::env::var("COROQ_DSTORAGE_PANIC_GUARD").ok().as_deref());
        tracing::info!(
            on,
            "storage: a read whose worker panics fails with E_FAIL and the worker goes on \
             (COROQ_DSTORAGE_PANIC_GUARD=0: the run stops, as before)"
        );
        on
    })
}

fn panicked(payload: &(dyn std::any::Any + Send)) {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("no message");
        tracing::error!(count = n, message, "storage: a read panicked; it fails with E_FAIL and its worker goes on");
    }
}

const SIM_CAP: &str = "COROQ_DSTORAGE_SIM_CAP";
const SIM_BUDGET: &str = "COROQ_DSTORAGE_SIM_BUDGET";
const SIM_WIDTH_LEAST: usize = 2;
const SIM_WIDTH_MOST: usize = 8;
const RAMP_CORES_MOST: usize = 6;
const RAMP_FROM_MOST: usize = 4;
const LIMITED_MOST_US: u64 = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecodeLimit {
    Off,
    PerQueue(usize),
    Across(usize),
    Ramp(usize),
}

#[derive(Clone, Copy)]
struct Limited {
    frame: u64,
    at: u64,
    told: bool,
}

impl Limited {
    fn is_overdue(self, now: u64) -> bool {
        now.saturating_sub(self.at) >= LIMITED_MOST_US
    }
}

impl DecodeLimit {
    fn of(asked: Option<&str>, budget: Option<usize>, cores: usize, apart: bool, workers: usize) -> DecodeLimit {
        if let Some(budget) = budget {
            return DecodeLimit::Across(budget);
        }
        if off_by_hand(asked) {
            return DecodeLimit::Off;
        }
        if apart {
            return DecodeLimit::PerQueue(SIM_WIDTH_MOST);
        }
        if cores <= RAMP_CORES_MOST {
            return DecodeLimit::Ramp((workers / 2).clamp(SIM_WIDTH_LEAST, RAMP_FROM_MOST));
        }
        DecodeLimit::PerQueue(cores.div_ceil(2).clamp(SIM_WIDTH_LEAST, SIM_WIDTH_MOST))
    }

    fn across(self) -> bool {
        matches!(self, DecodeLimit::Across(_) | DecodeLimit::Ramp(_))
    }

    fn holds(self, lane: &mut Lane, inflating: usize, frame: u64, now: impl Fn() -> u64) -> bool {
        let (running, width) = match self {
            DecodeLimit::Off => return false,
            DecodeLimit::PerQueue(width) => (lane.running.len(), width),
            DecodeLimit::Across(width) | DecodeLimit::Ramp(width) => (inflating, width),
        };
        let Some(over) = running.checked_sub(width) else {
            return false;
        };
        if matches!(self, DecodeLimit::Across(_)) {
            return true;
        }
        let more = if matches!(self, DecodeLimit::Ramp(_)) { over as u64 } else { 0 };
        let first = *lane.limited.get_or_insert_with(|| Limited { frame, at: now(), told: false });
        frame.wrapping_sub(first.frame) <= more && !first.is_overdue(now())
    }
}

fn sim_budget_of(value: Option<&str>) -> Option<usize> {
    value?.trim().parse::<usize>().ok().filter(|n| (1..=SIM_WIDTH_MOST).contains(n))
}

fn decode_limit(workers: usize) -> DecodeLimit {
    let apart = coroq_gpu::platform::processors::efficient_for(coroq_gpu::platform::processors::Worker::Storage).is_some();
    let cores = crate::modules::system::placement::process_cores()
        .filter(|&cores| cores > 0)
        .unwrap_or_else(|| coroq_gpu::platform::processors::usable().div_ceil(2));
    let limit = DecodeLimit::of(
        std::env::var(SIM_CAP).ok().as_deref(),
        sim_budget_of(std::env::var(SIM_BUDGET).ok().as_deref()),
        cores,
        apart,
        workers,
    );
    let rule = match limit {
        DecodeLimit::Off => "compressed reads are not held back".to_owned(),
        DecodeLimit::PerQueue(width) => {
            format!("at most {width} compressed reads run at once in each queue, for the burst's first simulated frame")
        }
        DecodeLimit::Across(width) => format!("at most {width} compressed reads run at once across the queues"),
        DecodeLimit::Ramp(from) => format!(
            "at most {from} compressed reads run at once across the queues, one more for each frame a burst has waited"
        ),
    };
    tracing::info!(
        cores,
        apart,
        workers,
        "storage: while the title simulates a frame, {rule}; a queue the title waits on goes past the limit, and a burst \
         is held back {} ms at most ({SIM_CAP}: on unless 0; {SIM_BUDGET}=N: N across the queues)",
        LIMITED_MOST_US / 1000
    );
    limit
}

fn simulated_frame(lanes: &Lanes) -> Option<u64> {
    if lanes.limit == DecodeLimit::Off {
        return None;
    }
    #[cfg(test)]
    if let Some(frame) = lanes.frame {
        return frame;
    }
    coroq_gpu::presentation::reflex::simulation_tick()
}

static HOLDING: AtomicBool = AtomicBool::new(false);

pub fn simulation_began() {
    record::tick(true);
}

pub fn simulation_ended() {
    record::tick(false);
    if HOLDING.load(Ordering::Relaxed)
        && HOLDING.swap(false, Ordering::Relaxed)
        && let Some(scheduler) = scheduler()
    {
        scheduler.work.notify_one();
    }
}

fn work(scheduler: &'static WorkerPool, pace: Pace, helper: bool, helped: bool) {
    static TURNS: Turns = Turns::of(HELPERS);
    let guarded = panic_guard();
    if guarded {
        coroq_loader::report::catch_panics_here();
    }
    let burst = pace.overflow;
    let keep = protected_landing();
    let work = if burst { &scheduler.burst_work } else { &scheduler.work };
    let at_the_lock = || lock_priority(pace.base, helped && TURNS.on());
    let (mut current, mut refused) = (pace.base, false);
    let mut lanes = scheduler.lock_as_worker();
    loop {
        if helper {
            lanes = scheduler.rest(lanes, || TURNS.on());
        }
        if !burst && inflate_cache::take_release_request() {
            drop(lanes);
            inflate_cache::release_under_pressure();
            lanes = scheduler.lock_as_worker();
            continue;
        }
        let frame = simulated_frame(&lanes);
        if lanes.resume(frame, poll_clock_us) {
            scheduler.wake_all();
        }
        let Some(job) = lanes.start_as(burst, frame) else {
            let rests = at_the_lock();
            if current != rests && !refused {
                drop(lanes);
                if set_priority(rests) {
                    current = rests;
                } else {
                    refused = true;
                }
                lanes = scheduler.lock_as_worker();
                continue;
            }
            if !burst && inflate_cache::release_requested() {
                continue;
            }
            if burst && lanes.leaves_a_read(frame, poll_clock_us) {
                read_left();
                scheduler.work.notify_one();
            }
            lanes = match lanes.looks_again_in(burst, poll_clock_us) {
                Some(at_most) => lanes.wait_at_most(work, at_most),
                None => lanes.wait(work),
            };
            continue;
        };
        refused = false;
        if !burst && lanes.burst_wake() {
            scheduler.burst_work.notify_all();
        }
        if lanes.leaves_a_read(frame, poll_clock_us) {
            scheduler.work.notify_one();
        }
        drop(lanes);
        record::started(job.lane, job.seq, burst, frame);
        let wanted = pace.for_read(job.pressed, job.urgent);
        if wanted != current && set_back(wanted, helped) {
            current = wanted;
        }
        let mut staging = job.staging;
        let read = job.read;
        let run = || {
            read.run(job.queued, job.urgent_class, || {
                let lands = if pace.holds_escape(current) { pace.base } else { current };
                let priority = at_the_lock();
                current = pace.before_landing(current, keep, staging != 0, set_priority, || {
                    let raised = lands < priority && set_priority(priority);
                    let mut lanes = scheduler.lock_as_worker();
                    lanes.staged -= std::mem::take(&mut staging);
                    if std::mem::take(&mut lanes.starved) {
                        scheduler.wake_all();
                    }
                    drop(lanes);
                    if raised {
                        set_back(lands, helped);
                    }
                });
            })
        };
        let result = if guarded {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|payload| {
                panicked(payload.as_ref());
                Err(E_FAIL)
            })
        } else {
            run()
        };
        let priority = at_the_lock();
        if (current < priority || pace.holds_escape(current)) && set_priority(priority) {
            current = priority;
        }
        record::ended(job.lane, job.seq, result.is_err());
        lanes = scheduler.lock_as_worker();
        lanes.finish_as(job.burst, job.lane, job.seq, staging, job.compressed, result);
        if std::mem::take(&mut lanes.starved) {
            scheduler.wake_all();
        }
        scheduler.finished.notify_all();
    }
}

impl Lanes {
    fn new(realtime: bool) -> Lanes {
        Lanes {
            allow_bypass: false,
            barrier_first: false,
            in_order: false,
            barrier_turns: 0,
            lanes: HashMap::new(),
            next_id: 0,
            next_seq: 0,
            staged: 0,
            staging: STAGING,
            large_plain: false,
            starved: false,
            clock: [0; 4],
            now: 0,
            lane_now: [0; 4],
            realtime,
            busy_primaries: 0,
            primary_workers: 0,
            burst_threshold: None,
            limit: DecodeLimit::Off,
            inflating: 0,
            deferred: None,
            hold_ends: true,
            #[cfg(test)]
            frame: None,
        }
    }

    fn weight(&self, class: usize) -> u64 {
        if self.realtime { BYTE_WEIGHT_REALTIME[class] } else { BYTE_WEIGHT[class] }
    }

    #[cfg(test)]
    fn start(&mut self) -> Option<Job> {
        self.start_as(false, None)
    }

    fn resume(&mut self, frame: Option<u64>, now: impl Fn() -> u64) -> bool {
        if self.deferred.is_none() || (self.deferred == frame && !self.has_overdue_burst(now)) {
            return false;
        }
        self.deferred = None;
        true
    }

    fn has_overdue_burst(&mut self, now: impl Fn() -> u64) -> bool {
        let (now, once) = (now(), self.hold_ends);
        let mut any = false;
        for first in self.lanes.values_mut().filter(|l| l.held_since.is_some()).filter_map(|l| l.limited.as_mut()) {
            if first.is_overdue(now) && !first.told {
                first.told = once;
                any = true;
            }
        }
        any
    }

    fn leaves_a_read(&mut self, frame: Option<u64>, now: impl Fn() -> u64) -> bool {
        let all_busy = self.busy_primaries >= self.primary_workers;
        if !self.hold_ends || self.deferred.is_none() || self.starved || all_busy {
            return false;
        }
        let held = self.held_lanes(frame, now);
        self.lanes.iter().any(|(id, l)| !l.reads.is_empty() && !held.contains(id))
    }

    fn looks_again_in(&self, burst: bool, now: impl FnOnce() -> u64) -> Option<std::time::Duration> {
        if burst || !self.hold_ends || self.deferred.is_none() {
            return None;
        }
        let mut held = self.lanes.values().filter(|l| l.held_since.is_some()).peekable();
        held.peek()?;
        let now = now();
        let left = |first: Limited| (first.at + LIMITED_MOST_US).saturating_sub(now);
        let next = held.filter_map(|l| l.limited).filter(|first| !first.is_overdue(now)).map(left).min();
        Some(std::time::Duration::from_micros(next.unwrap_or(LIMITED_MOST_US)))
    }

    fn held_lanes(&mut self, frame: Option<u64>, now: impl Fn() -> u64) -> Vec<u64> {
        let limit = self.limit;
        let Some(frame) = frame.filter(|_| limit != DecodeLimit::Off) else {
            return Vec::new();
        };
        let inflating = self.inflating;
        let waited_on = limit.across() && self.lanes.values().any(|l| l.waiting);
        let mut held = Vec::new();
        for (&id, lane) in &mut self.lanes {
            if waited_on
                || lane.is_awaited()
                || lane.reads.front().is_none_or(|(_, read, ..)| !is_compressed(&read.request))
            {
                continue;
            }
            if !limit.holds(lane, inflating, frame, &now) {
                continue;
            }
            if lane.held_since.is_none() {
                lane.held_since = Some(now());
                RUN[5].fetch_add(1, Ordering::Relaxed);
            }
            held.push(id);
        }
        if !held.is_empty() {
            self.deferred = Some(frame);
            HOLDING.store(true, Ordering::Relaxed);
        }
        held
    }

    fn wakes_for(&self, added: usize) -> Wake {
        if added > 4 {
            return Wake::All;
        }
        let idle = self.primary_workers.saturating_sub(self.busy_primaries);
        let burst = if added > idle && self.burst_wanted() { added - idle } else { 0 };
        Wake::Reads { primary: added - burst, burst }
    }

    fn burst_wanted(&self) -> bool {
        let Some(threshold) = self.burst_threshold else {
            return false;
        };
        let waiting: usize = self.lanes.values().map(|l| l.reads.len()).sum();
        waiting >= threshold
            || (self.busy_primaries >= self.primary_workers
                && self.lanes.values().any(|l| l.class >= URGENT_CLASS && !l.reads.is_empty()))
    }

    fn burst_wake(&self) -> bool {
        self.burst_threshold.is_some()
            && self.busy_primaries == self.primary_workers
            && self.burst_wanted()
            && (self.deferred.is_none() || self.lanes.values().any(Lane::is_never_held))
    }

    fn polled_barrier(
        &self,
        any_but: Option<u64>,
        held: &[u64],
        fits: impl Fn(&QueuedRead) -> bool,
        now: impl FnOnce() -> u64,
    ) -> Option<u64> {
        let (polled, _, id) = self
            .lanes
            .iter()
            .filter(|(id, l)| l.class == REALTIME_CLASS && !held.contains(id))
            .filter_map(|(&id, l)| {
                let (seq, read, ..) = l.reads.front()?;
                let (barrier, status) = l.statuses.front()?;
                let near = || l.reads.get(BARRIER_TAIL).is_none_or(|r| r.0 > *barrier);
                let wanted = any_but.map_or_else(near, |winner| id != winner);
                (seq < barrier && wanted && fits(read)).then_some((status.first_poll()?, *seq, id))
            })
            .min()?;
        (any_but.is_some() || now().saturating_sub(polled) >= BARRIER_AGE_US).then_some(id)
    }

    fn start_as(&mut self, burst: bool, frame: Option<u64>) -> Option<Job> {
        self.start_at(burst, frame, poll_clock_us)
    }

    fn start_at(&mut self, burst: bool, frame: Option<u64>, now: impl Fn() -> u64) -> Option<Job> {
        if burst && !self.burst_wanted() {
            return None;
        }
        let held = self.held_lanes(frame, &now);
        let across = self.limit.across();
        let clock = self.clock;
        let staged = self.staged;
        let staging = self.staging;
        static TURNS: Turns = Turns::of(ORDER);
        let in_order = self.in_order && TURNS.on();
        let key = |l: &Lane, seq: u64| {
            let served = if in_order && l.class == REALTIME_CLASS { 0 } else { l.clock };
            (clock[l.class], std::cmp::Reverse(l.class), served, seq)
        };
        let charge = |read: &QueuedRead| staging_charge(&read.request, self.large_plain);
        let fits = |bytes: u64| staged == 0 || staged.saturating_add(bytes) <= staging;

        let mut waiting = 0;
        let ((_, can_bypass, _), winner, bytes) = self
            .lanes
            .iter()
            .filter_map(|(&id, l)| {
                let (seq, req, ..) = l.reads.front()?;
                waiting += l.reads.len();
                if held.contains(&id) {
                    return None;
                }
                let order = (across && !l.waiting, l.bypasses < MAX_HOL_BYPASS, key(l, *seq));
                Some((order, id, charge(req)))
            })
            .min_by_key(|&(k, ..)| k)?;

        RUN[4].fetch_max(waiting as u64, Ordering::Relaxed);
        let mut id = if fits(bytes) {
            winner
        } else {
            let next = if self.allow_bypass && can_bypass {
                self.lanes
                    .iter()
                    .filter(|&(id, _)| !held.contains(id))
                    .filter_map(|(&id, l)| {
                        let (seq, req, ..) = l.reads.front()?;
                        fits(charge(req)).then_some(((across && !l.waiting, key(l, *seq)), id))
                    })
                    .min_by_key(|&(k, _)| k)
            } else {
                None
            };
            let Some((admitted, id)) = next else {
                if !can_bypass {
                    stats::capped_probe();
                }
                self.starved = true;
                stats::refused();
                return None;
            };

            for lane in self.lanes.values_mut() {
                if let Some((seq, ..)) = lane.reads.front()
                    && key(lane, *seq) < admitted.1
                {
                    lane.bypasses += 1;
                    stats::bypassed(lane.bypasses);
                }
            }
            id
        };
        let mut arrivals = None;
        if self.barrier_first
            && id == winner
            && let Some(lane) = self.lanes.get(&winner).filter(|l| l.class == REALTIME_CLASS)
        {
            let open = can_bypass && !(across && lane.waiting) && self.barrier_turns < MAX_BARRIER_TURNS;
            let any_but = in_order.then_some(winner);
            let polled = if open { self.polled_barrier(any_but, &held, |read| fits(charge(read)), &now) } else { None };
            if let Some(polled) = polled.filter(|&polled| polled != winner) {
                arrivals = Some(lane.clock);
                id = polled;
                self.barrier_turns += 1;
            } else {
                self.barrier_turns = 0;
            }
        }
        let class = self.lanes.get(&id)?.class;
        let weight = self.weight(class);
        let lane = self.lanes.get_mut(&id)?;
        let (seq, read, queued, at) = lane.reads.pop_front()?;
        lane.destinations.pop_front();
        if let Some(since) = lane.held_since.take() {
            RUN[6].fetch_max(now().saturating_sub(since), Ordering::Relaxed);
        }
        if lane.reads.is_empty() {
            lane.limited = None;
        }
        if lane.bypasses >= MAX_HOL_BYPASS {
            stats::capped_start();
        }
        lane.bypasses = 0;
        let staging = staging_charge(&read.request, self.large_plain);
        let age = right_now().saturating_duration_since(at);
        RUN[7].fetch_max(age.as_micros() as u64, Ordering::Relaxed);
        let pressed = is_pressed(burst, waiting, age);
        let urgent = is_urgent(class, age);
        let request = &read.request;
        lane.running.insert(seq, request.written_range());
        self.staged += staging;
        let size = u64::from(request.destination_size.max(request.source_size)).max(1);
        self.now = self.clock[class];
        self.clock[class] += size * weight;
        self.lane_now[class] = arrivals.unwrap_or(lane.clock);
        lane.clock += size;
        if !burst {
            self.busy_primaries += 1;
        }
        let compressed = is_compressed(request);
        self.inflating += usize::from(compressed);
        Some(Job {
            lane: id,
            seq,
            read,
            staging,
            queued,
            burst,
            pressed,
            urgent,
            urgent_class: class >= URGENT_CLASS,
            compressed,
        })
    }

    #[cfg(test)]
    fn finish(&mut self, id: u64, seq: u64, staging: u64, result: Result<(), HRESULT>) {
        self.finish_as(false, id, seq, staging, false, result);
    }

    fn finish_as(
        &mut self,
        burst: bool,
        id: u64,
        seq: u64,
        staging: u64,
        compressed: bool,
        result: Result<(), HRESULT>,
    ) {
        if !burst {
            self.busy_primaries = self.busy_primaries.saturating_sub(1);
        }
        self.staged -= staging;
        self.inflating = self.inflating.saturating_sub(usize::from(compressed));
        if let Some(lane) = self.lanes.get_mut(&id) {
            lane.running.remove(&seq);
            if let Err(hr) = result {
                lane.failures.insert(seq, hr);
            }
            lane.flush();
            lane.waiting = false;
        }
    }

    fn wait_on(&mut self, id: u64) -> bool {
        let Some(lane) = self.lanes.get_mut(&id) else { return false };
        lane.waiting = true;
        self.limit.across()
    }

    fn lower_running(&self, class: usize) -> bool {
        self.lanes.values().any(|lane| lane.class < class && !lane.running.is_empty())
    }

    fn submit(&mut self, id: u64) -> usize {
        let Some(class) = self.lanes.get(&id).map(|l| l.class) else {
            return 0;
        };
        if !self
            .lanes
            .values()
            .any(|l| l.class == class && !l.reads.is_empty())
        {
            self.clock[class] = self.clock[class].max(self.now);
        }
        let lower_running = coroq_gpu::textures::mips::stream_diagnostics_enabled() && self.lower_running(class);
        let Some(lane) = self.lanes.get_mut(&id) else {
            return 0;
        };
        if lane.reads.is_empty() {
            lane.clock = lane.clock.max(self.lane_now[class]);
        }
        let now = SubmitTime::now();
        let at = right_now();
        let commands = {
            let mut held = lane.held.lock().unwrap_or_else(|e| e.into_inner());
            held.room = lane.room().saturating_sub(held.commands.len());
            held.destinations.clear();
            std::mem::take(&mut held.commands)
        };
        tracing::trace!(commands = commands.len(), "dstorage: submit");
        let prior = lane.reads.len();
        record::submit(id, commands.len(), prior);
        let mut early = prior;
        for command in commands {
            let seq = self.next_seq;
            self.next_seq += 1;
            match command {
                Command::Read(mut read) => {
                    read.submitted(at, lower_running);
                    record::read(id, seq, &read);
                    let long = read.request.options == OPT_ZLIB && read.request.destination_size >= 4 << 20;
                    let tail = lane.reads.len();
                    lane.reads.push_back((seq, read, now, at));
                    if long {
                        lane.reads.swap(early, tail);
                        early += 1;
                    }
                }
                Command::Status(mut status) => {
                    early = lane.reads.len();
                    record::status(id, seq, &status);
                    status.submitted = now;
                    status.at = at;
                    lane.statuses.push_back((seq, status));
                }
            }
        }
        for (_, read, ..) in lane.reads.range(prior..) {
            lane.destinations.push(read.request.written_range());
        }
        let added = lane.reads.len() - prior;
        lane.flush();
        stats::depth(self.lanes.values().map(|l| l.reads.len()).sum());
        added
    }

    fn to_ask_ahead(&mut self, id: u64, added: usize) -> Option<ahead::Batch> {
        let lane = self.lanes.get_mut(&id)?;
        let from = lane.reads.len() - added;
        ahead::Batch::of(lane.reads.range_mut(from..).map(|(_, read, ..)| read))
    }
}

impl Lane {
    fn new(priority: i8, capacity: u16, realtime: bool) -> Lane {
        Lane {
            bypasses: 0,
            destinations: Destinations::default(),
            class: class_of(priority, realtime),
            capacity: usize::from(capacity),
            clock: 0,
            held: Arc::new(Mutex::new(Held {
                destinations: Destinations::default(),
                commands: Vec::new(),
                room: usize::from(capacity.max(2)) - 1,
                closed: false,
            })),
            reads: VecDeque::new(),
            statuses: VecDeque::new(),
            running: BTreeMap::new(),
            failures: BTreeMap::new(),
            limited: None,
            held_since: None,
            waiting: false,
        }
    }

    fn is_awaited(&self) -> bool {
        self.waiting
            || (self.class == REALTIME_CLASS && self.statuses.front().is_some_and(|(_, s)| s.first_poll().is_some()))
    }

    fn is_never_held(&self) -> bool {
        self.reads.front().is_some_and(|(_, read, ..)| self.is_awaited() || !is_compressed(&read.request))
    }

    fn room(&self) -> usize {
        let used = self.reads.len() + self.statuses.len() + self.running.len();
        (self.capacity.max(2) - 1).saturating_sub(used)
    }

    #[cfg(test)]
    fn hold(&self, command: Command) {
        self.held.lock().unwrap().push(command);
    }

    fn holds_write(&self, at: usize, end: usize, meets: impl Fn(Option<(usize, usize)>) -> bool) -> bool {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.destinations.any(held.commands.len(), at, end, |range| {
            held.commands[range]
                .iter()
                .any(|c| matches!(c, Command::Read(r) if meets(r.request.written_range())))
        })
    }

    fn flush(&mut self) {
        while let Some(&(seq, _)) = self.statuses.front() {
            let waiting = self.reads.front().map(|r| r.0);
            if waiting.into_iter().chain(self.running.first_key_value().map(|r| *r.0)).any(|s| s < seq) {
                return;
            }
            let Some((_, status)) = self.statuses.pop_front() else {
                return;
            };
            let later = self.failures.split_off(&seq);
            let first = std::mem::replace(&mut self.failures, later)
                .into_values()
                .next();
            record::written(seq, &status);
            status
                .entry()
                .store(first.unwrap_or(S_OK), Ordering::Release);
            stats::record_status_delay(status.submitted);
            waited(status.at);
        }
    }
}

fn is_compressed(request: &Request) -> bool {
    request.options & (OPT_ZLIB | OPT_BCPACK) != 0
}

fn staging_charge(request: &Request, large_plain: bool) -> u64 {
    let size = u64::from(request.source_size);
    let buffered = is_compressed(request);
    let counted = buffered || (large_plain && size > PLAIN_UNCOUNTED);
    let source = if request.options & OPT_MEMORY_SOURCE == 0 && counted { size } else { 0 };
    if request.options & OPT_ZLIB != 0
        && request.options & OPT_BCPACK != 0
        && request.intermediate_size as usize > scratch::RETAIN_CAP
    {
        source + u64::from(request.intermediate_size)
    } else {
        source
    }
}

fn remove_lane(id: u64) {
    if let Some(scheduler) = scheduler() {
        scheduler.close_lane(id);
    }
}

fn land_unrun(dropped: Vec<Destination>) {
    for into in dropped {
        coroq_gpu::textures::mips::landed(into, Err(E_FAIL), None);
    }
}

fn unrun(command: Command) -> Option<Destination> {
    match command {
        Command::Read(read) => read.unrun(),
        Command::Status(_) => None,
    }
}

impl WorkerPool {
    fn close_lane(&self, id: u64) {
        let mut lanes = self.lock();
        let Some(lane) = lanes.lanes.get_mut(&id) else {
            return;
        };
        let commands = {
            let mut held = lane.held.lock().unwrap_or_else(|e| e.into_inner());
            held.closed = true;
            held.destinations.clear();
            std::mem::take(&mut held.commands)
        };
        let mut dropped: Vec<Destination> = commands.into_iter().filter_map(unrun).collect();
        dropped.extend(lane.reads.drain(..).filter_map(|(_, read, ..)| read.unrun()));
        lane.destinations.clear();
        lane.statuses.clear();
        let since = record::stands();
        while lanes.lanes.get(&id).is_some_and(|l| !l.running.is_empty()) {
            if lanes.wait_on(id) {
                self.wake_all();
            }
            lanes = lanes.wait(&self.finished);
        }
        record::stood(id, since, true);
        lanes.lanes.remove(&id);
        self.finished.notify_all();
        drop(lanes);
        land_unrun(dropped);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    options: u64,
    destination: *mut c_void,
    _page_offset: u64,
    destination_size: u32,
    source: *const c_void,
    offset: u64,
    source_size: u32,
    intermediate_size: u32,
    tag: u64,
    name: *const c_char,
}

impl Request {
    fn written_range(&self) -> Option<(usize, usize)> {
        (self.options & OPT_PAGE_LIST == 0).then_some((self.destination as usize, self.destination_size as usize))
    }
}

pub fn destination_in_flight(at: usize, len: usize) -> bool {
    let Some(scheduler) = scheduler() else {
        return false;
    };
    writes_into(&scheduler.lock(), at, len)
}

fn writes_into(lanes: &Lanes, at: usize, len: usize) -> bool {
    let end = at.saturating_add(len.max(1));
    let meets = |d: Option<(usize, usize)>| d.is_some_and(|(a, n)| a < end && at < a.saturating_add(n.max(1)));
    lanes.lanes.values().any(|l| {
        l.holds_write(at, end, meets)
            || l.destinations.any(l.reads.len(), at, end, |range| {
                l.reads.range(range).any(|w| meets(w.1.request.written_range()))
            })
            || l.running.values().any(|&d| meets(d))
    })
}

const OPT_ZLIB: u64 = 1;
const OPT_BCPACK: u64 = 0xf << 1;
const OPT_PAGE_LIST: u64 = 1 << 21;
const OPT_MEMORY_SOURCE: u64 = 1 << 22;

enum Command {
    Read(QueuedRead),
    Status(Status),
}

struct Status {
    array: Array,
    index: u32,
    submitted: SubmitTime,
    at: std::time::Instant,
}

impl Drop for Status {
    fn drop(&mut self) {
        release(self.array);
    }
}

impl Status {
    fn state(&self) -> &StatusArray {
        &unsafe { &*self.array }.state
    }

    fn entry(&self) -> &AtomicI32 {
        &self.state().entries[self.index as usize]
    }

    fn first_poll(&self) -> Option<u64> {
        self.state().first_poll(self.index as usize)
    }
}

extern "system" fn enqueue_request(this: QueuePtr, request: *const Request) {
    let Some(&request) = (unsafe { request.as_ref() }) else {
        return;
    };
    queue(this, Command::Read(QueuedRead::new(request)));
}

extern "system" fn enqueue_status(this: QueuePtr, array: Array, index: u32) {
    let Some(statuses) = (unsafe { array.as_ref() }).map(|a| &a.state) else {
        return;
    };
    if !statuses.begin(index as usize) {
        tracing::warn!(index, "dstorage: status entry out of range");
        return;
    }
    record::begun(array as u64, index);
    add_object_ref(array);
    queue(
        this,
        Command::Status(Status {
            array,
            index,
            submitted: SubmitTime::now(),
            at: std::time::Instant::now(),
        }),
    );
}

fn queue(this: QueuePtr, command: Command) {
    let state = &unsafe { &*this }.state;
    let Some(scheduler) = scheduler() else {
        land_unrun(unrun(command).into_iter().collect());
        return;
    };
    if let Some(command) = scheduler.enqueue(state.id, &state.held, command, enqueue_local()) {
        land_unrun(unrun(command).into_iter().collect());
    }
}

impl WorkerPool {
    fn enqueue(&self, id: u64, held: &Mutex<Held>, command: Command, local: bool) -> Option<Command> {
        if local {
            let mut kept = held.lock().unwrap_or_else(|e| e.into_inner());
            if !kept.closed && kept.commands.len() < kept.room {
                kept.push(command);
                return None;
            }
        }
        let mut lanes = self.lock();
        while let Some(lane) = lanes.lanes.get(&id) {
            let mut kept = held.lock().unwrap_or_else(|e| e.into_inner());
            if kept.closed {
                break;
            }
            kept.room = lane.room();
            if kept.commands.len() < kept.room {
                kept.push(command);
                return None;
            }
            let submit = !kept.commands.is_empty();
            drop(kept);
            if submit {
                let added = lanes.submit(id);
                self.wake_reads(lanes.wakes_for(added));
                continue;
            }
            let since = record::stands();
            if lanes.wait_on(id) {
                self.wake_all();
            }
            lanes = lanes.wait(&self.finished);
            record::stood(id, since, false);
        }
        drop(lanes);
        Some(command)
    }
}

extern "system" fn submit(this: QueuePtr) {
    let _zone = coroq_telemetry::zone!("dstorage: the title submits");
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        return;
    };
    let asks = ahead::on();
    let mut lanes = scheduler.lock();
    let added = lanes.submit(id);
    let wake = lanes.wakes_for(added);
    let watched = watch::kind(&lanes, id);
    let ahead = if asks { lanes.to_ask_ahead(id, added) } else { None };
    drop(lanes);
    scheduler.wake_reads(wake);
    ahead::ask(ahead);
    watch::submitted(watched, added);
}

extern "system" fn close(this: QueuePtr) {
    remove_lane(unsafe { &*this }.state.id);
}

fn fail(request: &Request, hr: HRESULT, why: impl std::fmt::Display) -> HRESULT {
    tracing::warn!(
        options = format_args!("{:#x}", request.options),
        offset = request.offset,
        source_size = request.source_size,
        destination_size = request.destination_size,
        intermediate_size = request.intermediate_size,
        tag = request.tag,
        name = text(request.name),
        hr = format_args!("{:#010x}", hr as u32),
        "dstorage: request failed: {why}"
    );
    hr
}

fn execute(request: &Request, into: Option<&Destination>) -> Result<Served, HRESULT> {
    let _zone = coroq_telemetry::zone!("dstorage: request", "{} B", request.destination_size);
    let options = request.options;
    let fail = |hr: HRESULT, why: &str| fail(request, hr, why);
    if options & OPT_PAGE_LIST != 0 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                options = format_args!("{options:#x}"),
                destination_size = request.destination_size,
                name = text(request.name),
                "dstorage: requests that name their destination by physical pages are not supported: they fail \
                 with their destinations unwritten"
            );
        });
        return Err(E_NOTIMPL);
    }
    if options & !(OPT_ZLIB | OPT_BCPACK | OPT_MEMORY_SOURCE) != 0 {
        return Err(fail(E_NOTIMPL, "unsupported options"));
    }
    if request.source.is_null() || request.destination.is_null() {
        return Err(fail(E_INVALIDARG, "no source or destination"));
    }
    let bc = ((options & OPT_BCPACK) >> 1) as u8;
    let size = request.destination_size as usize;
    if options & (OPT_ZLIB | OPT_BCPACK) == 0 {
        if request.source_size > request.destination_size {
            return Err(fail(E_INVALIDARG, "source larger than destination"));
        }
        let size = request.source_size as usize;
        let bounce = options & OPT_MEMORY_SOURCE == 0;
        if bounce && matches!(into, Some(Destination::Buffer(_))) && direct_mip_reads() {
            return stats::timed(Phase::Write, || {
                into_destination(request, into, size, |out| {
                    check_file_range(request)?;
                    if !out.is_empty() {
                        read_into(request, out)?;
                    }
                    icon_movie(out);
                    Ok(size)
                })
            })
            .map(|()| Served::Plain)
            .map_err(|hr| fail(hr, "copying"));
        }
        return stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                if bounce {
                    let data = read_file_bytes(request)?;
                    out.copy_from_slice(&data);
                } else {
                    read_into(request, out)?;
                }
                icon_movie(out);
                Ok(size)
            })
        })
        .map(|()| Served::Plain)
        .map_err(|hr| fail(hr, "copying"));
    }
    let miss = match inflate_cache::lookup(request) {
        inflate_cache::Lookup::Hit(bytes) => {
            let entry = inflate_cache::Entry::Decoded(bytes);
            return write_decoded(request, into, None, |out| entry.fill(request, out));
        }
        inflate_cache::Lookup::Miss(miss) => Some(miss),
        inflate_cache::Lookup::Direct => None,
    };
    let tables = if bc != 0 { Some(decoder_tables()?) } else { None };
    let wanted = store::wanted(request, find_fingerprint(request));
    let stored = wanted.as_ref().and_then(|w| stats::timed(Phase::Store, || w.get()));
    if let (Some(wanted), Some(stored)) = (&wanted, stored) {
        let bytes = stored.bytes();
        if store::check() {
            let mut decoded = vec![0; size];
            let n = unpacked_source(request, bc)
                .and_then(|source| unpack(request, bc, tables, &source, &mut decoded))
                .ok();
            wanted.checked(request, bytes, n.map(|n| &decoded[..n]));
        }
        let n = bytes.len().min(size);
        stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                out[..n].copy_from_slice(&bytes[..n]);
                if bc == 0 {
                    icon_movie(&mut out[..n]);
                }
                Ok(n)
            })
        })?;
        if let Some(miss) = miss {
            miss.remember_stored(bytes);
        }
        return Ok(Served::Stored);
    }
    let source = unpacked_source(request, bc)?;
    if let Some(miss) = miss {
        let entry = miss.serve(request, source)?;
        if let inflate_cache::Entry::Decoded(bytes) = &entry
            && shared_store()
        {
            let result = write_decoded(request, into, None, |out| entry.fill(request, out))?;
            if let Some(query) = wanted
                && let Some(kept) = stats::timed(Phase::Store, || query.keep_shared(bytes))
            {
                query.put(kept);
            }
            return Ok(result);
        }
        return write_decoded(request, into, wanted, |out| entry.fill(request, out));
    }
    write_decoded(request, into, wanted, |out| unpack(request, bc, tables, &source, out))
}

fn write_decoded(
    request: &Request,
    into: Option<&Destination>,
    wanted: Option<store::StoreQuery<'_>>,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<Served, HRESULT> {
    let options = request.options;
    let bc = options & OPT_BCPACK;
    let size = request.destination_size as usize;
    let mut kept = None;
    stats::timed(Phase::Write, || {
        into_destination(request, into, size, |out| {
            let n = fill(out)?;
            if let Some(wanted) = &wanted {
                kept = stats::timed(Phase::Store, || wanted.keep(&out[..n]));
            }
            if bc == 0 {
                icon_movie(&mut out[..n]);
            }
            Ok(n)
        })
    })?;
    if let (Some(wanted), Some(kept)) = (wanted, kept) {
        wanted.put(kept);
    }
    tracing::trace!(
        options = format_args!("{options:#x}"),
        offset = request.offset,
        size,
        "dstorage: request done"
    );
    Ok(Served::Decoded)
}

#[cfg(test)]
thread_local! {
    static MOVIE_PROBE: std::cell::Cell<Option<fn(&mut [u8])>> = const { std::cell::Cell::new(None) };
}

fn icon_movie(out: &mut [u8]) {
    if out.len() >= 3 && matches!(&out[..3], b"GFX" | b"CFX" | b"FWS" | b"CWS") {
        #[cfg(test)]
        if let Some(hook) = MOVIE_PROBE.get() {
            return hook(out);
        }
        coroq_game::prompts::hook::decoded(out);
    }
}

fn find_fingerprint(request: &Request) -> Option<&store::FileFingerprint> {
    if request.options & OPT_MEMORY_SOURCE != 0 {
        return None;
    }
    unsafe { &*request.source.cast::<Instance<File>>() }
        .state
        .id
        .as_ref()
}

enum SourceBytes<'a> {
    Memory(&'a [u8]),
    Buffered(Scratch),
}

impl std::ops::Deref for SourceBytes<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Memory(bytes) => bytes,
            Self::Buffered(buf) => buf,
        }
    }
}

fn unpacked_source(request: &Request, bc: u8) -> Result<SourceBytes<'_>, HRESULT> {
    let source = read_source(request)?;
    if bc != 0 && request.options & OPT_ZLIB != 0 {
        let mut packed = Scratch::intermediate(request.intermediate_size as usize)
            .map_err(|_| fail(request, E_OUTOFMEMORY, "allocating zlib intermediate"))?;
        let n = inflate(&source, &mut packed).map_err(|error| error.report(request, &source))?;
        packed.truncate(n);
        return Ok(SourceBytes::Buffered(packed));
    }
    Ok(source)
}

fn unpack(request: &Request, bc: u8, tables: Option<&Tables>, source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    match tables {
        Some(tables) => stats::timed(Phase::Unpack, || {
            if bcpack_fast() {
                bcpack::decode_library(bc, source, out, tables)
            } else {
                bcpack::decode_with(bc, source, out, tables, false)
            }
        })
        .map(|()| out.len())
        .map_err(|e| fail(request, E_INVALID_DATA, e)),
        None => inflate(source, out)
            .or_else(|error| inflate_cache::recover(request, source, out).map_err(|_| error.report(request, source))),
    }
}

fn use_libdeflate() -> bool {
    static USE: OnceLock<bool> = OnceLock::new();
    *USE.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_INFLATE").as_deref().map(str::trim),
            Ok("zlib" | "zlib-rs" | "0")
        );
        tracing::info!(libdeflate = on, "dstorage: zlib decoder (COROQ_INFLATE)");
        on
    })
}

thread_local! {
    static DECOMP: std::cell::RefCell<Option<coroq_deflate::Decompressor>> =
        std::cell::RefCell::new(coroq_deflate::Decompressor::new());
}

fn inflate(source: &[u8], out: &mut [u8]) -> Result<usize, stream_error::Failure> {
    let _zone = coroq_telemetry::zone!("dstorage: inflate");
    stats::timed(Phase::Inflate, || {
        if use_libdeflate()
            && let Some(result) = DECOMP.with_borrow_mut(|slot| {
                let d = slot.as_mut()?;
                let mut scratch = [0u8; 1];
                let dest = if out.is_empty() { &mut scratch[..] } else { &mut *out };
                Some(d.zlib(source, dest))
            })
        {
            return match result {
                Ok(n) if n <= out.len() => Ok(n),
                other => Err(stream_error::Failure {
                    status: format!("libdeflate {other:?}"),
                    reason: "libdeflate stream error",
                    consumed: 0,
                    written: 0,
                }),
            };
        }
        decode_zlib(source, out)
    })
}

fn inflate_zlib(source: &[u8], out: &mut [u8]) -> Result<usize, &'static str> {
    decode_zlib(source, out).map_err(|error| error.reason)
}

fn decode_zlib(source: &[u8], out: &mut [u8]) -> Result<usize, stream_error::Failure> {
    thread_local! {
        static ZLIB_STATE: std::cell::RefCell<zlib_rs::Inflate> =
            std::cell::RefCell::new(zlib_rs::Inflate::new(true, 15));
    }
    ZLIB_STATE.with_borrow_mut(|state| {
        state.reset(true);
        let out_len = out.len();
        let mut scratch = [0u8; 1];
        let dest = if out_len == 0 { &mut scratch[..] } else { out };
        let (mut in_pos, mut out_pos) = (0usize, 0usize);
        let status = loop {
            match state.decompress(
                &source[in_pos..],
                &mut dest[out_pos..],
                zlib_rs::InflateFlush::NoFlush,
            ) {
                Ok(zlib_rs::Status::StreamEnd) => break Ok(zlib_rs::Status::StreamEnd),
                Ok(zlib_rs::Status::Ok) => {
                    let next_in = state.total_in() as usize;
                    let next_out = state.total_out() as usize;
                    if next_in == in_pos && next_out == out_pos {
                        break Ok(zlib_rs::Status::BufError);
                    }
                    in_pos = next_in;
                    out_pos = next_out;
                }
                other => break other,
            }
        };
        let written = state.total_out() as usize;
        match status {
            Ok(zlib_rs::Status::StreamEnd) if written <= out_len => Ok(written),
            other => {
                tracing::debug!(?other, "dstorage: zlib stream");
                Err(stream_error::Failure {
                    status: format!("{other:?}"),
                    reason: state.error_message().unwrap_or(match other {
                        Ok(zlib_rs::Status::BufError) => "incomplete stream or insufficient output space",
                        Ok(zlib_rs::Status::StreamEnd) => "output exceeds destination",
                        Err(error) => error.as_str(),
                        _ => "zlib stream did not end",
                    }),
                    consumed: state.total_in(),
                    written,
                })
            }
        }
    })
}

fn decoder_tables() -> Result<&'static Tables, HRESULT> {
    static TABLES: OnceLock<Result<Tables, String>> = OnceLock::new();
    static WARNED: AtomicBool = AtomicBool::new(false);
    match TABLES.get_or_init(parse_builtin_tables) {
        Ok(tables) => Ok(tables),
        Err(why) if !WARNED.swap(true, Ordering::Relaxed) => {
            tracing::warn!("dstorage: BCPack requests fail: {why}");
            Err(E_NOTIMPL)
        }
        Err(_) => {
            tracing::trace!("dstorage: BCPack request failed: no tables");
            Err(E_NOTIMPL)
        }
    }
}

fn parse_builtin_tables() -> Result<Tables, String> {
    Tables::builtin().map_err(|e| format!("the built-in BCPack tables: {e}"))
}

fn check_file_range(request: &Request) -> Result<(), HRESULT> {
    if request.source_size == 0 {
        return Ok(());
    }
    let state = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let file_len = match state.id.as_ref().map(|id| id.size) {
        Some(len) => len,
        None => state
            .file
            .metadata()
            .map_err(|error| fail(request, hresult_from_io(&error), "querying file length"))?
            .len(),
    };
    if request
        .offset
        .checked_add(u64::from(request.source_size))
        .is_none_or(|end| end > file_len)
    {
        return Err(fail(request, E_HANDLE_EOF, "source range past EOF"));
    }
    Ok(())
}

fn read_file_bytes(request: &Request) -> Result<Scratch, HRESULT> {
    check_file_range(request)?;
    let size = request.source_size as usize;
    if size == 0 {
        return Scratch::read(0).map_err(|_| E_OUTOFMEMORY);
    }
    let mut bytes = Scratch::read(size).map_err(|_| fail(request, E_OUTOFMEMORY, "allocating source"))?;
    cached_pages::leave_first(|| read_into(request, &mut bytes))?;
    Ok(bytes)
}

fn read_source(request: &Request) -> Result<SourceBytes<'_>, HRESULT> {
    let _zone = coroq_telemetry::zone!("dstorage: read the source");
    let size = request.source_size as usize;
    if request.options & OPT_MEMORY_SOURCE != 0 {
        let bytes = unsafe { std::slice::from_raw_parts(request.source.cast(), size) };
        return Ok(SourceBytes::Memory(bytes));
    }
    Ok(SourceBytes::Buffered(read_file_bytes(request)?))
}

fn read_into(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    let _zone = coroq_telemetry::zone!("dstorage: read");
    stats::timed(Phase::Read, || record::on_disk(|| read_from(request, out)))
}

fn read_from(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    if request.options & OPT_MEMORY_SOURCE != 0 {
        out.copy_from_slice(unsafe { std::slice::from_raw_parts(request.source.cast(), out.len()) });
        return Ok(());
    }
    disk_stands::here(Place::Reads);
    let entry = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let result = match entry.back.file() {
        Some(file) => read_exact_at(file.for_this_thread(), out, request.offset),
        None => read_exact_at(entry.for_this_thread(), out, request.offset),
    }
    .inspect(|()| lost_disk::answered())
    .or_else(|failed| entry.back.read_again(out, request.offset, failed));
    RUN[8].fetch_add(out.len() as u64, Ordering::Relaxed);
    result.map_err(|(done, hr)| fail(request, hr, format_args!("reading the source after {done} bytes")))
}

#[cold]
fn reclaim_memory() {
    scratch::release_idle();
    store::discard_pending();
    inflate_cache::release_decoded();
}

#[inline]
fn read_exact_at(file: &std::fs::File, out: &mut [u8], offset: u64) -> Result<(), (usize, HRESULT)> {
    read_exact_with(
        out,
        offset,
        |buf, at| {
            #[cfg(test)]
            if let Some(error) = lost_disk::tests::refusal() {
                return Err(error);
            }
            file.seek_read(buf, at)
        },
        reclaim_memory,
        |rest, at, code| read_after_give_back(file, rest, at, code),
        std::thread::sleep,
        std::time::Instant::now,
    )
}

const READ_PIECE: usize = 1 << 20;

static READS_REFUSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn read_give_back_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_DSTORAGE_READ_GIVE_BACK").is_ok_and(|v| v.trim() == "0"))
}

#[cold]
#[inline(never)]
fn read_after_give_back(file: &std::fs::File, out: &mut [u8], offset: u64, first: i32) -> Result<(), i32> {
    use coroq_gpu::memory::commit;
    if !read_give_back_on() {
        return Err(first);
    }
    let began = std::time::Instant::now();
    let mut done = 0;
    let (got, asks) = commit::for_read(out.len() as u64, || {
        while done < out.len() {
            let end = (done + READ_PIECE).min(out.len());
            match file.seek_read(&mut out[done..end], offset + done as u64) {
                Ok(0) => return Err(38),
                Ok(n) => done += n,
                Err(e) => return Err(e.raw_os_error().unwrap_or(0)),
            }
        }
        Ok(())
    });
    let n = READS_REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 16 || n.is_power_of_two() {
        match got {
            Ok(()) => tracing::warn!(
                offset,
                bytes = out.len(),
                code = first,
                asks,
                waited_ms = began.elapsed().as_millis() as u64,
                n,
                "dstorage: a read refused for want of system resources was read after the layer gave memory back \
                 (the first 16 said, then each that doubles the count)"
            ),
            Err(code) => tracing::warn!(
                offset,
                bytes = out.len(),
                code,
                asks,
                waited_ms = began.elapsed().as_millis() as u64,
                n,
                "dstorage: a read refused for want of system resources is still refused after the layer gave memory \
                 back; the request fails (the first 16 said, then each that doubles the count; \
                 COROQ_DSTORAGE_READ_GIVE_BACK=0: no give-back)"
            ),
        }
    }
    got
}

fn os_error(code: i32) -> HRESULT {
    if code == 38 { E_HANDLE_EOF } else { hresult_from_io(&std::io::Error::from_raw_os_error(code)) }
}

fn escalated(
    out: &mut [u8],
    offset: u64,
    done: usize,
    code: i32,
    give_back: Option<impl FnOnce(&mut [u8], u64, i32) -> Result<(), i32>>,
) -> Result<(), (usize, HRESULT)> {
    let Some(give_back) = give_back else {
        return Err((done, os_error(code)));
    };
    give_back(&mut out[done..], offset + done as u64, code)
        .map_err(|failed| (done, os_error(if failed == 0 { code } else { failed })))
}

const MIN_READ_CHUNK: usize = 64 << 10;

const RESOURCE_RETRY_BACKOFFS: [std::time::Duration; 3] = [
    std::time::Duration::from_millis(10),
    std::time::Duration::from_millis(50),
    std::time::Duration::from_millis(200),
];

const RESOURCE_RETRY_DEADLINE: std::time::Duration = std::time::Duration::from_millis(500);

#[inline]
fn read_exact_with(
    out: &mut [u8],
    offset: u64,
    mut read: impl FnMut(&mut [u8], u64) -> std::io::Result<usize>,
    release: impl FnOnce(),
    give_back: impl FnOnce(&mut [u8], u64, i32) -> Result<(), i32>,
    mut wait: impl FnMut(std::time::Duration),
    mut now: impl FnMut() -> std::time::Instant,
) -> Result<(), (usize, HRESULT)> {
    if offset.checked_add(out.len() as u64).is_none() {
        return Err((0, E_HANDLE_EOF));
    }
    let mut done = 0;
    let mut reclaim = Some(release);
    let mut give_back = Some(give_back);
    let mut chunk = out.len();
    let mut backoffs = RESOURCE_RETRY_BACKOFFS.into_iter();
    let mut spent = std::time::Duration::ZERO;
    let mut retrying = false;
    let (mut splits, mut waits) = (0u32, 0u32);
    while done < out.len() {
        let want = (out.len() - done).min(chunk);
        let began = retrying.then(&mut now);
        match read(&mut out[done..done + want], offset + done as u64) {
            Ok(0) => return Err((done, E_HANDLE_EOF)),
            Ok(n) if n > want => return Err((done, E_FAIL)),
            Ok(n) => {
                done += n;
                retrying = false;
            }
            Err(error) if error.raw_os_error().is_some_and(coroq_gpu::memory::commit::read_refused_code) => {
                let code = error.raw_os_error().unwrap_or(0);
                if let Some(start) = began {
                    spent = spent.saturating_add(now().saturating_duration_since(start));
                }
                if spent >= RESOURCE_RETRY_DEADLINE {
                    return escalated(out, offset, done, code, give_back.take());
                }
                retrying = true;
                if let Some(release) = reclaim.take() {
                    release();
                }
                if want > MIN_READ_CHUNK {
                    chunk = (want / 2).max(MIN_READ_CHUNK);
                    splits += 1;
                    continue;
                }
                let Some(delay) = backoffs.next() else {
                    return escalated(out, offset, done, code, give_back.take());
                };
                let delay = delay.min(RESOURCE_RETRY_DEADLINE.saturating_sub(spent));
                let start = now();
                wait(delay);
                spent = spent.saturating_add(now().saturating_duration_since(start).max(delay));
                waits += 1;
            }
            Err(error) => return Err((done, hresult_from_io(&error))),
        }
    }
    if splits > 0 || waits > 0 {
        tracing::debug!(
            offset,
            bytes = out.len(),
            chunk,
            splits,
            waits,
            "dstorage: a file read recovered after the system refused it for want of resources"
        );
    }
    Ok(())
}

fn into_destination(
    request: &Request,
    into: Option<&Destination>,
    len: usize,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<(), HRESULT> {
    let _zone = coroq_telemetry::zone!("dstorage: into the destination");
    match into {
        Some(Destination::Title) => {}
        Some(Destination::Buffer(_)) => {
            let room = request.destination_size as usize;
            if len > room {
                return Err(E_INVALIDARG);
            }
            let hold = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), room) };
            return fill_and_zero_tail(hold, len, fill);
        }
        Some(Destination::Refused) | None => return Err(E_INVALIDARG),
    }
    coroq_gpu::kernel_write_begins(request.destination as usize, len);
    coroq_gpu::memory::forget::before_a_read_over(request.destination as usize, len);
    let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
    let held = coroq_gpu::memory::unified::held(request.destination as usize, len);
    let done = fill(out);
    drop(held);
    coroq_gpu::kernel_wrote(request.destination as usize, len);
    #[cfg(test)]
    inflate_cache::tests::NOTIFIED.set(Some((request.destination as usize, len)));
    done.map(drop)
}

fn fill_and_zero_tail(
    hold: &mut [u8],
    len: usize,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<(), HRESULT> {
    let n = fill(&mut hold[..len])?;
    if n > len {
        return Err(E_INVALIDARG);
    }
    hold[n..].fill(0);
    Ok(())
}

static QUEUE_METHODS: Methods<12> = Methods([
    missing::<0> as *const (),
    add_object_ref::<Queue> as *const (),
    release::<Queue> as *const (),
    enqueue_request as *const (),
    enqueue_status as *const (),
    missing::<5> as *const (),
    submit as *const (),
    missing::<7> as *const (),
    close as *const (),
    missing::<9> as *const (),
    missing::<10> as *const (),
    missing::<11> as *const (),
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dstorage",
        dlls: &["xcrdapi.dll"],
        exports: vec![hle_export!(DStorageGetFactory)],
    }
}

#[cfg(test)]
mod pressure_tests {
    use super::*;

    fn clock() -> (std::cell::Cell<std::time::Instant>, std::cell::RefCell<Vec<std::time::Duration>>) {
        (std::cell::Cell::new(std::time::Instant::now()), std::cell::RefCell::new(Vec::new()))
    }

    #[test]
    fn archive_pressure_reclaims_once_and_resumes_at_the_unread_suffix() {
        let released = std::cell::Cell::new(false);
        let (now, slept) = clock();
        let mut out = [0; 4];
        let mut calls = 0;
        let result = read_exact_with(
            &mut out,
            17,
            |buf, at| {
                calls += 1;
                match calls {
                    1 => {
                        assert_eq!(at, 17);
                        buf[..2].copy_from_slice(b"ab");
                        Ok(2)
                    }
                    2 => Err(std::io::Error::from_raw_os_error(1450)),
                    3 => {
                        assert!(released.get());
                        assert_eq!(at, 19);
                        buf.copy_from_slice(b"cd");
                        Ok(2)
                    }
                    _ => unreachable!(),
                }
            },
            || released.set(true),
            |_, _, _| unreachable!(),
            |d| {
                slept.borrow_mut().push(d);
                now.set(now.get() + d);
            },
            || now.get(),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(&out, b"abcd");
        assert_eq!(*slept.borrow(), [RESOURCE_RETRY_BACKOFFS[0]]);
    }

    #[test]
    fn small_reads_wait_three_times_then_give_back_and_other_errors_pass_through() {
        let pressure = 0x8007_05aau32 as i32;
        let denied = 0x8007_0005u32 as i32;
        let commit_limit = 0x8007_05afu32 as i32;
        for (steps, expected, done, reclaims, waits, given_back) in [
            (vec![Ok(2), Err(5)], denied, 2, 0, 0, 0),
            (vec![Ok(2), Err(1450), Err(1450), Err(1450), Err(1450)], pressure, 2, 1, 3, 1),
            (vec![Ok(2), Err(1455), Err(1455), Err(1455), Err(1455)], commit_limit, 2, 1, 3, 1),
            (vec![Ok(2), Err(1450), Err(5)], denied, 2, 1, 1, 0),
            (vec![Ok(2), Err(1450), Ok(1), Ok(0)], E_HANDLE_EOF, 3, 1, 1, 0),
        ] {
            let (now, slept) = clock();
            let mut out = [0; 4];
            let mut steps = steps.into_iter();
            let mut releases = 0;
            let given = std::cell::Cell::new(0);
            let result = read_exact_with(
                &mut out,
                17,
                |buf, at| {
                    assert_eq!(at + buf.len() as u64, 21);
                    match steps.next().unwrap() {
                        Ok(n) => {
                            buf[..n].fill(1);
                            Ok(n)
                        }
                        Err(code) => Err(std::io::Error::from_raw_os_error(code)),
                    }
                },
                || releases += 1,
                |rest, at, code| {
                    assert_eq!(at + rest.len() as u64, 21);
                    given.set(given.get() + 1);
                    Err(code)
                },
                |d| {
                    slept.borrow_mut().push(d);
                    now.set(now.get() + d);
                },
                || now.get(),
            );
            assert_eq!(result, Err((done, expected)));
            assert_eq!(releases, reclaims);
            assert_eq!(slept.borrow().len(), waits);
            assert_eq!(given.get(), given_back);
        }
    }

    #[test]
    fn a_read_still_refused_after_the_waits_is_read_after_the_layer_gives_memory_back() {
        let (now, slept) = clock();
        let mut out = [0u8; 4];
        let mut calls = 0;
        let result = read_exact_with(
            &mut out,
            17,
            |buf, _| {
                calls += 1;
                if calls == 1 {
                    buf[..1].copy_from_slice(b"a");
                    return Ok(1);
                }
                Err(std::io::Error::from_raw_os_error(1450))
            },
            || {},
            |rest, at, code| {
                assert_eq!((at, rest.len(), code), (18, 3, 1450));
                rest.copy_from_slice(b"bcd");
                Ok(())
            },
            |d| {
                slept.borrow_mut().push(d);
                now.set(now.get() + d);
            },
            || now.get(),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(&out, b"abcd");
        assert_eq!(slept.borrow().len(), RESOURCE_RETRY_BACKOFFS.len());
    }

    #[test]
    fn large_reads_split_their_chunk_and_keep_their_offsets() {
        let (now, slept) = clock();
        let mut out = vec![0u8; 512 << 10];
        let mut calls = Vec::new();
        let result = read_exact_with(
            &mut out,
            0x10_0000,
            |buf, at| {
                calls.push((at, buf.len()));
                if buf.len() > (128 << 10) {
                    return Err(std::io::Error::from_raw_os_error(1450));
                }
                for (i, byte) in buf.iter_mut().enumerate() {
                    *byte = (at + i as u64) as u8;
                }
                Ok(buf.len())
            },
            || {},
            |_, _, _| unreachable!(),
            |d| {
                slept.borrow_mut().push(d);
                now.set(now.get() + d);
            },
            || now.get(),
        );
        assert_eq!(result, Ok(()));
        assert!(slept.borrow().is_empty());
        assert_eq!(
            calls,
            vec![
                (0x10_0000, 512 << 10),
                (0x10_0000, 256 << 10),
                (0x10_0000, 128 << 10),
                (0x12_0000, 128 << 10),
                (0x14_0000, 128 << 10),
                (0x16_0000, 128 << 10),
            ]
        );
        assert!(out.iter().enumerate().all(|(i, &b)| b == (0x10_0000 + i as u64) as u8));
    }
}

#[cfg(test)]
mod scheduling_tests {
    use super::*;
    #[test]
    fn dstorage_workers_are_capped_by_installed_memory() {
        assert_eq!(streaming_workers(12, 12, 0), 2);
        assert_eq!(streaming_workers(4, 8, 0), 2);
        assert_eq!(streaming_workers(1, 1, 0), 1);
        assert_eq!(streaming_workers(2, 2, 0), 2);
        assert_eq!(streaming_workers(12, 12, 6), 6);
        assert_eq!(streaming_workers(12, 16, 0), 12);
        assert_eq!(dstorage_workers_for(Some(15), 16), 4);
        assert_eq!(dstorage_workers_for(Some(16), 16), 4);
        assert_eq!(dstorage_workers_for(Some(17), 16), 6);
        assert_eq!(dstorage_workers_for(Some(23), 16), 6);
        assert_eq!(dstorage_workers_for(Some(24), 16), 6);
        assert_eq!(dstorage_workers_for(Some(25), 16), 12);
        assert_eq!(dstorage_workers_for(Some(31), 24), 12);
        assert_eq!(dstorage_workers_for(Some(32), 16), 12);
        assert_eq!(dstorage_workers_for(Some(33), 32), 16);
        assert_eq!(dstorage_workers_for(Some(63), 32), 16);
        assert_eq!(dstorage_workers_for(Some(64), 32), 16);
        assert_eq!(dstorage_workers_for(Some(65), 32), 24);
        assert_eq!(dstorage_workers_for(Some(128), 32), 24);
        assert_eq!(dstorage_workers_for(None, 12), 8);
        assert_eq!(dstorage_workers_for(Some(32), 4), 4);
        assert_eq!(dstorage_workers_for(Some(16), 0), 1);
    }

    #[test]
    fn streaming_keeps_the_full_ram_tier_above_twelve_threads() {
        let pool = |ram, threads, ecores| crew_for(Some(ram), threads, ecores, false);
        assert_eq!(pool(32, 12, 0), (2, 2));
        assert_eq!(pool(32, 13, 0), (12, 0));
        assert_eq!(pool(32, 15, 0), (12, 0));
        assert_eq!(pool(32, 16, 0), (12, 0));
        assert_eq!(pool(64, 16, 0), (16, 0));
        assert_eq!(pool(16, 16, 0), (4, 0));
        assert_eq!(pool(32, 16, 6), (6, 0));
        assert_eq!(pool(32, 17, 0), (12, 0));
    }

    #[test]
    fn helpers_bring_a_crew_to_half_of_the_threads_and_four_at_most() {
        let crew = |ram, threads, ecores| crew_for(Some(ram), threads, ecores, true);
        assert_eq!([16, 32, 64].map(|ram| crew(ram, 12, 0)), [(2, 4); 3]);
        assert_eq!(crew(16, 10, 0), (2, 3));
        assert_eq!([15, 16].map(|ram| crew(ram, 16, 0)), [(4, 4); 2]);
        assert_eq!([23, 24].map(|ram| crew(ram, 16, 0)), [(6, 2); 2]);
        assert_eq!(crew(16, 13, 0), (4, 2));
        assert_eq!(crew(16, 32, 0), (4, 4));
        assert_eq!(crew(24, 32, 0), (6, 4));
        assert_eq!(crew_for(None, 16, 0, true), (8, 0));
        for (ram, threads, ecores) in [(16, 4, 0), (16, 6, 0), (16, 8, 0), (32, 16, 0), (64, 32, 0), (16, 20, 8), (32, 24, 8)] {
            assert_eq!(crew(ram, threads, ecores), crew_for(Some(ram), threads, ecores, false));
        }
        assert_eq!(["1", " 1 ", "0", "", "on"].map(|v| asked_for(Some(v))), [true, true, false, false, false]);
        assert!(!asked_for(None));
    }

    #[test]
    fn helpers_only_come_when_they_are_asked_for() {
        let crew = |ram, threads, ecores| helped_crew(None, Some(ram), threads, ecores);
        assert_eq!([16, 32].map(|ram| crew(ram, 12, 0)), [(2, 2, 0); 2]);
        assert_eq!((crew(16, 8, 0), crew(16, 16, 0), crew(24, 16, 0)), ((2, 2, 0), (4, 0, 0), (6, 0, 0)));
        assert_eq!((crew(32, 16, 0), crew(64, 32, 0), crew(16, 32, 0)), ((12, 0, 0), (16, 0, 0), (4, 0, 0)));
        assert_eq!((crew(16, 16, 4), crew(32, 20, 8)), ((4, 0, 0), (8, 0, 0)));
        for (threads, off, on) in [(12, (2, 2, 0), (2, 4, 2)), (16, (4, 0, 0), (4, 4, 4))] {
            assert_eq!(["0", " 0 ", "1", ""].map(|v| helped_crew(Some(v), Some(16), threads, 0)), [off, off, on, on]);
        }
    }

    #[test]
    fn only_the_workers_the_switch_adds_rest_in_its_off_turns() {
        let rest = |crew, helpers| (0..crew).filter(|&slot| is_helper(slot, crew, helpers)).collect::<Vec<_>>();
        assert_eq!(rest(6, 2), [4, 5]);
        assert_eq!(rest(8, 4), [4, 5, 6, 7]);
        assert!(rest(4, 0).is_empty() && rest(16, 0).is_empty());
    }

    #[test]
    fn a_worker_that_goes_below_the_title_gives_its_place_where_helpers_run() {
        assert_eq!([BURST_PRIORITY, NORMAL_PRIORITY, ABOVE_NORMAL_PRIORITY].map(|p| gives_its_place(p, true)), [true, false, false]);
        assert!(!gives_its_place(BURST_PRIORITY, false));
    }

    #[test]
    fn a_low_worker_takes_the_lock_of_the_queues_at_normal_priority_where_helpers_run() {
        assert_eq!([false, true].map(|helped| lock_priority(BURST_PRIORITY, helped)), [BURST_PRIORITY, NORMAL_PRIORITY]);
        for base in [NORMAL_PRIORITY, ABOVE_NORMAL_PRIORITY] {
            assert_eq!([false, true].map(|helped| lock_priority(base, helped)), [base; 2]);
        }
    }

    #[test]
    fn a_helper_whose_turn_is_over_passes_its_call_on() {
        let pool = WorkerPool {
            lanes: Mutex::new(Lanes::new(true)),
            work: Condvar::new(),
            burst_work: Condvar::new(),
            finished: Condvar::new(),
        };
        let [turn, called, back] = [const { AtomicBool::new(false) }; 3];
        let waiting = AtomicU32::new(0);
        let waits = || {
            let lanes = pool.lock();
            waiting.fetch_add(1, Ordering::Relaxed);
            lanes.wait(&pool.burst_work)
        };
        let until = |done: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !done() && start.elapsed() < std::time::Duration::from_secs(20) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            done()
        };
        let wait = |count| {
            let _lanes = pool.lock();
            waiting.load(Ordering::Relaxed) == count
        };
        let (passed, stayed) = std::thread::scope(|scope| {
            scope.spawn(|| {
                drop(pool.rest(waits(), || turn.load(Ordering::Relaxed)));
                back.store(true, Ordering::Relaxed);
            });
            until(&|| wait(1));
            scope.spawn(|| {
                drop(waits());
                called.store(true, Ordering::Relaxed);
            });
            until(&|| wait(2));
            pool.burst_work.notify_one();
            let passed = until(&|| called.load(Ordering::Relaxed));
            let stayed = !back.load(Ordering::Relaxed);
            turn.store(true, Ordering::Relaxed);
            pool.wake_all();
            (passed, stayed)
        });
        assert!(passed && stayed && back.load(Ordering::Relaxed));
    }

    fn read(options: u64, size: u32, at: usize) -> Command {
        Command::Read(QueuedRead::fixture(Request {
            options,
            destination: at as *mut c_void,
            _page_offset: 0,
            destination_size: size,
            source: std::ptr::null(),
            offset: 0,
            source_size: size.min(1024),
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }))
    }

    fn push(lanes: &mut Lanes, id: u64, size: u32) {
        lanes.lanes[&id].hold(read(OPT_ZLIB, size, 0));
        lanes.submit(id);
    }

    fn done(lanes: &mut Lanes, job: Job) {
        lanes.finish_as(false, job.lane, job.seq, job.staging, job.compressed, Ok(()));
    }

    #[test]
    fn six_cores_or_fewer_ramp_and_the_others_hold_a_queue_to_half_their_cores() {
        let limit = |cores, apart, workers| DecodeLimit::of(None, None, cores, apart, workers);
        for cores in 1..=6 {
            assert_eq!(limit(cores, false, 2), DecodeLimit::Ramp(2));
            assert_eq!(limit(cores, false, 4), DecodeLimit::Ramp(2));
            assert_eq!(limit(cores, false, 6), DecodeLimit::Ramp(3));
            assert_eq!(limit(cores, false, 12), DecodeLimit::Ramp(4));
            assert_eq!(limit(cores, true, 4), DecodeLimit::PerQueue(8));
        }
        assert_eq!(limit(7, false, 12), DecodeLimit::PerQueue(4));
        assert_eq!(limit(8, false, 12), DecodeLimit::PerQueue(4));
        assert_eq!(limit(16, false, 16), DecodeLimit::PerQueue(8));
        assert_eq!(limit(32, false, 24), DecodeLimit::PerQueue(8));
        for off in ["0", " OFF ", "false", "no"] {
            assert_eq!(DecodeLimit::of(Some(off), None, 6, false, 4), DecodeLimit::Off);
        }
        assert_eq!(DecodeLimit::of(Some("1"), None, 6, false, 4), DecodeLimit::Ramp(2));
        assert_eq!(DecodeLimit::of(Some("0"), Some(3), 6, false, 4), DecodeLimit::Across(3));
        assert_eq!(sim_budget_of(Some("4")), Some(4));
        assert_eq!(sim_budget_of(Some("0")), None);
        assert_eq!(sim_budget_of(Some("9")), None);
        assert_eq!(sim_budget_of(Some("x")), None);
    }

    #[test]
    fn a_decode_burst_is_held_for_its_first_simulated_frame_only() {
        let mut lanes = Lanes::new(false);
        lanes.limit = DecodeLimit::PerQueue(2);
        lanes.lanes.insert(1, Lane::new(0, 16, false));
        for _ in 0..6 {
            push(&mut lanes, 1, 1024);
        }
        let start = |lanes: &mut Lanes, frame| lanes.start_at(false, frame, || 0);
        let first = start(&mut lanes, Some(7)).unwrap();
        let _second = start(&mut lanes, Some(7)).unwrap();
        assert!(start(&mut lanes, Some(7)).is_none(), "two compressed reads while the frame simulates");
        assert_eq!(lanes.deferred, Some(7));
        assert!(!lanes.resume(Some(7), || 0));
        done(&mut lanes, first);
        assert!(start(&mut lanes, Some(7)).is_some(), "a finished read makes room in the same frame");
        assert!(start(&mut lanes, Some(7)).is_none());
        assert!(lanes.resume(None, || 0), "the end of the simulation wakes the workers held back");
        assert!(start(&mut lanes, None).is_some(), "no limit outside the simulation");
        assert!(start(&mut lanes, Some(8)).is_some(), "the next frame lets a queue still backed up catch up");
        assert!(start(&mut lanes, Some(8)).is_some());
    }

    #[test]
    fn a_ramp_starts_one_more_read_for_each_frame_a_burst_has_waited() {
        let mut lanes = Lanes::new(false);
        lanes.limit = DecodeLimit::Ramp(2);
        for id in [1, 2] {
            lanes.lanes.insert(id, Lane::new(0, 32, false));
            for _ in 0..8 {
                push(&mut lanes, id, 1024);
            }
        }
        for (frame, running) in [(5, 2), (6, 3), (7, 4), (9, 6)] {
            while lanes.start_at(false, Some(frame), || 0).is_some() {}
            assert_eq!(lanes.inflating, running, "frame {frame}");
            assert_eq!(lanes.deferred, Some(frame));
        }
        assert!(lanes.start_at(false, None, || 0).is_some(), "no limit outside the simulation");
        assert!(lanes.wait_on(2), "a waited-on queue wakes the workers held back");
        for _ in 0..3 {
            assert!(lanes.start_at(false, Some(9), || 0).is_some());
        }
    }

    #[test]
    fn a_long_simulated_frame_holds_a_burst_fifty_milliseconds_at_most() {
        for limit in [DecodeLimit::Ramp(2), DecodeLimit::PerQueue(2)] {
            let mut lanes = Lanes::new(false);
            lanes.limit = limit;
            lanes.lanes.insert(1, Lane::new(0, 16, false));
            for _ in 0..8 {
                push(&mut lanes, 1, 1024);
            }
            let first = lanes.start_at(false, Some(3), || 100).unwrap();
            lanes.start_at(false, Some(3), || 100).unwrap();
            assert!(lanes.start_at(false, Some(3), || 100).is_none());
            assert!(lanes.start_at(false, Some(3), || 99 + LIMITED_MOST_US).is_none());
            assert!(!lanes.resume(Some(3), || 99 + LIMITED_MOST_US));
            done(&mut lanes, first);
            assert!(lanes.resume(Some(3), || 100 + LIMITED_MOST_US), "the workers held back are woken");
            for _ in 0..3 {
                lanes.start_at(false, Some(3), || 100 + LIMITED_MOST_US).unwrap();
            }
            assert!(!lanes.resume(Some(3), || 100 + LIMITED_MOST_US), "they are woken once");
        }
    }

    #[test]
    fn a_real_time_queue_the_title_has_polled_is_not_held() {
        let (mut lanes, status) = real_time_lanes(6, true);
        lanes.limit = DecodeLimit::Ramp(2);
        for _ in 0..4 {
            push(&mut lanes, 1, 32);
        }
        let start = |lanes: &mut Lanes| lanes.start_at(false, Some(1), || 0).map(|job| job.lane);
        assert!(start(&mut lanes).is_some() && start(&mut lanes).is_some());
        assert_eq!(start(&mut lanes), None);
        assert_eq!(status.state().result(0, || 5), E_PENDING);
        while !lanes.lanes[&2].reads.is_empty() {
            assert_eq!(start(&mut lanes), Some(2));
        }
        assert_eq!(start(&mut lanes), None);
        assert!(!lanes.lanes[&1].reads.is_empty());
    }

    #[test]
    fn held_reads_do_not_wake_the_burst_workers_but_plain_ones_do() {
        let mut lanes = Lanes::new(false);
        (lanes.limit, lanes.primary_workers, lanes.burst_threshold) = (DecodeLimit::Ramp(2), 2, Some(4));
        lanes.lanes.insert(1, Lane::new(0, 16, false));
        for _ in 0..8 {
            push(&mut lanes, 1, 1024);
        }
        lanes.start_at(false, Some(1), || 0).unwrap();
        lanes.start_at(false, Some(1), || 0).unwrap();
        assert!(lanes.burst_wake());
        assert!(lanes.start_at(true, Some(1), || 0).is_none());
        assert!(!lanes.burst_wake());
        lanes.lanes.insert(2, Lane::new(0, 16, false));
        lanes.lanes[&2].hold(read(0, 1024, 0));
        lanes.submit(2);
        assert!(lanes.burst_wake());
        assert!(!lanes.start_at(true, Some(1), || 0).unwrap().compressed);
        assert!(!lanes.burst_wake());
        assert!(lanes.resume(Some(2), || 0));
        assert!(lanes.burst_wake());
    }

    struct Play {
        lanes: Lanes,
        running: Vec<(u64, Job)>,
        asleep: usize,
        longest_hold: u64,
        most_at_once: usize,
    }

    impl Play {
        fn attempt<F: FnMut() -> u64>(&mut self, at: u64, frame: Option<u64>, takes: &mut F) {
            if self.lanes.resume(frame, || at) {
                self.wake(at, frame, takes);
            }
            let held: HashMap<u64, u64> =
                self.lanes.lanes.iter().filter_map(|(&id, l)| Some((id, l.held_since?))).collect();
            let Some(job) = self.lanes.start_at(false, frame, || at) else {
                self.asleep += 1;
                return;
            };
            if let Some(since) = held.get(&job.lane) {
                self.longest_hold = self.longest_hold.max(at - since);
            }
            if frame.is_some() {
                self.most_at_once = self.most_at_once.max(self.lanes.inflating);
            }
            self.running.push((at + takes(), job));
        }

        fn wake<F: FnMut() -> u64>(&mut self, at: u64, frame: Option<u64>, takes: &mut F) {
            for _ in 0..std::mem::take(&mut self.asleep) {
                self.attempt(at, frame, takes);
            }
        }
    }

    fn play(limit: DecodeLimit, seed: u64) -> (u64, u64, usize) {
        let mut state = seed;
        let mut next = move |below: u64| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) % below
        };
        let (period, simulated) = (10_000 + next(40_000), 2_000 + next(8_000));
        let bursts: Vec<(u64, u64, u64)> = (0..12).map(|_| (next(400_000), 1 + next(6), 1 + next(120))).collect();
        let mut durations = (0..4096).map(|_| if next(60) == 0 { 20_000 + next(20_000) } else { 50 + next(900) }).collect::<Vec<_>>();
        let mut takes = move || durations.pop().unwrap_or(300);
        let frame = |at: u64| (at % period < simulated).then_some(at / period);
        let mut lanes = Lanes::new(false);
        lanes.limit = limit;
        for id in 1..=6 {
            lanes.lanes.insert(id, Lane::new(0, 4096, false));
        }
        let mut play = Play { lanes, running: Vec::new(), asleep: 4, longest_hold: 0, most_at_once: 0 };
        let (mut at, mut tick_ended) = (0, 0);
        loop {
            let submitted = bursts.iter().map(|b| b.0).filter(|&t| t >= at).min();
            let finished = play.running.iter().map(|r| r.0).min();
            let ends = (tick_ended * period + simulated).max(at);
            let Some(event) = submitted.into_iter().chain(finished).min() else { break };
            if ends < event {
                (at, tick_ended) = (ends, tick_ended + 1);
                if play.lanes.deferred.is_some() && play.asleep > 0 {
                    play.asleep -= 1;
                    play.attempt(at, frame(at), &mut takes);
                }
                continue;
            }
            at = event;
            while let Some(done) = play.running.iter().position(|r| r.0 == at) {
                let (_, job) = play.running.swap_remove(done);
                play.lanes.finish_as(false, job.lane, job.seq, job.staging, job.compressed, Ok(()));
                if std::mem::take(&mut play.lanes.starved) {
                    play.wake(at, frame(at), &mut takes);
                }
                play.attempt(at, frame(at), &mut takes);
            }
            let arrived: Vec<_> = bursts.iter().filter(|b| b.0 == at).copied().collect();
            for (_, lane, reads) in arrived {
                for _ in 0..reads {
                    play.lanes.lanes[&lane].hold(read(OPT_ZLIB, 1024, 0));
                }
                play.lanes.submit(lane);
                play.wake(at, frame(at), &mut takes);
            }
            at += 1;
        }
        assert!(play.lanes.lanes.values().all(|l| l.reads.is_empty() && l.running.is_empty()));
        assert_eq!((play.lanes.inflating, play.asleep), (0, 4));
        (at, play.longest_hold, play.most_at_once)
    }

    #[test]
    fn a_ramp_leaves_no_read_behind() {
        let mut held = 0;
        for seed in 1..=300 {
            let (free, none, _) = play(DecodeLimit::Off, seed);
            assert_eq!(none, 0);
            let (ramped, longest, most) = play(DecodeLimit::Ramp(2), seed);
            assert!(longest <= LIMITED_MOST_US + 40_000, "seed {seed}: a read was held {longest} us");
            assert!(ramped <= free + 2 * LIMITED_MOST_US, "seed {seed}: {ramped} us, {free} us with no limit");
            assert!(most <= 4);
            held += usize::from(longest > 0);
        }
        assert!(held > 250, "{held}");
    }

    #[test]
    fn plain_reads_and_waited_on_queues_go_past_the_limit() {
        let mut lanes = Lanes::new(false);
        lanes.limit = DecodeLimit::PerQueue(2);
        lanes.lanes.insert(1, Lane::new(0, 16, false));
        for _ in 0..3 {
            push(&mut lanes, 1, 1024);
        }
        lanes.lanes[&1].hold(read(0, 1024, 0));
        lanes.submit(1);
        lanes.start_as(false, Some(3)).unwrap();
        lanes.start_as(false, Some(3)).unwrap();
        assert!(lanes.start_as(false, Some(3)).is_none());
        assert!(!lanes.wait_on(1), "a queue's own limit wakes no one");
        let waited = lanes.start_as(false, Some(3)).unwrap();
        assert!(waited.compressed, "the queue the title waits on goes past the limit");
        lanes.lanes.get_mut(&1).unwrap().waiting = false;
        let plain = lanes.start_as(false, Some(3)).unwrap();
        assert!(!plain.compressed, "a read with nothing to unpack is never held");
    }

    #[test]
    fn a_budget_across_queues_holds_the_burst_but_not_what_the_title_waits_on() {
        let mut lanes = Lanes::new(false);
        lanes.limit = DecodeLimit::Across(2);
        for id in [1, 2] {
            lanes.lanes.insert(id, Lane::new(0, 16, false));
            for _ in 0..3 {
                push(&mut lanes, id, 1024);
            }
        }
        let a = lanes.start_as(false, Some(3)).unwrap();
        let _b = lanes.start_as(false, Some(3)).unwrap();
        assert_eq!(lanes.inflating, 2);
        assert!(lanes.start_as(false, Some(3)).is_none(), "two unpacking across the queues while simulating");
        assert!(lanes.start_as(false, Some(4)).is_none(), "across the queues the limit holds for the whole burst");
        assert!(lanes.wait_on(2), "a waited-on queue wakes the workers held back");
        let waited = lanes.start_as(false, Some(4)).unwrap();
        assert_eq!(waited.lane, 2, "the waited-on queue first, past the budget");
        lanes.lanes.get_mut(&2).unwrap().waiting = false;
        done(&mut lanes, a);
        assert_eq!(lanes.inflating, 2);
        assert!(lanes.start_as(false, Some(4)).is_none());
        assert!(lanes.start_as(false, None).is_some());
    }

    #[test]
    fn a_buffer_destination_gets_its_unwritten_tail_zeroed() {
        let mut hold = [0xAAu8; 8];
        fill_and_zero_tail(&mut hold, 6, |out| {
            out[..3].copy_from_slice(b"abc");
            Ok(3)
        })
        .unwrap();
        assert_eq!(&hold, b"abc\0\0\0\0\0");
        let mut hold = [0xAAu8; 4];
        assert_eq!(fill_and_zero_tail(&mut hold, 2, |_| Ok(3)), Err(E_INVALIDARG));
        let mut hold = [0xAAu8; 4];
        fill_and_zero_tail(&mut hold, 4, |out| Ok(out.len())).unwrap();
        assert_eq!(hold, [0xAA; 4]);
    }

    #[test]
    fn small_submissions_wake_only_eligible_workers() {
        let mut lanes = Lanes::new(false);
        lanes.primary_workers = 2;
        lanes.burst_threshold = Some(4);
        lanes.lanes.insert(1, Lane::new(0, 8, false));
        for n in 0..4 {
            assert_eq!(lanes.wakes_for(n), Wake::Reads { primary: n, burst: 0 });
            push(&mut lanes, 1, 1);
        }
        assert_eq!(lanes.wakes_for(4), Wake::Reads { primary: 2, burst: 2 });
        assert_eq!(lanes.wakes_for(5), Wake::All);
    }

    #[test]
    fn low_io_priority_is_opt_in_and_keeps_mips_and_urgent_reads_apart() {
        assert!(!low_io_priority_of(None));
        for off in ["", "0", " off ", "FALSE", "no"] {
            assert!(!low_io_priority_of(Some(off)), "{off}");
        }
        for on in ["1", "on", " yes "] {
            assert!(low_io_priority_of(Some(on)), "{on}");
        }
        assert!(!read_is_foreground(true, false, None));
        assert!(!read_is_foreground(true, false, Some(&Destination::Title)));
        assert!(read_is_foreground(true, true, None));
        assert!(!read_is_foreground(false, true, None));
        assert_eq!(reader_index(0, 8, false), 0);
        assert_eq!(reader_index(0, 8, true), 1);
        assert_eq!(reader_index(5, 8, true), 3);
        assert_eq!(reader_index(3, 2, false), 0);
        assert_eq!(reader_index(3, 2, true), 1);
    }

    #[test]
    fn equal_service_prefers_urgent_reads_then_repays_background_work() {
        for realtime in [false, true] {
            let mut lanes = Lanes::new(realtime);
            for (id, priority) in [(1, -1), (2, 0), (3, 1)] {
                lanes.lanes.insert(id, Lane::new(priority, 32, realtime));
                push(&mut lanes, id, 1 << 20);
                push(&mut lanes, id, 1 << 20);
            }
            for expected in [3, 2, 1] {
                let job = lanes.start().unwrap();
                assert_eq!(job.lane, expected);
                lanes.finish(job.lane, job.seq, job.staging, Ok(()));
            }
        }
    }

    #[test]
    fn large_file_inflates_respect_submit_status_and_failure_order() {
        let mut lanes = Lanes::new(false);
        assert_eq!(lanes.submit(1), 0);
        lanes.lanes.insert(1, Lane::new(0, 16, false));
        let array: Array = Instance::create(
            Object::new("dstorage status array", &STATUS_ARRAY_METHODS),
            StatusArray::new(2, false),
        ).cast();
        assert!((0..2).all(|index| unsafe { &*array }.state.begin(index)));
        let marker = |index| {
            add_object_ref(array);
            Command::Status(Status { array, index, submitted: SubmitTime::now(), at: std::time::Instant::now() })
        };
        lanes.lanes[&1].hold(marker(0));
        assert_eq!(lanes.submit(1), 0);
        assert_eq!(get_hresult(array, 0), S_OK);
        push(&mut lanes, 1, 1);
        let lane = &lanes.lanes[&1];
        lane.hold(read(OPT_ZLIB, (4 << 20) - 1, 0));
        lane.hold(read(OPT_ZLIB, 4 << 20, 0));
        lane.hold(marker(1));
        lane.hold(read(OPT_ZLIB | OPT_MEMORY_SOURCE, 8 << 20, 0));
        lane.hold(read(OPT_ZLIB | 2, 8 << 20, 0));
        lane.hold(read(OPT_ZLIB, 8 << 20, 0));
        assert_eq!(lanes.submit(1), 5);
        assert_eq!(lanes.submit(1), 0);
        let first = lanes.start().unwrap();
        let large = lanes.start().unwrap();
        assert_eq!((first.seq, large.seq), (1, 3));
        lanes.finish(1, first.seq, first.staging, Ok(()));
        lanes.finish(1, large.seq, large.staging, Err(E_INVALIDARG));
        assert!(!is_complete(array, 1));
        let small = lanes.start().unwrap();
        assert_eq!(small.seq, 2);
        lanes.finish(1, small.seq, small.staging, Err(E_INVALID_DATA));
        assert_eq!(get_hresult(array, 1), E_INVALID_DATA);
        for expected in [7, 6, 5] {
            let job = lanes.start().unwrap();
            assert_eq!(job.seq, expected);
            lanes.finish(1, job.seq, job.staging, Ok(()));
        }
        release(array);
    }

    #[test]
    fn reordered_destinations_stay_visible_across_groups() {
        let mut lanes = Lanes::new(false);
        lanes.lanes.insert(1, Lane::new(0, 64, false));
        let lane = &lanes.lanes[&1];
        lane.hold(read(0, 4, 0x1000));
        for _ in 1..GROUP_SIZE {
            lane.hold(read(0, 4, 0x2000));
        }
        lane.hold(read(OPT_ZLIB, 4 << 20, 0x800000));
        assert_eq!(lanes.submit(1), GROUP_SIZE + 1);
        assert!(writes_into(&lanes, 0x800000, 1));
        let job = lanes.start().unwrap();
        assert_eq!(job.seq, GROUP_SIZE as u64);
        lanes.finish(1, job.seq, job.staging, Ok(()));
        assert!(!writes_into(&lanes, 0x800000, 1));
        assert!(writes_into(&lanes, 0x1000, 1));
    }

    #[test]
    fn oversized_two_stage_inflates_share_staging_even_for_borrowed_sources() {
        let request = Request {
            options: OPT_ZLIB | 2,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 1 << 20,
            source: std::ptr::null(),
            offset: 0,
            source_size: 1 << 20,
            intermediate_size: 12 << 20,
            tag: 0,
            name: std::ptr::null(),
        };
        assert_eq!(staging_charge(&request, false), 13 << 20);
        assert_eq!(staging_charge(&Request { options: OPT_ZLIB, ..request }, false), 1 << 20);
        assert_eq!(staging_charge(&Request { options: 2, ..request }, false), 1 << 20);
        assert_eq!(staging_charge(&Request { intermediate_size: 8 << 20, ..request }, false), 1 << 20);
        let borrowed = Request { options: request.options | OPT_MEMORY_SOURCE, ..request };
        assert_eq!(staging_charge(&borrowed, true), 12 << 20);
        let mut lanes = Lanes::new(false);
        lanes.staging = 8 << 20;
        lanes.lanes.insert(1, Lane::new(0, 8, false));
        for req in [borrowed, request] {
            lanes.lanes[&1].hold(Command::Read(QueuedRead::fixture(req)));
        }
        lanes.submit(1);
        let first = lanes.start().unwrap();
        assert_eq!(first.staging, 12 << 20);
        assert!(lanes.start().is_none());
        lanes.finish(1, first.seq, first.staging, Err(E_OUTOFMEMORY));
        let next = lanes.start().unwrap();
        assert_eq!(next.staging, 13 << 20);
        lanes.finish(1, next.seq, next.staging, Ok(()));
        assert_eq!(lanes.staged, 0);
    }

    #[test]
    fn bypass_counts_only_actual_starts_then_waits_for_drain() {
        let mut lanes = Lanes::new(true);
        lanes.staging = 16;
        lanes.allow_bypass = true;
        lanes.lanes.insert(1, Lane::new(1, 16, true));
        lanes.lanes.insert(2, Lane::new(0, 16, true));
        push(&mut lanes, 2, 10);
        let hold = lanes.start().unwrap();
        push(&mut lanes, 1, 20);
        for _ in 0..10 {
            assert!(lanes.start().is_none());
        }
        for _ in 0..MAX_HOL_BYPASS {
            push(&mut lanes, 2, 4);
            let job = lanes.start().unwrap();
            assert_eq!(job.lane, 2);
            lanes.finish(2, job.seq, job.staging, Ok(()));
        }
        push(&mut lanes, 2, 4);
        assert!(lanes.start().is_none());
        lanes.finish(2, hold.seq, hold.staging, Ok(()));
        let large = lanes.start().unwrap();
        assert_eq!((large.lane, lanes.staged), (1, 20));
        assert_eq!(lanes.lanes[&1].bypasses, 0);
    }

    #[test]
    fn grouped_destinations_follow_the_live_fifo() {
        let mut ranges = Destinations::default();
        for n in 0..96 {
            ranges.push(Some((n * 100, 8)));
        }
        for _ in 0..33 {
            ranges.pop_front();
        }
        let mut scanned = Vec::new();
        assert!(!ranges.any(63, 3100, 3101, |_| panic!("retired group")));
        assert!(ranges.any(63, 6404, 6405, |group| {
            scanned.push(group.clone());
            group.contains(&31)
        }));
        assert_eq!(scanned, vec![31..63]);
        ranges.clear();
        assert_eq!(ranges.len, 0);
    }

    #[test]
    fn overflow_stays_below_normal_on_shared_cpus() {
        let pace = Pace {
            base: BURST_PRIORITY,
            overflow: true,
            adaptive: true,
            many_threads: false,
            guard: false,
        };
        assert_eq!(pace.for_read(true, false), BURST_PRIORITY);
        assert_eq!(pace.for_read(true, true), BURST_PRIORITY);
        assert_eq!(
            Pace {
                many_threads: true,
                ..pace
            }
            .for_read(true, false),
            NORMAL_PRIORITY
        );
    }

    #[test]
    fn priority_guard_is_limited_to_the_automatic_shared_pool() {
        assert!(starvation_guard(None, 12, 0, false));
        assert!(starvation_guard(Some("1"), 8, 0, false));
        for off in ["0", " off ", "FALSE", "no"] {
            assert!(!starvation_guard(Some(off), 12, 0, false));
        }
        assert!(!starvation_guard(None, 13, 0, false));
        assert!(!starvation_guard(None, 12, 4, false));
        assert!(!starvation_guard(None, 12, 0, true));
        for (class, ms, urgent) in [(1, 24, false), (1, 25, true), (2, 7, false), (2, 8, true), (3, 8, true)] {
            let age = std::time::Duration::from_millis(ms);
            assert_eq!(is_urgent(class, age), urgent);
            for slot in 0..4 {
                let overflow = slot >= 2;
                let base = if overflow { BURST_PRIORITY } else { NORMAL_PRIORITY };
                let pace = Pace {
                    base,
                    overflow,
                    adaptive: true,
                    many_threads: false,
                    guard: guard_reader(overflow, slot, 2),
                };
                let pressed = is_pressed(overflow, 32, age);
                let escape = urgent && matches!(slot, 0 | 2);
                assert_eq!(pace.for_read(pressed, is_urgent(class, age)), base + i32::from(escape));
                assert_eq!(
                    Pace {
                        adaptive: false,
                        ..pace
                    }
                    .for_read(pressed, is_urgent(class, age)),
                    base
                );
            }
        }
        let first = Pace {
            base: NORMAL_PRIORITY,
            overflow: false,
            adaptive: true,
            many_threads: false,
            guard: true,
        };
        let idle = std::time::Duration::ZERO;
        assert_eq!(first.for_read(is_pressed(false, 1, idle), is_urgent(3, idle)), NORMAL_PRIORITY);
        assert_eq!(first.for_read(is_pressed(false, 32, idle), is_urgent(3, idle)), NORMAL_PRIORITY);
        assert!(first.holds_escape(ABOVE_NORMAL_PRIORITY));
        assert!(!first.holds_escape(NORMAL_PRIORITY));
        assert!(!Pace { guard: false, ..first }.holds_escape(ABOVE_NORMAL_PRIORITY));
    }

    #[test]
    fn aged_high_backlog_boosts_the_primary_and_first_helper() {
        let mut lanes = Lanes::new(false);
        lanes.primary_workers = 2;
        lanes.burst_threshold = Some(4);
        lanes.lanes.insert(1, Lane::new(1, 16, false));
        for _ in 0..8 {
            push(&mut lanes, 1, 4096);
            lanes.lanes.get_mut(&1).unwrap().reads.back_mut().unwrap().3 -= std::time::Duration::from_millis(50);
        }
        for slot in [0, 2] {
            let overflow = slot == 2;
            let job = lanes.start_as(overflow, None).unwrap();
            assert!(job.pressed && job.urgent);
            let pace = Pace {
                base: if overflow { BURST_PRIORITY } else { NORMAL_PRIORITY },
                overflow,
                adaptive: true,
                many_threads: false,
                guard: guard_reader(overflow, slot, 2),
            };
            let raised = if overflow { NORMAL_PRIORITY } else { ABOVE_NORMAL_PRIORITY };
            assert_eq!(pace.for_read(job.pressed, job.urgent), raised);
            lanes.finish_as(job.burst, job.lane, job.seq, job.staging, job.compressed, Ok(()));
        }
    }

    fn barrier(lanes: &mut Lanes, id: u64) -> Status {
        let statuses = StatusArray::new(1, lanes.barrier_first);
        assert!(statuses.begin(0));
        let array: Array =
            Instance::create(Object::new("dstorage status array", &STATUS_ARRAY_METHODS), statuses).cast();
        let status = || Status { array, index: 0, submitted: SubmitTime::now(), at: std::time::Instant::now() };
        let watched = status();
        add_object_ref(array);
        lanes.lanes[&id].hold(Command::Status(status()));
        lanes.submit(id);
        watched
    }

    fn real_time_lanes(reads: usize, barrier_first: bool) -> (Lanes, Status) {
        let mut lanes = Lanes::new(true);
        lanes.barrier_first = barrier_first;
        for id in [1, 2] {
            lanes.lanes.insert(id, Lane::new(2, 128, true));
        }
        push(&mut lanes, 1, 32);
        for _ in 0..reads {
            push(&mut lanes, 2, 32);
        }
        let status = barrier(&mut lanes, 2);
        (lanes, status)
    }

    fn end(lanes: &mut Lanes, job: &Job, result: Result<(), HRESULT>) {
        lanes.finish(job.lane, job.seq, job.staging, result);
    }

    #[test]
    fn a_status_is_timed_from_its_first_pending_poll_across_reuse() {
        let statuses = StatusArray::new(1, true);
        assert_eq!(statuses.result(0, || unreachable!()), S_OK);
        assert_eq!(statuses.result(1, || unreachable!()), E_INVALIDARG);
        assert!(!statuses.begin(1));
        assert!(statuses.begin(0));
        assert_eq!(statuses.first_poll(0), None);
        let late = statuses.result(0, || {
            statuses.entries[0].store(S_OK, Ordering::Release);
            assert!(statuses.begin(0));
            10
        });
        assert_eq!((late, statuses.first_poll(0)), (E_PENDING, None));
        assert_eq!(statuses.result(0, || 20), E_PENDING);
        assert_eq!(statuses.result(0, || unreachable!()), E_PENDING);
        assert_eq!(statuses.first_poll(0), Some(20));
        statuses.entries[0].store(E_HANDLE_EOF, Ordering::Release);
        assert_eq!(statuses.result(0, || unreachable!()), E_HANDLE_EOF);
        let untimed = StatusArray::new(1, false);
        assert!(untimed.begin(0));
        assert_eq!(untimed.result(0, || unreachable!()), E_PENDING);
        assert_eq!(untimed.first_poll(0), None);
        assert!(poll_clock_us() > 0);
    }

    #[test]
    fn only_the_last_reads_of_a_barrier_polled_for_long_go_first() {
        for (barrier_first, polled, reads, age, expected) in [
            (false, true, 1, BARRIER_AGE_US, 1),
            (true, false, 1, BARRIER_AGE_US, 1),
            (true, true, BARRIER_TAIL, BARRIER_AGE_US - 1, 1),
            (true, true, BARRIER_TAIL, BARRIER_AGE_US, 2),
            (true, true, BARRIER_TAIL + 1, BARRIER_AGE_US, 1),
        ] {
            let (mut lanes, status) = real_time_lanes(reads, barrier_first);
            push(&mut lanes, 2, 32);
            assert_eq!(status.first_poll(), None);
            if polled {
                assert!(!is_complete(status.array, 0));
            }
            let now = status.first_poll().unwrap_or(0) + age;
            let job = lanes.start_at(false, None, || now).unwrap();
            assert_eq!(job.lane, expected);
            assert_eq!(lanes.barrier_turns, u8::from(expected == 2));
        }
        for class in 0..REALTIME_CLASS {
            let (mut lanes, status) = real_time_lanes(1, true);
            lanes.lanes.get_mut(&1).unwrap().class = class;
            lanes.clock[REALTIME_CLASS] = 1;
            assert!(!is_complete(status.array, 0));
            assert_eq!(lanes.start_at(false, None, || unreachable!()).unwrap().lane, 1);
        }
    }

    #[test]
    fn real_time_queues_go_in_the_order_the_title_filled_them() {
        for (in_order, expected) in [(false, [1, 2, 3, 3, 2, 3, 1, 1]), (true, [1, 1, 1, 2, 2, 3, 3, 3])] {
            let mut lanes = Lanes::new(true);
            lanes.in_order = in_order;
            for (id, reads, size) in [(1, 3, 96), (2, 2, 32), (3, 3, 16)] {
                lanes.lanes.insert(id, Lane::new(2, 8, true));
                for _ in 0..reads {
                    push(&mut lanes, id, size);
                }
            }
            let served = std::iter::from_fn(|| {
                let job = lanes.start()?;
                let lane = job.lane;
                done(&mut lanes, job);
                Some(lane)
            });
            assert_eq!(served.collect::<Vec<_>>(), expected);
        }
        let mut lanes = Lanes::new(true);
        lanes.in_order = true;
        for (id, size) in [(1, 64), (2, 16)] {
            lanes.lanes.insert(id, Lane::new(1, 8, true));
            push(&mut lanes, id, size);
            push(&mut lanes, id, size);
        }
        assert_eq!([(); 4].map(|()| lanes.start().unwrap().lane), [1, 2, 2, 1]);
    }

    #[test]
    fn the_order_of_sending_is_kept_where_few_readers_serve_a_small_processor() {
        for (ram, threads, ecores, expected) in [
            (16, 8, 0, true),
            (16, 12, 0, true),
            (64, 12, 0, true),
            (16, 16, 0, false),
            (24, 16, 0, false),
            (32, 16, 0, false),
            (64, 16, 0, false),
            (16, 32, 0, false),
            (64, 32, 0, false),
            (16, 16, 4, false),
            (32, 20, 8, false),
        ] {
            let (primary, burst, _) = helped_crew(None, Some(ram), threads, ecores);
            let on = [None, Some("0"), Some("1"), Some("")].map(|asked| in_order_for(asked, threads, primary + burst));
            assert_eq!(on, [expected, false, true, expected], "{ram} GB, {threads} threads");
        }
    }

    #[test]
    fn a_real_time_queue_the_title_asks_about_goes_at_once_three_turns_in_four() {
        for (in_order, both, expected) in
            [(false, false, [1, 2, 2, 1, 1]), (true, false, [2, 2, 2, 1, 2]), (true, true, [2, 2, 2, 1, 1])]
        {
            let (mut lanes, status) = real_time_lanes(BARRIER_TAIL + 8, true);
            (lanes.in_order, lanes.next_seq) = (in_order, 1_000);
            for _ in 0..4 {
                push(&mut lanes, 1, 16);
            }
            let next_in_order = barrier(&mut lanes, 1);
            assert!(!both || next_in_order.state().result(0, || 10) == E_PENDING);
            assert_eq!(status.state().result(0, || 20), E_PENDING);
            let next = |lanes: &mut Lanes| {
                let job = lanes.start_at(false, None, || 20).unwrap();
                let lane = job.lane;
                done(lanes, job);
                lane
            };
            assert_eq!([(); 5].map(|()| next(&mut lanes)), expected);
        }
    }

    #[test]
    fn a_barrier_leaves_one_real_time_turn_in_four_to_the_other_queues() {
        let (mut lanes, status) = real_time_lanes(8, true);
        assert_eq!(status.state().result(0, || 20), E_PENDING);
        let polled = 20 + BARRIER_AGE_US;
        for expected in [2, 2, 2, 1] {
            let job = lanes.start_at(false, None, || polled).unwrap();
            assert_eq!(job.lane, expected);
            assert_eq!(lanes.lane_now[REALTIME_CLASS], 0);
            end(&mut lanes, &job, Ok(()));
        }
        assert_eq!((lanes.lanes[&2].clock, lanes.clock[REALTIME_CLASS], lanes.barrier_turns), (96, 128, 0));
        push(&mut lanes, 1, 32);
        lanes.lanes.get_mut(&1).unwrap().bypasses = MAX_HOL_BYPASS;
        assert_eq!(lanes.start_at(false, None, || unreachable!()).unwrap().lane, 1);

        let (mut lanes, status) = real_time_lanes(8, true);
        assert_eq!(status.state().result(0, || 20), E_PENDING);
        lanes.lanes.insert(3, Lane::new(1, 8, true));
        for _ in 0..4 {
            push(&mut lanes, 3, 3);
        }
        for expected in [2, 3, 3, 2, 3, 2, 3, 1] {
            let job = lanes.start_at(false, None, || polled).unwrap();
            assert_eq!(job.lane, expected);
            end(&mut lanes, &job, Ok(()));
        }
        assert_eq!(lanes.barrier_turns, 0);
    }

    #[test]
    fn a_barrier_never_takes_the_place_of_a_staging_bypass_nor_of_a_waited_on_queue() {
        for (sizes, expected) in [([64, 16, 16], 2), ([16, 16, 64], 1)] {
            let mut lanes = Lanes::new(true);
            (lanes.barrier_first, lanes.allow_bypass) = (true, true);
            (lanes.barrier_turns, lanes.staging, lanes.staged) = (2, 64, 32);
            for (id, size) in [1, 2, 3].into_iter().zip(sizes) {
                lanes.lanes.insert(id, Lane::new(2, 8, true));
                push(&mut lanes, id, size);
            }
            let status = barrier(&mut lanes, 3);
            assert!(!is_complete(status.array, 0));
            assert_eq!(lanes.start_at(false, None, || u64::MAX).unwrap().lane, expected);
            assert_eq!(lanes.staged, 48);
            assert_eq!(lanes.lanes[&1].bypasses, usize::from(expected == 2));
            assert_eq!(lanes.barrier_turns, if expected == 2 { 2 } else { 0 });
        }
        let (mut lanes, status) = real_time_lanes(1, true);
        lanes.limit = DecodeLimit::Across(2);
        assert!(!is_complete(status.array, 0));
        assert!(lanes.wait_on(1));
        assert_eq!(lanes.start_at(false, None, || u64::MAX).unwrap().lane, 1);
    }

    #[test]
    fn the_barrier_polled_first_goes_first_and_keeps_its_first_failure() {
        let (mut lanes, status) = real_time_lanes(2, true);
        push(&mut lanes, 2, 32);
        lanes.lanes.insert(3, Lane::new(2, 8, true));
        push(&mut lanes, 3, 32);
        let older = barrier(&mut lanes, 3);
        assert_eq!(older.state().result(0, || 10), E_PENDING);
        assert_eq!(status.state().result(0, || 20), E_PENDING);
        let next = |lanes: &mut Lanes| lanes.start_at(false, None, || 20 + BARRIER_AGE_US).unwrap();
        let other = next(&mut lanes);
        assert_eq!(other.lane, 3);
        end(&mut lanes, &other, Ok(()));
        assert_eq!(get_hresult(older.array, 0), S_OK);
        let (a, b) = (next(&mut lanes), next(&mut lanes));
        assert_eq!((a.lane, b.lane), (2, 2));
        assert!(a.seq < b.seq);
        assert!(lanes.polled_barrier(None, &[], |_| true, || u64::MAX).is_none());
        assert_eq!(next(&mut lanes).lane, 1);
        end(&mut lanes, &b, Err(E_INVALIDARG));
        assert!(!is_complete(status.array, 0));
        end(&mut lanes, &a, Err(E_HANDLE_EOF));
        assert_eq!(get_hresult(status.array, 0), E_HANDLE_EOF);
        assert_eq!(lanes.lanes[&2].reads.len(), 1);
    }

    #[test]
    fn a_late_read_is_landed_at_the_priority_it_was_raised_to() {
        let first =
            Pace { base: NORMAL_PRIORITY, overflow: false, adaptive: true, many_threads: false, guard: true };
        let landing = |pace: Pace, current: i32, keep: bool, staged: bool, refused: bool| {
            let steps = std::cell::RefCell::new(Vec::new());
            let left = pace.before_landing(
                current,
                keep,
                staged,
                |priority| {
                    steps.borrow_mut().push(Some(priority));
                    !refused
                },
                || steps.borrow_mut().push(None),
            );
            (left, steps.into_inner())
        };
        let (base, raised) = (NORMAL_PRIORITY, ABOVE_NORMAL_PRIORITY);
        for (keep, staged, expected) in [
            (true, true, (raised, vec![Some(base), None, Some(raised)])),
            (true, false, (raised, vec![])),
            (false, true, (base, vec![Some(base), None])),
            (false, false, (base, vec![Some(base)])),
        ] {
            assert_eq!(landing(first, raised, keep, staged, false), expected);
        }
        assert_eq!(landing(first, raised, true, true, true), (raised, vec![Some(base), None]));
        assert_eq!(landing(first, base, true, true, false), (base, vec![None]));
        let many = Pace { many_threads: true, ..first };
        assert_eq!(landing(many, raised, true, true, false), (raised, vec![None]));
        let overflow = Pace { base: BURST_PRIORITY, overflow: true, ..first };
        assert_eq!(landing(overflow, base, true, true, false), (base, vec![None]));
    }
}
