// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Once, OnceLock};
use std::time::Duration;

type Query = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

const PAGE: u64 = 4096;
const EVERY: Duration = Duration::from_secs(60);

const WHOLE_PC: u32 = 2;
const FREE_PAGES: usize = 44;
const BROUGHT_BACK: usize = 80;
const READS: usize = 84;

const PROGRAMS: u32 = 5;
const NEXT: usize = 0;
const HARD_FAULTS: usize = 16;
const PROGRAM: usize = 80;
const TOO_SMALL: i32 = 0xC000_0004_u32 as i32;
const MOST_WORDS: usize = 4 << 20;

static LEAST_FREE: AtomicU64 = AtomicU64::new(u64::MAX);
static LEAST_IN_RAM: AtomicU64 = AtomicU64::new(u64::MAX);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::on() && super::wanted(std::env::var_os("COROQ_PAGING_LOG").as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "paging: a long frame says how many pages of memory Windows brought back meanwhile, from the page file or \
             from a file, and a line once a minute says how many were the game's (COROQ_PAGING_LOG: on unless 0)"
        );
        on
    })
}

fn ask(class: u32, words: &mut [u64]) -> Result<usize, i32> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    let query = QUERY
        .get_or_init(|| unsafe {
            crate::platform::proc_address("ntdll.dll", c"NtQuerySystemInformation")
                .map(|f| std::mem::transmute::<*const c_void, Query>(f))
        })
        .ok_or(0)?;
    let mut used = 0;
    let status = unsafe { query(class, words.as_mut_ptr().cast(), size_of_val(words) as u32, &mut used) };
    if status < 0 { Err(status) } else { Ok((used as usize).min(size_of_val(words))) }
}

fn bytes_of(words: &[u64], used: usize) -> &[u8] {
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), used.min(size_of_val(words))) }
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn whole_pc(bytes: &[u8]) -> Option<[u32; 3]> {
    Some([number(bytes, FREE_PAGES)?, number(bytes, BROUGHT_BACK)?, number(bytes, READS)?])
}

fn hard_faults(bytes: &[u8], program: u32) -> Option<u32> {
    let mut rest = bytes;
    loop {
        if number(rest, PROGRAM)? == program {
            return number(rest, HARD_FAULTS);
        }
        match number(rest, NEXT)? as usize {
            0 => return None,
            next => rest = rest.get(next..)?,
        }
    }
}

fn read_of_files() -> Option<u64> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
    let mut counts = IO_COUNTERS::default();
    (unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut counts) } != 0).then_some(counts.ReadTransferCount)
}

fn hard_faults_of_the_game() -> Option<u32> {
    let mut words = 1 << 17;
    while words <= MOST_WORDS {
        let mut programs = vec![0u64; words];
        match ask(PROGRAMS, &mut programs) {
            Ok(used) => return hard_faults(bytes_of(&programs, used), std::process::id()),
            Err(TOO_SMALL) => words *= 2,
            Err(_) => return None,
        }
    }
    None
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Paging {
    brought_back: u32,
    reads: u32,
    faults: u32,
    in_ram: u64,
    free: u64,
}

impl Paging {
    fn read() -> Option<Paging> {
        let mut words = [0u64; 128];
        let used = ask(WHOLE_PC, &mut words).ok()?;
        let [free, brought_back, reads] = whole_pc(bytes_of(&words, used))?;
        let (in_ram, faults) = crate::platform::ram::in_ram_and_faults();
        Some(Paging { brought_back, reads, faults, in_ram, free: u64::from(free) * PAGE })
    }

    pub(super) fn now() -> Option<Paging> {
        if !on() {
            return None;
        }
        keep_minutes();
        let now = Paging::read()?;
        LEAST_FREE.fetch_min(now.free, Relaxed);
        LEAST_IN_RAM.fetch_min(now.in_ram, Relaxed);
        Some(now)
    }

    pub(super) fn since(&self, before: &Paging) -> String {
        format!(
            "Windows brought back {} pages in {} reads for all programs; the game had {} page faults and {} MB in RAM \
             ({:+} MB), {} MB free",
            self.brought_back.wrapping_sub(before.brought_back),
            self.reads.wrapping_sub(before.reads),
            self.faults.wrapping_sub(before.faults),
            self.in_ram >> 20,
            (self.in_ram as i64 - before.in_ram as i64) >> 20,
            self.free >> 20,
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct Minute {
    paging: Paging,
    game: u32,
    files: u64,
}

impl Minute {
    fn now() -> Option<Minute> {
        Some(Minute { paging: Paging::read()?, game: hard_faults_of_the_game()?, files: read_of_files()? })
    }

    fn line(&self, before: &Minute, least_in_ram: u64, least_free: u64) -> String {
        let (now, then) = (&self.paging, &before.paging);
        format!(
            "paging: over the last {} s Windows brought back {} pages of the game, of {} in {} reads for all programs; \
             the game had {} page faults and {} MB in RAM (at least {}), {} MB free (at least {}); it read {} MB of \
             files (COROQ_PAGING_LOG)",
            EVERY.as_secs(),
            self.game.wrapping_sub(before.game),
            now.brought_back.wrapping_sub(then.brought_back),
            now.reads.wrapping_sub(then.reads),
            now.faults.wrapping_sub(then.faults),
            now.in_ram >> 20,
            least_in_ram.min(now.in_ram) >> 20,
            now.free >> 20,
            least_free.min(now.free) >> 20,
            self.files.wrapping_sub(before.files) >> 20,
        )
    }
}

fn keep_minutes() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("coroq-paging".into()).spawn(|| {
            let mut before = Minute::now();
            loop {
                std::thread::sleep(EVERY);
                let now = Minute::now();
                let least = [&LEAST_IN_RAM, &LEAST_FREE].map(|least| least.swap(u64::MAX, Relaxed));
                if let (Some(now), Some(before)) = (now, before) {
                    tracing::info!(target: "coroq_gpu::host", "{}", now.line(&before, least[0], least[1]));
                }
                before = now;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn paging(brought_back: u32, reads: u32, faults: u32, in_ram: u64, free: u64) -> Paging {
        Paging { brought_back, reads, faults, in_ram, free }
    }

    #[test]
    fn a_long_frame_says_what_windows_brought_back_meanwhile() {
        let before = paging(u32::MAX - 9, 100, 5_000, 9 * GB, GB);
        let now = paging(3_402, 912, 9_100, 9 * GB - (31 << 20), 640 << 20);
        assert_eq!(
            now.since(&before),
            "Windows brought back 3412 pages in 812 reads for all programs; the game had 4100 page faults and 9185 MB \
             in RAM (-31 MB), 640 MB free"
        );
        assert_eq!(
            before.since(&before),
            "Windows brought back 0 pages in 0 reads for all programs; the game had 0 page faults and 9216 MB in RAM \
             (+0 MB), 1024 MB free"
        );
    }

    #[test]
    fn a_minute_says_the_game_s_own_pages_and_the_least_it_had() {
        let before = Minute { paging: paging(10, 5, 1_000, 9 * GB, 2 * GB), game: 7, files: 5 * GB };
        let now = Minute { paging: paging(20_010, 3_005, 51_000, 8 * GB, GB), game: 12_352, files: 12 * GB };
        assert_eq!(
            now.line(&before, 7 * GB, 312 << 20),
            "paging: over the last 60 s Windows brought back 12345 pages of the game, of 20000 in 3000 reads for all \
             programs; the game had 50000 page faults and 8192 MB in RAM (at least 7168), 1024 MB free (at least 312); \
             it read 7168 MB of files (COROQ_PAGING_LOG)"
        );
        assert!(now.line(&before, u64::MAX, u64::MAX).contains("8192 MB in RAM (at least 8192), 1024 MB free (at least 1024)"));
    }

    #[test]
    fn what_the_game_reads_of_its_files_is_counted() {
        let program = std::env::current_exe().unwrap();
        let before = read_of_files().unwrap();
        let read = std::fs::read(program).unwrap().len() as u64;
        assert!(read > 0 && read_of_files().unwrap() - before >= read);
    }

    #[test]
    fn a_program_is_found_among_the_others_by_its_number() {
        let mut list = vec![0u8; 3 * 256];
        for (n, (program, faults)) in [(4u32, 1u32), (70_000, 2), (812, 3)].into_iter().enumerate() {
            let record = &mut list[n * 256..];
            record[NEXT..NEXT + 4].copy_from_slice(&(if n < 2 { 256u32 } else { 0 }).to_le_bytes());
            record[HARD_FAULTS..HARD_FAULTS + 4].copy_from_slice(&faults.to_le_bytes());
            record[PROGRAM..PROGRAM + 4].copy_from_slice(&program.to_le_bytes());
        }
        assert_eq!([4, 70_000, 812, 5].map(|program| hard_faults(&list, program)), [Some(1), Some(2), Some(3), None]);
        assert_eq!(hard_faults(&list[..590], 812), None);
        assert_eq!(whole_pc(&[0; 86]), None);
    }

    #[test]
    fn pages_read_from_the_disk_count_and_those_still_in_ram_do_not() {
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_NO_BUFFERING;
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
        };
        const NAME: &str = "pages_read_from_the_disk_count_and_those_still_in_ram_do_not";
        const LEN: usize = 32 << 20;
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, false);
        }
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let path = Gone(std::env::temp_dir().join(format!("coroq-paging-{}.bin", std::process::id())));
        let mut file = std::fs::File::create(&path.0).unwrap();
        file.write_all(&vec![7u8; LEN]).unwrap();
        file.sync_all().unwrap();
        drop(file);
        drop(std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_NO_BUFFERING).open(&path.0).unwrap());
        let file = std::fs::File::open(&path.0).unwrap();
        let touched = || unsafe {
            let section = CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
            let view = MapViewOfFile(section, FILE_MAP_READ, 0, 0, LEN);
            let pages = std::slice::from_raw_parts(view.Value.cast::<u8>(), LEN);
            let count = LEN / PAGE as usize;
            let scattered = (0..count).map(|n| n * 1_021 % count * PAGE as usize);
            let sum: usize = scattered.map(|at| usize::from(std::ptr::read_volatile(&pages[at]))).sum();
            UnmapViewOfFile(view);
            CloseHandle(section);
            sum
        };
        let mut looks = Vec::new();
        for _ in 0..2 {
            let (before, game) = (Paging::read().unwrap(), hard_faults_of_the_game().unwrap());
            assert_eq!(touched(), 7 * LEN / PAGE as usize);
            let now = Paging::read().unwrap();
            looks.push([
                hard_faults_of_the_game().unwrap() - game,
                now.brought_back.wrapping_sub(before.brought_back),
                now.faults.wrapping_sub(before.faults),
            ]);
        }
        let [cold, warm] = looks[..] else { unreachable!() };
        println!("cold {cold:?}, warm {warm:?} (the game's from the disk, all programs' from the disk, the game's faults)");
        assert!(cold[0] >= 64 && cold[1] >= cold[0], "{cold:?}");
        assert!(warm[0] * 8 <= cold[0], "cold {cold:?}, warm {warm:?}");
        assert!(warm[2] > 0);
        let t = std::time::Instant::now();
        (0..1_000).for_each(|_| assert!(Paging::read().is_some()));
        println!("a reading takes {:.1} us", t.elapsed().as_secs_f64() * 1e3);
    }
}
