// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::limiter::{KINDS, Limit};
use super::notice::{self, Notice};
use crate::memory::card_budget::pressure;

const SAMPLE: Duration = Duration::from_millis(500);
const GAP: Duration = Duration::from_secs(2);
const SUSTAIN: Duration = Duration::from_secs(5);
const SHADERS_SUSTAIN: Duration = Duration::from_secs(3);
const RECOVER: Duration = Duration::from_secs(3);
const COOLDOWN: Duration = Duration::from_secs(180);
const SHADERS_QUEUED: u64 = 20;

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
pub enum Alert {
    Vram,
    Memory,
    Shaders,
}

impl Alert {
    pub const ALL: [Alert; 3] = [Alert::Vram, Alert::Memory, Alert::Shaders];

    pub const fn word(self) -> &'static str {
        match self {
            Alert::Vram => "vram",
            Alert::Memory => "memory",
            Alert::Shaders => "shaders",
        }
    }

    fn sustain(self) -> Duration {
        if self == Alert::Shaders { SHADERS_SUSTAIN } else { SUSTAIN }
    }
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Auto as u8);

pub fn set_mode(mode: Mode) {
    if MODE.swap(mode as u8, Relaxed) != mode as u8 {
        tracing::info!(mode = mode.word(), "performance alerts");
    }
    if mode != Mode::Always {
        notice::pin(None);
    }
}

pub fn mode() -> Mode {
    Mode::of_u8(MODE.load(Relaxed))
}

pub fn enabled() -> bool {
    mode() != Mode::Off
}

#[derive(Clone, Copy, Debug)]
struct Track {
    on_since: Option<Instant>,
    off_since: Option<Instant>,
    cooled_until: Option<Instant>,
    active: bool,
}

impl Track {
    const NEW: Track = Track { on_since: None, off_since: None, cooled_until: None, active: false };

    fn step(&mut self, now: Instant, seen: bool, sustain: Duration) -> bool {
        if self.cooled_until.is_some_and(|until| now < until) {
            return false;
        }
        self.cooled_until = None;
        if seen {
            self.off_since = None;
            let since = *self.on_since.get_or_insert(now);
            if !self.active && now.duration_since(since) >= sustain {
                self.active = true;
                return true;
            }
        } else {
            self.on_since = None;
            if self.active {
                let since = *self.off_since.get_or_insert(now);
                if now.duration_since(since) >= RECOVER {
                    self.active = false;
                    self.off_since = None;
                    self.cooled_until = Some(now + COOLDOWN);
                }
            }
        }
        false
    }
}

struct State {
    last: Option<Instant>,
    tracks: [Track; 3],
    texts: [Vec<(String, String)>; 3],
    limits: [Vec<(String, String)>; KINDS],
    page_file: Vec<(String, String)>,
    page_file_said: bool,
    shown: u32,
    dismissed: bool,
    bar_hidden: bool,
}

const NO_TEXTS: Vec<(String, String)> = Vec::new();

static STATE: Mutex<State> = Mutex::new(State {
    last: None,
    tracks: [Track::NEW; 3],
    texts: [NO_TEXTS; 3],
    limits: [NO_TEXTS; KINDS],
    page_file: NO_TEXTS,
    page_file_said: false,
    shown: 0,
    dismissed: false,
    bar_hidden: false,
});

pub fn set_texts(alert: Alert, texts: Vec<(String, String)>) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.texts[alert as usize] = texts;
}

pub fn set_page_file_texts(texts: Vec<(String, String)>) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.page_file = texts;
}

pub fn set_limit_texts(limit: Limit, texts: Vec<(String, String)>) {
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.limits[limit.index()] = texts;
}

pub fn hotkey() -> bool {
    let mode = mode();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match mode {
        Mode::Always => {
            st.bar_hidden = !st.bar_hidden;
            if st.bar_hidden {
                notice::pin(None);
                notice::dismiss(PREFIX);
            }
            tracing::info!(hidden = st.bar_hidden, "performance alerts: {DISMISS_KEY} hides or shows the limiter line");
            true
        }
        Mode::Auto if notice::dismiss(PREFIX) => {
            st.dismissed = true;
            tracing::info!("performance alerts: dismissed with {DISMISS_KEY} for this session");
            true
        }
        Mode::Auto | Mode::Off => false,
    }
}

pub fn status() -> Option<&'static str> {
    let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match mode() {
        Mode::Auto if st.dismissed => Some("panel.alerts.dismissed"),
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
    if mode == Mode::Off || !notice::enabled() {
        st.last = Some(now);
        return;
    }
    match st.last {
        Some(last) if now.duration_since(last) > GAP => {
            for t in &mut st.tracks {
                t.on_since = None;
                t.off_since = None;
            }
        }
        _ => {}
    }
    st.last = Some(now);
    let world = crate::diag::capture::world_shown();
    let seen = [
        world && pressure::vram_short(),
        world && (pressure::warning() == Some(pressure::Warning::CommitFull) || crate::memory::commit::room().pressed()),
        world && crate::pipeline::waited_for() >= SHADERS_QUEUED,
    ];
    let quiet = match mode {
        Mode::Auto => st.dismissed,
        Mode::Always => st.bar_hidden,
        Mode::Off => true,
    };
    if world
        && !quiet
        && !st.page_file_said
        && !st.page_file.is_empty()
        && crate::memory::commit::page_file_short()
        && crate::memory::commit::page_file_notice_on()
        && notice::offer_aside(Notice {
            id: PAGE_FILE_NOTICE.to_owned(),
            version: String::new(),
            texts: st.page_file.clone(),
        })
    {
        st.page_file_said = true;
        tracing::info!("performance alert shown: Windows' page file is off or very small (COROQ_PAGEFILE_NOTICE=0: not shown)");
    }
    for alert in Alert::ALL {
        let at = alert as usize;
        if st.tracks[at].step(now, seen[at], alert.sustain()) && !quiet && !st.texts[at].is_empty() {
            st.shown += 1;
            let id = format!("{PREFIX}{}.{}", alert.word(), st.shown);
            if alert == Alert::Vram {
                let (config_fit, observed_fit) = crate::memory::card_budget::config_fit::alert_fit();
                tracing::info!(alert = alert.word(), config_fit, observed_fit, "performance alert shown");
            } else {
                tracing::info!(alert = alert.word(), "performance alert shown");
            }
            notice::offer(Notice { id, version: String::new(), texts: st.texts[at].clone() });
        }
    }
    if mode != Mode::Always {
        return;
    }
    {
        let line = (!st.bar_hidden)
            .then(super::limiter::current)
            .flatten()
            .and_then(|limit| {
                let language = crate::presentation::window::language().unwrap_or_else(|| "en".to_owned());
                notice::pick(&st.limits[limit.index()], &language).map(str::to_owned)
            });
        drop(st);
        notice::pin(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alert_starts_after_its_problem_lasted_and_rests_after_it_cleared() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_millis(s * 500);
        let mut t = Track::NEW;
        assert!(!t.step(at(0), true, SUSTAIN));
        assert!(!t.step(at(9), true, SUSTAIN));
        assert!(t.step(at(10), true, SUSTAIN));
        assert!(!t.step(at(11), true, SUSTAIN), "once");
        assert!(!t.step(at(12), false, SUSTAIN));
        assert!(!t.step(at(18), false, SUSTAIN));
        assert!(!t.active);
        assert!(!t.step(at(20), true, SUSTAIN));
        assert!(!t.step(at(40), true, SUSTAIN), "resting");
        let after = at(18) + COOLDOWN;
        assert!(!t.step(after, true, SUSTAIN));
        assert!(t.step(after + SUSTAIN, true, SUSTAIN));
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
        assert!(!t.step(start, true, SHADERS_SUSTAIN));
        assert!(!t.step(start + Duration::from_secs(2), false, SHADERS_SUSTAIN));
        assert!(!t.step(start + Duration::from_secs(4), true, SHADERS_SUSTAIN));
        assert!(!t.active);
    }
}
