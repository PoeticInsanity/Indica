// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use std::fs::File;
use std::os::windows::fs::FileTimesExt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CARD: (u32, u32) = (0x10DE, 0x2C02);
const MADE_FOR: &str = "10de-2c02-53101462-a1-200000000f8402 key";
const EMPTY: u64 = 40_960;
const PREPARED: u64 = 200 << 20;

struct Pc {
    root: PathBuf,
    file: PathBuf,
    place: PathBuf,
    made_for: String,
    prepared_again: u32,
}

impl Pc {
    fn new(name: &str) -> Pc {
        let root = std::env::temp_dir().join(format!("coroq-windows-cache-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let file = root.join(r"D3DSCache\21666b775bbf0a9a\X_VEN_10DE&DEV_2C02&SUBSYS_5310&REV_A1.dxcache");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("shared")).unwrap();
        let place = root.join("shared").join(record_name("0123456789abcdef", CARD));
        Pc { root, file, place, made_for: MADE_FOR.to_owned(), prepared_again: 0 }
    }

    fn installed(name: &str) -> Pc {
        let mut pc = Pc::new(name);
        assert_eq!(pc.start(), Some(Seen::First), "the first start after the installation");
        assert_eq!(pc.times(), 0);
        pc.prepare();
        pc
    }

    fn sized(&self, bytes: u64) {
        File::options().create(true).write(true).truncate(false).open(&self.file).unwrap().set_len(bytes).unwrap();
    }

    fn bytes(&self) -> u64 {
        std::fs::metadata(&self.file).map_or(0, |m| m.len())
    }

    fn emptied(&self) {
        std::fs::remove_dir_all(self.file.parent().unwrap()).unwrap();
    }

    fn opened(&self) {
        std::fs::create_dir_all(self.file.parent().unwrap()).unwrap();
        self.sized(self.bytes().max(EMPTY));
    }

    fn born(&self, at: SystemTime) {
        let times = std::fs::FileTimes::new().set_created(at);
        File::options().write(true).open(&self.file).unwrap().set_times(times).unwrap();
    }

    fn look(&self, prepared: bool) -> Option<Seen> {
        let (now, _) = held(&self.file)?;
        Some(compare(&self.place, &self.made_for, now, prepared).unwrap())
    }

    fn times(&self) -> u32 {
        times_of(&self.place, &self.made_for)
    }

    fn start(&mut self) -> Option<Seen> {
        let before = self.times();
        self.opened();
        let seen = self.look(false);
        assert_eq!(self.times() == before + 1, seen == Some(Seen::Emptied), "{seen:?}");
        if seen == Some(Seen::Emptied) {
            self.prepared_again += 1;
        }
        seen
    }

    fn prepare(&self) {
        let times = self.times();
        self.sized(self.bytes().max(PREPARED));
        self.look(true);
        assert_eq!(self.times(), times, "a preparation never asks for another one");
    }

    fn play(&self) {
        self.sized(self.bytes() + (50 << 20));
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn context(times: u32) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"all the rest");
    feed(&mut h, times);
    h.finalize().to_hex().to_string()
}

#[test]
fn a_cache_never_emptied_changes_no_context() {
    assert_eq!(context(0), blake3::hash(b"all the rest").to_hex().to_string());
    assert_ne!(context(1), context(0));
    assert_ne!(context(2), context(1));
}

#[test]
fn a_hundred_starts_with_the_file_in_place_prepare_nothing_again() {
    let mut pc = Pc::installed("in-place");
    for start in 0..100 {
        assert_eq!(pc.start(), Some(Seen::Same), "start {start}");
        pc.play();
    }
    assert_eq!((pc.prepared_again, pc.times()), (0, 0));
}

#[test]
fn an_emptied_cache_is_prepared_again_at_the_next_start_and_only_then() {
    let mut pc = Pc::installed("emptied");
    for _ in 0..3 {
        assert_eq!(pc.start(), Some(Seen::Same));
        pc.play();
    }
    pc.emptied();
    assert_eq!(pc.start(), Some(Seen::Emptied), "the program itself has already made the folder and its file anew");
    assert_eq!(pc.look(false), Some(Seen::Same), "the preparation that follows the check");
    pc.prepare();
    for start in 0..50 {
        assert_eq!(pc.start(), Some(Seen::Same), "start {start}");
        pc.play();
    }
    assert_eq!((pc.prepared_again, pc.times()), (1, 1));
}

#[test]
fn a_preparation_stopped_half_way_is_followed_all_the_same() {
    let mut pc = Pc::new("half-way");
    assert_eq!(pc.start(), Some(Seen::First));
    pc.sized(PREPARED / 2);
    assert_eq!(pc.start(), Some(Seen::Same), "stopped before its end was noted, then started again");
    pc.emptied();
    assert_eq!(pc.start(), Some(Seen::Emptied));
    assert_eq!(pc.start(), Some(Seen::Same), "the shaders are still to prepare: nothing more is asked");
    assert_eq!((pc.prepared_again, pc.times()), (1, 1));
}

#[test]
fn a_tool_that_empties_it_before_every_start_is_not_followed_for_ever() {
    let mut pc = Pc::installed("every-start");
    for start in 0..40 {
        pc.emptied();
        let seen = pc.start();
        assert_ne!(seen, Some(Seen::Same), "start {start}");
        if seen == Some(Seen::Emptied) {
            pc.prepare();
        }
        for _ in 0..4 {
            pc.play();
        }
    }
    assert_eq!((pc.prepared_again, pc.times()), (TIMES, TIMES));

    pc.made_for = "10de-2c02-53101462-a1-200000000f9000 key".to_owned();
    pc.emptied();
    assert_eq!(pc.start(), Some(Seen::First), "a new driver has everything prepared again by itself");
    assert_eq!(pc.times(), 0);
}

#[test]
fn a_folder_that_is_not_there_is_never_followed() {
    let pc = Pc::new("no-folder");
    std::fs::remove_dir_all(pc.root.join("D3DSCache")).unwrap();
    for _ in 0..5 {
        assert_eq!(pc.look(false), None, "another brand, a company's policy, a cache turned off");
        assert_eq!(pc.look(true), None);
    }
    assert!(!pc.place.exists());
    assert_eq!(pc.times(), 0);

    let mut pc = Pc::installed("gone-for-good");
    std::fs::remove_dir_all(pc.root.join("D3DSCache")).unwrap();
    for _ in 0..5 {
        assert_eq!(pc.look(false), None, "gone since, and this process has none open");
    }
    assert_eq!(pc.times(), 0);
    assert_eq!(pc.start(), Some(Seen::Emptied), "back, and empty");
}

#[test]
fn a_cache_with_nothing_in_it_has_nothing_to_lose() {
    let mut pc = Pc::new("nothing-in-it");
    assert_eq!(pc.start(), Some(Seen::First));
    for _ in 0..20 {
        pc.emptied();
        assert_eq!(pc.start(), Some(Seen::Another), "a driver that keeps its work elsewhere");
    }
    assert_eq!(pc.times(), 0);
}

#[test]
fn a_new_driver_or_other_shaders_are_not_an_emptied_cache() {
    for made_for in ["10de-2c02-53101462-a1-200000000f9000 key", "10de-2c02-53101462-a1-200000000f8402 other"] {
        let mut pc = Pc::installed("driver");
        made_for.clone_into(&mut pc.made_for);
        pc.emptied();
        assert_eq!(pc.start(), Some(Seen::First), "the driver's installer may empty it: {made_for}");
        assert_eq!(pc.start(), Some(Seen::Same));
        pc.prepare();
        assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 0));
        MADE_FOR.clone_into(&mut pc.made_for);
        assert_eq!((pc.start(), pc.times()), (Some(Seen::First), 0), "back to the one before");
    }
}

#[test]
fn a_file_moved_or_brought_back_with_what_it_held_is_not_emptied() {
    let mut pc = Pc::installed("moved");
    let elsewhere = pc.root.join("backup");
    std::fs::copy(&pc.file, &elsewhere).unwrap();
    let before = held(&pc.file).unwrap().0;
    pc.emptied();
    std::fs::create_dir_all(pc.file.parent().unwrap()).unwrap();
    std::fs::copy(&elsewhere, &pc.file).unwrap();
    let after = held(&pc.file).unwrap().0;
    assert!(after.id != before.id && after.bytes == before.bytes);
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Another), 0));
    pc.emptied();
    assert_eq!(pc.start(), Some(Seen::Emptied), "its record followed it");
}

#[test]
fn the_same_file_shrunk_or_dated_anew_is_not_emptied() {
    let mut pc = Pc::installed("shrunk");
    File::options().write(true).open(&pc.file).unwrap().set_len(EMPTY).unwrap();
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 0), "Windows drops old entries of its file by itself");

    let mut pc = Pc::installed("dated-anew");
    pc.born(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 0));
}

#[test]
fn a_file_made_anew_at_once_has_the_date_of_the_old_one_and_is_told_apart() {
    let mut pc = Pc::installed("at-once");
    let born = std::fs::metadata(&pc.file).unwrap().created().unwrap();
    std::fs::remove_file(&pc.file).unwrap();
    pc.opened();
    pc.born(born);
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Emptied), 1));
}

#[test]
fn a_clock_set_back_changes_nothing() {
    let past = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let mut pc = Pc::installed("clock");
    for start in 0..10u64 {
        let place = File::options().write(true).open(&pc.place).unwrap();
        place.set_modified(past + Duration::from_secs(86_400 * (10 - start))).unwrap();
        drop(place);
        assert_eq!(pc.start(), Some(Seen::Same));
    }
    assert_eq!(pc.times(), 0);
    pc.emptied();
    pc.opened();
    pc.born(past);
    assert_eq!(pc.start(), Some(Seen::Emptied), "made anew at a date before that of the file it replaces");
    pc.prepare();
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 1));
}

#[test]
fn a_record_that_does_not_read_asks_for_nothing() {
    let mut pc = Pc::installed("record");
    let whole = std::fs::read_to_string(&pc.place).unwrap();
    assert_eq!(Record::of(&whole).unwrap().text(), whole);
    for cut in (0..whole.len() - 1).step_by(7) {
        std::fs::write(&pc.place, &whole[..cut]).unwrap();
        pc.emptied();
        assert_eq!((pc.start(), pc.times()), (Some(Seen::First), 0), "cut after {cut} bytes");
        std::fs::write(&pc.place, &whole).unwrap();
    }
    std::fs::remove_file(&pc.place).unwrap();
    std::fs::create_dir(&pc.place).unwrap();
    pc.opened();
    let now = held(&pc.file).unwrap().0;
    assert!(compare(&pc.place, MADE_FOR, now, false).is_err());
    assert_eq!(pc.times(), 0);
}

#[test]
fn a_record_that_cannot_be_written_asks_for_nothing() {
    let pc = Pc::installed("read-only");
    let whole = std::fs::read_to_string(&pc.place).unwrap();
    let mut lock = std::fs::metadata(&pc.place).unwrap().permissions();
    lock.set_readonly(true);
    std::fs::set_permissions(&pc.place, lock.clone()).unwrap();
    pc.emptied();
    pc.opened();
    let now = held(&pc.file).unwrap().0;
    let asked = compare(&pc.place, MADE_FOR, now, false);
    let after = std::fs::read_to_string(&pc.place).unwrap();
    assert_eq!(asked.is_err(), after == whole, "{asked:?}");
    assert_eq!(std::fs::read_dir(pc.root.join("shared")).unwrap().count(), 1, "nothing left beside it");
    #[allow(clippy::permissions_set_readonly_false)]
    lock.set_readonly(false);
    let _ = std::fs::set_permissions(&pc.place, lock);
    std::fs::remove_dir_all(pc.root.join("shared")).unwrap();
    assert!(compare(&pc.place, MADE_FOR, now, false).is_err());
    assert_eq!(pc.times(), 0);
}

#[test]
fn each_card_of_a_pc_has_a_file_and_a_record_of_its_own() {
    const OTHER: (u32, u32) = (0x10DE, 0x2684);
    let folder = r"\Device\HarddiskVolume3\Users\a\AppData\Local\D3DSCache\21666b775bbf0a9a\";
    let of = |card: &str, end: &str| format!("{folder}6F75932F-TEST_{card}&SUBSYS_5310&REV_A1.dxcache{end}");
    let (one, two) = ("VEN_10DE&DEV_2C02", "VEN_10DE&DEV_2684");
    let mapped = [
        r"\Device\HarddiskVolume3\Windows\Fonts\a.ttf".to_owned(),
        format!("{folder}F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache-shm"),
        of("VEN_1002&DEV_13C0", "-shm"),
        of(two, "-shm"),
        of(one, "-shm"),
        of(one, "-wal"),
        of(one, "").to_ascii_lowercase(),
    ];
    assert_eq!(only_one(&mapped, CARD), Some(of(one, "").as_str()));
    assert_eq!(only_one(&mapped, OTHER), Some(of(two, "").as_str()));
    assert_eq!(only_one(&mapped, (0x10DE, 0x2C0)), None);
    assert_eq!(only_one(&mapped, (0x8086, 0xE20B)), None);
    assert_eq!(only_one(&mapped[..2], CARD), None, "the runtime's own, of no card");
    let twins = [of(one, "-shm"), of(one, "-shm").replace("5310", "5311")];
    assert_eq!(only_one(&twins, CARD), None, "two files that could be it");
    assert_eq!(only_one(&[of(one, "-shm").replace("dxcache", "idx")], CARD), None, "the format of an older Windows");
    assert_ne!(record_name("0123456789abcdef", CARD), record_name("0123456789abcdef", OTHER));
}

#[test]
fn a_pc_with_two_cards_follows_each_by_itself() {
    const OTHER: (u32, u32) = (0x10DE, 0x2684);
    let mut pc = Pc::installed("two-cards");
    let mut other = Pc {
        root: pc.root.join("other"),
        file: pc.file.with_file_name("X_VEN_10DE&DEV_2684&SUBSYS_1&REV_A1.dxcache"),
        place: pc.place.with_file_name(record_name("0123456789abcdef", OTHER)),
        made_for: "10de-2684-1-a1-200000000f8402 key".to_owned(),
        prepared_again: 0,
    };
    assert_eq!(other.start(), Some(Seen::First));
    other.prepare();
    for _ in 0..10 {
        assert_eq!((pc.start(), other.start()), (Some(Seen::Same), Some(Seen::Same)), "one card after the other");
        pc.play();
        other.play();
    }
    std::fs::remove_file(&other.file).unwrap();
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 0));
    assert_eq!((other.start(), other.times()), (Some(Seen::Emptied), 1));
    assert_eq!((pc.start(), pc.times()), (Some(Seen::Same), 0));
}

#[test]
fn the_launcher_is_told_of_a_file_only_while_there_is_something_in_it() {
    let pc = Pc::installed("least");
    let least = || held(&pc.file).and_then(|(now, path)| least_of(now, path));
    let (bytes, path) = least().unwrap();
    assert_eq!(bytes, PREPARED / 2);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), PREPARED, "{}", path.display());
    assert!(path.ends_with(pc.file.strip_prefix(&pc.root).unwrap()), "{}", path.display());
    pc.emptied();
    assert_eq!(least(), None);
    pc.opened();
    assert_eq!(least(), None);
}

#[test]
fn the_file_is_the_one_this_process_has_open() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
    };
    const FAKE: (u32, u32) = (0x10DE, 0xF55);
    let pc = Pc::new("open");
    let whole = pc.file.with_file_name("X_VEN_10DE&DEV_F55&SUBSYS_1&REV_A1.dxcache");
    std::fs::write(&whole, "the database").unwrap();
    let beside = whole.with_extension("dxcache-shm");
    std::fs::write(&beside, [0u8; 32_768]).unwrap();
    assert_eq!(file(None, || FAKE), None, "not open yet");
    let open = File::open(&beside).unwrap();
    let (section, view) = unsafe {
        let section =
            CreateFileMappingW(open.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
        (section, MapViewOfFile(section, FILE_MAP_READ, 0, 0, 0))
    };
    assert!(!view.Value.is_null());
    let found = file(None, || FAKE);
    unsafe {
        UnmapViewOfFile(view);
        CloseHandle(section);
    }
    let (now, path) = held(&found.unwrap()).unwrap();
    assert_eq!(now, held(&whole).unwrap().0);
    assert_eq!(path.file_name(), whole.file_name());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "the database");
    assert_eq!(file(None, || FAKE), None, "closed");
    assert_eq!(file(Some("a path".to_owned()), || panic!("the file named is the one")), Some("a path".into()));
}

#[test]
#[ignore = "opens the card itself: what Windows keeps for this test program, right after the device"]
fn the_card_s_file_is_open_with_its_device() {
    let host = crate::host::host().unwrap();
    let card = crate::host::adapter::device_card();
    let name = |path: &str| path.rsplit('\\').take(2).collect::<Vec<_>>().join(" in ");
    let began = std::time::Instant::now();
    let mapped = driver_cache::mapped_files();
    println!("{} mapped files read in {:.1} ms", mapped.len(), began.elapsed().as_secs_f64() * 1e3);
    for path in mapped.iter().filter(|path| path.to_ascii_lowercase().contains("cache")) {
        println!("open: {}", name(path));
    }
    let found = file(None, || card).expect("no file of the card in Windows' shader cache");
    let (now, _) = held(&found).unwrap();
    println!("card {:x}:{:x}, {now:?}, device alive: {}", card.0, card.1, unsafe { host.device.GetDeviceRemovedReason() }.is_ok());
}
