// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::Mutex;

use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;
use windows::core::HRESULT;

use super::*;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const FOLDER: &str = "COROQ_TEST_SAMPLER_PLACES";
const CASE: &str = "COROQ_TEST_SAMPLER_PLACES_CASE";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let root = std::env::temp_dir().join(format!("coroq-sampler-places-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a folder");
        Folder(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ran(process: &mut std::process::Command) -> String {
    let run = process.output().expect("a process");
    let said = [run.stdout, run.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert!(run.status.success() && said.contains("1 passed"), "{said}");
    said
}

fn queue_of(device: &ID3D12Device) -> ID3D12CommandQueue {
    unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue")
}

fn on_the_software_card<T>(test: impl FnOnce(&Card) -> T) -> T {
    let device = crate::host::software_device();
    test(&Card { device: &device, queue: &queue_of(&device), holds_places: true })
}

pub(in crate::pipeline) fn reads_right(own: u32, blob: &[u8]) -> bool {
    let device = &crate::host::host().expect("a device").device;
    let card = Card { device, queue: &queue_of(device), holds_places: true };
    let read = card.made(own, Some(blob)).expect("a pipeline").let_go();
    alike(&read, &card.compiled().expect("compiled").reads)
}

fn told(entry: &Entry) -> [Option<u8>; WORDS] {
    let (point, compares) = (entry.filter & 0x14 == 0, entry.filter & 0x80 != 0);
    let anisotropic = entry.filter & 0x40 != 0;
    let border = [0, 255, 255][entry.border as usize];
    let opaque = [0, 0, 255][entry.border as usize];
    let mut told = [Some(0); WORDS];
    if compares {
        told[..4].fill(Some(191));
        for (axis, read) in told[4..12].chunks_mut(4).enumerate() {
            read.fill(Some(if entry.address[axis] == 4 { border } else { 0 }));
        }
        return told;
    }
    for (axis, read) in told[..12].chunks_mut(4).enumerate() {
        read.copy_from_slice(&[82, 82, 82, 20].map(Some));
        match entry.address[axis] {
            1 => {}
            2 => read[axis] = Some(134),
            3 => read[axis] = Some(186),
            _ => read.copy_from_slice(&[border, border, border, opaque].map(Some)),
        }
    }
    told[12..15].fill(Some(if point { 134 } else { 121 }));
    told[15] = Some(20);
    let (between_mips, as_it_is) = (entry.filter & 1 != 0, entry.mip_lod_bias == 0);
    told[16] = as_it_is.then_some(if between_mips { 136 } else { 100 });
    told[17] = (as_it_is && !anisotropic).then_some(200);
    told
}

#[test]
fn each_sampler_reads_as_it_was_made() {
    let reads = on_the_software_card(|card| card.compiled().expect("compiled").reads);
    for (entry, read) in TABLE.iter().zip(&reads) {
        println!("{}\t{read:?}", sampler_table::line(entry));
    }
    for (entry, read) in TABLE.iter().zip(&reads) {
        let apart = told(entry).iter().zip(read).any(|(told, read)| told.is_some_and(|told| told.abs_diff(*read) > 2));
        assert!(!apart, "{}: {read:?}, not {:?}", sampler_table::line(entry), told(entry));
    }
    let alike: Vec<[usize; 2]> = (0..SAMPLERS)
        .flat_map(|a| (a + 1..SAMPLERS).map(move |b| [a, b]))
        .filter(|&[a, b]| near(&reads[a], &reads[b]))
        .collect();
    assert_eq!(alike, [[14, 15]], "only the farthest level tells these two apart");
}

#[test]
fn each_one_kept_is_another_program_for_the_driver() {
    let compares = TABLE.map(|entry| entry.filter & 0x80 != 0);
    assert!(!compares[..PLAIN].contains(&true) && !compares[PLAIN..].contains(&false));
    let orders: BTreeSet<_> = (0..1000).map(|n| order(OWN_ORDER | n * 7919)).collect();
    assert!(orders.len() == 1000 && order(7919).into_iter().eq(0..SAMPLERS), "those of the first version keep theirs");
    for order in orders {
        let all: BTreeSet<_> = order.into_iter().collect();
        assert!(all.into_iter().eq(0..SAMPLERS) && order[PLAIN..].iter().copied().eq(PLAIN..SAMPLERS));
    }
}

static NEXT: AtomicU32 = AtomicU32::new(0);
static COMPILED: Mutex<BTreeSet<(u32, [u8; SAMPLERS])>> = Mutex::new(BTreeSet::new());

#[derive(Clone)]
struct Driver {
    places: [u8; SAMPLERS],
    reads: Vec<u8>,
    fails: Option<HRESULT>,
    lives: bool,
    repeats: bool,
    compiles_what_it_loads: bool,
    holds_places: bool,
}

impl Driver {
    fn usual() -> Driver {
        let reads = (0..SAMPLERS as u8).map(|at| 8 * at).collect();
        let places = std::array::from_fn(|at| at as u8);
        Driver {
            places,
            reads,
            fails: None,
            lives: true,
            repeats: true,
            compiles_what_it_loads: true,
            holds_places: true,
        }
    }

    fn never_twice_the_same(self) -> Driver {
        Driver { repeats: false, compiles_what_it_loads: false, ..self }
    }

    fn blob(&self) -> Vec<u8> {
        let stamp = blake3::hash(&NEXT.fetch_add(1, Relaxed).to_le_bytes()).as_bytes().repeat(4);
        [&self.places.repeat(8)[..], if self.repeats { &stamp[..24] } else { &stamp[..] }].concat()
    }

    fn compile(&self, own: u32) -> bool {
        COMPILED.lock().expect("the driver's own").insert((own, self.places))
    }

    fn puts_right(&self, own: u32) -> bool {
        let known = COMPILED.lock().expect("the driver's own").contains(&(own, self.places));
        known || self.compiles_what_it_loads && !self.compile(own)
    }

    fn further(by: u8) -> Driver {
        let mut driver = Driver::usual();
        driver.places = driver.places.map(|at| at + by);
        driver.reads.splice(..0, (0..by).map(|at| 230 + at));
        driver
    }

    fn with_one_as(mut self, one: usize, other: usize) -> Driver {
        let from = self.places[one];
        self.reads.remove(from.into());
        self.places[one] = self.places[other];
        self.places = self.places.map(|at| if at > from { at - 1 } else { at });
        self
    }

    fn failing(why: HRESULT) -> Driver {
        Driver { fails: Some(why), ..Driver::usual() }
    }

    fn with_another_setting(mut self) -> Driver {
        self.reads[5] += 3;
        self
    }

    fn read(&self, places: &[u8]) -> Reads {
        std::array::from_fn(|at| [self.reads.get(usize::from(places[at])).copied().unwrap_or(77); WORDS])
    }
}

impl Asked for Driver {
    fn compiled(&self) -> Result<Kept> {
        let own = NEXT.fetch_add(1, Relaxed);
        self.compile(own);
        std::thread::sleep(Duration::from_millis(5));
        let reads = self.read(&self.places);
        Ok(Kept { own, older: Older::NOT_ASKED, reads, blob: self.blob() })
    }

    fn compiled_now(&self, kept: &Kept) -> Result<Option<Vec<u8>>> {
        self.compile(kept.own);
        Ok(self.holds_places.then(|| self.blob()))
    }

    fn reads(&self, kept: &Kept) -> Result<Reads> {
        match self.fails {
            Some(why) => Err(why.into()),
            None if kept.blob.len() < 8 * SAMPLERS => Err(E_INVALIDARG.into()),
            None if self.puts_right(kept.own) => Ok(self.read(&self.places)),
            None => Ok(self.read(&kept.blob[..SAMPLERS])),
        }
    }

    fn lives(&self) -> bool {
        self.lives
    }
}

struct Ending;

impl Asked for Ending {
    fn compiled(&self) -> Result<Kept> {
        std::process::exit(3)
    }

    fn compiled_now(&self, _: &Kept) -> Result<Option<Vec<u8>>> {
        std::process::exit(3)
    }

    fn reads(&self, _: &Kept) -> Result<Reads> {
        std::process::exit(3)
    }

    fn lives(&self) -> bool {
        true
    }
}

#[test]
fn a_start_with_the_samplers_elsewhere_is_known_the_next_time() {
    let folder = Folder::new("elsewhere");
    let file = folder.0.join("static-samplers.bin");
    let look_at = |driver: &Driver| {
        let Looked { places, kept, stands } = look(driver, &file).expect("looked at");
        (places, kept.expect("kept").start(), stands)
    };
    let row = |of: &mut dyn Iterator<Item = usize>| of.map(|at| at.to_string()).collect::<Vec<_>>().join(" ");
    let (new, known) = (Places::Moved { known: false }, Places::Moved { known: true });

    let (places, first, _) = look_at(&Driver::usual());
    assert_eq!((places, look_at(&Driver::usual())), (Places::First, (Places::Same, first, String::new())));

    let (places, third, stands) = look_at(&Driver::further(3));
    assert_eq!((places, stands), (new, format!("- - - {}", row(&mut (0..SAMPLERS - 3)))));
    assert_ne!(third, first);
    let one_less = Driver::usual().with_one_as(9, 4);
    let (places, less, stands) = look_at(&one_less);
    assert_eq!((places, stands), (new, format!("{} -", row(&mut (0..SAMPLERS).filter(|&at| at != 9)))));
    assert!(![first, third].contains(&less), "a setting that makes two of them one moves only some");

    for _ in 0..2 {
        assert_eq!(
            [look_at(&Driver::usual()).0, look_at(&Driver::usual().with_another_setting()).0],
            [Places::Same; 2]
        );
        assert_eq!(look_at(&Driver::usual()).1, first, "read otherwise, from the same places");
        assert_eq!([&Driver::further(3), &one_less].map(|driver| look_at(driver).1), [third, less]);
        assert_eq!([&Driver::further(3), &one_less].map(|driver| look_at(driver).0), [known; 2]);
    }

    let fourth = Driver::further(4);
    let at_once: Vec<_> = std::thread::scope(|threads| {
        let looks: Vec<_> = (0..6).map(|_| threads.spawn(|| look_at(&fourth))).collect();
        looks.into_iter().map(|look| look.join().expect("looked at")).collect()
    });
    assert_eq!(at_once.iter().filter(|(places, ..)| *places == new).count(), 1, "the others wait for the first");
    assert!(at_once.iter().all(|(places, start, _)| [new, known].contains(places) && *start == at_once[0].1));

    keep(&file, &Kept { blob: vec![1; 64], ..Driver::usual().compiled().expect("compiled") }).expect("kept");
    assert_eq!(look_at(&Driver::further(3)).1, third, "that of the expected places is not needed for this");
    let (places, again, _) = look_at(&Driver::usual());
    assert_eq!((places, look_at(&Driver::usual()).1), (Places::First, again), "the driver refused the one kept");
    assert_ne!(again, first);

    let count = || files_of(&file).iter().filter(|file| file.exists()).count();
    assert_eq!(count(), 4);
    assert!((5..12).all(|by| look_at(&Driver::further(by)).0 == new));
    assert_eq!((count(), look_at(&Driver::usual()).1), (KEPT, again), "no more than these, the first one stays");
    assert_eq!([look_at(&Driver::further(11)).0, look_at(&Driver::further(3)).0], [known, new], "the oldest one left");
}

#[test]
fn a_driver_that_puts_a_kept_program_right_hides_no_move() {
    let [new, known] = [false, true].map(|known| Places::Moved { known });
    let [usual, further] = [Driver::usual(), Driver::further(3)];
    let folder = Folder::new("put right");
    let file = folder.0.join("static-samplers.bin");
    let start = |driver: &Driver| look(driver, &file).expect("looked at").places;
    assert_eq!([&usual, &usual, &further].map(start), [Places::First, Places::Same, new]);
    for _ in 0..3 {
        assert_eq!([&further, &further, &usual, &usual].map(start), [known, known, Places::Same, Places::Same]);
    }
    std::fs::remove_file(&files_of(&file)[1]).expect("removed");
    assert_eq!([&further, &further, &usual].map(start), [new, known, Places::Same], "though one is lost");
}

#[test]
fn a_driver_that_only_compiles_otherwise_has_nothing_made_again() {
    let [new, known] = [false, true].map(|known| Places::Moved { known });
    let [usual, further] = [Driver::usual(), Driver::further(3)];
    let [never, never_further] = [usual.clone(), further].map(Driver::never_twice_the_same);
    let another_maker = Driver { holds_places: false, ..never.clone() };
    let looks = |name: &str, starts: &[(&Driver, Places)]| {
        let folder = Folder::new(name);
        let file = folder.0.join("static-samplers.bin");
        for (n, (driver, places)) in starts.iter().enumerate() {
            assert_eq!(look(*driver, &file).expect("looked at").places, *places, "{name}, start {n}");
        }
        spare_of(&file).exists()
    };
    let same = Places::Same;
    let since = [(&usual, Places::First), (&usual, same), (&never, same), (&never, same), (&usual, same)];
    assert!(looks("another way since", &since), "one beside it, once the driver made the first one again");
    let ever = [(&never, Places::First), (&never, same), (&never, same)];
    let moved = [(&never_further, new), (&never_further, known), (&never, same), (&never_further, known)];
    assert!(!looks("never the same", &[&ever[..], &moved].concat()), "none beside it, what it reads tells");
    assert!(!looks("another maker", &[(&another_maker, Places::First), (&another_maker, same)]), "not compared");
}

#[test]
fn only_a_program_the_driver_refuses_is_replaced() {
    let folder = Folder::new("refused");
    let file = folder.0.join("static-samplers.bin");
    let start = |driver: &Driver| match look(driver, &file) {
        Ok(looked) => Ok((looked.places, looked.kept.expect("kept").start())),
        Err(e) => Err(e.code()),
    };
    let (_, first) = start(&Driver::usual()).expect("looked at");
    for why in [E_OUTOFMEMORY, E_FAIL, DXGI_ERROR_DEVICE_REMOVED] {
        assert_eq!(start(&Driver::failing(why)), Err(why));
        assert_eq!(start(&Driver::usual()), Ok((Places::Same, first)), "it stays");
    }
    let mut last = first;
    for why in [E_INVALIDARG, D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH] {
        let (places, start) = start(&Driver::failing(why)).expect("another");
        assert!(places == Places::First && start != std::mem::replace(&mut last, start));
    }
    assert_eq!(start(&Driver::usual()), Ok((Places::Same, last)));
}

#[test]
fn a_driver_that_ends_two_starts_is_asked_no_more() {
    const NAME: &str = "a_driver_that_ends_two_starts_is_asked_no_more";
    let asked = |card: &dyn Fn(&Path) -> Result<Looked>, folder: &Path| {
        !card(&folder.join("static-samplers.bin")).is_err_and(|e| e.code() == E_ABORT)
    };
    if is_the_child() {
        let folder = PathBuf::from(std::env::var_os(FOLDER).expect("a folder"));
        assert!(!asked(&|file| look(&Ending, file), &folder));
        return;
    }
    let folder = Folder::new("ended");
    let ends_the_start = || {
        let run = a_process_for(module_path!(), NAME, true).env(FOLDER, &folder.0).output().expect("a process");
        run.status.code() == Some(3)
    };
    let usual = || asked(&|file| look(&Driver::usual(), file), &folder.0);
    assert!(ends_the_start() && usual(), "one may have been stopped by the player");
    assert_eq!(folder.0.read_dir().expect("a folder").count(), 1, "nothing beside the program");
    assert!(ends_the_start() && ends_the_start() && !ends_the_start() && !usual());

    let folder = Folder::new("card lost");
    let lost = Driver { lives: false, ..Driver::failing(DXGI_ERROR_DEVICE_REMOVED) };
    let [usual, lost] = [Driver::usual(), lost].map(|driver| move |file: &Path| look(&driver, file));
    assert!(asked(&usual, &folder.0) && asked(&lost, &folder.0) && asked(&lost, &folder.0));
    assert!(!asked(&lost, &folder.0) && !asked(&usual, &folder.0));
}

#[test]
fn a_file_another_start_takes_away_is_asked_for_again() {
    const DELETE: u32 = 0x1_0000;
    const DELETED_WHEN_CLOSED: u32 = 0x400_0000;
    const BY_ALL: u32 = 7;
    let folder = Folder::new("taken away");
    let file = folder.0.join("static-samplers.bin");
    let at = file.with_extension("asked");
    let held = OpenOptions::new().write(true).create(true).truncate(false).share_mode(BY_ALL).open(&at).expect("made");
    let away = OpenOptions::new().access_mode(DELETE).share_mode(BY_ALL).custom_flags(DELETED_WHEN_CLOSED).open(&at);
    drop(away.expect("opened"));
    assert_eq!(File::open(&at).map(drop).map_err(|e| e.raw_os_error()), Err(Some(5)), "on its way out");
    let turn = std::thread::scope(|threads| {
        let turn = threads.spawn(|| Turn::take_within(&file, Duration::from_secs(60)));
        std::thread::sleep(Duration::from_millis(50));
        drop(held);
        turn.join().expect("a thread")
    });
    let turn = turn.expect("its turn");
    assert_eq!(turn.unfinished, 0);
    turn.over();
    assert!(!at.exists());

    std::fs::create_dir(&at).expect("a folder in its place");
    assert!(Turn::take_within(&file, Duration::ZERO).is_err(), "one that is never given is refused in the end");
}

#[test]
fn the_program_is_kept_for_the_next_starts() {
    let folder = Folder::new("kept");
    let store = folder.0.join("not made yet");
    let file = store.join("static-samplers.bin");
    let kept = || match kept_at(&file).expect("read") {
        Found::Kept(kept) => kept,
        _ => panic!("nothing kept"),
    };
    on_the_software_card(|card| {
        let look = || {
            let looked = look(card, &file).expect("looked at");
            assert_eq!(looked.kept.expect("kept").bytes(), kept().bytes());
            looked.places
        };
        assert_eq!(look(), Places::First);
        let first = kept();
        assert!(!first.blob.is_empty() && !spare_of(&file).exists());
        assert_eq!([look(), look()], [Places::Same; 2]);
        assert_eq!(kept().bytes(), first.bytes(), "left as it was");

        let older = Older { before: Before::Fits, sample: [[24, 0, 1], [2, 3, 4]] };
        let mut other = Kept { blob: first.blob.clone(), older, ..first };
        other.reads[9][3] ^= 0x40;
        keep(&file, &other).expect("kept");
        assert_eq!(look(), Places::Same, "it reads as one compiled now");
        other.reads = first.reads;
        assert_eq!(kept().bytes(), other.bytes(), "what it reads now is kept");
        assert_eq!(kept().start(), first.start(), "the programs of that start fit still");

        let mut bytes = first.bytes();
        bytes[100] ^= 1;
        std::fs::write(&file, &bytes).expect("written");
        assert!(matches!(kept_at(&file), Ok(Found::Damaged)));
        assert_eq!(look(), Places::First, "another in the place of a damaged one");
        assert_eq!(look(), Places::Same);
        assert_ne!(kept().start(), first.start(), "where the programs of the earlier starts stand is not known");

        keep(&file, &Kept { blob: vec![1; 64], ..kept() }).expect("kept");
        assert_eq!(look(), Places::First, "another in the place of one the driver refuses");
        assert_eq!(look(), Places::Same);

        let left: Vec<_> = store.read_dir().expect("a folder").map(|entry| entry.expect("an entry").path()).collect();
        assert_eq!(left, [file.clone(), spare_of(&file)], "nothing else beside it");
    });
}

#[test]
fn only_programs_of_places_moved_are_named_otherwise() {
    let today = |places, start| Today {
        places,
        start,
        file: PathBuf::new(),
        holds_places: true,
        known: Older::NOT_ASKED,
        before: AtomicU8::new(0),
    };
    let [new, known] = [false, true].map(|known| Places::Moved { known });
    let mark = |places, start| today(places, start).mark();
    assert_eq!(
        [mark(Places::First, Some(7)), mark(Places::Same, Some(7)), mark(Places::First, None)],
        [const { String::new() }; 3]
    );
    assert!(mark(new, Some(7)) == mark(known, Some(7)) && !mark(new, Some(7)).is_empty());
    assert!(mark(new, Some(7)) != mark(new, Some(8)) && !mark(new, None).is_empty());

    const NAME: &str = "only_programs_of_places_moved_are_named_otherwise";
    if !is_the_child() {
        for case in ["kept", "not kept"] {
            ran(a_process_for(module_path!(), NAME, true).env(CASE, case));
        }
        return;
    }
    crate::host::install_warp();
    let with = |samplers: &[Entry]| {
        let samplers: Vec<_> =
            samplers.iter().zip(0..).map(|(e, n)| sampler_order::desc(e, n, 0, D3D12_SHADER_VISIBILITY_ALL)).collect();
        let root = sampler_order::serialize(&[], &samplers).expect("serialized");
        blobs::name("compute", &root, &[b"code"], "state")
    };
    let names = || [with(&TABLE[7..8]), with(&[])];
    let before = names();
    let start = (std::env::var(CASE).expect("a case") == "kept").then_some(7);
    assert!(TODAY.set(today(new, start)).is_ok(), "not looked at without a store");
    let after = names();
    assert_ne!(after[0], before[0], "a pipeline with static samplers");
    assert_eq!(after[1], before[1], "one without any");
    assert_eq!(after.map(|name| blobs::without_blob(&name)), [start.is_none(), false], "kept where its places are");
    assert!(!before.iter().any(|name| blobs::without_blob(name)));
}

#[test]
fn a_start_looks_once_its_device_and_the_folder_are_known() {
    const NAME: &str = "a_start_looks_once_its_device_and_the_folder_are_known";
    if is_the_child() {
        let use_folder = || crate::pipeline::use_pipeline_cache(std::env::var_os(FOLDER).expect("a folder").into());
        let device_first = std::env::var(CASE).expect("a case") == "device first";
        if !device_first {
            use_folder();
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        if device_first {
            assert!(TODAY.get().is_none(), "no folder yet");
            use_folder();
        }
        host.log_messages();
        assert!(host.static_samplers.is_some());
        let places = TODAY.get().map(|today| today.places);
        return println!("places {places:?}, {} messages", crate::host::debug_layer::messages());
    }
    let folder = Folder::new("start");
    let [game, worker] = ["device first", "folder first"];
    for (asked, case, told) in
        [("1", game, "Some(First)"), ("1", worker, "Some(Same)"), ("1", game, "Some(Same)"), ("0", game, "None")]
    {
        let mut process = a_process_for(module_path!(), NAME, true);
        process.envs([("COROQ_D3D12_DEBUG", "1"), (SWITCH, asked), (AHEAD, "3"), (CASE, case)]);
        let said = ran(process.env(FOLDER, &folder.0));
        assert!(said.contains(&format!("places {told}, 0 messages")), "{case}\n{said}");
    }
    let files = folder.0.read_dir().expect("a folder").map(|file| file.expect("a file").file_name());
    let spares = files.map(|name| name.to_string_lossy().ends_with(".spare.bin")).collect::<Vec<_>>();
    assert_eq!(spares, [false, true], "one for the card and its driver, with one beside it");
}

#[test]
fn what_the_older_programs_are_is_found_once() {
    const NAME: &str = "what_the_older_programs_are_is_found_once";
    if is_the_child() {
        let folder = PathBuf::from(std::env::var_os(FOLDER).expect("a folder"));
        crate::pipeline::use_pipeline_cache(folder);
        crate::host::install_warp();
        crate::host::host().expect("a device");
        let file = &TODAY.get().expect("asked").file;
        let on_disk = || match kept_at(file) {
            Ok(Found::Kept(kept)) => (kept.start(), kept.older),
            _ => panic!("nothing kept"),
        };
        let start = today().expect("a start");
        let told = |before, sample| (start, Older { before, sample });
        assert_eq!((sampled(), before(), on_disk()), (true, Before::NotAsked, (start, Older::NOT_ASKED)));
        let [few, many] = [[[3, 0, 0], [0; 3]], [[24, 0, 0], [0; 3]]];
        assert!(!settle_before(Before::NotAsked, few));
        assert_eq!((sampled(), before(), on_disk()), (true, Before::NotAsked, told(Before::NotAsked, few)));
        assert!(settle_before(Before::Fits, many) && !settle_before(Before::Fits, many));
        assert_eq!((sampled(), before(), on_disk()), (false, Before::Fits, told(Before::Fits, many)));
        assert!(!found_elsewhere_since());
        assert!(settle_before(Before::Elsewhere, few) && !settle_before(Before::Fits, many));
        assert_eq!((sampled(), before(), on_disk()), (false, Before::Elsewhere, told(Before::Elsewhere, many)));
        assert!(found_elsewhere_since());
        std::fs::remove_file(file).expect("removed");
        assert!(!settle_before(Before::Fits, few) && before() == Before::Elsewhere, "said, though not kept");
        assert_eq!(file.parent().expect("a folder").read_dir().expect("a folder").count(), 0);
        return;
    }
    let folder = Folder::new("older");
    ran(a_process_for(module_path!(), NAME, true).env(FOLDER, &folder.0));
}

#[test]
fn the_program_players_have_kept_stays_the_same() {
    let digest =
        PROGRAM.iter().fold(0xCBF2_9CE4_8422_2325, |h: u64, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3));
    assert_eq!(
        digest, 0xFCC8_DDAC_5EDE_2427,
        "another one has every player prepare every program with static samplers again"
    );
}

#[test]
#[ignore = "asks the PC's own card for about half a minute, run alone with --ignored --nocapture"]
fn a_table_further_on_is_seen_on_the_card() {
    const NAME: &str = "a_table_further_on_is_seen_on_the_card";
    if is_the_child() {
        let folder = PathBuf::from(std::env::var_os(FOLDER).expect("a folder"));
        crate::pipeline::use_pipeline_cache(folder);
        let host = crate::host::host().expect("a device");
        let today = TODAY.get().expect("asked");
        println!("places\t{:?}\tmade by {:x}", Some(today.places), crate::host::made_vendor().unwrap_or(0));
        let card = Card { device: &host.device, queue: &queue_of(&host.device), holds_places: true };
        let began = Instant::now();
        let again = look(&card, &today.file).map(|looked| (looked.places, looked.stands));
        println!("again\t{again:?} in {:.1} ms", began.elapsed().as_secs_f64() * 1e3);
        if std::env::var_os(CASE).is_some() {
            let told = card.compiled().expect("compiled").reads;
            for (at, file) in files_of(&today.file).iter().enumerate() {
                let Ok(Found::Kept(kept)) = kept_at(file) else { continue };
                let read = |cached| {
                    let read = card.made(kept.own, cached).expect("a pipeline").let_go();
                    if alike(&read, &told) { "right" } else { "others" }
                };
                let marked = [&kept.blob[..], &[7; 16]].concat();
                let [from_blob, with_more, compiled] = [Some(&kept.blob[..]), Some(&marked[..]), None].map(read);
                let again = card.compiled_now(&kept).expect("compiled").expect("asked to");
                let apart = kept.blob.iter().zip(&again).filter(|(kept, again)| kept != again).count();
                println!(
                    "kept {at}\tfrom its blob {from_blob}, with 16 bytes more {with_more}, compiled again {compiled}, \
                     {apart} bytes apart of {} and {}",
                    kept.blob.len(),
                    again.len()
                );
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        return;
    }
    let folder = Folder::new("card");
    let run = |ahead: &str, set: &[(&str, &str)]| {
        let mut process = a_process_for(module_path!(), NAME, false);
        process.env(FOLDER, &folder.0).env(AHEAD, ahead).envs(set.iter().copied());
        let said = ran(&mut process);
        println!("--- {ahead} made ahead {set:?}\n{said}");
        said
    };
    let [new, known] = ["Moved { known: false }", "Moved { known: true }"];
    let short: &[(&str, &str)] = &[];
    let [each_kept, traces] = [(CASE, "each one kept"), ("COROQ_D3D12_DRED", "1")];
    let plan: [(&str, &[(&str, &str)], &str); 18] = [
        ("0", short, "First"),
        ("0", short, "Same"),
        ("0", &[each_kept, traces], "Same"),
        ("0", short, "Same"),
        ("3", short, new),
        ("3", short, known),
        ("3", short, known),
        ("0", short, "Same"),
        ("40", short, new),
        ("3", short, known),
        ("40", short, known),
        ("0", &[each_kept], "Same"),
        ("3", &[each_kept], known),
        ("40", &[each_kept], known),
        ("0", short, "Same"),
        ("3", short, known),
        ("40", short, known),
        ("3", short, known),
    ];
    let mut told: Vec<_> = plan.into_iter().map(|(ahead, set, told)| (told, run(ahead, set))).collect();
    let mut files = folder.0.read_dir().expect("a folder").map(|entry| entry.expect("an entry").path());
    if let Some(of_the_first_move) = files.find(|path| path.to_string_lossy().ends_with(".1.bin")) {
        std::fs::remove_file(of_the_first_move).expect("removed");
    }
    told.extend([("3", new), ("3", known), ("0", "Same")].map(|(ahead, told)| (told, run(ahead, short))));
    if told[0].1.contains("made by 10de") {
        for (n, (told, said)) in told.iter().enumerate() {
            assert!(said.contains(&format!("places\tSome({told})")), "start {n} is not what this start said: {told}");
        }
    }
}
