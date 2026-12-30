// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod builds;
mod desk;
mod driver;
mod first;
#[cfg(test)]
mod on_card;
mod order;
mod pack;
mod weights;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::CStr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use windows::core::Interface;

use super::nr::unlock::{compiler::Compiler, fatbin, let_go, load, options};
use crate::host::Host;
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::library::{Loaded, Module, check_image, check_sites, digest, put_back, write_all};
use builds::{Build, RECONSTRUCTION, SUPER_RESOLUTION};
use desk::{Counts, Desk, Ours, Ready};
use driver::Driver;
use order::Orders;
use pack::{Lighter, Pack, Pass, Set};
use weights::Laid;

const FOLDER: &str = "dlss-int8";
const FILE: &str = "kernels.bin";
const SHIPPED: &str = "1ca82eb22bc25ed87a872d60e58a392cafa02d81338f196ba62f4233cd4f2421";
const FOR_A_TRIAL: &str = "b215606ac4a1226b0388a7d191e441d9ed0adf4f3953f699eb93ad9e965dbd7e";

const STOPPED_LAST_TIME: &str = "the last session ended during its first pictures with them; off, then on again, tries once more";

const RECONSTRUCTION_F: u8 = b'F';
const NETWORKS: [u8; 3] = [b'M', b'L', RECONSTRUCTION_F];
const COMPILER_THREADS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Choice {
    Off,
    Precision,
    Performance,
}

impl Choice {
    pub const ALL: [Choice; 3] = [Choice::Off, Choice::Precision, Choice::Performance];

    pub fn word(self) -> &'static str {
        match self {
            Choice::Off => "off",
            Choice::Precision => "precision",
            Choice::Performance => "performance",
        }
    }

    pub fn of_word(word: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|choice| choice.word().eq_ignore_ascii_case(word.trim()))
    }

    fn performance(self) -> Option<bool> {
        (self != Choice::Off).then_some(self == Choice::Performance)
    }
}

const UNSET: u8 = u8::MAX;

static SETTING: AtomicU8 = AtomicU8::new(UNSET);

fn by_environment(value: Option<&str>) -> Option<Choice> {
    match value?.trim() {
        "0" => Some(Choice::Off),
        "1" => Some(Choice::Precision),
        word => Choice::of_word(word),
    }
}

fn at_the_start() -> Option<Choice> {
    static READ: OnceLock<Option<Choice>> = OnceLock::new();
    *READ.get_or_init(|| by_environment(std::env::var("COROQ_DLSS_INT8").ok().as_deref()))
}

pub fn chosen() -> Choice {
    let setting = SETTING.load(Relaxed);
    Choice::ALL.into_iter().find(|&choice| choice as u8 == setting).or_else(at_the_start).unwrap_or(Choice::Off)
}

pub fn choose(choice: Choice) {
    let before = chosen();
    SETTING.store(choice as u8, Relaxed);
    if before == choice {
        return;
    }
    tracing::info!(choice = choice.word(), "DLSS in INT8: the player's choice (graphics.json dlss_int8)");
    let mut stage = held(&STAGE);
    if let Stage::Refused(_) = *stage {
        first::forget();
        *stage = Stage::NextStart;
    }
    drop(stage);
    if let Some(opened) = opened() {
        opened.follow(chosen(), None);
    }
}

pub(crate) fn ended_well() {
    first::ended_well();
}

pub(crate) fn card_lost() {
    first::card_lost();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Way {
    generation: u32,
    card: u32,
}

impl Way {
    fn of(shown: Tier, real: Tier) -> Option<Way> {
        let of = |tier: Tier| match tier {
            Tier::Rtx20 => Some(75),
            Tier::Rtx30 => Some(86),
            Tier::Rtx40 => Some(89),
            Tier::Rtx50 => Some(120),
            _ => None,
        };
        if !matches!(shown, Tier::Rtx20 | Tier::Rtx30) {
            return None;
        }
        Some(Way { generation: of(shown)?, card: of(real)? })
    }

    fn is_a_trial(self) -> bool {
        self.generation != self.card
    }
}

#[derive(Clone, Copy)]
struct Opened {
    way: Way,
    desk: &'static Desk,
}

enum Stage {
    Untouched,
    NextStart,
    Refused(String),
    Opened(Opened),
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Untouched);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn opened() -> Option<Opened> {
    match &*held(&STAGE) {
        Stage::Opened(opened) => Some(*opened),
        _ => None,
    }
}

pub fn at_the_next_start() -> bool {
    matches!(*held(&STAGE), Stage::NextStart | Stage::Refused(_))
}

pub(crate) fn asks_for_the_model_f() -> bool {
    opened().is_some() && chosen() != Choice::Off
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    NotOffered,
    Off,
    NothingToLighten,
    NextStart,
    Preparing,
    On,
    SetAside,
    Refused(String),
}

pub fn state() -> State {
    if Way::of(offer::tier(), offer::real_tier()).is_none() || !there() {
        return State::NotOffered;
    }
    let Some(performance) = chosen().performance() else { return State::Off };
    let state = match &*held(&STAGE) {
        Stage::Untouched => State::Preparing,
        Stage::NextStart => State::NextStart,
        Stage::Refused(why) if why == STOPPED_LAST_TIME => return State::SetAside,
        Stage::Refused(why) => return State::Refused(why.clone()),
        Stage::Opened(Opened { desk, .. }) => match desk.counts().refused {
            Some(status) => return State::Refused(format!("the driver refused one ({status})")),
            None if desk.lighter(performance).is_some() => State::On,
            None => State::Preparing,
        },
    };
    if something_to_lighten() { state } else { State::NothingToLighten }
}

fn something_to_lighten() -> bool {
    use super::{dlss, rr};
    let reconstruction = rr::asked() && rr::locked().is_none() && rr::may_run_the_model_f();
    reconstruction || dlss::preset_letter().is_none_or(|letter| lighter_letter(&letter))
}

fn lighter_letter(letter: &str) -> bool {
    matches!(letter.as_bytes(), [letter] if NETWORKS.contains(letter) && *letter != RECONSTRUCTION_F)
}

fn program_folder() -> PathBuf {
    std::env::current_exe().ok().and_then(|program| program.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn place() -> PathBuf {
    std::env::var_os("COROQ_DLSS_INT8_PACK")
        .filter(|path| !path.is_empty())
        .map_or_else(|| program_folder().join(FOLDER).join(FILE), PathBuf::from)
}

pub fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| place().is_file())
}

fn read_pack(way: Way) -> Result<Pack, String> {
    let path = place();
    let bytes = std::fs::read(&path).map_err(|e| format!("{} was not read ({e})", path.display()))?;
    let sum = crate::platform::sha256(&bytes).ok_or("the system's SHA-256 refused the kernels")?;
    if sum != if way.is_a_trial() { FOR_A_TRIAL } else { SHIPPED } {
        let (size, start) = (bytes.len(), sum.get(..12).unwrap_or_default());
        return Err(format!("{} is not the file of this version ({size} bytes, sha256 {start}...)", path.display()));
    }
    Pack::of(bytes).ok_or_else(|| format!("{} does not read as expected", path.display()))
}

fn sequence(pack: &Pack, way: Way, performance: bool, network: u8) -> Option<Vec<&Pass>> {
    pack.sequence(Set { performance, generation: way.generation, network })
}

fn orders(pack: &Pack, way: Way) -> Result<Orders, String> {
    let names = |performance: bool| -> Option<Vec<Vec<&CStr>>> {
        let of = |network| {
            let passes = sequence(pack, way, performance, network)?;
            Some(passes.into_iter().map(|pass| pass.name.as_c_str()).collect())
        };
        NETWORKS.into_iter().map(of).collect()
    };
    match [false, true].map(names) {
        [Some(precision), Some(performance)] if precision == performance => Ok(Orders::of(precision)),
        _ => Err("the kernels are not those of the networks this version knows".to_owned()),
    }
}

fn lift(module: &mut impl Module, build: &'static Build, [maker, launcher]: [usize; 2]) -> Result<(), String> {
    let places = [(build.function_maker, maker), (build.launcher, launcher)];
    if places.iter().any(|&(rva, _)| module.read(rva, 8).as_deref() != Some(&[0; 8])) {
        return Err("the places of the driver's functions are not empty".to_owned());
    }
    let table = [&build.table];
    check_sites(module, &table).map_err(|(_, why)| why)?;
    write_all(module, &table).map_err(|(why, undone)| format!("{why}{}", if undone { "" } else { "; it could not be put back" }))?;
    for (rva, address) in places {
        let address = (address as u64).to_le_bytes();
        if module.write(rva, &address).is_err() || module.read(rva, 8).as_deref() != Some(&address) {
            let emptied = places.iter().all(|&(rva, _)| module.write(rva, &[0; 8]).is_ok());
            let back = put_back(module, &table) && emptied;
            return Err(format!("our functions were not placed{}", if back { "" } else { "; it could not be put back" }));
        }
    }
    Ok(())
}

fn library(folder: &Path, build: &'static Build) -> Result<(), String> {
    let path = folder.join(build.file);
    let (size, sha256) = digest(&path)?;
    if !build.is(size, &sha256) {
        let start = sha256.get(..12).unwrap_or_default();
        return Err(format!("{} is not {} ({size} bytes, sha256 {start}...)", path.display(), build.name()));
    }
    let base = load(&path).map_err(|why| format!("{} was not loaded ({why})", build.file))?;
    let mut module = Loaded::new(base);
    let ours = [desk::make_function as driver::MakeFunction as usize, desk::launch as driver::Launch as usize];
    let done = match module.version() {
        Some(version) if version == build.identity.version => {
            check_image(&module, &build.identity).and_then(|()| lift(&mut module, build, ours))
        }
        _ => Err("the loaded library has another version".to_owned()),
    };
    done.map_err(|why| {
        let_go(base);
        format!("{}: {why}", build.file)
    })
}

fn open(folder: &Path, way: Way) -> Result<(Opened, Pack, String), String> {
    let pack = read_pack(way)?;
    let orders = orders(&pack, way)?;
    let driver = Driver::found().ok_or("this driver does not offer what they need")?;
    let desk = desk::open(Desk::new(driver, orders));
    let (mut taken, mut refused) = (Vec::new(), Vec::new());
    for build in [&RECONSTRUCTION, &SUPER_RESOLUTION] {
        match library(folder, build) {
            Ok(()) => taken.push(build.name()),
            Err(why) => refused.push(why),
        }
    }
    if taken.is_empty() {
        return Err(refused.join("; "));
    }
    let said = [taken.join(", "), refused.join("; ")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
    Ok((Opened { way, desk }, pack, said.join("; without ")))
}

pub(crate) fn before_ngx(models: Option<&str>) {
    let Some(way) = Way::of(offer::tier(), offer::real_tier()) else { return };
    let choice = chosen();
    if choice == Choice::Off {
        first::forget();
        *held(&STAGE) = Stage::NextStart;
        return;
    }
    if !there() {
        tracing::info!("DLSS in INT8: chosen, but {} is not in this package; NVIDIA's own kernels stay", place().display());
        return;
    }
    let began = Instant::now();
    let models = models.map_or_else(program_folder, PathBuf::from);
    let stopped = first::ended_badly(choice);
    let opened = if stopped { Err(STOPPED_LAST_TIME.to_owned()) } else { open(&models, way) };
    match opened {
        Ok((opened, pack, libraries)) => {
            tracing::info!(
                choice = choice.word(),
                ?way,
                libraries,
                took_ms = began.elapsed().as_millis() as u64,
                "DLSS in INT8: this card has no FP8, lighter kernels take the place of NVIDIA's at each launch; in this process's \
                 memory only, the signed files are not changed (COROQ_DLSS_INT8=0 leaves them out)"
            );
            *held(&STAGE) = Stage::Opened(opened);
            opened.follow(choice, Some(pack));
        }
        Err(why) => {
            tracing::warn!("DLSS in INT8: nothing was changed, NVIDIA's own kernels stay: {why}");
            *held(&STAGE) = Stage::Refused(why);
        }
    }
}

impl Opened {
    fn follow(self, choice: Choice, pack: Option<Pack>) {
        self.desk.choose(choice.performance());
        if let Some(performance) = choice.performance() {
            self.make_ready(performance, pack);
        }
    }

    fn make_ready(self, performance: bool, pack: Option<Pack>) {
        static BEGUN: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
        if BEGUN[usize::from(performance)].swap(true, Relaxed) {
            return;
        }
        let work = move || {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
            let began = Instant::now();
            let made = catch_unwind(AssertUnwindSafe(|| {
                let host = crate::host::host().ok_or("no host D3D12 device")?;
                let pack = pack.map_or_else(|| read_pack(self.way), Ok)?;
                prepared(host, self, &pack, performance)
            }));
            match made.unwrap_or_else(|_| Err("its thread stopped".to_owned())) {
                Ok((ready, weights)) => {
                    tracing::info!(
                        performance,
                        passes = ready.iter().flatten().flatten().count(),
                        weights_kb = weights / 1024,
                        took_ms = began.elapsed().as_millis() as u64,
                        "DLSS in INT8: the lighter kernels are ready"
                    );
                    self.desk.serve(performance, ready);
                    first::watch(self.desk, performance);
                }
                Err(why) => {
                    tracing::warn!(performance, "DLSS in INT8: NVIDIA's own kernels stay: {why}");
                    self.desk.choose(None);
                    *held(&STAGE) = Stage::Refused(why);
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("coroq-int8-kernels".into()).spawn(work) {
            tracing::warn!("DLSS in INT8: NVIDIA's own kernels stay, no thread to prepare the others ({e})");
        }
    }
}

fn wanted(network: u8) -> bool {
    network == RECONSTRUCTION_F || super::dlss::may_ask_for_the_model(network)
}

fn prepared(host: &Host, opened: Opened, pack: &Pack, performance: bool) -> Result<(Ready, usize), String> {
    let Opened { way, desk } = opened;
    let compiler = way.is_a_trial().then(|| Compiler::open(&super::dlss::core_folders())).transpose()?;
    let (mut laid, mut functions, mut places) = (Laid::default(), HashMap::new(), HashMap::new());
    let mut one = |pass: &Pass, lighter: &Lighter| -> Result<Ours, String> {
        let plain = |piece| pack.plain(piece).ok_or_else(|| format!("{} does not read as expected", pass.name.to_string_lossy()));
        let at = match places.entry(lighter.weights) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(new) => *new.insert(laid.add(&plain(lighter.weights)?)),
        };
        let function = match functions.entry((lighter.kernel, pass.name.clone())) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(new) => {
                let module = Vec::leak(module(plain(lighter.kernel)?, compiler.as_ref(), way.card)?);
                *new.insert(desk.driver().function(host.device.as_raw(), module, &pass.name)?)
            }
        };
        let tables = lighter.tables.map(|table| at + u64::from(table));
        let Lighter { given, weights_at, block, .. } = *lighter;
        Ok(Ours { function, given, weights_at, weights: at, tables, block })
    };
    let mut ready: Ready = Vec::with_capacity(NETWORKS.len());
    for network in NETWORKS {
        let passes = sequence(pack, way, performance, network).ok_or("a network is not whole")?;
        let ours = |pass: &Pass| pass.lighter.as_ref().filter(|_| wanted(network)).map(|lighter| one(pass, lighter)).transpose();
        ready.push(passes.into_iter().map(ours).collect::<Result<_, _>>()?);
    }
    let there = laid.to_the_card(host)?;
    let base = unsafe { there.GetGPUVirtualAddress() };
    for ours in ready.iter_mut().flatten().flatten() {
        ours.weights += base;
        ours.tables.iter_mut().for_each(|table| *table += base);
    }
    std::mem::forget(there);
    Ok((ready, laid.len()))
}

fn module(kernel: Vec<u8>, compiler: Option<&Compiler>, card: u32) -> Result<Vec<u64>, String> {
    let Some(compiler) = compiler else { return Ok(words(&kernel)) };
    let text = String::from_utf8(kernel).map_err(|_| "a kernel's text does not read as expected".to_owned())?;
    Ok(fatbin::wrap(&compiler.machine_code(text, &options(card, COMPILER_THREADS))?, card))
}

fn words(bytes: &[u8]) -> Vec<u64> {
    let word = |eight: &[u8]| {
        let mut word = [0; 8];
        word[..eight.len()].copy_from_slice(eight);
        u64::from_le_bytes(word)
    };
    bytes.chunks(8).map(word).collect()
}

pub(crate) fn line() -> Option<String> {
    let Counts { ours, theirs, out_of_order, other_size, functions, refused } = opened()?.desk.counts();
    let refused = refused.map_or_else(String::new, |status| format!("; the driver refused one ({status}) and they stopped"));
    Some(format!(
        "DLSS in INT8: {ours} passes launched with the lighter kernels, {theirs} with NVIDIA's own ({out_of_order} out of order, \
         {other_size} of another size), {functions} functions known{refused}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::library::stand_in::Memory;
    use pack::made::{Told, pack};

    #[test]
    fn the_choice_is_read_from_the_environment_first() {
        let read = |value| by_environment(value);
        assert_eq!(read(None), None);
        assert_eq!([read(Some("")), read(Some("other"))], [None; 2]);
        assert_eq!([read(Some("0")), read(Some(" OFF "))], [Some(Choice::Off); 2]);
        assert_eq!([read(Some("1")), read(Some("precision"))], [Some(Choice::Precision); 2]);
        assert_eq!(read(Some("Performance")), Some(Choice::Performance));
        assert_eq!(Choice::ALL.map(Choice::performance), [None, Some(false), Some(true)]);
    }

    #[test]
    fn super_resolution_has_two_models_to_lighten() {
        let lighter: Vec<&str> = ["J", "K", "L", "M", "F", "", "default", "ML"].into_iter().filter(|letter| lighter_letter(letter)).collect();
        assert_eq!(lighter, ["L", "M"]);
    }

    #[test]
    fn only_cards_without_fp8_get_them() {
        let way = |generation, card| Some(Way { generation, card });
        assert_eq!(Way::of(Tier::Rtx30, Tier::Rtx30), way(86, 86));
        assert_eq!(Way::of(Tier::Rtx20, Tier::Rtx20), way(75, 75));
        assert_eq!(Way::of(Tier::Rtx30, Tier::Rtx50), way(86, 120));
        assert!(Way::of(Tier::Rtx30, Tier::Rtx50).is_some_and(Way::is_a_trial));
        assert!(!Way::of(Tier::Rtx30, Tier::Rtx30).is_some_and(Way::is_a_trial));
        for tier in [Tier::Rtx40, Tier::Rtx50, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown] {
            assert_eq!(Way::of(tier, tier), None);
        }
        assert_eq!(Way::of(Tier::Rtx30, Tier::Amd), None);
    }

    fn at_rest(build: &'static Build) -> Memory {
        let mut memory = Memory::holding(&[&build.table]);
        memory.bytes.resize((build.launcher + 8 - memory.at) as usize, 0);
        memory
    }

    #[test]
    fn our_functions_are_placed_and_the_library_stops_clearing_them() {
        for build in [&RECONSTRUCTION, &SUPER_RESOLUTION] {
            let mut memory = at_rest(build);
            assert_eq!(lift(&mut memory, build, [0x1234, 0x5678]), Ok(()));
            let place = |rva| u64::from_le_bytes(memory.read(rva, 8).unwrap().try_into().unwrap());
            assert_eq!([build.function_maker, build.launcher].map(place), [0x1234, 0x5678]);
            assert_eq!(memory.read(build.table.rva, 6).as_deref(), Some(build.table.patched));
            assert!(lift(&mut memory, build, [1, 2]).unwrap_err().contains("not empty"));
        }
    }

    #[test]
    fn a_library_that_cannot_be_written_is_left_as_shipped() {
        let mut memory = at_rest(&RECONSTRUCTION);
        let shipped = memory.bytes.clone();
        memory.refuses_after = 0;
        assert!(lift(&mut memory, &RECONSTRUCTION, [1, 2]).is_err());
        assert_eq!(memory.bytes, shipped);
        memory.refuses_after = 2;
        assert!(lift(&mut memory, &RECONSTRUCTION, [1, 2]).unwrap_err().contains("could not be put back"));
        let mut other = at_rest(&RECONSTRUCTION);
        other.bytes[0] ^= 1;
        assert!(lift(&mut other, &RECONSTRUCTION, [1, 2]).is_err());
    }

    fn whole(names: impl Fn(bool, u8) -> Vec<&'static CStr>) -> Pack {
        let set = |performance, network| Set { performance, generation: 86, network };
        let of = |(performance, network)| {
            let told = move |(launch, name)| Told { set: set(performance, network), launch, name, lighter: None };
            (0..).zip(names(performance, network)).map(told).collect::<Vec<_>>()
        };
        let sets = [false, true].into_iter().flat_map(|performance| NETWORKS.map(|network| (performance, network)));
        Pack::of(pack(&sets.flat_map(of).collect::<Vec<_>>())).expect("a pack")
    }

    #[test]
    fn both_choices_must_have_the_same_passes() {
        let way = Way { generation: 86, card: 86 };
        let same = |_, network| if network == b'F' { vec![c"first", c"second"] } else { vec![c"alone"] };
        assert!(orders(&whole(same), way).is_ok_and(|orders| orders.known(c"second").is_some()));
        assert!(orders(&whole(same), Way { generation: 75, card: 75 }).is_err());
        let other = |performance, _| if performance { vec![c"first"] } else { vec![c"first", c"second"] };
        assert!(orders(&whole(other), way).is_err());
    }

    #[test]
    #[ignore = "builds the text of each lighter kernel with the driver's own compiler, on the processor alone, some minutes"]
    fn the_drivers_compiler_takes_every_lighter_kernel() {
        let way = Way { generation: 86, card: 120 };
        let pack = read_pack(way).expect("the kernels' text");
        let compiler = Compiler::open(&crate::presentation::upscale::dlss::core_folders()).expect("the driver's compiler");
        let only = std::env::var("COROQ_TEST_INT8_NETWORK").unwrap_or_default();
        for (performance, network) in [false, true].into_iter().flat_map(|performance| NETWORKS.map(|network| (performance, network))) {
            if !only.is_empty() && !only.as_bytes().contains(&network) {
                continue;
            }
            let (began, mut known) = (Instant::now(), HashMap::new());
            for pass in sequence(&pack, way, performance, network).expect("a network") {
                let Some(lighter) = pass.lighter else { continue };
                known.entry(lighter.kernel).or_insert_with(|| {
                    let began = Instant::now();
                    let made = module(pack.plain(lighter.kernel).expect("a text"), Some(&compiler), way.card);
                    let made = made.unwrap_or_else(|why| panic!("{:?}: {why}", pass.name));
                    println!("{} {performance} {:?} {} ms, {} KB", char::from(network), pass.name, began.elapsed().as_millis(), made.len() / 128);
                });
            }
            println!("{} performance {performance}: {} kernels in {} ms", char::from(network), known.len(), began.elapsed().as_millis());
        }
    }

    #[test]
    fn a_kernel_is_carried_by_whole_words() {
        assert_eq!(words(&[1, 0, 0, 0, 0, 0, 0, 0, 2]), [1, 2]);
        assert!(words(&[]).is_empty());
    }
}
