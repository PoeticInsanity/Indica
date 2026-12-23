// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io::{BufWriter, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU8, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

const APART: f64 = (256 << 10) as f64;

const FRAMES: usize = 24;
const SITES: usize = 1 << 14;
const PROBES: usize = 64;

const BUCKETS: usize = 1 << 16;
const WAYS: usize = 8;
const SEEN: usize = 1 << 22;

const TITLE: u64 = 1;

const EVERY: Duration = Duration::from_secs(10);

const PAGE: usize = 4096;
const PART: usize = 64 << 10;
const PARTS: usize = 16;
const AT_ONCE: usize = 4096;

#[repr(C)]
struct Site {
    hash: AtomicU64,
    depth: AtomicUsize,
    frames: [AtomicUsize; FRAMES],
    bytes: AtomicI64,
    blocks: AtomicI64,
    made: AtomicU64,
}

#[repr(C)]
struct Sample {
    at: AtomicUsize,
    what: AtomicU64,
}

#[repr(C)]
struct Tables {
    seen: [AtomicU8; SEEN],
    samples: [[Sample; WAYS]; BUCKETS],
    sites: [Site; SITES],
    lost: AtomicU64,
}

static TABLES: OnceLock<Option<&'static Tables>> = OnceLock::new();

thread_local! {
    static LEFT: Cell<f64> = const { Cell::new(-1.0) };
    static SEED: Cell<u64> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn draw() -> f64 {
    let mut seed = SEED.get();
    if seed == 0 {
        let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        seed = (u64::from(thread) << 32 | 0x9E37_79B9) ^ unsafe { std::arch::x86_64::_rdtsc() } | 1;
    }
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    SEED.set(seed);
    let even = ((seed >> 11) + 1) as f64 / (1u64 << 53) as f64;
    -even.ln() * APART
}

fn met(size: usize) -> bool {
    let mut left = LEFT.get();
    if left < 0.0 {
        left = draw();
    }
    left -= size as f64;
    let met = left <= 0.0;
    LEFT.set(if met { draw() } else { left });
    met
}

fn stands_for(size: usize) -> (i64, i64) {
    let chance = -(-(size as f64) / APART).exp_m1();
    ((size as f64 / chance) as i64, ((1.0 / chance) * 1000.0) as i64)
}

fn spread(at: usize) -> u64 {
    (at as u64 >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn hashed(frames: &[usize]) -> u64 {
    let hash = frames.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &f| (h ^ f as u64).wrapping_mul(0x0000_0100_0000_01B3));
    hash.max(TITLE + 1)
}

impl Tables {
    fn new() -> Option<&'static Tables> {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        let at =
            unsafe { VirtualAlloc(std::ptr::null(), size_of::<Tables>(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        unsafe { at.cast::<Tables>().as_ref() }
    }

    fn site(&self, hash: u64, frames: &[usize]) -> Option<usize> {
        let first = (hash % SITES as u64) as usize;
        for i in (0..PROBES).map(|n| (first + n) % SITES) {
            let site = &self.sites[i];
            match site.hash.compare_exchange(0, hash, AcqRel, Acquire) {
                Ok(_) => {
                    for (kept, &frame) in site.frames.iter().zip(frames) {
                        kept.store(frame, Relaxed);
                    }
                    site.depth.store(frames.len().min(FRAMES) + 1, Release);
                    return Some(i);
                }
                Err(there) if there == hash => return Some(i),
                Err(_) => {}
            }
        }
        None
    }

    fn keep(&self, at: usize, size: usize, hash: u64, frames: &[usize]) {
        let kept = self.site(hash, frames).filter(|&site| {
            let bucket = &self.samples[(spread(at) >> 48) as usize % BUCKETS];
            bucket.iter().any(|sample| {
                let free = sample.at.load(Relaxed) == 0 && sample.at.compare_exchange(0, at, AcqRel, Relaxed).is_ok();
                if free {
                    sample.what.store((size as u64) << 16 | site as u64, Release);
                }
                free
            })
        });
        let Some(site) = kept else {
            self.lost.fetch_add(1, Relaxed);
            return;
        };
        self.seen[(spread(at) >> 40) as usize % SEEN].fetch_add(1, Relaxed);
        let (bytes, blocks) = stands_for(size);
        let site = &self.sites[site];
        site.bytes.fetch_add(bytes, Relaxed);
        site.blocks.fetch_add(blocks, Relaxed);
        site.made.fetch_add(bytes as u64, Relaxed);
    }

    fn leave(&self, at: usize) {
        let seen = &self.seen[(spread(at) >> 40) as usize % SEEN];
        if seen.load(Relaxed) == 0 {
            return;
        }
        let bucket = &self.samples[(spread(at) >> 48) as usize % BUCKETS];
        let Some(sample) = bucket.iter().find(|sample| sample.at.load(Acquire) == at) else { return };
        let what = sample.what.load(Acquire);
        sample.at.store(0, Release);
        seen.fetch_sub(1, Relaxed);
        let (bytes, blocks) = stands_for((what >> 16) as usize);
        let site = &self.sites[(what & 0xFFFF) as usize];
        site.bytes.fetch_sub(bytes, Relaxed);
        site.blocks.fetch_sub(blocks, Relaxed);
    }

    fn in_ram(&self) -> Vec<i64> {
        let (mut pages, mut whose) = (Vec::new(), Vec::new());
        for sample in self.samples.iter().flatten() {
            let (at, what) = (sample.at.load(Acquire), sample.what.load(Acquire));
            let size = (what >> 16) as usize;
            if at == 0 || size == 0 {
                continue;
            }
            let parts = size.div_ceil(PART).min(PARTS);
            let each = stands_for(size).0 / parts as i64;
            pages.extend((0..parts).map(|n| (at + size / parts * n) & !(PAGE - 1)));
            whose.resize(pages.len(), ((what & 0xFFFF) as usize, each));
        }
        let mut held = vec![0; SITES];
        for (pages, whose) in pages.chunks(AT_ONCE).zip(whose.chunks(AT_ONCE)) {
            let there = crate::memory::census::in_ram(pages).unwrap_or_default();
            for (&(site, bytes), _) in whose.iter().zip(there).filter(|&(_, there)| there) {
                held[site] += bytes;
            }
        }
        held
    }
}

#[inline(never)]
pub(crate) fn took(at: *mut u8, size: usize, title: bool) {
    if size == 0 || !met(size) || BUSY.replace(true) {
        return;
    }
    if let Some(Some(tables)) = TABLES.get() {
        if title {
            tables.keep(at as usize, size, TITLE, &[]);
        } else {
            let mut frames = [std::ptr::null_mut(); FRAMES];
            let n = unsafe {
                windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace(
                    1,
                    FRAMES as u32,
                    frames.as_mut_ptr(),
                    std::ptr::null_mut(),
                )
            };
            let frames = frames.map(|f| f as usize);
            let frames = &frames[..usize::from(n)];
            tables.keep(at as usize, size, hashed(frames), frames);
        }
    }
    BUSY.set(false);
}

#[inline(never)]
pub(crate) fn gave(at: *mut u8) {
    if let Some(Some(tables)) = TABLES.get() {
        tables.leave(at as usize);
    }
}

fn file(value: Option<OsString>) -> Option<OsString> {
    value.filter(|v| !v.is_empty() && v != "0")
}

fn of_process(mut file: OsString, id: Option<u32>) -> OsString {
    if let Some(id) = id {
        file.push(format!(".{id}"));
    }
    file
}

pub(crate) fn begin(process: Option<u32>) {
    let Some(path) = file(std::env::var_os("COROQ_HEAP_SITES")).map(|f| of_process(f, process)) else { return };
    if cfg!(feature = "diagnostics") {
        tracing::warn!("engine heap: this engine counts its blocks another way; what holds them is not told (COROQ_HEAP_SITES)");
        return;
    }
    let made = std::fs::File::create(&path).and_then(|file| {
        let tables = TABLES.get_or_init(Tables::new).ok_or(std::io::ErrorKind::OutOfMemory)?;
        std::thread::Builder::new()
            .name("coroq-heap-sites".to_owned())
            .spawn(move || Book::new(tables, BufWriter::with_capacity(1 << 20, file)).keep_writing())
    });
    match made {
        Ok(_) => {
            crate::out_of_memory::note_sites();
            tracing::info!(
                file = %std::path::Path::new(&path).display(),
                "engine heap: what holds it goes to this file every {} s, by the place in the program that asked, one \
                 block in 256 KB looked at (COROQ_HEAP_SITES)",
                EVERY.as_secs()
            );
        }
        Err(e) => tracing::warn!(error = %e, "engine heap: what holds it cannot be written (COROQ_HEAP_SITES)"),
    }
}

struct Book<W: Write> {
    tables: &'static Tables,
    out: W,
    began: Instant,
    told: Vec<bool>,
    modules: BTreeMap<usize, (usize, usize)>,
    outside: HashMap<usize, String>,
}

impl<W: Write> Book<W> {
    fn new(tables: &'static Tables, out: W) -> Self {
        Self {
            tables,
            out,
            began: Instant::now(),
            told: vec![false; SITES],
            modules: BTreeMap::new(),
            outside: HashMap::new(),
        }
    }

    fn keep_writing(mut self) {
        loop {
            std::thread::sleep(EVERY);
            if let Err(e) = self.look() {
                tracing::warn!(error = %e, "engine heap: what holds it could not be written; it ends here (COROQ_HEAP_SITES)");
                return;
            }
        }
    }

    fn look(&mut self) -> std::io::Result<()> {
        let (private, resident) = process();
        let handed = crate::out_of_memory::engine_heap_bytes().unwrap_or(0);
        let arenas = super::mimalloc_commit().map_or(0, |(now, _)| now);
        let live: Vec<(usize, i64, i64, u64)> = self
            .tables
            .sites
            .iter()
            .enumerate()
            .filter(|(_, site)| site.depth.load(Acquire) != 0)
            .map(|(i, site)| (i, site.bytes.load(Relaxed), site.blocks.load(Relaxed), site.made.load(Relaxed)))
            .collect();
        for &(i, ..) in &live {
            if !std::mem::replace(&mut self.told[i], true) {
                self.tell(i)?;
            }
        }
        writeln!(
            self.out,
            "look,{},{handed},{arenas},{private},{resident},{}",
            self.began.elapsed().as_millis(),
            self.tables.lost.load(Relaxed)
        )?;
        let in_ram = self.tables.in_ram();
        for (i, bytes, blocks, made) in live {
            if bytes != 0 || made >= 1 << 20 {
                writeln!(self.out, "live,{i},{bytes},{},{made},{}", blocks / 1000, in_ram[i])?;
            }
        }
        self.out.flush()
    }

    fn tell(&mut self, i: usize) -> std::io::Result<()> {
        let site = &self.tables.sites[i];
        if site.hash.load(Acquire) == TITLE {
            return writeln!(self.out, "site,{i},title");
        }
        let depth = site.depth.load(Acquire) - 1;
        let mut line = format!("site,{i}");
        for frame in &site.frames[..depth] {
            let at = frame.load(Relaxed);
            line.push(',');
            line.push_str(&self.place(at)?);
        }
        writeln!(self.out, "{line}")
    }

    fn place(&mut self, at: usize) -> std::io::Result<String> {
        let known = self.modules.range(..=at).next_back().filter(|&(&base, &(_, size))| at < base + size);
        if let Some((&base, &(number, _))) = known {
            return Ok(format!("{number}+{:x}", at - base));
        }
        if let Some(said) = self.outside.get(&at) {
            return Ok(said.clone());
        }
        let Some((base, size, name)) = module_of(at) else {
            let said = format!("?{at:x}");
            self.outside.insert(at, said.clone());
            return Ok(said);
        };
        let number = self.modules.len();
        self.modules.insert(base, (number, size));
        writeln!(self.out, "module,{number},{base:x},{size:x},{name}")?;
        Ok(format!("{number}+{:x}", at - base))
    }
}

fn module_of(at: usize) -> Option<(usize, usize, String)> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32GetModuleInformation, MODULEINFO};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut module = std::ptr::null_mut();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    if unsafe { GetModuleHandleExW(flags, at as *const u16, &mut module) } == 0 || module.is_null() {
        return None;
    }
    let mut info = MODULEINFO::default();
    let sized = unsafe { K32GetModuleInformation(GetCurrentProcess(), module, &mut info, size_of::<MODULEINFO>() as u32) };
    let mut name = [0u16; 520];
    let n = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
    let name = String::from_utf16_lossy(&name[..n]);
    let name = name.rsplit('\\').next().unwrap_or_default().to_owned();
    (sized != 0).then_some((module as usize, info.SizeOfImage as usize, name))
}

fn process() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (c.PagefileUsage as u64, c.WorkingSetSize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(tables: &Tables) -> (i64, i64) {
        tables.sites.iter().fold((0, 0), |(bytes, blocks), site| {
            (bytes + site.bytes.load(Relaxed), blocks + site.blocks.load(Relaxed))
        })
    }

    fn near(told: i64, real: i64, percent: i64) -> bool {
        (told - real).abs() * 100 <= real * percent
    }

    #[test]
    fn what_a_place_holds_is_told_within_a_tenth_whatever_the_size_of_its_blocks() {
        for size in [48usize, 4 << 10, 300 << 10, 6 << 20] {
            let tables = Tables::new().expect("the tables");
            let blocks = (1usize << 30) / size;
            let at = |n: usize| 0x1_0000_0000 + n * size.next_multiple_of(16);
            for n in 0..blocks {
                if met(size) {
                    tables.keep(at(n), size, hashed(&[size]), &[size]);
                }
            }
            assert_eq!(tables.lost.load(Relaxed), 0, "blocks of {size}: samples without a place");
            let (bytes, told) = held(tables);
            assert!(near(bytes, (blocks * size) as i64, 10), "blocks of {size}: {bytes} bytes told");
            assert!(near(told / 1000, blocks as i64, 10), "blocks of {size}: {told} thousandths told of {blocks}");
            for n in 0..blocks {
                tables.leave(at(n));
            }
            assert_eq!(held(tables), (0, 0), "blocks of {size}: something stays once all are given back");
        }
    }

    #[test]
    fn two_places_stay_apart_and_a_place_keeps_its_way_there() {
        let tables = Tables::new().expect("the tables");
        let ways = [vec![1usize, 2, 3], vec![1, 2, 4]];
        for (n, way) in ways.iter().enumerate() {
            tables.keep(0x1000 * (n + 1), 1 << 20, hashed(way), way);
        }
        let kept: Vec<Vec<usize>> = tables
            .sites
            .iter()
            .filter(|site| site.depth.load(Relaxed) > 0)
            .map(|site| site.frames[..site.depth.load(Relaxed) - 1].iter().map(|f| f.load(Relaxed)).collect())
            .collect();
        assert_eq!(kept.len(), 2);
        assert!(ways.iter().all(|way| kept.contains(way)), "{kept:?}");
    }

    #[test]
    fn the_file_names_the_module_of_a_place_once_and_says_how_much_it_holds() {
        let tables = Tables::new().expect("the tables");
        let here = held as *const () as usize;
        tables.keep(0x1000, 32 << 20, hashed(&[here, here + 1]), &[here, here + 1]);
        tables.keep(0x2000, 32 << 20, TITLE, &[]);
        let mut book = Book::new(tables, Vec::new());
        book.look().expect("written");
        book.look().expect("written");
        let text = String::from_utf8(book.out).expect("plain text");
        let count = |start: &str| text.lines().filter(|l| l.starts_with(start)).count();
        assert_eq!((count("module,"), count("site,"), count("look,"), count("live,")), (1, 2, 2, 4), "{text}");
        assert!(text.lines().any(|l| l.starts_with("site,") && l.ends_with(",title")), "{text}");
    }

    #[test]
    fn a_place_is_told_with_what_it_has_in_ram() {
        const BLOCK: usize = 8 << 20;
        let tables = Tables::new().expect("the tables");
        let blocks = [vec![1u8; BLOCK], vec![1u8; BLOCK]];
        for (n, block) in blocks.iter().enumerate() {
            tables.keep(block.as_ptr() as usize, BLOCK, hashed(&[n + 1]), &[n + 1]);
        }
        let told = || -> i64 { tables.in_ram().iter().sum() };
        assert!(near(told(), 2 * BLOCK as i64, 1), "{} bytes told in RAM", told());
        let first = blocks[1].as_ptr() as usize & !(PAGE - 1);
        let pages: Vec<usize> = (first..first + BLOCK).step_by(PAGE).collect();
        crate::memory::census::out_of_ram(&pages, 64);
        assert!(near(told(), BLOCK as i64, 10), "{} bytes told once one block left the RAM", told());
        for block in &blocks {
            tables.leave(block.as_ptr() as usize);
        }
        assert_eq!(told(), 0);
    }

    #[test]
    fn a_block_of_the_engine_s_is_told_where_it_was_asked_for_until_it_is_given_back() {
        const BLOCK: usize = 64 << 20;
        #[inline(never)]
        fn asks() -> Vec<u8> {
            std::hint::black_box(vec![1u8; BLOCK])
        }
        let tables = TABLES.get_or_init(Tables::new).expect("the tables");
        let here = asks as *const () as usize;
        let told = || -> i64 {
            tables
                .sites
                .iter()
                .filter(|site| site.frames.iter().any(|f| (here..here + 512).contains(&f.load(Relaxed))))
                .map(|site| site.bytes.load(Relaxed))
                .sum()
        };
        crate::out_of_memory::note_sites();
        let block = asks();
        let with = told();
        drop(block);
        let after = told();
        crate::out_of_memory::note_nothing();
        assert!(near(with, BLOCK as i64, 1), "{with} bytes told where {BLOCK} were asked for");
        assert_eq!(after, 0, "what was given back is still told");
    }

    #[test]
    fn only_a_file_s_name_turns_it_on() {
        let asked = |v: &str| file(Some(v.into())).is_some();
        assert!(asked("D:/sites.txt"));
        assert!(!asked("") && !asked("0") && file(None).is_none());
        assert_eq!(of_process("a.sites".into(), None), "a.sites");
        assert_eq!(of_process("a.sites".into(), Some(12)), "a.sites.12", "a preparation has several processes");
    }
}
