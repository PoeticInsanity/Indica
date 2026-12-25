// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Instant;

use coroq_gpu::diag::turns::Turns;
use coroq_gpu::platform::processors::{Worker, efficient_for, select_for_current_thread};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READONLY, PrefetchVirtualMemory,
    UnmapViewOfFile, WIN32_MEMORY_RANGE_ENTRY,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::read::{FileRef, QueuedRead};
use super::{File, asked_for, cached_pages};

const SWITCH: &str = "COROQ_DSTORAGE_AHEAD";
const PIECE: u64 = 1 << 20;
const PIECES: usize = 64;
const MOST: u64 = 64 << 20;
const BATCHES: usize = 64;
const REFUSED_MOST: u32 = 16;
const NEAR: u64 = 4 << 10;

static WAITING: Mutex<VecDeque<Batch>> = Mutex::new(VecDeque::new());
static SENT: Condvar = Condvar::new();
static LEFT: AtomicU64 = AtomicU64::new(0);
static TOLD: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    *ON.get_or_init(|| asked_for(std::env::var(SWITCH).ok().as_deref()) && start()) && TURNS.on()
}

fn start() -> bool {
    let started = std::thread::Builder::new().name("dstorage ahead".into()).spawn(ask_for_each_batch);
    match &started {
        Ok(_) => tracing::info!(
            "storage: Windows is asked for the pieces of the title's archives as soon as the title sends its reads, \
             {} MB ahead of the workers at most ({SWITCH})",
            MOST >> 20
        ),
        Err(error) => tracing::warn!(%error, "storage: nothing is asked of the disk ahead of the workers ({SWITCH})"),
    }
    started.is_ok()
}

pub(super) struct Asked {
    bytes: u64,
    left: &'static AtomicU64,
    begun: Arc<AtomicUsize>,
}

impl Asked {
    fn of(bytes: u64, left: &'static AtomicU64, begun: &Arc<AtomicUsize>) -> Option<Asked> {
        let room = |now: u64| now.checked_add(bytes).filter(|&then| then <= MOST);
        left.fetch_update(Relaxed, Relaxed, room).ok()?;
        Some(Asked { bytes, left, begun: Arc::clone(begun) })
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.left.fetch_sub(self.bytes, Relaxed);
        self.begun.fetch_add(1, Relaxed);
    }
}

pub(super) struct Place {
    pub(super) file: FileRef,
    pub(super) at: u64,
    pub(super) size: u64,
}

pub(super) struct Batch {
    sent: Instant,
    places: Vec<Place>,
    begun: Arc<AtomicUsize>,
}

impl Batch {
    pub(super) fn of<'a>(reads: impl Iterator<Item = &'a mut QueuedRead>) -> Option<Batch> {
        Batch::within(&LEFT, reads)
    }

    fn within<'a>(left: &'static AtomicU64, reads: impl Iterator<Item = &'a mut QueuedRead>) -> Option<Batch> {
        let begun = Arc::default();
        let places: Vec<_> = reads.filter_map(|read| read.place(|bytes| Asked::of(bytes, left, &begun))).collect();
        (!places.is_empty()).then(|| Batch { sent: Instant::now(), places, begun })
    }

    fn not_begun(mut self) -> Vec<Place> {
        let begun = self.begun.load(Relaxed).min(self.places.len());
        self.places.drain(..begun);
        self.places
    }
}

pub(super) fn ask(batch: Option<Batch>) {
    let Some(batch) = batch else { return };
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let late = if waiting.len() < BATCHES { None } else { waiting.pop_front() };
    waiting.push_back(batch);
    drop(waiting);
    SENT.notify_one();
    drop(late);
}

fn joined(mut places: Vec<Place>) -> Vec<Place> {
    places.sort_unstable_by_key(|place| (place.file.file().generation, place.at));
    places.dedup_by(|next, last| {
        let end = last.at.saturating_add(last.size);
        let near = next.file.file().generation == last.file.file().generation && next.at <= end.saturating_add(NEAR);
        if near {
            last.size = end.max(next.at.saturating_add(next.size)) - last.at;
        }
        near
    });
    places
}

fn next() -> Batch {
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if let Some(batch) = waiting.pop_front() {
            return batch;
        }
        waiting = SENT.wait(waiting).unwrap_or_else(|e| e.into_inner());
    }
}

fn ask_for_each_batch() {
    if let Some(sets) = efficient_for(Worker::Storage) {
        select_for_current_thread(Some(sets));
    }
    let (mut views, mut refused) = (Views::new(PIECES), 0);
    loop {
        let batch = next();
        if refused >= REFUSED_MOST {
            continue;
        }
        let (sent, reads, began) = (batch.sent, batch.places.len(), Instant::now());
        let places = batch.not_begun();
        let late = reads - places.len();
        TOLD[0].fetch_add(reads as u64, Relaxed);
        TOLD[1].fetch_add(late as u64, Relaxed);
        if places.is_empty() {
            continue;
        }
        let bytes: u64 = places.iter().map(|place| place.size).sum();
        let places = joined(places);
        let asked = cached_pages::leave_first(|| views.ask(&places));
        refused = if asked.is_ok() { 0 } else { refused + 1 };
        if let (Err(error), REFUSED_MOST) = (asked, refused) {
            tracing::warn!(%error, "storage: Windows refuses to be asked ahead; the workers read as without {SWITCH}");
        }
        let (waited, took) = (began - sent, began.elapsed());
        TOLD[2].fetch_add(places.len() as u64, Relaxed);
        TOLD[3].fetch_add(bytes, Relaxed);
        TOLD[4].fetch_max(waited.as_micros() as u64, Relaxed);
        TOLD[5].fetch_add(took.as_micros() as u64, Relaxed);
        TOLD[6].fetch_max(took.as_micros() as u64, Relaxed);
    }
}

pub(super) fn line() {
    let [reads, late, places, bytes, waited, took, longest] = TOLD.each_ref().map(|told| told.swap(0, Relaxed));
    if reads > 0 {
        let ms = |us: u64| us as f64 / 1e3;
        tracing::info!(
            "storage asked ahead: reads={reads} too_late={late} places={places} mb={:.1} asked_after_ms_longest={:.2} \
             call_ms_all={:.1} call_ms_longest={:.2}",
            bytes as f64 / 1e6,
            ms(waited),
            ms(took),
            ms(longest),
        );
    }
}

#[derive(Default)]
pub(super) struct Archive(OnceLock<Option<Section>>);

struct Section(HANDLE, u64);

unsafe impl Send for Section {}
unsafe impl Sync for Section {}

impl Section {
    fn of(file: &File) -> Option<Section> {
        let len = file.id.as_ref().map(|id| id.size).or_else(|| Some(file.file.metadata().ok()?.len()))?;
        let handle = file.file.as_raw_handle();
        let section = unsafe { CreateFileMappingW(handle, std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null()) };
        (!section.is_null()).then_some(Section(section, len))
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct View {
    file: u64,
    piece: u64,
    base: MEMORY_MAPPED_VIEW_ADDRESS,
    used: u64,
}

impl View {
    fn of(file: u64, section: &Section, piece: u64) -> Option<View> {
        let at = piece * PIECE;
        let len = PIECE.min(section.1.checked_sub(at)?) as usize;
        let base = unsafe { MapViewOfFile(section.0, FILE_MAP_READ, (at >> 32) as u32, at as u32, len) };
        (!base.Value.is_null()).then_some(View { file, piece, base, used: 0 })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.base) };
    }
}

fn parts(at: u64, size: u64, len: u64) -> impl Iterator<Item = (u64, u64, u64)> {
    let end = at.saturating_add(size).min(len);
    std::iter::successors(Some(at), |&at| at.checked_add(PIECE - at % PIECE))
        .take_while(move |&at| at < end)
        .map(move |at| (at / PIECE, at % PIECE, (PIECE - at % PIECE).min(end - at)))
}

struct Views {
    kept: Vec<View>,
    most: usize,
    batches: u64,
}

impl Views {
    fn new(most: usize) -> Views {
        Views { kept: Vec::new(), most, batches: 0 }
    }

    fn base(&mut self, file: &File, section: &Section, piece: u64) -> Option<*mut u8> {
        let known = self.kept.iter().position(|view| view.piece == piece && view.file == file.generation);
        let n = match known {
            Some(n) => n,
            None => {
                self.kept.push(View::of(file.generation, section, piece)?);
                self.kept.len() - 1
            }
        };
        self.kept[n].used = self.batches;
        Some(self.kept[n].base.Value.cast())
    }

    fn ask(&mut self, places: &[Place]) -> std::io::Result<()> {
        self.batches += 1;
        let mut ranges = Vec::with_capacity(places.len() + 8);
        for place in places {
            let file = place.file.file();
            let Some(section) = file.ahead.0.get_or_init(|| Section::of(file)) else { continue };
            for (piece, at, bytes) in parts(place.at, place.size, section.1) {
                if let Some(base) = self.base(file, section, piece) {
                    ranges.push(WIN32_MEMORY_RANGE_ENTRY {
                        VirtualAddress: base.wrapping_add(at as usize).cast(),
                        NumberOfBytes: bytes as usize,
                    });
                }
            }
        }
        let asked = if ranges.is_empty() {
            Err(std::io::ErrorKind::UnexpectedEof.into())
        } else if unsafe { PrefetchVirtualMemory(GetCurrentProcess(), ranges.len(), ranges.as_ptr(), 0) } == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        };
        if self.kept.len() > self.most {
            self.kept.sort_by_key(|view| std::cmp::Reverse(view.used));
            self.kept.truncate(self.most);
        }
        asked
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FILE_METHODS, Instance, OPT_MEMORY_SOURCE, OPT_ZLIB, Object, Request, release};
    use super::*;

    fn opened(name: &str, len: u64) -> (std::path::PathBuf, *mut Instance<File>) {
        let path = std::env::temp_dir().join(format!("coroq-{name}-{}", std::process::id()));
        std::fs::File::create(&path).unwrap().set_len(len).unwrap();
        let state = File::new(std::fs::File::open(&path).unwrap(), None);
        (path, Instance::create(Object::new("dstorage file", &FILE_METHODS), state).cast())
    }

    fn read(file: *mut Instance<File>, options: u64, offset: u64, source_size: u32) -> QueuedRead {
        QueuedRead::new(Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 0,
            source: file.cast(),
            offset,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        })
    }

    #[test]
    fn a_read_is_cut_where_two_pieces_meet_and_never_goes_past_its_file() {
        let told = |at, size, len| parts(at, size, len).collect::<Vec<_>>();
        assert_eq!(told(5, 10, 100), [(0, 5, 10)]);
        assert_eq!(told(PIECE - 4, 10, 1 << 40), [(0, PIECE - 4, 4), (1, 0, 6)]);
        assert_eq!(told(3 * PIECE, 2 * PIECE + 1, 1 << 40), [(3, 0, PIECE), (4, 0, PIECE), (5, 0, 1)]);
        assert_eq!(told(PIECE, PIECE, PIECE + 7), [(1, 0, 7)]);
        for (at, size, len) in [(100, 10, 100), (7, 0, 100), (u64::MAX - 3, 10, 1 << 40)] {
            assert!(told(at, size, len).is_empty(), "{at} {size} {len}");
        }
    }

    #[test]
    fn neighbours_of_one_file_are_asked_for_together() {
        let (paths, files): (Vec<_>, Vec<_>) = ["near", "far"].map(|name| opened(name, 1 << 20)).into_iter().unzip();
        let file = |n: usize| FileRef::to(std::ptr::NonNull::new(files[n]).unwrap());
        let place = |n, at, size| Place { file: file(n), at, size };
        let generation = |file: &*mut Instance<File>| unsafe { &**file }.state.generation;
        let which = |place: &Place| files.iter().position(|file| generation(file) == place.file.file().generation);
        let far = NEAR + 1;
        let told: Vec<_> = joined(vec![
            place(0, 900, 100),
            place(1, 950, 10),
            place(0, 100, 50),
            place(0, 120, 10),
            place(0, 150 + NEAR, 100),
            place(0, 250 + NEAR + far, 7),
        ])
        .iter()
        .map(|place| (which(place).unwrap(), place.at, place.size))
        .collect();
        assert_eq!(told, [(0, 100, 150 + NEAR), (0, 250 + NEAR + far, 7), (1, 950, 10)]);
        for (path, file) in paths.into_iter().zip(files) {
            assert_eq!(unsafe { &*file }.refs.load(Relaxed), 1);
            release(file);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn only_so_much_is_asked_ahead_and_a_read_that_begins_makes_room() {
        static LEFT: AtomicU64 = AtomicU64::new(0);
        let begun = Arc::default();
        let asked = |bytes| Asked::of(bytes, &LEFT, &begun);
        let first = asked(MOST - 10);
        assert!(first.is_some() && asked(11).is_none() && asked(u64::MAX).is_none());
        let second = asked(10);
        assert!(second.is_some());
        drop(first);
        assert_eq!((LEFT.load(Relaxed), begun.load(Relaxed)), (10, 1));
        drop(second);
        assert_eq!((LEFT.load(Relaxed), begun.load(Relaxed)), (0, 2));
    }

    #[test]
    fn the_reads_already_begun_are_not_asked_for() {
        static LEFT: AtomicU64 = AtomicU64::new(0);
        let (path, file) = opened("begun", 1 << 20);
        let mut reads: Vec<_> = (0..4).map(|n| read(file, 0, n * 100, 50 * u32::from(n != 1))).collect();
        let batch = |reads: &mut Vec<QueuedRead>| Batch::within(&LEFT, reads.iter_mut()).unwrap();
        let first = |batch: Batch| batch.not_begun().iter().map(|place| place.at).collect::<Vec<_>>();
        assert_eq!(first(batch(&mut reads)), [0, 200, 300]);
        let sent = batch(&mut reads);
        assert_eq!(LEFT.load(Relaxed), 150);
        reads.drain(..3);
        assert_eq!((first(sent), LEFT.load(Relaxed)), (vec![300], 50));
        let sent = batch(&mut reads);
        drop(reads);
        assert!(first(sent).is_empty() && Batch::within(&LEFT, [].iter_mut()).is_none());
        assert_eq!((LEFT.load(Relaxed), unsafe { &*file }.refs.load(Relaxed)), (0, 1));
        release(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_batch_is_asked_for_and_every_file_is_let_go() {
        static LEFT: AtomicU64 = AtomicU64::new(0);
        let (path, file) = opened("asked-ahead", 4 * PIECE + 100);
        let refs = || unsafe { &*file }.refs.load(Relaxed);
        let mut views = Views::new(2);
        let mut ask = |reads: &[(u64, u64, u32)]| {
            let mut reads: Vec<_> = reads.iter().map(|&(options, at, size)| read(file, options, at, size)).collect();
            let places = Batch::within(&LEFT, reads.iter_mut()).unwrap().not_begun();
            let told = (places.len(), LEFT.load(Relaxed), refs(), views.ask(&places).is_ok());
            let mut kept: Vec<_> = views.kept.iter().map(|view| view.piece).collect();
            kept.sort_unstable();
            (told, kept)
        };
        assert_eq!(ask(&[(OPT_ZLIB, 0, 10), (0, PIECE - 5, 10)]), ((2, 20, 5, true), vec![0, 1]));
        assert_eq!((LEFT.load(Relaxed), refs()), (0, 1));
        let two = ask(&[(0, 4 * PIECE, 1 << 20), (0, PIECE, 0), (0, PIECE, 1)]);
        assert_eq!(two, ((2, (1 << 20) + 1, 6, true), vec![1, 4]));
        assert_eq!(ask(&[(0, 5 * PIECE, 9)]), ((1, 9, 3, false), vec![1, 4]));
        let mut out = [0u8; 4];
        let mut kept = read(out.as_mut_ptr().cast(), OPT_MEMORY_SOURCE, 0, 4);
        assert!(Batch::within(&LEFT, std::iter::once(&mut kept)).is_none());
        drop(views);
        assert_eq!(refs(), 1);
        release(file);
        std::fs::remove_file(path).unwrap();
    }
}
