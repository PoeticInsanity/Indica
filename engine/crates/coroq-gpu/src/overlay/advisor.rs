// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 F11 alert dismissal hook port (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::limiter::{KINDS, Limit};
use super::notice::{self, Notice};
use super::signs;
use crate::memory::card_budget::{self, Source, pressure};
use pressure::Warning;

const SAMPLE: Duration = Duration::from_millis(500);
const GAP: Duration = Duration::from_secs(2);
const SUSTAIN: Duration = Duration::from_secs(5);
const RECOVER: Duration = Duration::from_secs(3);
const AGAIN: Duration = Duration::from_secs(600);

pub const PREFIX: &str = "advisor.";

pub const DISMISS_KEY: &str = "F11";

const PAGE_FILE_NOTICE: &str = "coroq-no-page-file";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Auto = 0,
    Always = 1,
    Off = 2,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Auto, Mode::Always, Mode::Off];

    pub const fn word(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Always => "always",
            Mode::Off => "off",
        }
    }

    pub fn of_word(word: &str) -> Option<Mode> {
        match word.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "auto" | "true" | "on" | "1" | "yes" => Some(Mode::Auto),
            "always" => Some(Mode::Always),
            "off" | "false" | "0" | "no" => Some(Mode::Off),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    const fn of_u8(v: u8) -> Mode {
        match v {
            1 => Mode::Always,
            2 => Mode::Off,
            _ => Mode::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advice {
    LowerTextures,
    ClosePrograms,
    RaiseLimit,
    FreeMemory,
    PageFile,
    CheckDisk,
}

impl Advice {
    pub const ALL: [Advice; 6] = [
        Advice::LowerTextures,
        Advice::ClosePrograms,
        Advice::RaiseLimit,
        Advice::FreeMemory,
        Advice::PageFile,
        Advice::CheckDisk,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Advice::LowerTextures => "perf.alert.vram",
            Advice::ClosePrograms => "perf.alert.vram_shared",
            Advice::RaiseLimit => "perf.alert.vram_limit",
            Advice::FreeMemory => "perf.alert.memory",
            Advice::PageFile => "perf.alert.page_file",
            Advice::CheckDisk => "perf.alert.disk",
        }
    }

    fn for_video_memory(source: Option<Source>, budget: u64, capacity: u64) -> Advice {
        match source {
            Some(Source::Launcher) => Advice::RaiseLimit,
            Some(Source::Margin) => Advice::FreeMemory,
            _ if card_budget::taken_by_others(source, budget, capacity) => Advice::ClosePrograms,
            Some(Source::Dxgi | Source::Physical) | None => Advice::LowerTextures,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Problem {
    VideoMemory,
    Memory,
    Disk,
}

impl Problem {
    const ALL: [Problem; 3] = [Problem::VideoMemory, Problem::Memory, Problem::Disk];

    const fn word(self) -> &'static str {
        match self {
            Problem::VideoMemory => "vram",
            Problem::Memory => "memory",
            Problem::Disk => "disk",
        }
    }

    fn of_id(id: &str) -> Option<Problem> {
        let word = id.strip_prefix(PREFIX)?.split('.').next()?;
        Problem::ALL.into_iter().find(|problem| problem.word() == word)
    }

    const fn of_warning(warning: Warning) -> Problem {
        match warning {
            Warning::OverBudget | Warning::CardFull => Problem::VideoMemory,
            Warning::CommitFull => Problem::Memory,
        }
    }

    fn id(self, shown: u32) -> String {
        format!("{PREFIX}{}.{shown}", self.word())
    }

    fn seen(self, world: bool) -> bool {
        match self {
            Problem::VideoMemory => world && pressure::vram_short(),
            Problem::Memory => world && crate::memory::commit::low_ram::low_ram(),
            Problem::Disk => DISK_AWAY.load(Relaxed),
        }
    }

    fn advice(self) -> Advice {
        match self {
            Problem::VideoMemory => {
                let (budget, source) = card_budget::panel_figures()
                    .map_or((0, None), |(figures, source)| (figures.shown().1, Some(source)));
                Advice::for_video_memory(source, budget, crate::memory::ballast::effective_size())
            }
            Problem::Memory => Advice::FreeMemory,
            Problem::Disk => Advice::CheckDisk,
        }
    }
}

static DISK_AWAY: AtomicBool = AtomicBool::new(false);

pub fn disk_away(away: bool) {
    DISK_AWAY.store(away, Relaxed);
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Auto as u8);

pub fn set_mode(mode: Mode) {
    if MODE.swap(mode as u8, Relaxed) != mode as u8 {
        tracing::info!(mode = mode.word(), "performance alerts");
    }
    if mode != Mode::Always {
        signs::limit(None);
    }
}

pub fn mode() -> Mode {
    Mode::of_u8(MODE.load(Relaxed))
}

pub fn enabled() -> bool {
    mode() != Mode::Off
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Same,
    Starts,
    Ends,
}

#[derive(Clone, Copy, Debug)]
struct Track {
    on_since: Option<Instant>,
    off_since: Option<Instant>,
    said_at: Option<Instant>,
    active: bool,
}

impl Track {
    const NEW: Track = Track { on_since: None, off_since: None, said_at: None, active: false };

    fn step(&mut self, now: Instant, seen: bool) -> Turn {
        if seen {
            self.off_since = None;
            let since = *self.on_since.get_or_insert(now);
            let rested = self.said_at.is_none_or(|at| now.duration_since(at) >= AGAIN);
            if self.active || !rested || now.duration_since(since) < SUSTAIN {
                return Turn::Same;
            }
            self.active = true;
            self.said_at = Some(now);
            return Turn::Starts;
        }
        self.on_since = None;
        if !self.active || now.duration_since(*self.off_since.get_or_insert(now)) < RECOVER {
            return Turn::Same;
        }
        self.active = false;
        self.off_since = None;
        Turn::Ends
    }

    fn skip_gap(&mut self) {
        self.on_since = None;
        self.off_since = None;
    }
}

type Texts = Vec<(String, String)>;

struct State {
    last: Option<Instant>,
    tracks: [Track; Problem::ALL.len()],
    offered: [Option<String>; Problem::ALL.len()],
    texts: [Texts; Advice::ALL.len()],
    limits: [Texts; KINDS],
    page_file_said: bool,
    shown: u32,
    dismissed: Option<Problem>,
    bar_hidden: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    last: None,
    tracks: [Track::NEW; Problem::ALL.len()],
    offered: [const { None }; Problem::ALL.len()],
    texts: [const { Vec::new() }; Advice::ALL.len()],
    limits: [const { Vec::new() }; KINDS],
    page_file_said: false,
    shown: 0,
    dismissed: None,
    bar_hidden: false,
});

pub fn set_texts(advice: Advice, texts: Vec<(String, String)>) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.texts[advice as usize] = texts;
}

pub fn set_limit_texts(limit: Limit, texts: Vec<(String, String)>) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.limits[limit.index()] = texts;
}

fn in_language(texts: &Texts) -> Option<&str> {
    notice::pick(texts, &crate::presentation::window::language().unwrap_or_else(|| "en".to_owned()))
}

#[cfg(feature = "overlay-shot")]
pub(super) fn text(advice: Advice) -> String {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    in_language(&st.texts[advice as usize]).unwrap_or_default().to_owned()
}

#[cfg(feature = "overlay-shot")]
pub(super) fn limit_text(limit: Limit) -> String {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    in_language(&st.limits[limit.index()]).unwrap_or_default().to_owned()
}

pub(super) fn warns(id: &str) -> bool {
    id.starts_with(PREFIX) || id == PAGE_FILE_NOTICE
}

/// F11 also switches DLSS 5: it closes an alert, and leaves the limiter line of Always as it is.
pub fn dismiss_alert() {
    if mode() == Mode::Auto {
        hotkey();
    }
}

pub fn hotkey() -> bool {
    let mode = mode();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match mode {
        Mode::Always => {
            st.bar_hidden = !st.bar_hidden;
            if st.bar_hidden {
                signs::limit(None);
                notice::dismiss(PREFIX);
            }
            tracing::info!(hidden = st.bar_hidden, "performance alerts: {DISMISS_KEY} hides or shows the limiter line");
            true
        }
        Mode::Auto => {
            let Some(problem) = notice::dismiss(PREFIX).as_deref().and_then(Problem::of_id) else { return false };
            st.dismissed = Some(problem);
            tracing::info!(alert = problem.word(), "performance alerts: dismissed with {DISMISS_KEY} for this session");
            true
        }
        Mode::Off => false,
    }
}

pub(super) fn dismissed(warning: Warning) -> bool {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    mode() == Mode::Auto && st.dismissed == Some(Problem::of_warning(warning))
}

pub fn status() -> Option<&'static str> {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match mode() {
        Mode::Auto if st.dismissed.is_some() => Some("panel.alerts.dismissed"),
        Mode::Always if st.bar_hidden => Some("panel.alerts.hidden"),
        _ => None,
    }
}

pub(crate) fn frame() {
    let mode = mode();
    let now = Instant::now();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if st.last.is_some_and(|last| now.duration_since(last) < SAMPLE) {
        return;
    }
    let gap = st.last.replace(now).is_some_and(|last| now.duration_since(last) > GAP);
    if mode == Mode::Off || !notice::enabled() {
        return;
    }
    if gap {
        st.tracks.iter_mut().for_each(Track::skip_gap);
    }
    let world = crate::diag::capture::world_shown();
    let quiet = match mode {
        Mode::Auto => st.dismissed.is_some(),
        Mode::Always => st.bar_hidden,
        Mode::Off => true,
    };
    if world && !quiet {
        advise_page_file(&mut st);
    }
    let on_panel = super::panel_tells() && super::panel::warning::current().is_some();
    if on_panel {
        notice::dismiss(PREFIX);
    }
    for (at, problem) in Problem::ALL.into_iter().enumerate() {
        let turn = st.tracks[at].step(now, problem.seen(world));
        if turn == Turn::Starts && !quiet && !on_panel {
            advise(&mut st, at, problem);
        } else if (turn == Turn::Ends || on_panel)
            && let Some(id) = st.offered[at].take()
        {
            notice::withdraw(&id);
        }
    }
    let line = (mode == Mode::Always && !st.bar_hidden).then(super::limiter::current).flatten();
    signs::limit(line.and_then(|limit| in_language(&st.limits[limit.index()])));
}

fn advise(st: &mut State, at: usize, problem: Problem) {
    let advice = problem.advice();
    st.shown += 1;
    let id = problem.id(st.shown);
    if problem == Problem::VideoMemory {
        let (config_fit, observed_fit) = card_budget::config_fit::alert_fit();
        tracing::info!(alert = problem.word(), ?advice, config_fit, observed_fit, "performance alert shown");
    } else {
        tracing::info!(alert = problem.word(), ?advice, "performance alert shown");
    }
    notice::offer(Notice { id: id.clone(), version: String::new(), texts: st.texts[advice as usize].clone() });
    st.offered[at] = Some(id);
}

fn advise_page_file(st: &mut State) {
    let texts = &st.texts[Advice::PageFile as usize];
    if st.page_file_said
        || texts.is_empty()
        || !crate::memory::commit::page_file_short()
        || !crate::memory::commit::page_file_notice_on()
    {
        return;
    }
    notice::offer(Notice { id: PAGE_FILE_NOTICE.to_owned(), version: String::new(), texts: texts.clone() });
    st.page_file_said = true;
    tracing::info!("performance alert shown: Windows' page file is off or very small (COROQ_PAGEFILE_NOTICE=0: not shown)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alert_starts_after_its_problem_lasted_and_rests_ten_minutes() {
        let start = Instant::now();
        let at = |half_seconds: u64| start + Duration::from_millis(half_seconds * 500);
        let mut t = Track::NEW;
        assert_eq!(t.step(at(0), true), Turn::Same);
        assert_eq!(t.step(at(9), true), Turn::Same);
        assert_eq!(t.step(at(10), true), Turn::Starts);
        assert_eq!(t.step(at(11), true), Turn::Same, "once");
        assert_eq!(t.step(at(12), false), Turn::Same);
        assert_eq!(t.step(at(17), false), Turn::Same);
        assert_eq!(t.step(at(18), false), Turn::Ends);
        assert_eq!(t.step(at(20), true), Turn::Same);
        assert_eq!(t.step(at(40), true), Turn::Same, "resting");
        assert_eq!(t.step(at(10) + AGAIN - Duration::from_millis(500), true), Turn::Same);
        assert_eq!(t.step(at(10) + AGAIN, true), Turn::Starts);
    }

    #[test]
    fn a_disk_that_does_not_answer_is_told_on_a_loading_screen_too() {
        disk_away(true);
        assert!([false, true].map(|world| Problem::Disk.seen(world)) == [true; 2]);
        assert_eq!(Problem::Disk.advice(), Advice::CheckDisk);
        disk_away(false);
        assert!(!Problem::Disk.seen(true));
    }

    #[test]
    fn a_dismissed_alert_is_known_by_its_problem() {
        for problem in Problem::ALL {
            assert_eq!(Problem::of_id(&problem.id(12)), Some(problem));
        }
        assert_eq!(Problem::of_id(PAGE_FILE_NOTICE), None);
        assert_eq!(Problem::of_warning(Warning::CardFull), Problem::VideoMemory);
        assert_eq!(Problem::of_warning(Warning::OverBudget), Problem::VideoMemory);
        assert_eq!(Problem::of_warning(Warning::CommitFull), Problem::Memory);
    }

    #[test]
    fn the_mode_reads_older_profiles_and_its_own_words() {
        assert_eq!(Mode::of_word("true"), Some(Mode::Auto));
        assert_eq!(Mode::of_word("false"), Some(Mode::Off));
        for mode in Mode::ALL {
            assert_eq!(Mode::of_word(mode.word()), Some(mode));
            assert_eq!(Mode::of_word(&format!("\"{}\"", mode.word())), Some(mode));
            assert_eq!(Mode::of_u8(mode as u8), mode);
        }
        assert_eq!(Mode::of_word("sometimes"), None);
    }

    #[test]
    fn a_short_problem_raises_nothing() {
        let start = Instant::now();
        let mut t = Track::NEW;
        assert_eq!(t.step(start, true), Turn::Same);
        assert_eq!(t.step(start + Duration::from_secs(4), false), Turn::Same);
        assert_eq!(t.step(start + Duration::from_secs(6), true), Turn::Same);
        assert!(!t.active);
    }

    #[test]
    fn the_advice_on_video_memory_follows_its_cause() {
        let gib = |n: u64| n << 30;
        let advice = Advice::for_video_memory;
        assert_eq!(advice(Some(Source::Launcher), gib(4), gib(8)), Advice::RaiseLimit);
        assert_eq!(advice(Some(Source::Margin), gib(7), gib(8)), Advice::FreeMemory);
        assert_eq!(advice(Some(Source::Dxgi), gib(5), gib(8)), Advice::ClosePrograms);
        assert_eq!(advice(Some(Source::Dxgi), gib(7), gib(8)), Advice::LowerTextures);
        assert_eq!(advice(None, 0, 0), Advice::LowerTextures);
    }
}
