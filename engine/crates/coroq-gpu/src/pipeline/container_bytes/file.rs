// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::ops::{Deref, Range};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
    VirtualUnlock,
};

use super::super::containers::short_hash;
use super::ContainerBytes;

const MOST_RAM_MB: u64 = 24 * 1024 + 512;
const DRIVE_FIXED: u32 = 3;
const PIECE: usize = 1 << 20;

pub(in crate::pipeline) struct View {
    at: usize,
    len: usize,
}

impl View {
    fn of(path: &Path) -> io::Result<View> {
        let mut file = File::open(path)?;
        let len = usize::try_from(file.metadata()?.len()).map_err(io::Error::other)?;
        let mut piece = vec![0; PIECE];
        while file.read(&mut piece)? != 0 {}
        let section = unsafe {
            CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null())
        };
        if section.is_null() {
            return Err(io::Error::last_os_error());
        }
        let at = unsafe { MapViewOfFile(section, FILE_MAP_READ, 0, 0, len) }.Value;
        let error = io::Error::last_os_error();
        unsafe { CloseHandle(section) };
        if at.is_null() { Err(error) } else { Ok(View { at: at as usize, len }) }
    }

    fn leave_working_set(&self) {
        for at in (0..self.len).step_by(PIECE) {
            unsafe { VirtualUnlock((self.at + at) as *const _, PIECE.min(self.len - at)) };
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Deref for View {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.at as *const u8, self.len) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at as *mut _ }) };
    }
}

fn mapped(value: Option<&str>, total_mb: u64) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => (1..=MOST_RAM_MB).contains(&total_mb),
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let total_mb = crate::memory::commit::room().total_mb;
        let on = mapped(std::env::var("COROQ_SHADER_FILE_MAPPED").ok().as_deref(), total_mb);
        tracing::info!(
            on,
            total_mb,
            "pipelines: the game's programs kept from earlier runs {} (COROQ_SHADER_FILE_MAPPED=0 or 1 to choose; the \
             rule: up to 24 GB of memory)",
            if on { "are read where they lie in their file, Windows may let them go" } else { "are copied in memory" }
        );
        on
    })
}

fn on_a_fixed_drive(path: &Path) -> bool {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut volume = [0u16; 261];
    unsafe {
        GetVolumePathNameW(path.as_ptr(), volume.as_mut_ptr(), volume.len() as u32) != 0
            && GetDriveTypeW(volume.as_ptr()) == DRIVE_FIXED
    }
}

pub(in crate::pipeline) enum Source {
    Read(Vec<u8>),
    Mapped(Arc<View>),
}

impl Source {
    pub(in crate::pipeline) fn open(path: &Path) -> Source {
        Source::of(path, on() && on_a_fixed_drive(path))
    }

    pub(in crate::pipeline) fn of(path: &Path, map: bool) -> Source {
        if map {
            match View::of(path) {
                Ok(view) => return Source::Mapped(Arc::new(view)),
                Err(e) => tracing::info!(error = %e, "pipelines: the file of the game's programs is not mapped"),
            }
        }
        Source::Read(std::fs::read(path).unwrap_or_default())
    }

    pub(in crate::pipeline) fn known(&self, whole: u64) -> Option<Known> {
        match self {
            Source::Mapped(view) if whole == view.len as u64 => {
                Some(Known { view: Arc::clone(view), at: HashMap::new() })
            }
            _ => None,
        }
    }
}

impl Default for Source {
    fn default() -> Source {
        Source::Read(Vec::new())
    }
}

impl Deref for Source {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Source::Read(bytes) => bytes,
            Source::Mapped(view) => view,
        }
    }
}

pub(in crate::pipeline) struct Known {
    view: Arc<View>,
    at: HashMap<[u8; 32], Range<usize>>,
}

impl Known {
    pub(in crate::pipeline) fn keep(&mut self, full: &blake3::Hash, body: &[u8]) -> ContainerBytes {
        let start = body.as_ptr() as usize - self.view.at;
        let at = start..start + body.len();
        self.at.insert(*full.as_bytes(), at.clone());
        ContainerBytes::InFile(Arc::clone(&self.view), at)
    }

    fn get(&self, full: &blake3::Hash) -> Option<ContainerBytes> {
        let at = self.at.get(full.as_bytes())?;
        Some(ContainerBytes::InFile(Arc::clone(&self.view), at.clone()))
    }

    fn names(&self) -> (HashSet<String>, u64) {
        let names = self.at.keys().map(|full| short_hash(blake3::Hash::from_bytes(*full)));
        (names.collect(), self.view.len as u64)
    }
}

static KNOWN: OnceLock<Known> = OnceLock::new();

pub(in crate::pipeline) fn know(known: Known) {
    let _ = KNOWN.set(known);
}

pub(in crate::pipeline) fn known(full: &blake3::Hash) -> Option<ContainerBytes> {
    KNOWN.get()?.get(full)
}

pub(in crate::pipeline) fn names() -> Option<(HashSet<String>, u64)> {
    KNOWN.get().map(Known::names)
}

pub(in crate::pipeline) fn rest() {
    if let Some(known) = KNOWN.get() {
        known.view.leave_working_set();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use coroq_base::store::{append_containers, containers_in};

    use super::super::super::containers::index_source;
    use super::*;

    fn in_a_folder(name: &str, test: impl FnOnce(&Path)) {
        let folder = std::env::temp_dir().join(format!("coroq-programs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        test(&folder.join("programs.bin"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn name(bytes: &[u8]) -> String {
        short_hash(blake3::hash(bytes))
    }

    #[test]
    fn the_file_is_mapped_up_to_24_gb_or_as_asked() {
        for (total_mb, on) in [(0, false), (8_000, true), (15_900, true), (24_300, true), (32_000, false)] {
            assert_eq!(mapped(None, total_mb), on, "{total_mb} MB");
            assert!(mapped(Some(" 1 "), total_mb) && !mapped(Some("0"), total_mb));
        }
    }

    #[test]
    fn a_program_is_read_in_its_file_which_still_takes_new_ones() {
        let programs: [&[u8]; 3] = [b"the first program", b"the second one", b"one more"];
        in_a_folder("mapped", |path| {
            for once in [false, true] {
                let whole = append_containers(path, 0, &programs[..2]).unwrap();
                let source = Source::of(path, true);
                let mut index = index_source(&source, once);
                for bytes in &programs[..2] {
                    let kept = index.get(&name(bytes)).expect("listed");
                    assert!(matches!(kept, ContainerBytes::InFile(..)) && **kept == **bytes);
                }
                let known = index.in_file.take().expect("a whole file");
                drop((index, source));
                assert_eq!(known.names(), (programs[..2].iter().map(|bytes| name(bytes)).collect(), whole));
                let after = append_containers(path, whole, &programs[2..]).unwrap();
                known.view.leave_working_set();
                assert_eq!(containers_in(&std::fs::read(path).unwrap(), 0), (programs.to_vec(), after));
                for bytes in &programs[..2] {
                    let kept = known.get(&blake3::hash(bytes)).expect("a program of the file");
                    assert!(matches!(&kept, ContainerBytes::InFile(..)) && *kept.clone() == **bytes);
                }
                assert!(known.get(&blake3::hash(programs[2])).is_none());
            }
        });
    }

    #[test]
    fn a_file_cut_short_is_copied_and_can_still_be_cut() {
        in_a_folder("cut", |path| {
            let whole = append_containers(path, 0, &[b"a whole program"]).unwrap();
            let mut bytes = std::fs::read(path).unwrap();
            bytes.extend_from_slice(&[9, 0, 0, 0, b'c', b'u', b't']);
            std::fs::write(path, &bytes).unwrap();
            let index = index_source(&Source::of(path, true), false);
            let kept = index.get(&name(b"a whole program")).expect("listed");
            assert!(matches!(kept, ContainerBytes::Private(_)) && **kept == *b"a whole program");
            assert!(index.in_file.is_none());
            append_containers(path, whole, &[b"after the cut"]).unwrap();
            assert_eq!(containers_in(&std::fs::read(path).unwrap(), 0).0, [&b"a whole program"[..], b"after the cut"]);
        });
    }

    #[test]
    fn what_another_writer_left_unfinished_is_written_over_while_the_file_is_read() {
        for unfinished in [&[9, 0, 0, 0, b'c'][..], &[0xc8; 9_000], &[0; 9_000]] {
            in_a_folder("unfinished", |path| {
                let whole = append_containers(path, 0, &[b"read in the file"]).unwrap();
                let source = Source::of(path, true);
                let mut index = index_source(&source, false);
                let known = index.in_file.take().expect("a whole file");
                let mut other = std::fs::OpenOptions::new().append(true).open(path).unwrap();
                std::io::Write::write_all(&mut other, unfinished).unwrap();
                drop(other);
                let after = append_containers(path, whole, &[b"saved meanwhile"]).unwrap();
                let bytes = std::fs::read(path).unwrap();
                assert_eq!(containers_in(&bytes, 0).0[..2], [&b"read in the file"[..], b"saved meanwhile"]);
                let (_, from) = containers_in(&bytes, 0);
                assert!(from >= after);
                append_containers(path, from, &[b"and once more"]).unwrap();
                let bytes = std::fs::read(path).unwrap();
                assert!(containers_in(&bytes, 0).0.contains(&&b"and once more"[..]));
                assert_eq!(*known.get(&blake3::hash(b"read in the file")).expect("still there"), *b"read in the file");
            });
        }
    }

    fn private_and_in_ram_mb() -> [usize; 2] {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), size) };
        [c.PrivateUsage >> 20, c.WorkingSetSize >> 20]
    }

    #[test]
    #[ignore = "requires COROQ_TEST_PROGRAMS, a real created-shaders.bin, and COROQ_TEST_MAPPED, 0 or 1"]
    fn what_the_programs_of_a_real_file_cost() {
        let path = std::path::PathBuf::from(std::env::var_os("COROQ_TEST_PROGRAMS").expect("the file"));
        let map = std::env::var("COROQ_TEST_MAPPED").expect("0 or 1") == "1";
        let [before, _] = private_and_in_ram_mb();
        let began = Instant::now();
        let source = Source::of(&path, map);
        let read = began.elapsed();
        let mut index = index_source(&source, false);
        let indexed = began.elapsed() - read;
        let names: Vec<_> = containers_in(&source, 0).0.into_iter().map(name).collect();
        let copying = Instant::now();
        let programs: Vec<_> = names.iter().map(|name| index.get(name).expect("listed").clone()).collect();
        let copied = copying.elapsed();
        let [most, _] = private_and_in_ram_mb();
        let known = index.in_file.take();
        drop((source, index));
        let [held, in_ram] = private_and_in_ram_mb();
        let resting = Instant::now();
        known.iter().for_each(|known| known.view.leave_working_set());
        let rested = resting.elapsed();
        let [_, in_ram_after] = private_and_in_ram_mb();
        let again = Instant::now();
        let pages = |bytes: &ContainerBytes| bytes.iter().step_by(4096).map(|&b| usize::from(b)).sum::<usize>();
        let sum: usize = programs.iter().map(pages).sum();
        println!(
            "mapped {map}: {} programs, read in {read:.0?}, indexed in {indexed:.0?}, kept in {copied:.0?}; private \
             memory {before} MB before, {most} at the most, {held} held; {in_ram} MB in RAM, {in_ram_after} once left \
             to Windows in {rested:.0?}, all read again in {:.0?} ({sum})",
            programs.len(),
            again.elapsed()
        );
    }

    #[test]
    fn a_missing_or_an_empty_file_gives_no_program() {
        in_a_folder("none", |path| {
            assert!(matches!(Source::of(path, true), Source::Read(bytes) if bytes.is_empty()));
            std::fs::write(path, []).unwrap();
            assert!(matches!(Source::of(path, true), Source::Read(bytes) if bytes.is_empty()));
        });
    }
}
