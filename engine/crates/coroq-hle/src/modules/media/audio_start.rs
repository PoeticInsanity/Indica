// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::audio_endpoint::{self as endpoint, Host, STEREO};
use super::audio_return::{self, Instead, Refusal};
use super::outputs::{self, Owned};
use crate::modules::input::gameinput::named_dualsense;
use crate::settings::notice;

type Title = extern "system" fn(*mut c_void, *mut c_void, u32, u32, *const c_void) -> u32;

pub static TITLE: AtomicUsize = AtomicUsize::new(0);

const STREAMS: usize = 0x4FC;
const RINGS: usize = 0x52C;
const BETWEEN_PASSES: Duration = Duration::from_secs(2);
const UNNAMED: &str = "Audio";
const SPEAKERS: u32 = 1;
const HEADPHONES: u32 = 3;
const HEADSET: u32 = 5;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn all_speakers() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = all_speakers_by(std::env::var("COROQ_AUDIO_ALL_SPEAKERS").ok().as_deref());
        tracing::info!(
            "audio output: an output with more than two channels {} (COROQ_AUDIO_ALL_SPEAKERS=0: the title's own choice)",
            if on { "plays on all of them, headphones plugged in elsewhere or not" } else { "is what the title makes of it" }
        );
        on
    })
}

fn all_speakers_by(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Output {
    id: Option<Vec<u16>>,
    name: String,
    form: Option<u32>,
    channels: Option<u16>,
    formats: u32,
}

impl Output {
    fn read(device: *mut Host) -> Output {
        Output {
            id: endpoint::device_id(device),
            name: outputs::friendly_name(device).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| UNNAMED.to_owned()),
            form: outputs::form_factor(device),
            channels: outputs::mix(device).map(|m| m.channels),
            formats: 0,
        }
    }

    fn pad(&self) -> bool {
        self.channels == Some(4) && named_dualsense(&self.name)
    }

    fn rank(&self) -> u8 {
        match self.form {
            _ if self.pad() => 4,
            Some(HEADPHONES | HEADSET) => 0,
            Some(SPEAKERS) => 1,
            Some(2 | 6..=9) => 2,
            _ => 3,
        }
    }

    fn worn(&self, title: u32) -> u32 {
        match self.form {
            Some(HEADPHONES | HEADSET) => 1,
            Some(1 | 2 | 7..=9) => 0,
            _ => title,
        }
    }

    fn told(&self, headphones: u32, all_speakers: bool) -> u32 {
        match self.channels {
            _ if !all_speakers => headphones,
            _ if self.pad() => 1,
            Some(channels) if channels > 2 => 0,
            _ => headphones,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plays {
    Chosen,
    Other(usize),
    Nothing,
}

fn asks(chosen: &Output, others: &[Output]) -> Vec<(Plays, bool)> {
    let mut asks = Vec::new();
    if chosen.formats > 0 && chosen.channels != Some(STEREO.0) {
        asks.push((Plays::Chosen, true));
    }
    let mut order: Vec<usize> = (0..others.len())
        .filter(|&at| others[at].formats > 0 && (others[at].id.is_none() || others[at].id != chosen.id))
        .collect();
    order.sort_by_key(|&at| (others[at].rank(), Reverse(others[at].formats), at));
    for at in order {
        asks.push((Plays::Other(at), false));
        if others[at].channels != Some(STEREO.0) {
            asks.push((Plays::Other(at), true));
        }
    }
    asks.push((Plays::Nothing, false));
    asks
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Started(u32),
    Refused,
    Left,
}

fn first_to_play(asks: &[(Plays, bool)], mut open: impl FnMut(Plays, bool) -> Answer) -> Option<(Plays, bool, u32)> {
    for &(plays, stereo) in asks {
        match open(plays, stereo) {
            Answer::Started(answer) => return Some((plays, stereo, answer)),
            Answer::Refused => {}
            Answer::Left => return None,
        }
    }
    None
}

unsafe fn left_behind(manager: *const c_void) -> Option<(u32, u32)> {
    let count = |at: usize| unsafe { manager.cast::<u8>().add(at).cast::<u32>().read_unaligned() };
    let counts = (count(STREAMS), count(RINGS));
    (counts != (0, 0)).then_some(counts)
}

struct Call {
    title: Title,
    manager: *mut c_void,
    changed: u32,
    config: *const c_void,
}

impl Call {
    fn open(&self, device: *mut c_void, headphones: u32) -> u32 {
        (self.title)(self.manager, device, headphones, self.changed, self.config)
    }

    fn again(&self, device: &Owned, headphones: u32) -> Answer {
        if let Some((streams, rings)) = unsafe { left_behind(self.manager) } {
            tracing::warn!(streams, rings, "audio output: the refused start left its streams open: no other output is asked");
            return Answer::Left;
        }
        let answer = self.open(device.pointer().cast(), headphones);
        if answer & 0xFF != 0 { Answer::Started(answer) } else { Answer::Refused }
    }
}

struct Passes {
    failed: Option<Instant>,
}

impl Passes {
    fn resting(&self, now: Instant) -> bool {
        self.failed.is_some_and(|at| now.saturating_duration_since(at) < BETWEEN_PASSES)
    }
}

static PASSES: Mutex<Passes> = Mutex::new(Passes { failed: None });

pub extern "system" fn start(
    manager: *mut c_void,
    device: *mut c_void,
    headphones: u32,
    changed: u32,
    config: *const c_void,
) -> u32 {
    let title: Title = unsafe { std::mem::transmute(TITLE.load(Ordering::Acquire)) };
    let call = Call { title, manager, changed, config };
    if manager.is_null() || device.is_null() {
        return call.open(device, headphones);
    }
    let began = Instant::now();
    let chosen = Output::read(device.cast());
    let told = chosen.told(headphones, all_speakers());
    say_told(&chosen, headphones, told);
    endpoint::take_objects_asked();
    let answer = call.open(device, told);
    if answer & 0xFF != 0 {
        lock(&PASSES).failed = None;
        started(&chosen, told, began);
        return answer;
    }
    let Ok(mut passes) = PASSES.try_lock() else { return answer };
    if passes.resting(Instant::now()) {
        return answer;
    }
    let recovered = recover(&call, device.cast(), chosen, headphones, began);
    passes.failed = recovered.is_none().then(Instant::now);
    recovered.unwrap_or(answer)
}

fn say_told(chosen: &Output, headphones: u32, told: u32) {
    if (headphones & 0xFF != 0) == (told & 0xFF != 0) || !(3..=6).contains(&chosen.channels.unwrap_or(0)) {
        return;
    }
    tracing::info!(
        output = %chosen.name,
        channels = chosen.channels,
        "audio output: {}",
        if told == 0 {
            "the title takes this output for headphones: it is told otherwise, so that all its speakers play"
        } else {
            "a pad's output, two of whose channels shake it: the title is told that it is headphones, which get two"
        }
    );
}

fn started(chosen: &Output, headphones: u32, began: Instant) {
    let nothing = chosen.id.as_deref().is_some_and(endpoint::is_silent);
    tracing::info!(
        output = %chosen.name,
        channels = chosen.channels,
        headphones = headphones & 0xFF,
        ms = began.elapsed().as_millis() as u64,
        "audio output: the title's sound started{}",
        if nothing { " on the silent output" } else { "" }
    );
    audio_return::plays(&chosen.id);
    tell(if nothing { (!endpoint::silenced()).then_some(Told::NoOutput) } else { in_place_of_the_choice(chosen) });
}

pub(super) fn stays_on(plays: String) {
    tell(endpoint::chosen().map(|_| Told::Default { plays }));
}

fn in_place_of_the_choice(plays: &Output) -> Option<Told> {
    endpoint::choice_missing().then(|| Told::Default { plays: plays.name.clone() })
}

fn recover(call: &Call, device: *mut Host, mut chosen: Output, headphones: u32, began: Instant) -> Option<u32> {
    let objects = endpoint::take_objects_asked();
    let host = endpoint::behind(device);
    let probe = outputs::spatial_formats(host);
    chosen.formats = probe.unwrap_or(0);
    let (step, hr) = match probe {
        Ok(0) => ("it offers no format", 0),
        Ok(_) => ("it offers formats, its stream did not open", 0),
        Err(refusal) => refusal,
    };
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Ordering::Relaxed) < 8 {
        tracing::warn!(
            output = %chosen.name,
            form = ?chosen.form,
            channels = ?chosen.channels,
            formats = chosen.formats,
            hr = format_args!("{:#010x}", hr as u32),
            "audio output: this output refuses the game's spatial sound ({step}): others are asked"
        );
    }
    let devices = outputs::active();
    let others: Vec<Output> = devices
        .iter()
        .map(|d| Output {
            formats: outputs::spatial_formats(d.pointer()).unwrap_or(0),
            ..Output::read(endpoint::device(d.pointer(), None).pointer())
        })
        .collect();
    let (plays, stereo, answer) = first_to_play(&asks(&chosen, &others), |plays, stereo| {
        let speakers = stereo.then_some(STEREO);
        match plays {
            Plays::Chosen => call.again(&endpoint::device(host, speakers), 0),
            Plays::Other(at) => {
                let other = &others[at];
                let told = if stereo { 0 } else { other.told(other.worn(headphones), all_speakers()) };
                call.again(&endpoint::device(devices[at].pointer(), speakers), told)
            }
            Plays::Nothing => call.again(&endpoint::silent_output(), 0),
        }
    })?;
    let ms = began.elapsed().as_millis() as u64;
    let (id, channels) = (chosen.id.clone(), chosen.channels);
    let instead = match plays {
        Plays::Chosen => {
            tracing::info!(output = %chosen.name, ms, "audio output: this output takes the game's sound in stereo");
            tell(in_place_of_the_choice(&chosen));
            Instead::Stereo
        }
        Plays::Other(at) => {
            let other = &others[at];
            endpoint::plays_on(other.id.clone());
            tracing::warn!(refused = %chosen.name, output = %other.name, stereo, ms, "audio output: the game plays on another output");
            tell(Some(Told::Another { refused: chosen.name, plays: other.name.clone() }));
            Instead::Another
        }
        Plays::Nothing => {
            endpoint::plays_nowhere();
            tracing::warn!(refused = %chosen.name, ms, "audio output: no output takes the game's sound: it plays into the silent one");
            tell(Some(Told::Refused { refused: chosen.name }));
            Instead::Silence
        }
    };
    audio_return::fell_back(Refusal { id, channels, objects, instead });
    Some(answer)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Told {
    Another { refused: String, plays: String },
    Default { plays: String },
    Refused { refused: String },
    NoOutput,
}

type Text<'a> = (&'static str, Vec<&'a str>);

impl Told {
    fn notice(&self) -> Option<Text<'_>> {
        match self {
            Told::Another { refused, plays } => Some(("audio.notice.another", vec![refused, plays])),
            Told::Default { .. } => None,
            Told::Refused { refused } => Some(("audio.notice.refused", vec![refused])),
            Told::NoOutput => Some(("audio.notice.none", Vec::new())),
        }
    }

    fn line(&self) -> Text<'_> {
        match self {
            Told::Another { plays, .. } | Told::Default { plays } => ("audio.device.plays", vec![plays]),
            Told::Refused { .. } | Told::NoOutput => ("audio.device.silent", Vec::new()),
        }
    }

    fn why(&self) -> Option<Text<'_>> {
        match self {
            Told::Another { refused, .. } => Some(("audio.device.refuses", vec![refused])),
            Told::Default { .. } => None,
            Told::Refused { refused } => Some(("audio.device.all_refuse", vec![refused])),
            Told::NoOutput => Some(("audio.device.none", Vec::new())),
        }
    }
}

static TOLD: Mutex<(u32, Option<Told>)> = Mutex::new((0, None));

fn tell(now: Option<Told>) {
    let mut told = lock(&TOLD);
    if told.1 == now {
        return;
    }
    let id = |n: u32| format!("audio-output.{n}");
    if told.1.as_ref().and_then(Told::notice).is_some() {
        notice::withdraw(&id(told.0));
    }
    if let Some((key, args)) = now.as_ref().and_then(Told::notice) {
        told.0 += 1;
        notice::offer(&id(told.0), key, &args);
    }
    told.1 = now;
}

#[cfg(any(test, feature = "overlay-shot"))]
thread_local! {
    static SHOWN: std::cell::RefCell<Option<Told>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "overlay-shot"))]
pub(crate) fn show(names: Option<(&str, &str)>) {
    SHOWN.set(names.map(|(plays, refused)| match (plays.to_owned(), refused.to_owned()) {
        (plays, refused) if plays.is_empty() && refused.is_empty() => Told::NoOutput,
        (plays, refused) if plays.is_empty() => Told::Refused { refused },
        (plays, refused) if refused.is_empty() => Told::Default { plays },
        (plays, refused) => Told::Another { refused, plays },
    }));
}

fn told() -> Option<Told> {
    #[cfg(any(test, feature = "overlay-shot"))]
    if let Some(shown) = SHOWN.with_borrow(Clone::clone) {
        return Some(shown);
    }
    lock(&TOLD).1.clone()
}

pub(crate) fn line(say: impl FnOnce(&str, &[&str]) -> String) -> Option<String> {
    told().map(|told| {
        let (key, names) = told.line();
        say(key, &names)
    })
}

pub(crate) fn why(say: impl FnOnce(&str, &[&str]) -> String) -> Option<String> {
    told()?.why().map(|(key, names)| say(key, &names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::notice::in_every_language;

    fn output(id: u16, form: u32, channels: u16, formats: u32) -> Output {
        Output { id: Some(vec![id]), name: format!("Output {id}"), form: Some(form), channels: Some(channels), formats }
    }

    fn pad(id: u16) -> Output {
        Output { name: "Speakers (DualSense Wireless Controller)".into(), ..output(id, HEADSET, 4, 1) }
    }

    #[test]
    fn an_output_with_more_than_two_channels_is_not_told_as_headphones() {
        for channels in [4, 6, 8] {
            assert_eq!(output(1, SPEAKERS, channels, 1).told(1, true), 0);
            assert_eq!(output(1, SPEAKERS, channels, 1).told(1, false), 1);
        }
        assert_eq!(output(1, SPEAKERS, 2, 1).told(1, true), 1);
        assert_eq!(output(1, SPEAKERS, 2, 1).told(0, true), 0);
        assert_eq!(Output { channels: None, ..output(1, SPEAKERS, 2, 1) }.told(1, true), 1);
        assert_eq!(pad(1).told(1, true), 1);
        assert_eq!(pad(1).told(0, true), 1);
        assert_eq!(pad(1).told(0, false), 0);
        assert!(all_speakers_by(None) && all_speakers_by(Some("1")));
        assert!(!all_speakers_by(Some("0")) && !all_speakers_by(Some(" Off ")));
    }

    #[test]
    fn an_other_output_is_headphones_by_what_it_is() {
        for (form, worn) in [(HEADPHONES, 1), (HEADSET, 1), (SPEAKERS, 0), (2, 0), (8, 0), (9, 0)] {
            assert_eq!(output(1, form, 2, 1).worn(0), worn);
            assert_eq!(output(1, form, 2, 1).worn(1), worn);
        }
        assert_eq!(output(1, 10, 2, 1).worn(1), 1);
        assert_eq!(Output { form: None, ..output(1, 0, 2, 1) }.worn(0), 0);
    }

    #[test]
    fn the_same_output_in_stereo_then_headphones_then_the_rest_then_silence() {
        let chosen = output(1, SPEAKERS, 8, 1);
        let others =
            [output(2, 9, 2, 1), pad(3), output(1, SPEAKERS, 8, 1), output(4, SPEAKERS, 6, 1), output(5, HEADPHONES, 2, 1), output(6, HEADSET, 2, 0)];
        assert_eq!(
            asks(&chosen, &others),
            [
                (Plays::Chosen, true),
                (Plays::Other(4), false),
                (Plays::Other(3), false),
                (Plays::Other(3), true),
                (Plays::Other(0), false),
                (Plays::Other(1), false),
                (Plays::Other(1), true),
                (Plays::Nothing, false),
            ]
        );
        assert_eq!(asks(&output(1, SPEAKERS, 2, 1), &[]), [(Plays::Nothing, false)]);
        assert_eq!(asks(&output(1, SPEAKERS, 8, 0), &[]), [(Plays::Nothing, false)]);
    }

    #[test]
    fn the_first_output_that_starts_ends_the_search() {
        let asks = [(Plays::Chosen, true), (Plays::Other(0), false), (Plays::Nothing, false)];
        let mut asked = Vec::new();
        let found = first_to_play(&asks, |plays, stereo| {
            asked.push((plays, stereo));
            if plays == Plays::Other(0) { Answer::Started(0x101) } else { Answer::Refused }
        });
        assert_eq!(found, Some((Plays::Other(0), false, 0x101)));
        assert_eq!(asked, asks[..2]);
        assert_eq!(first_to_play(&asks, |_, _| Answer::Refused), None);
        let mut asked = 0;
        assert_eq!(
            first_to_play(&asks, |_, _| {
                asked += 1;
                Answer::Left
            }),
            None
        );
        assert_eq!(asked, 1);
    }

    #[test]
    fn a_start_that_left_streams_open_is_not_followed_by_another() {
        let mut manager = [0u8; RINGS + 4];
        let left = |manager: &[u8]| unsafe { left_behind(manager.as_ptr().cast()) };
        assert_eq!(left(&manager), None);
        manager[STREAMS] = 2;
        assert_eq!(left(&manager), Some((2, 0)));
        manager[STREAMS] = 0;
        manager[RINGS] = 1;
        assert_eq!(left(&manager), Some((0, 1)));
    }

    #[test]
    fn the_title_asks_every_100_ms_and_the_outputs_every_2_s() {
        let now = Instant::now();
        assert!(!Passes { failed: None }.resting(now));
        assert!(Passes { failed: Some(now) }.resting(now + Duration::from_millis(1900)));
        assert!(!Passes { failed: Some(now) }.resting(now + BETWEEN_PASSES));
    }

    #[test]
    fn the_player_reads_which_output_plays_in_every_language() {
        let all = [
            Told::Another { refused: "HDMI".into(), plays: "Realtek".into() },
            Told::Default { plays: "Realtek".into() },
            Told::Refused { refused: "HDMI".into() },
            Told::NoOutput,
        ];
        assert!(all[1].notice().is_none() && all[1].why().is_none());
        for (key, args) in all.iter().flat_map(|told| [told.notice(), Some(told.line()), told.why()]).flatten() {
            let texts = in_every_language(key, &args);
            assert_eq!(texts.len(), 9);
            for (code, text) in &texts {
                assert!(!text.is_empty() && !text.contains('{'), "{key} {code}");
                assert!(args.iter().all(|name| text.contains(name)), "{key} {code}");
                assert!(code == "en" || *text != texts[0].1, "{key} {code}");
                assert!(text.chars().count() < 120, "{key} {code}");
            }
        }
    }
}
