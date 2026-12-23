// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId};

use super::read::QueuedRead;
use super::{OPT_BCPACK, OPT_MEMORY_SOURCE, OPT_ZLIB, Status, poll_clock_us};

const RECORD: &str = "COROQ_DSTORAGE_RECORD";
const WRITE_EVERY: Duration = Duration::from_millis(100);
const MOST_ROWS: u64 = (1 << 30) / size_of::<Row>() as u64;

pub(super) const MAGIC: u64 = u64::from_le_bytes(*b"COROQDS1");
pub(super) const ZLIB: u8 = 1;
pub(super) const BCPACK: u8 = 2;
pub(super) const FROM_MEMORY: u8 = 4;
pub(super) const TEXTURE: u8 = 8;

pub(super) type Row = [u64; 6];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Kind {
    Queue = 1,
    Submit,
    Read,
    Status,
    Started,
    Ended,
    Polled,
    Seen,
    Written,
    Stood,
    Tick,
}

struct Rows {
    rows: Vec<Row>,
    asked: BTreeMap<(u64, u64), u64>,
}

static ON: AtomicBool = AtomicBool::new(false);
static ROWS: Mutex<Rows> = Mutex::new(Rows::new());

thread_local! {
    static ON_DISK_US: Cell<u64> = const { Cell::new(0) };
    static RAN_US: Cell<u64> = const { Cell::new(0) };
    static CYCLES: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
}

fn cycles() -> (u64, u64) {
    let mut own = 0;
    unsafe {
        QueryThreadCycleTime(GetCurrentThread(), &mut own);
        (own, core::arch::x86_64::_rdtsc())
    }
}

fn head(kind: Kind, flags: u8, lane: u64) -> u64 {
    let thread = unsafe { GetCurrentThreadId() };
    kind as u64 | u64::from(flags) << 8 | (lane & 0xffff) << 16 | u64::from(thread) << 32
}

fn halves(low: u64, high: u64) -> u64 {
    low.min(u64::from(u32::MAX)) | high.min(u64::from(u32::MAX)) << 32
}

impl Rows {
    const fn new() -> Rows {
        Rows { rows: Vec::new(), asked: BTreeMap::new() }
    }

    fn queue(&mut self, at: u64, id: u64, class: usize, desc: (u16, i8, u64), name: &str) {
        let (capacity, priority, source) = desc;
        let mut said = [0u8; 16];
        let len = name.len().min(said.len());
        said[..len].copy_from_slice(&name.as_bytes()[..len]);
        let half = |from: usize| said[from..from + 8].iter().rev().fold(0, |word, &byte| word << 8 | u64::from(byte));
        let told = u64::from(capacity) | u64::from(priority as u8) << 16 | (source & 0xffff_ffff) << 32;
        self.rows.push([head(Kind::Queue, class as u8, id), at, told, half(0), half(8), 0]);
    }

    fn read(&mut self, at: u64, lane: u64, seq: u64, read: &QueuedRead) {
        let request = &read.request;
        let mut flags = 0;
        for (option, flag) in [(OPT_ZLIB, ZLIB), (OPT_BCPACK, BCPACK), (OPT_MEMORY_SOURCE, FROM_MEMORY)] {
            flags |= if request.options & option != 0 { flag } else { 0 };
        }
        flags |= if read.is_for_a_texture() { TEXTURE } else { 0 };
        self.rows.push([
            head(Kind::Read, flags, lane),
            at,
            seq,
            halves(request.source_size.into(), request.destination_size.into()),
            request.offset & 0xffff_ffff_ffff | (read.file_opened() & 0xffff) << 48,
            request.intermediate_size.into(),
        ]);
    }

    fn status(&mut self, at: u64, lane: u64, seq: u64, status: &Status) {
        self.rows.push([head(Kind::Status, 0, lane), at, seq, status.array as u64, status.index.into(), 0]);
    }

    fn begun(&mut self, array: u64, index: u64) {
        self.asked.insert((array, index), 0);
    }

    fn polled(&mut self, at: u64, array: u64, index: u64, pending: bool) {
        let Some(polls) = self.asked.get_mut(&(array, index)) else { return };
        *polls += 1;
        let polls = *polls;
        if !pending {
            self.asked.remove(&(array, index));
            self.rows.push([head(Kind::Seen, 0, 0), at, array, index, polls, 0]);
        } else if polls == 1 {
            self.rows.push([head(Kind::Polled, 0, 0), at, array, index, 0, 0]);
        }
    }
}

fn rows() -> MutexGuard<'static, Rows> {
    ROWS.lock().unwrap_or_else(|e| e.into_inner())
}

#[inline]
pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

pub(super) fn start() {
    let Some(path) = std::env::var_os(RECORD).filter(|path| !path.is_empty() && path != "0") else { return };
    let made = std::fs::File::create(&path)
        .and_then(|file| std::thread::Builder::new().name("coroq-storage-record".into()).spawn(move || write_out(file)));
    if let Err(error) = made {
        tracing::warn!(path = ?path, %error, "storage: the record of the requests could not be made ({RECORD})");
        return;
    }
    ON.store(true, Relaxed);
    tracing::info!(path = ?path, "storage: every request, status and first poll of the title goes to this file ({RECORD})");
}

fn write_out(mut file: std::fs::File) {
    let unix_ms = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |since| since.as_millis() as u64);
    let mut taken = vec![[MAGIC, poll_clock_us(), unix_ms, size_of::<Row>() as u64, 0, 0]];
    let mut written = 0;
    loop {
        let bytes: Vec<u8> = taken.iter().flatten().flat_map(|word| word.to_le_bytes()).collect();
        written += taken.len() as u64;
        taken.clear();
        let error = file.write_all(&bytes).err();
        if error.is_some() || written >= MOST_ROWS {
            ON.store(false, Relaxed);
            tracing::warn!(rows = written, error = error.map(|e| e.to_string()), "storage: the record of the requests ends here ({RECORD})");
            return;
        }
        std::thread::sleep(WRITE_EVERY);
        std::mem::swap(&mut rows().rows, &mut taken);
    }
}

pub(super) fn queue(id: u64, class: usize, desc: (u16, i8, u64), name: &str) {
    if on() {
        rows().queue(poll_clock_us(), id, class, desc, name);
    }
}

pub(super) fn submit(lane: u64, commands: usize, waiting: usize) {
    if on() {
        put(Kind::Submit, 0, lane, [commands as u64, waiting as u64, 0, 0]);
    }
}

pub(super) fn read(lane: u64, seq: u64, read: &QueuedRead) {
    if on() {
        rows().read(poll_clock_us(), lane, seq, read);
    }
}

pub(super) fn status(lane: u64, seq: u64, status: &Status) {
    if on() {
        rows().status(poll_clock_us(), lane, seq, status);
    }
}

pub(super) fn begun(array: u64, index: u32) {
    if on() {
        rows().begun(array, index.into());
    }
}

pub(super) fn polled(array: u64, index: u32, pending: bool) {
    if on() {
        rows().polled(poll_clock_us(), array, index.into(), pending);
    }
}

fn put(kind: Kind, flags: u8, lane: u64, told: [u64; 4]) {
    let [a, b, c, d] = told;
    let head = head(kind, flags, lane);
    rows().rows.push([head, poll_clock_us(), a, b, c, d]);
}

pub(super) fn started(lane: u64, seq: u64, burst: bool, frame: Option<u64>) {
    if on() {
        ON_DISK_US.set(0);
        RAN_US.set(0);
        put(Kind::Started, burst.into(), lane, [seq, frame.unwrap_or(u64::MAX), 0, 0]);
        CYCLES.set(cycles());
    }
}

pub(super) fn ended(lane: u64, seq: u64, failed: bool) {
    if on() {
        let ((own, clock), (own_then, clock_then)) = (cycles(), CYCLES.get());
        let (own, clock) = (own.saturating_sub(own_then), clock.saturating_sub(clock_then));
        put(Kind::Ended, failed.into(), lane, [seq, halves(ON_DISK_US.get(), RAN_US.get()), own, clock]);
    }
}

pub(super) fn on_disk<T>(read: impl FnOnce() -> T) -> T {
    if !on() {
        return read();
    }
    let began = Instant::now();
    let result = read();
    ON_DISK_US.set(ON_DISK_US.get() + began.elapsed().as_micros() as u64);
    result
}

pub(super) fn ran(us: u64) {
    if on() {
        RAN_US.set(us);
    }
}

pub(super) fn written(seq: u64, status: &Status) {
    if on() {
        put(Kind::Written, 0, 0, [seq, status.array as u64, status.index.into(), 0]);
    }
}

pub(super) fn stands() -> u64 {
    if on() { poll_clock_us() } else { 0 }
}

pub(super) fn stood(lane: u64, since: u64, closing: bool) {
    if since != 0 && on() {
        put(Kind::Stood, closing.into(), lane, [since, 0, 0, 0]);
    }
}

pub(super) fn tick(began: bool) {
    if on() {
        put(Kind::Tick, began.into(), 0, [0; 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(row: &Row) -> (u8, u8, u16) {
        (row[0] as u8, (row[0] >> 8) as u8, (row[0] >> 16) as u16)
    }

    #[test]
    fn a_status_is_noted_when_first_asked_for_and_when_first_seen_done() {
        let mut rows = Rows::new();
        rows.polled(1, 7, 0, true);
        assert!(rows.rows.is_empty(), "a status with nothing sent for it is left out");
        rows.begun(7, 0);
        for at in 2..6 {
            rows.polled(at, 7, 0, true);
        }
        rows.polled(9, 7, 0, false);
        rows.polled(10, 7, 0, false);
        rows.begun(7, 0);
        rows.polled(11, 7, 0, false);
        let told: Vec<_> = rows.rows.iter().map(|row| (said(row).0, row[1], row[4])).collect();
        assert_eq!(told, [(Kind::Polled as u8, 2, 0), (Kind::Seen as u8, 9, 5), (Kind::Seen as u8, 11, 1)]);
    }

    #[test]
    fn a_queue_keeps_its_class_capacity_and_name() {
        let mut rows = Rows::new();
        rows.queue(3, 5, 2, (1024, -1, 1), "a queue with a long name");
        let row = rows.rows[0];
        assert_eq!(said(&row), (Kind::Queue as u8, 2, 5));
        assert_eq!((row[1], row[2] & 0xffff, (row[2] >> 16) as u8 as i8, row[2] >> 32), (3, 1024, -1, 1));
        let name: Vec<u8> = row[3].to_le_bytes().into_iter().chain(row[4].to_le_bytes()).collect();
        assert_eq!(name, b"a queue with a l");
        assert_eq!(halves(5, u64::MAX), 5 | 0xffff_ffff << 32);
    }
}
