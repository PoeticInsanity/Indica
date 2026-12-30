// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod builds;
pub(in crate::presentation::upscale) mod compiler;
pub(in crate::presentation::upscale) mod fatbin;
mod kernels;
mod swap;
pub(in crate::presentation::upscale) mod zstd;

use std::ffi::CString;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::{Standing, held, runtime};
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::library::{
    Loaded, Module, Site, check_image, check_sites, digest, put_back, version_text, write_all,
};
use builds::Build;
use compiler::Compiler;
use swap::{Counts, Function, Rebuilt};

const NOT_KNOWN: &str = "This DLSS 5 file is not one known for RTX 40 cards";
const CHANGED: &str = "The DLSS 5 file is not as shipped in memory";
const NO_COMPILER: &str = "This driver cannot prepare DLSS 5 for an RTX 40";
const NOT_REBUILT: &str = "DLSS 5 could not be prepared for this RTX 40";
const NOT_TAKEN: &str = "This driver refused DLSS 5 as prepared for an RTX 40";
const STILL_REFUSED: &str = "NGX does not offer DLSS 5 on this RTX 40";
const NEXT_START: &str = "DLSS 5 starts at the next launch on an RTX 40";
const ONLY_RTX50: &str = "Requires a GeForce RTX 50 series card";
const NO_FP8: &str = "Needs an RTX 40 or 50: older cards have no FP8 compute";
const OTHER_CARD: &str = "Requires a GeForce RTX 40 or 50 series card";

const RTX40: u32 = 89;
const RTX50: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Native,
    Unlocked,
    Trial,
    Disguised,
    Closed,
}

impl Way {
    fn of(shown: Tier, real: Tier, rule: Option<&str>, trial: Option<&str>) -> Way {
        let simulated = shown == Tier::Rtx40 && real == Tier::Rtx50;
        let trial = trial.map(str::trim).filter(|v| !matches!(*v, "" | "0")).or(simulated.then_some("1"));
        match (if shown == Tier::Rtx40 { real } else { shown }, trial) {
            (Tier::Rtx50, None) => Way::Native,
            (Tier::Rtx50, Some("refused")) => Way::Disguised,
            (Tier::Rtx50, _) if opens(rule) => Way::Trial,
            (Tier::Rtx40, _) if opens(rule) => Way::Unlocked,
            _ => Way::Closed,
        }
    }

    fn generation(self) -> u32 {
        if self == Way::Unlocked { RTX40 } else { RTX50 }
    }
}

fn opens(rule: Option<&str>) -> bool {
    rule.is_none_or(|v| v.trim() != "0")
}

fn rule() -> Option<String> {
    std::env::var("COROQ_DLSS_NR_RTX40").ok()
}

pub(super) fn open_to_rtx40() -> bool {
    opens(rule().as_deref())
}

static WAY: OnceLock<Way> = OnceLock::new();

pub(super) fn way() -> Way {
    *WAY.get_or_init(|| {
        let trial = std::env::var("COROQ_DLSS_NR_AS_RTX40").ok();
        let way = Way::of(offer::tier(), offer::real_tier(), rule().as_deref(), trial.as_deref());
        if matches!(way, Way::Trial | Way::Disguised) {
            tracing::warn!(
                ?way,
                "DLSS 5 neural rendering: this RTX 50 passes for an RTX 40 (for tests: COROQ_DLSS_NR_AS_RTX40, COROQ_CARD_AS)"
            );
        }
        way
    })
}

fn closed(tier: Tier, rule: Option<&str>) -> &'static str {
    match tier {
        _ if !opens(rule) => ONLY_RTX50,
        Tier::Rtx30 | Tier::Rtx20 => NO_FP8,
        _ => OTHER_CARD,
    }
}

pub(super) fn closed_reason() -> &'static str {
    closed(offer::tier(), rule().as_deref())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Refusal {
    said: &'static str,
    detail: String,
}

fn no<T>(said: &'static str, detail: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal { said, detail: detail.into() })
}

#[derive(Clone, Copy, Debug)]
struct Lifted {
    base: usize,
    build: &'static Build,
    way: Way,
}

#[derive(Clone, Debug)]
enum Stage {
    Untouched,
    NextStart,
    Refused(Refusal),
    Lifted(Lifted),
    Running(Lifted),
    Official,
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Untouched);
static KERNELS: OnceLock<Result<(), String>> = OnceLock::new();
static AT_WORK: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

fn disguise(build: &'static Build, way: Way) -> Vec<&'static Site> {
    if way == Way::Unlocked { Vec::new() } else { build.as_rtx40.iter().collect() }
}

fn gates(build: &'static Build, way: Way) -> Vec<&'static Site> {
    match way {
        Way::Unlocked => build.rtx40.iter().chain([&build.table]).collect(),
        Way::Trial => build.trial.iter().chain([&build.table]).collect(),
        _ => Vec::new(),
    }
}

fn write(module: &mut impl Module, sites: &[&Site]) -> Result<(), Refusal> {
    check_sites(module, sites).or_else(|(_, why)| no(CHANGED, why))?;
    write_all(module, sites).or_else(|(why, undone)| {
        no(CHANGED, format!("{why}; {}", if undone { "everything was put back" } else { "it could not be put back" }))
    })
}

fn lift(module: &mut impl Module, build: &'static Build, way: Way, maker: usize) -> Result<(), Refusal> {
    let (disguise, gates) = (disguise(build, way), gates(build, way));
    if module.read(build.module_maker, 8).as_deref() != Some(&[0; 8]) {
        return no(CHANGED, "the place of the driver's module function is not empty");
    }
    write(module, &disguise)?;
    if way == Way::Disguised {
        return Ok(());
    }
    if let Err(refusal) = write(module, &gates) {
        put_back(module, &disguise);
        return Err(refusal);
    }
    let address = (maker as u64).to_le_bytes();
    let placed = module.write(build.module_maker, &address).and_then(|()| {
        let read = module.read(build.module_maker, 8);
        if read.as_deref() == Some(&address) { Ok(()) } else { Err("it did not read back as written".to_owned()) }
    });
    if let Err(why) = placed {
        give_back(module, build, way);
        return no(CHANGED, format!("the driver's module function was not placed: {why}"));
    }
    Ok(())
}

fn give_back(module: &mut impl Module, build: &'static Build, way: Way) -> bool {
    let emptied = way == Way::Disguised || module.write(build.module_maker, &[0; 8]).is_ok();
    let gates = put_back(module, &gates(build, way));
    let disguise = put_back(module, &disguise(build, way));
    emptied && gates && disguise
}

pub(in crate::presentation::upscale) fn load(path: &Path) -> Result<usize, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 0) };
    if module.is_null() { Err(std::io::Error::last_os_error().to_string()) } else { Ok(module as usize) }
}

pub(in crate::presentation::upscale) fn let_go(base: usize) {
    unsafe { windows_sys::Win32::Foundation::FreeLibrary(base as _) };
}

fn open(path: &Path, way: Way) -> Result<Lifted, Refusal> {
    let (size, sha256) = digest(path).or_else(|why| no(NOT_KNOWN, why))?;
    let Some(build) = builds::known(size, &sha256) else {
        let known = builds::listed();
        return no(NOT_KNOWN, format!("{size} bytes, sha256 {}..., known: {known}", sha256.get(..12).unwrap_or_default()));
    };
    let compiler = Compiler::open(&super::dlss::core_folders()).or_else(|why| no(NO_COMPILER, why))?;
    let Some(driver) = swap::drivers() else {
        return no(NO_COMPILER, "the driver does not offer NvAPI_D3D12_CreateCuModule");
    };
    let base = load(path).or_else(|why| no(CHANGED, format!("it was not loaded ({why})")))?;
    let mut module = Loaded::new(base);
    let checked = if module.version() == Some(build.identity.version) {
        check_image(&module, &build.identity).or_else(|why| no(CHANGED, why))
    } else {
        no(CHANGED, "the loaded library has another version")
    };
    if let Err(refusal) = checked.and_then(|()| lift(&mut module, build, way, swap::before(driver))) {
        let_go(base);
        return Err(refusal);
    }
    let lifted = Lifted { base, build, way };
    if way == Way::Disguised {
        let _ = KERNELS.set(Err("a card that stays refused needs none".to_owned()));
    } else {
        rebuild(lifted, compiler);
    }
    Ok(lifted)
}

pub(super) fn left_for_the_next_start() {
    *held(&STAGE) = Stage::NextStart;
}

pub(super) fn at_the_next_start() -> bool {
    matches!(*held(&STAGE), Stage::NextStart)
}

pub(super) fn prepare(path: &Path) {
    let began = Instant::now();
    let way = way();
    let stage = match open(path, way) {
        Ok(lifted) => {
            let written: Vec<&str> =
                disguise(lifted.build, way).iter().chain(&gates(lifted.build, way)).map(|site| site.role).collect();
            tracing::info!(
                model = version_text(lifted.build.identity.version),
                card = offer::tier().word(),
                ?way,
                written = written.join(", "),
                took_ms = began.elapsed().as_millis() as u64,
                "DLSS 5 neural rendering: {}",
                if way == Way::Disguised {
                    "the model refuses this card in memory as it refuses an RTX 40; nothing is unlocked"
                } else {
                    "NVIDIA does not offer it on an RTX 40 yet; unlocked in this process's memory only, the signed file and \
                     the driver are not changed (COROQ_DLSS_NR_RTX40=0 leaves it closed)"
                }
            );
            Stage::Lifted(lifted)
        }
        Err(refusal) => {
            tracing::warn!(
                detail = refusal.detail,
                "DLSS 5 neural rendering: nothing was changed for the RTX 40, NGX alone decides: {}",
                refusal.said
            );
            Stage::Refused(refusal)
        }
    };
    *held(&STAGE) = stage;
}

fn threads_of(processors: usize) -> usize {
    (processors / 4).clamp(1, 4)
}

pub(in crate::presentation::upscale) fn options(generation: u32, threads: usize) -> [CString; 4] {
    ["--gpu-name", &format!("sm_{generation}"), "--set-texmode-raw=true", &format!("--split-compile={threads}")]
        .map(|option| CString::new(option).unwrap_or_default())
}

fn rebuilt(lifted: Lifted, compiler: &Compiler, options: &[CString]) -> Result<(Vec<Rebuilt>, usize), String> {
    let shipped = Loaded::new(lifted.base);
    let generation = lifted.way.generation();
    let count = lifted.build.modules.len();
    let mut places = 0;
    let mut made = Vec::with_capacity(count);
    for (i, &(rva, size)) in lifted.build.modules.iter().enumerate() {
        if STOP.load(Relaxed) {
            return Err("not needed any more".to_owned());
        }
        let one = (|| {
            let bytes = shipped.read(rva, size as usize).ok_or("it is not readable")?;
            let text = fatbin::text_of(&bytes).ok_or("it does not read as expected")?;
            let (text, rewritten) = kernels::rewrite(&text, generation)?;
            places += rewritten;
            Ok::<_, String>(fatbin::wrap(&compiler.machine_code(text, options)?, generation))
        })();
        let module = one.map_err(|why| format!("module {} of {count}: {why}", i + 1))?;
        made.push(Rebuilt { address: lifted.base + rva as usize, size, module });
    }
    Ok((made, places))
}

fn rebuild(lifted: Lifted, compiler: Compiler) {
    let threads = threads_of(std::thread::available_parallelism().map_or(1, usize::from));
    let work = move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        let began = Instant::now();
        let generation = lifted.way.generation();
        let made = catch_unwind(AssertUnwindSafe(|| rebuilt(lifted, &compiler, &options(generation, threads))))
            .unwrap_or_else(|_| Err("its thread stopped".to_owned()));
        let [major, minor] = compiler.version;
        let done = match made {
            Ok((made, places)) => {
                tracing::info!(
                    modules = made.len(),
                    places,
                    kilobytes = made.iter().map(|one| std::mem::size_of_val(&one.module[..])).sum::<usize>() / 1024,
                    threads,
                    compiler = format_args!("{major}.{minor}"),
                    took_ms = began.elapsed().as_millis() as u64,
                    "DLSS 5 neural rendering: the model's kernels rebuilt for this card (sm_{generation}) by the driver's own \
                     compiler, kept in memory for this run"
                );
                swap::serve(made);
                Ok(())
            }
            Err(why) => {
                tracing::warn!(
                    compiler = format_args!("{major}.{minor}"),
                    library = compiler.path,
                    "DLSS 5 neural rendering: the model's kernels were not rebuilt for this card (sm_{generation}): {why}"
                );
                Err(why)
            }
        };
        let _ = KERNELS.set(done);
        AT_WORK.store(false, Relaxed);
    };
    AT_WORK.store(true, Relaxed);
    if let Err(e) = std::thread::Builder::new().name("coroq-nr-kernels".into()).spawn(work) {
        let _ = KERNELS.set(Err(format!("its thread did not start ({e})")));
        AT_WORK.store(false, Relaxed);
    }
}

fn module_of(address: usize) -> Option<usize> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
    };
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let mut module = std::ptr::null_mut();
    let found = unsafe { GetModuleHandleExW(flags, address as *const u16, &mut module) };
    (found != 0 && !module.is_null()).then_some(module as usize)
}

fn back(lifted: Lifted) {
    STOP.store(true, Relaxed);
    KERNELS.wait();
    if give_back(&mut Loaded::new(lifted.base), lifted.build, lifted.way) {
        let_go(lifted.base);
    } else {
        tracing::error!("DLSS 5 neural rendering: the model could not be put back as shipped in memory");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Refuse(&'static str),
    Ours,
    Nvidias,
    ByItself,
}

fn next(stage: &Stage, offered: Result<(), &'static str>, chosen: Option<usize>) -> Next {
    match (stage, offered) {
        (Stage::NextStart, Err(runtime::NOT_ON_CARD | runtime::MISSING)) => Next::Refuse(NEXT_START),
        (Stage::Refused(refusal), Err(runtime::NOT_ON_CARD)) => Next::Refuse(refusal.said),
        (Stage::Lifted(_), Err(runtime::NOT_ON_CARD)) => Next::Refuse(STILL_REFUSED),
        (_, Err(why)) => Next::Refuse(why),
        (Stage::Lifted(lifted), Ok(())) if chosen.is_none_or(|base| base == lifted.base) => Next::Ours,
        (Stage::Lifted(_), Ok(())) => Next::Nvidias,
        (_, Ok(())) => Next::ByItself,
    }
}

pub(super) fn settle(offered: Result<(), &'static str>, callback: Option<usize>) -> Result<(), &'static str> {
    if way() == Way::Native {
        return offered;
    }
    let stage = held(&STAGE).clone();
    match (next(&stage, offered, callback.and_then(module_of)), stage) {
        (Next::Refuse(why), _) => return Err(why),
        (Next::Ours, Stage::Lifted(lifted)) => {
            KERNELS.wait().as_ref().map_err(|_| NOT_REBUILT)?;
            *held(&STAGE) = Stage::Running(lifted);
            return Ok(());
        }
        (_, Stage::Lifted(lifted)) => back(lifted),
        _ => {}
    }
    *held(&STAGE) = Stage::Official;
    tracing::info!("DLSS 5 neural rendering: NVIDIA's own model runs on this card as it is: nothing is unlocked");
    Ok(())
}

pub(super) fn leave(why: &'static str) {
    let stage = held(&STAGE).clone();
    if let Stage::Lifted(lifted) = stage {
        back(lifted);
        *held(&STAGE) = Stage::Refused(Refusal { said: why, detail: "put back as shipped in memory".to_owned() });
    }
}

fn running() -> Option<Lifted> {
    match *held(&STAGE) {
        Stage::Running(lifted) => Some(lifted),
        _ => None,
    }
}

fn in_place(lifted: &Lifted) -> Function {
    let place = Loaded::new(lifted.base).read(lifted.build.module_maker, 8);
    let address = place.and_then(|bytes| Some(u64::from_le_bytes(bytes.try_into().ok()?) as usize));
    swap::whose(address.unwrap_or(0))
}

fn missed(lifted: &Lifted, counts: &Counts, function: Function) -> Option<String> {
    let [address, size] = counts.first_unknown;
    Some(match (function, counts.still_out(lifted.build.needed)) {
        _ if counts.refused != 0 => format!("the driver refused {} (last error {})", counts.refused, counts.last_error),
        (Function::Missing, _) => "the model has cleared the place of our function".to_owned(),
        (Function::Drivers, _) => "the model calls the driver's own function and not ours".to_owned(),
        (Function::Anothers, _) => "the model calls another function and not ours".to_owned(),
        (Function::Ours, _) if counts.unknown != 0 => format!(
            "the model made {} that is not known, the first at {:#x} with {size} bytes",
            counts.unknown,
            address.wrapping_sub(lifted.base)
        ),
        (Function::Ours, 0) => return None,
        (Function::Ours, out) => format!("the model did not ask for {out} of them"),
    })
}

pub(super) fn created() {
    let Some(lifted) = running() else { return };
    let counts = swap::counts();
    let (taken, needed, calls) = (counts.taken(), lifted.build.needed.count_ones(), counts.calls);
    match missed(&lifted, &counts, in_place(&lifted)) {
        Some(why) => tracing::warn!(
            taken,
            needed,
            calls,
            "DLSS 5 neural rendering: the driver did not take the rebuilt modules the model needs: {why}; those it ships with \
             are for an RTX 50 only"
        ),
        None => tracing::info!(
            taken,
            needed,
            calls,
            "DLSS 5 neural rendering: the driver took the rebuilt modules of the model"
        ),
    }
}

pub(super) fn not_taken() -> Option<&'static str> {
    running().and_then(|_| (swap::counts().refused != 0).then_some(NOT_TAKEN))
}

pub(super) fn standing(now: Standing, why: Option<&str>) -> Standing {
    told(now, why, AT_WORK.load(Relaxed))
}

fn told(now: Standing, why: Option<&str>, at_work: bool) -> Standing {
    match (now, why) {
        (Standing::Ended, Some(NEXT_START)) => Standing::NextStart,
        (Standing::Ended, Some(runtime::MISSING)) => Standing::NoRuntime,
        (Standing::Ended, Some(runtime::INVALID)) => Standing::Unsigned,
        (Standing::Ended, Some(NOT_KNOWN | CHANGED)) => Standing::OtherFile,
        (Standing::Ended, Some(NO_COMPILER | NOT_REBUILT | NOT_TAKEN)) => Standing::NotForDriver,
        (Standing::Ended, Some(runtime::UPDATE)) => Standing::OldDriver,
        (Standing::NoGuides, _) if at_work => Standing::Preparing,
        _ => now,
    }
}

pub(super) fn unofficial() -> Option<bool> {
    WAY.get().map(|&way| beyond_nvidia(way, &held(&STAGE)))
}

fn beyond_nvidia(way: Way, stage: &Stage) -> bool {
    matches!(way, Way::Unlocked | Way::Trial | Way::Disguised) && !matches!(stage, Stage::Official)
}

pub(super) fn report_line() -> String {
    let Some(way) = WAY.get() else { return "not decided (NGX was not made ready in this run)".to_owned() };
    let Ok(stage) = STAGE.try_lock() else { return "being decided".to_owned() };
    match (way, &*stage) {
        (Way::Native, _) => "not needed: an RTX 50 runs the model as shipped".to_owned(),
        (Way::Closed, _) => format!("closed: {}", closed_reason()),
        (_, Stage::Untouched) => "nothing changed: no DLSS 5 file to prepare".to_owned(),
        (_, Stage::NextStart) => "nothing changed: DLSS 5 was off at this start".to_owned(),
        (_, Stage::Refused(refusal)) => format!("closed: {} ({})", refusal.said, refusal.detail),
        (_, Stage::Official) => "nothing changed: NVIDIA's own model runs on this card as it is".to_owned(),
        (_, Stage::Lifted(lifted)) => {
            format!("model {} unlocked in memory, NGX not asked yet ({way:?})", version_text(lifted.build.identity.version))
        }
        (_, Stage::Running(lifted)) => {
            let counts = swap::counts();
            format!(
                "model {} unlocked in memory (unofficial, experimental, {way:?}): {} rebuilt modules taken by the driver, {} needed{}",
                version_text(lifted.build.identity.version),
                counts.taken(),
                lifted.build.needed.count_ones(),
                missed(lifted, &counts, in_place(lifted)).map_or_else(String::new, |why| format!(" ({why})"))
            )
        }
    }
}

#[cfg(test)]
pub(super) fn every_program_is_found(device: *mut std::ffi::c_void) -> [usize; 3] {
    let lifted = running().expect("an unlocked model");
    let (mut found, mut named) = (0, 0);
    for &(rva, size) in &lifted.build.modules {
        let shipped = Loaded::new(lifted.base).read(rva, size as usize).expect("the module");
        let text = fatbin::text_of(&shipped).expect("its text");
        let entries = text.split(".entry ").skip(1).filter_map(|rest| rest.split(['(', '\n', ' ']).next());
        let names: Vec<CString> = entries.map(|name| CString::new(name).expect("a name")).collect();
        named += names.len();
        found += swap::programs_of(device, lifted.base + rva as usize, size, &names);
    }
    [swap::counts().taken() as usize, found, named]
}

#[cfg(test)]
pub(super) const REASONS: [&str; 10] =
    [NOT_KNOWN, CHANGED, NO_COMPILER, NOT_REBUILT, NOT_TAKEN, STILL_REFUSED, NEXT_START, ONLY_RTX50, NO_FP8, OTHER_CARD];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::library::stand_in::Memory;

    const WAYS: [Way; 3] = [Way::Unlocked, Way::Trial, Way::Disguised];

    fn build() -> &'static Build {
        builds::BUILDS[0]
    }

    fn shipped() -> Memory {
        let build = build();
        let maker = Site { role: "maker", rva: build.module_maker, original: &[0; 8], patched: &[0; 8] };
        Memory::holding(&[&build.rtx40[0], &build.rtx40[1], &build.as_rtx40[1], &build.table, &maker])
    }

    fn at(memory: &Memory, site: &Site) -> Vec<u8> {
        memory.read(site.rva, site.original.len()).unwrap()
    }

    fn lifted(way: Way) -> Stage {
        Stage::Lifted(Lifted { base: 0x1000, build: build(), way })
    }

    #[test]
    fn the_card_and_the_switches_choose_the_way() {
        for (tier, rule, trial, way) in [
            (Tier::Rtx50, None, None, Way::Native),
            (Tier::Rtx50, Some("0"), None, Way::Native),
            (Tier::Rtx50, None, Some("0"), Way::Native),
            (Tier::Rtx50, None, Some("1"), Way::Trial),
            (Tier::Rtx50, Some("0"), Some("1"), Way::Closed),
            (Tier::Rtx50, None, Some("refused"), Way::Disguised),
            (Tier::Rtx40, None, None, Way::Unlocked),
            (Tier::Rtx40, Some("1"), Some("refused"), Way::Unlocked),
            (Tier::Rtx40, Some(" 0 "), None, Way::Closed),
        ] {
            assert_eq!(Way::of(tier, tier, rule, trial), way, "{tier:?} {rule:?} {trial:?}");
        }
        for tier in [Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown] {
            for trial in [None, Some("1"), Some("refused")] {
                assert_eq!(Way::of(tier, tier, None, trial), Way::Closed, "{tier:?}");
            }
        }
        assert_eq!([Way::Unlocked, Way::Trial].map(Way::generation), [89, 120]);
    }

    #[test]
    fn a_simulated_rtx_40_gets_the_kernels_of_the_card_that_is_there() {
        for (shown, real, rule, trial, way) in [
            (Tier::Rtx40, Tier::Rtx50, None, None, Way::Trial),
            (Tier::Rtx40, Tier::Rtx50, None, Some("0"), Way::Trial),
            (Tier::Rtx40, Tier::Rtx50, None, Some("refused"), Way::Disguised),
            (Tier::Rtx40, Tier::Rtx50, Some("0"), None, Way::Closed),
            (Tier::Rtx40, Tier::Rtx40, None, None, Way::Unlocked),
            (Tier::Rtx40, Tier::Rtx30, None, None, Way::Closed),
            (Tier::Rtx40, Tier::OtherNvidia, None, Some("1"), Way::Closed),
            (Tier::Rtx30, Tier::Rtx50, None, None, Way::Closed),
        ] {
            assert_eq!(Way::of(shown, real, rule, trial), way, "{shown:?} on {real:?} {rule:?} {trial:?}");
        }
    }

    #[test]
    fn a_card_that_cannot_run_it_is_told_why() {
        assert_eq!([Tier::Rtx30, Tier::Rtx20].map(|tier| closed(tier, None)), [NO_FP8; 2]);
        assert_eq!([Tier::Amd, Tier::Unknown].map(|tier| closed(tier, Some("1"))), [OTHER_CARD; 2]);
        assert_eq!([Tier::Rtx40, Tier::Rtx30, Tier::Rtx50].map(|tier| closed(tier, Some("0"))), [ONLY_RTX50; 3]);
    }

    #[test]
    fn an_rtx_40_is_let_in_and_the_model_is_put_back() {
        let build = build();
        let mut memory = shipped();
        let untouched = memory.bytes.clone();
        lift(&mut memory, build, Way::Unlocked, 0x1234_5678).unwrap();
        assert_eq!(at(&memory, &build.rtx40[0]), [0xB8, 0x90, 0x01, 0x00, 0x00, 0xC3]);
        assert_eq!(at(&memory, &build.rtx40[1]), at(&memory, &build.as_rtx40[1]), "both cards take the same case");
        assert_eq!(at(&memory, &build.table), build.table.patched, "the model leaves our function in its place");
        assert_eq!(memory.read(build.module_maker, 8).unwrap(), 0x1234_5678u64.to_le_bytes());
        assert!(give_back(&mut memory, build, Way::Unlocked));
        assert_eq!(memory.bytes, untouched);
    }

    #[test]
    fn a_trial_is_refused_before_it_is_let_in() {
        let build = build();
        let mut memory = shipped();
        let untouched = memory.bytes.clone();
        lift(&mut memory, build, Way::Disguised, 1).unwrap();
        assert_eq!(at(&memory, &build.as_rtx40[0]), [0xB8, 0xD0, 0x01, 0x00, 0x00, 0xC3]);
        assert_eq!(at(&memory, &build.as_rtx40[1]), at(&memory, &build.rtx40[1]), "the case that refuses an RTX 40");
        assert_eq!(memory.read(build.module_maker, 8).unwrap(), [0; 8]);
        assert_eq!(at(&memory, &build.table), build.table.original);
        assert!(give_back(&mut memory, build, Way::Disguised));
        assert_eq!(memory.bytes, untouched);
        lift(&mut memory, build, Way::Trial, 1).unwrap();
        assert_eq!(at(&memory, &build.trial[0]), build.rtx40[0].patched);
        assert_eq!(at(&memory, &build.trial[1]), build.rtx40[1].patched);
        assert_eq!(at(&memory, &build.table), build.table.patched);
        assert!(give_back(&mut memory, build, Way::Trial));
        assert_eq!(memory.bytes, untouched);
    }

    #[test]
    fn a_model_that_is_not_as_shipped_is_left_alone() {
        let build = build();
        for way in WAYS {
            let mut busy = shipped();
            busy.write(build.module_maker, &[1]).unwrap();
            let mut changed = shipped();
            changed.write(build.rtx40[0].rva, &[0x90]).unwrap();
            let mut guarded = shipped();
            guarded.page.execute_read = false;
            for mut memory in [busy, changed, guarded] {
                let before = memory.bytes.clone();
                assert_eq!(lift(&mut memory, build, way, 1).unwrap_err().said, CHANGED);
                assert_eq!(memory.bytes, before);
            }
        }
    }

    #[test]
    fn a_write_that_fails_unlocks_nothing() {
        let build = build();
        for (way, writes) in [(Way::Unlocked, 4), (Way::Trial, 6), (Way::Disguised, 2)] {
            for done in 0..writes {
                let mut memory = shipped();
                let untouched = memory.bytes.clone();
                memory.refuses_after = done;
                assert_eq!(lift(&mut memory, build, way, 1).unwrap_err().said, CHANGED, "{way:?} {done}");
                memory.refuses_after = usize::MAX;
                assert!(give_back(&mut memory, build, way));
                assert_eq!(memory.bytes, untouched);
            }
            let mut memory = shipped();
            memory.refuses_after = writes;
            assert!(lift(&mut memory, build, way, 1).is_ok(), "{way:?}");
        }
    }

    #[test]
    fn what_nvidia_offers_by_itself_comes_first() {
        let refused = Stage::Refused(Refusal { said: NOT_KNOWN, detail: String::new() });
        for stage in [Stage::Untouched, Stage::NextStart, refused] {
            assert_eq!(next(&stage, Ok(()), Some(0x9000)), Next::ByItself, "{stage:?}");
        }
        assert_eq!(next(&lifted(Way::Unlocked), Ok(()), Some(0x9000)), Next::Nvidias);
        assert_eq!(next(&lifted(Way::Unlocked), Ok(()), Some(0x1000)), Next::Ours);
        assert_eq!(next(&lifted(Way::Unlocked), Ok(()), None), Next::Ours);
    }

    #[test]
    fn a_refusal_says_what_was_in_the_way() {
        let refused = Stage::Refused(Refusal { said: NO_COMPILER, detail: String::new() });
        for (stage, offered, said) in [
            (refused.clone(), runtime::NOT_ON_CARD, NO_COMPILER),
            (refused, runtime::UPDATE, runtime::UPDATE),
            (Stage::NextStart, runtime::NOT_ON_CARD, NEXT_START),
            (Stage::NextStart, runtime::MISSING, NEXT_START),
            (Stage::NextStart, runtime::UPDATE, runtime::UPDATE),
            (Stage::Untouched, runtime::MISSING, runtime::MISSING),
            (lifted(Way::Disguised), runtime::NOT_ON_CARD, STILL_REFUSED),
            (lifted(Way::Unlocked), runtime::UPDATE, runtime::UPDATE),
        ] {
            assert_eq!(next(&stage, Err(offered), None), Next::Refuse(said), "{stage:?} {offered}");
        }
    }

    #[test]
    fn the_player_reads_what_can_be_done() {
        for (why, standing) in [
            (NEXT_START, Standing::NextStart),
            (NOT_KNOWN, Standing::OtherFile),
            (CHANGED, Standing::OtherFile),
            (NO_COMPILER, Standing::NotForDriver),
            (NOT_REBUILT, Standing::NotForDriver),
            (NOT_TAKEN, Standing::NotForDriver),
            (runtime::MISSING, Standing::NoRuntime),
            (runtime::INVALID, Standing::Unsigned),
            (runtime::UPDATE, Standing::OldDriver),
            (runtime::NOT_ON_CARD, Standing::Ended),
            (STILL_REFUSED, Standing::Ended),
        ] {
            assert_eq!(told(Standing::Ended, Some(why), false), standing, "{why}");
            assert_eq!(told(Standing::Active, Some(why), true), Standing::Active);
        }
        assert_eq!(told(Standing::NoGuides, None, true), Standing::Preparing);
        assert_eq!(told(Standing::NoGuides, None, false), Standing::NoGuides);
    }

    #[test]
    fn it_is_unofficial_until_nvidias_own_runs() {
        for way in WAYS {
            assert!(beyond_nvidia(way, &Stage::NextStart) && beyond_nvidia(way, &lifted(way)), "{way:?}");
            assert!(!beyond_nvidia(way, &Stage::Official), "{way:?}");
        }
        assert!(![Way::Native, Way::Closed].iter().any(|&way| beyond_nvidia(way, &Stage::Untouched)));
    }

    #[test]
    fn the_compiler_leaves_room_for_the_start_of_the_game() {
        assert_eq!([1, 4, 8, 12, 16, 32, 64].map(threads_of), [1, 1, 2, 3, 4, 4, 4]);
        assert_eq!(options(89, 2)[1].to_str(), Ok("sm_89"));
        assert_eq!(options(89, 2)[3].to_str(), Ok("--split-compile=2"));
    }

    #[test]
    fn the_model_of_the_package_is_known_and_every_kernel_of_it_is_read() {
        use std::io::{Read, Seek, SeekFrom};
        const AHEAD_OF_THE_FILE: u64 = 0x2000;
        let Some(crate_folder) = std::env::var_os("CARGO_MANIFEST_DIR") else { return };
        let path = Path::new(&crate_folder).join(r"..\..\..\bin\native\streamline\nvngx_dlssnr.dll");
        let Ok(mut file) = std::fs::File::open(path) else { return };
        assert_eq!(file.metadata().unwrap().len(), build().identity.file_size, "without it, no RTX 40 runs DLSS 5");
        let rewritten = |&(rva, size): &(u32, u32)| {
            let mut module = vec![0; size as usize];
            file.seek(SeekFrom::Start(u64::from(rva) - AHEAD_OF_THE_FILE)).unwrap();
            file.read_exact(&mut module).unwrap();
            kernels::rewrite(&fatbin::text_of(&module).unwrap(), RTX40).unwrap().1
        };
        assert_eq!(build().modules.iter().map(rewritten).sum::<usize>(), 1412);
    }

    #[test]
    #[ignore = "reads NVIDIA's model named by COROQ_DLSS_NR_PATH and compiles it with the installed driver, no card used"]
    fn the_shipped_model_opens_and_its_kernels_are_rebuilt() {
        let path = std::path::PathBuf::from(std::env::var_os("COROQ_DLSS_NR_PATH").unwrap());
        let declared = |base: usize| {
            use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
            let name = c"NVSDK_NGX_GetGPUArchitecture";
            let found = unsafe { GetProcAddress(base as _, name.as_ptr().cast()) }.unwrap();
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn() -> u32>(found)() }
        };
        let way = if std::env::var_os("COROQ_DLSS_NR_AS_RTX40").is_some() { Way::Trial } else { Way::Unlocked };
        let lifted = open(&path, way).unwrap();
        assert_eq!(declared(lifted.base), 0x190);
        assert_eq!(load(&path).unwrap(), lifted.base, "NGX gets the library that is already loaded");
        assert_eq!(module_of(lifted.base + build().module_maker as usize), Some(lifted.base));
        KERNELS.wait().as_ref().unwrap();
        let modules = swap::served();
        assert_eq!(modules.len(), build().modules.len());
        for (i, one) in modules.iter().enumerate() {
            let bytes: Vec<u8> = one.module.iter().flat_map(|word| word.to_le_bytes()).collect();
            println!("module {i}: {} bytes, sha256 {}", bytes.len(), crate::platform::sha256(&bytes).unwrap());
        }
        back(lifted);
        assert_eq!(declared(lifted.base), 0x1B0);
        assert_eq!(Loaded::new(lifted.base).read(build().module_maker, 8).unwrap(), [0; 8]);
    }
}
