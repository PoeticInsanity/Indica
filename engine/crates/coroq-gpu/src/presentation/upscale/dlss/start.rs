// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::*};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::presentation::upscale::{ngx_lock, recovery};

pub type Found = Result<String, String>;

type After = Box<dyn FnOnce(&Found) + Send>;

#[derive(Default)]
struct State {
    begun: bool,
    found: Option<Found>,
    after: Vec<After>,
}

const UNDECIDED: u8 = 0;
const MADE_MEANWHILE: u8 = 1;
const REFUSED_BEFORE: u8 = 2;

struct Start {
    under_way: AtomicBool,
    refused: AtomicBool,
    first: AtomicU8,
    over_at: OnceLock<Instant>,
    state: Mutex<State>,
    over: Condvar,
}

thread_local! {
    static STARTS_NGX: Cell<bool> = const { Cell::new(false) };
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Start {
    const fn new() -> Start {
        Start {
            under_way: AtomicBool::new(false),
            refused: AtomicBool::new(false),
            first: AtomicU8::new(UNDECIDED),
            over_at: OnceLock::new(),
            state: Mutex::new(State { begun: false, found: None, after: Vec::new() }),
            over: Condvar::new(),
        }
    }

    fn claims(&self) -> bool {
        let mut state = held(&self.state);
        if state.begun {
            return false;
        }
        state.begun = true;
        self.under_way.store(true, Release);
        true
    }

    fn gives_back(&self) {
        *held(&self.state) = State::default();
        self.under_way.store(false, Release);
        self.over.notify_all();
    }

    fn expected(&self) -> bool {
        self.under_way.load(Acquire) && !self.refused.load(Acquire)
    }

    fn goes_on_meanwhile(&self) -> bool {
        self.expected()
            && matches!(self.first.compare_exchange(UNDECIDED, MADE_MEANWHILE, AcqRel, Acquire), Ok(_) | Err(MADE_MEANWHILE))
    }

    fn refused_before_any_was_made(&self) -> bool {
        self.refused.store(true, Release);
        self.first.compare_exchange(UNDECIDED, REFUSED_BEFORE, AcqRel, Acquire).is_ok()
    }

    fn ends(&self, found: Found) {
        loop {
            let after = {
                let mut state = held(&self.state);
                if state.after.is_empty() {
                    state.found = Some(found);
                    let _ = self.over_at.set(Instant::now());
                    self.under_way.store(false, Release);
                    break;
                }
                std::mem::take(&mut state.after)
            };
            for f in after {
                if std::panic::catch_unwind(AssertUnwindSafe(|| f(&found))).is_err() {
                    tracing::error!("DLSS: what follows NGX's start stopped on an error of the engine; the title goes on");
                }
            }
        }
        self.over.notify_all();
    }

    fn settle(&self) -> Option<Duration> {
        if !self.under_way.load(Acquire) || STARTS_NGX.get() {
            return None;
        }
        let began = Instant::now();
        drop(self.over.wait_while(held(&self.state), |state| state.begun && state.found.is_none()));
        Some(began.elapsed())
    }

    fn then(&self, after: After) {
        let found = {
            let mut state = held(&self.state);
            match state.found.clone() {
                Some(found) => found,
                None if state.begun => {
                    state.after.push(after);
                    return;
                }
                None => Err(NOT_STARTED.to_owned()),
            }
        };
        after(&found);
    }
}

const NOT_STARTED: &str = "NGX was not started";

static START: Start = Start::new();

static BEHIND: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_unless_zero(std::env::var("COROQ_DLSS_START_AHEAD").ok().as_deref()))
}

fn on_unless_zero(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn unwaited() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DLSS_CONTEXT_AHEAD").is_ok_and(|v| v.trim() == "1"))
}

pub(super) fn goes_on_meanwhile() -> bool {
    unwaited() && behind() && super::live() && super::ahead::used() && recovery::enabled() && START.goes_on_meanwhile()
}

pub fn beside_the_unlocker() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_MFG_UNLOCKER_BESIDE").is_ok_and(|v| v.trim() == "1"))
}

const STACK: usize = 8 << 20;

pub fn begin(notes: PathBuf, needed_at_once: bool, unlocker: Option<&str>) -> bool {
    if !on() || !START.claims() {
        return false;
    }
    let note = signature(unlocker).map(|signature| Note { path: notes, signature });
    let unfinished = note.as_ref().and_then(Note::unfinished);
    let behind = !needed_at_once
        && unfinished.is_some_and(|n| n < most_unfinished(unlocker.is_some()))
        && note.as_ref().is_some_and(|note| note.write(unfinished.map(|n| n + 1)));
    BEHIND.store(behind, Release);
    let spawned = std::thread::Builder::new().name("coroq-ngx-start".into()).stack_size(STACK).spawn(move || {
        STARTS_NGX.set(true);
        let began = Instant::now();
        let found = started();
        let there = found.is_ok();
        tracing::info!(
            ms = began.elapsed().as_millis() as u64,
            there,
            beside_the_title = behind,
            unfinished,
            "DLSS: NGX started on a thread of its own (COROQ_DLSS_START_AHEAD=0: the title waits for it, as before)"
        );
        over(found);
        STARTS_NGX.set(false);
        if let Some(note) = &note {
            note.write(there.then_some(unfinished.unwrap_or(0)));
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("DLSS: no thread for NGX's start ({e}), it is waited for as before");
        BEHIND.store(false, Release);
        START.gives_back();
        return false;
    }
    true
}

fn over(found: Found) {
    if let Err(why) = &found {
        super::missing(super::DLSS, why);
        if START.refused_before_any_was_made() {
            super::choose_again();
        } else {
            tracing::warn!(
                "DLSS: refused after the title made its upscaler for it; the pictures go on in the title's own colour \
                 until the title's frame reset takes another"
            );
        }
    }
    START.ends(found);
}

#[cfg(test)]
pub(super) fn begins_for_test() -> impl FnOnce(Found) {
    assert!(START.claims());
    BEHIND.store(true, Release);
    over
}

fn started() -> Found {
    let Some(_inside) = ngx_lock::enter() else { return Err("the game is closing".to_owned()) };
    std::panic::catch_unwind(super::prepare).unwrap_or_else(|_| Err("its start stopped on an error of the engine".to_owned()))
}

pub fn begun() -> bool {
    held(&START.state).begun
}

pub fn behind() -> bool {
    BEHIND.load(Acquire)
}

pub(crate) fn expected() -> bool {
    START.expected()
}

pub(super) fn over_at() -> Option<Instant> {
    START.over_at.get().copied()
}

pub(crate) fn settle() {
    if let Some(waited) = START.settle() {
        tracing::info!(ms = waited.as_millis() as u64, "DLSS: the end of NGX's start waited for");
    }
}

pub fn settled() -> Found {
    settle();
    held(&START.state).found.clone().unwrap_or_else(|| Err(NOT_STARTED.to_owned()))
}

pub fn then(after: impl FnOnce(&Found) + Send + 'static) {
    START.then(Box::new(after));
}

fn signature(unlocker: Option<&str>) -> Option<String> {
    let card = crate::host::adapter_identity()?;
    let program = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let models = std::env::var("COROQ_DLSS_PATH").ok().filter(|p| !p.trim().is_empty()).map(PathBuf::from);
    Some(signature_of(&card, &program, models.as_deref().unwrap_or(&program), unlocker))
}

fn signature_of(card: &str, program: &Path, models: &Path, unlocker: Option<&str>) -> String {
    let mut said = format!("{}\n{card}\n{}\n{}\n", env!("CARGO_PKG_VERSION"), program.display(), models.display());
    said.extend(models_in(models).into_iter().map(|model| model + "\n"));
    said.extend(unlocker.map(|version| format!("MFG Unlocker {version}\n")));
    blake3::hash(said.as_bytes()).to_hex().to_string()
}

fn models_in(folder: &Path) -> Vec<String> {
    let mut models: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().to_string_lossy().to_ascii_lowercase();
            let about = file.metadata().ok().filter(|_| name.starts_with("nvngx") && name.ends_with(".dll"))?;
            let written = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
            Some(format!("{name} {} {written}", about.len()))
        })
        .collect();
    models.sort_unstable();
    models
}

const MOST_NOTES: usize = 8;

fn most_unfinished(with_the_unlocker: bool) -> u32 {
    if with_the_unlocker { 1 } else { 2 }
}

struct Note {
    path: PathBuf,
    signature: String,
}

impl Note {
    fn unfinished(&self) -> Option<u32> {
        unfinished_in(&std::fs::read_to_string(&self.path).ok()?, &self.signature)
    }

    fn write(&self, unfinished: Option<u32>) -> bool {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        let now = with(&text, &self.signature, unfinished);
        if now == text {
            return true;
        }
        let beside = self.path.with_extension("new");
        let written = std::fs::write(&beside, now).and_then(|()| std::fs::rename(&beside, &self.path));
        if let Err(e) = &written {
            tracing::warn!("DLSS: {} not written: {e}; the next start waits for NGX as before", self.path.display());
        }
        written.is_ok()
    }
}

fn unfinished_in(text: &str, signature: &str) -> Option<u32> {
    let line = text.lines().find_map(|line| line.trim().strip_prefix(signature))?;
    line.trim().parse().ok()
}

fn with(text: &str, signature: &str, unfinished: Option<u32>) -> String {
    let mut lines: Vec<String> =
        text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(signature)).map(str::to_owned).collect();
    lines.extend(unfinished.map(|n| format!("{signature} {n}")));
    let from = lines.len().saturating_sub(MOST_NOTES);
    lines[from..].iter().map(|line| format!("{line}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc;

    #[test]
    fn it_is_on_unless_turned_off() {
        assert!(on_unless_zero(None) && on_unless_zero(Some("1")) && on_unless_zero(Some("")));
        assert!(!on_unless_zero(Some("0")) && !on_unless_zero(Some(" 0 ")));
    }

    #[test]
    fn whoever_needs_the_answer_waits_for_it_and_no_one_does_before_or_after() {
        let start = Start::new();
        assert_eq!(start.settle(), None);
        assert!(start.claims() && !start.claims());
        std::thread::scope(|threads| {
            let (tell, told) = mpsc::channel();
            let start = &start;
            let waiter = threads.spawn(move || {
                tell.send(()).unwrap();
                (start.settle(), held(&start.state).found.clone())
            });
            told.recv().unwrap();
            std::thread::sleep(Duration::from_millis(20));
            assert!(!waiter.is_finished());
            start.ends(Ok("there".to_owned()));
            let (waited, found) = waiter.join().unwrap();
            assert!(waited.is_some());
            assert_eq!(found, Some(Ok("there".to_owned())));
        });
        assert_eq!(start.settle(), None);
        assert!(!start.claims());
    }

    #[test]
    fn the_thread_that_starts_ngx_never_waits_for_itself() {
        let start = Start::new();
        assert!(start.claims());
        STARTS_NGX.set(true);
        assert_eq!(start.settle(), None);
        STARTS_NGX.set(false);
        start.ends(Err("not there".to_owned()));
    }

    #[test]
    fn dlss_counts_as_there_until_the_answer_and_no_longer_once_it_is_refused() {
        let start = Start::new();
        assert!(!start.expected());
        assert!(start.claims());
        assert!(start.expected());
        start.refused.store(true, Release);
        assert!(!start.expected() && start.under_way.load(Acquire));
        start.ends(Err("not there".to_owned()));
        assert!(!start.expected());
    }

    #[test]
    fn either_an_upscaler_is_made_meanwhile_or_the_refusal_lets_another_be_chosen() {
        let start = Start::new();
        assert!(!start.goes_on_meanwhile(), "nothing starts");
        assert!(start.claims());
        assert!(start.goes_on_meanwhile() && start.goes_on_meanwhile());
        assert!(!start.refused_before_any_was_made());
        assert!(!start.goes_on_meanwhile(), "the next one waits for the answer");

        let start = Start::new();
        assert!(start.claims());
        assert!(start.refused_before_any_was_made());
        assert!(!start.goes_on_meanwhile());
        assert!(start.over_at.get().is_none());
        start.ends(Err("not there".to_owned()));
        assert!(start.over_at.get().is_some_and(|at| at.elapsed() < Duration::from_secs(60)));
    }

    #[test]
    fn what_comes_after_runs_once_at_the_end_or_at_once_when_it_is_past() {
        let start = Start::new();
        let ran = Arc::new(AtomicU32::new(0));
        let once = |ran: &Arc<AtomicU32>, there: bool| {
            let ran = ran.clone();
            Box::new(move |found: &Found| {
                assert_eq!(found.is_ok(), there);
                ran.fetch_add(1, Relaxed);
            })
        };
        start.then(once(&ran, false));
        assert_eq!(ran.load(Relaxed), 1);
        assert!(start.claims());
        start.then(once(&ran, true));
        start.then(once(&ran, true));
        assert_eq!(ran.load(Relaxed), 1);
        start.ends(Ok("there".to_owned()));
        assert_eq!(ran.load(Relaxed), 3);
        start.then(once(&ran, true));
        assert_eq!(ran.load(Relaxed), 4);
    }

    #[test]
    fn whoever_waits_is_let_go_once_what_comes_after_has_run_even_when_it_fails() {
        let start = Start::new();
        assert!(start.claims());
        let ran = Arc::new(AtomicU32::new(0));
        let count = |ran: &Arc<AtomicU32>| {
            let ran = ran.clone();
            Box::new(move |_: &Found| {
                std::thread::sleep(Duration::from_millis(20));
                ran.fetch_add(1, Relaxed);
            })
        };
        start.then(count(&ran));
        start.then(Box::new(|_| panic!("a step after the start that fails")));
        start.then(count(&ran));
        std::thread::scope(|threads| {
            let (tell, told) = mpsc::channel();
            let (start, ran) = (&start, &ran);
            let waiter = threads.spawn(move || {
                tell.send(()).unwrap();
                start.settle();
                ran.load(Relaxed)
            });
            told.recv().unwrap();
            start.ends(Ok("there".to_owned()));
            assert_eq!(waiter.join().unwrap(), 2);
        });
        assert!(!start.expected());
    }

    #[test]
    fn a_start_with_no_thread_leaves_everything_as_before() {
        let start = Start::new();
        assert!(start.claims());
        start.gives_back();
        assert_eq!(start.settle(), None);
        assert!(!start.expected() && held(&start.state).found.is_none());
        assert!(start.claims());
    }

    #[test]
    fn a_start_is_known_by_its_card_its_driver_its_folder_and_its_models() {
        let folder = std::env::temp_dir().join(format!("coroq-ngx-start-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let note = |signature: &str| Note { path: folder.join("ngx-starts.txt"), signature: signature.to_owned() };
        let now = || signature_of("10de-2c02-1-a1-20000f0008", &folder, &folder, None);
        let first = now();
        assert_eq!(first, now());
        assert_eq!(note(&first).unfinished(), None);
        assert!(note(&first).write(Some(0)));
        assert_eq!(note(&first).unfinished(), Some(0));
        std::fs::write(folder.join("readme.txt"), b"no model").unwrap();
        assert_eq!(first, now());
        std::fs::write(folder.join("nvngx_dlss.dll"), b"another model").unwrap();
        let second = now();
        assert_ne!(first, second);
        std::fs::write(folder.join("NVNGX_dlssnr.dll"), b"one more").unwrap();
        assert_eq!(models_in(&folder).len(), 2);
        assert_ne!(second, now());
        std::fs::remove_file(folder.join("NVNGX_dlssnr.dll")).unwrap();
        assert_eq!(second, now());
        assert_ne!(second, signature_of("10de-2c02-1-a1-20000f0009", &folder, &folder, None));
        assert_ne!(second, signature_of("10de-2c02-1-a1-20000f0008", Path::new("elsewhere"), &folder, None));
        let unlocked = |version| signature_of("10de-2c02-1-a1-20000f0008", &folder, &folder, Some(version));
        assert_ne!(second, unlocked("1.7.3"));
        assert_ne!(unlocked("1.7.3"), unlocked("1.7.4"));
        assert_eq!(note(&second).unfinished(), None);
        assert!(note(&second).write(Some(1)));
        assert_eq!((note(&first).unfinished(), note(&second).unfinished()), (Some(0), Some(1)));
        assert!(note(&first).write(None));
        assert_eq!((note(&first).unfinished(), note(&second).unfinished()), (None, Some(1)));
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!note(&first).write(Some(0)));
    }

    #[test]
    fn the_notes_keep_the_latest_starts_and_how_many_did_not_finish() {
        let text: String = (10..22).map(|i| format!("{i} 0\n")).collect();
        assert_eq!(with(&text, "22", Some(0)), "15 0\n16 0\n17 0\n18 0\n19 0\n20 0\n21 0\n22 0\n");
        assert_eq!(with("a 0\nb 1\n\n c 2 \n", "b", Some(2)), "a 0\nc 2\nb 2\n");
        assert_eq!(with("a 0\nb 1\nc 2\n", "b", None), "a 0\nc 2\n");
        assert_eq!(with("", "b", None), "");
        assert_eq!([unfinished_in("a 0\nb 1\n", "b"), unfinished_in("a 0\nb\n", "b"), unfinished_in("", "b")], [Some(1), None, None]);
    }
}
