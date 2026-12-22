// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::audio_endpoint as endpoint;
use super::outputs::{self, Refused};

const AGAIN_AFTER: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(60)];
const SETTLED: Duration = Duration::from_millis(300);
const HELD: Duration = Duration::from_secs(60);
const STUCK: Duration = Duration::from_secs(5);
const FRONT_PAIR: u32 = 0x6;

type Id = Option<Vec<u16>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Instead {
    Stereo,
    Another,
    Silence,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    pub(super) id: Id,
    pub(super) channels: Option<u16>,
    pub(super) objects: Option<u32>,
    pub(super) instead: Instead,
}

impl Refusal {
    fn objects_for(&self, id: &Id, channels: Option<u16>) -> u32 {
        self.objects.filter(|_| *id == self.id && channels == self.channels).unwrap_or(FRONT_PAIR)
    }
}

struct Fallback {
    refusal: Refusal,
    next: Instant,
    told: bool,
}

struct Watch {
    fallback: Option<Fallback>,
    about: Id,
    asks: usize,
    back: Option<Instant>,
    followed: Id,
    asking: Option<Instant>,
    running: bool,
}

impl Watch {
    const fn new() -> Watch {
        Watch { fallback: None, about: None, asks: 0, back: None, followed: None, asking: None, running: false }
    }

    fn wait(&self) -> Duration {
        AGAIN_AFTER[self.asks.min(AGAIN_AFTER.len() - 1)]
    }

    fn fell_back(&mut self, refusal: Refusal, now: Instant) {
        let held = self.back.take().is_some_and(|at| now.saturating_duration_since(at) >= HELD);
        if self.about != refusal.id || held {
            self.asks = 0;
            self.followed = None;
        }
        self.about.clone_from(&refusal.id);
        self.fallback = Some(Fallback { refusal, next: now + self.wait(), told: false });
    }

    fn plays(&mut self, id: &Id, now: Instant) {
        if self.fallback.take().is_some() {
            self.back = Some(now);
        }
        self.followed = None;
        if self.about != *id {
            self.about = None;
        }
    }

    fn changed(&mut self, now: Instant) -> bool {
        let Some(fallback) = &mut self.fallback else { return false };
        fallback.next = fallback.next.min(now + SETTLED);
        fallback.told = true;
        self.asks = 0;
        self.running && self.asking.is_none_or(|since| now.saturating_duration_since(since) < STUCK)
    }

    fn asked(&mut self, now: Instant) {
        let Some(mut fallback) = self.fallback.take() else { return };
        if !std::mem::take(&mut fallback.told) {
            self.asks += 1;
        }
        fallback.next = now + self.wait();
        self.fallback = Some(fallback);
    }

    fn follows(&mut self, id: Id, takes: bool) -> bool {
        let known = self.followed == id;
        if takes {
            self.followed = id;
        } else if known {
            self.followed = None;
        }
        takes && !known
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());
static WAKE: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_by(std::env::var("COROQ_AUDIO_RETURN").ok().as_deref());
        tracing::info!(
            "audio output: an output that refused the game's sound is asked again {} (COROQ_AUDIO_RETURN=0: only when a device changes)",
            if on { "after 5, 15 and 60 s, then every minute, and as soon as Windows tells of a change" } else { "only when a device changes" }
        );
        on
    })
}

fn on_by(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(super) fn fell_back(refusal: Refusal) {
    let watched = refusal.instead == Instead::Silence || on();
    let mut watch = lock();
    if !watched {
        watch.fallback = None;
        return;
    }
    watch.fell_back(refusal, Instant::now());
    if watch.running {
        WAKE.notify_one();
        return;
    }
    match std::thread::Builder::new().name("coroq audio return".into()).spawn(run) {
        Ok(_) => watch.running = true,
        Err(e) => {
            watch.fallback = None;
            tracing::warn!("audio output: the output that refused is not asked again by itself ({e})");
        }
    }
}

pub(super) fn plays(id: &Id) {
    lock().plays(id, Instant::now());
    WAKE.notify_one();
}

pub(super) fn changed() -> bool {
    let watched = lock().changed(Instant::now());
    WAKE.notify_one();
    watched
}

pub(super) fn changed_on(id: &[u16]) -> bool {
    let about = lock().fallback.as_ref().is_some_and(|fallback| fallback.refusal.id.as_deref() == Some(id));
    about && changed()
}

fn run() {
    let com = outputs::Com::enter();
    let mut watch = lock();
    if com.is_none() {
        watch.fallback = None;
        tracing::warn!("audio output: no COM on its thread: the output that refused is not asked again by itself");
    }
    let mut refused = 0u32;
    while let Some(fallback) = &watch.fallback {
        let now = Instant::now();
        let wait = fallback.next.saturating_duration_since(now);
        if !wait.is_zero() {
            watch = WAKE.wait_timeout(watch, wait).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        let refusal = fallback.refusal.clone();
        if refusal.instead == Instead::Silence {
            watch.asked(now);
            endpoint::restart("no output took the sound: they are asked again");
            continue;
        }
        watch.asking = Some(now);
        drop(watch);
        let Asked { id, name, answer } = ask(&refusal);
        watch = lock();
        watch.asking = None;
        if watch.fallback.as_ref().is_none_or(|fallback| fallback.refusal != refusal) {
            continue;
        }
        watch.asked(Instant::now());
        let goes_back = watch.follows(id, answer.is_ok());
        if goes_back {
            refused = 0;
            tracing::info!(output = %name, "audio output: asked again, it takes the game's sound: the game goes back to it");
            endpoint::restart("the output that refused takes the sound");
        } else if let Err((step, hr)) = answer {
            refused += 1;
            if refused.is_power_of_two() {
                tracing::info!(
                    output = %name,
                    times = refused,
                    hr = format_args!("{:#010x}", hr as u32),
                    "audio output: asked again, it still refuses the game's sound ({step})"
                );
            }
        }
    }
    watch.running = false;
}

struct Asked {
    id: Id,
    name: String,
    answer: Result<(), Refused>,
}

fn ask(refusal: &Refusal) -> Asked {
    let Some(output) = endpoint::chosen_output() else {
        return Asked { id: None, name: String::new(), answer: Err(("Windows has no output", 0)) };
    };
    let output = output.pointer();
    let id = endpoint::device_id(output);
    let answer = if id.is_none() {
        Err(("Windows does not name it", 0))
    } else if refusal.instead == Instead::Another && id == endpoint::current() {
        Ok(())
    } else {
        let channels = outputs::mix(endpoint::device(output, None).pointer()).map(|mix| mix.channels);
        outputs::opens_stream(output, refusal.objects_for(&id, channels))
    };
    Asked { id, name: outputs::friendly_name(output).unwrap_or_default(), answer }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDMI: u16 = 1;
    const HEADSET: u16 = 2;

    fn id(n: u16) -> Id {
        Some(vec![n])
    }

    fn refusal(n: u16, instead: Instead) -> Refusal {
        Refusal { id: id(n), channels: Some(8), objects: Some(0x7E), instead }
    }

    fn seconds(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn next(watch: &Watch, from: Instant) -> Duration {
        watch.fallback.as_ref().expect("a fallback plays").next - from
    }

    fn fallen(refusal: Refusal, now: Instant) -> Watch {
        let mut watch = Watch { running: true, ..Watch::new() };
        watch.fell_back(refusal, now);
        watch
    }

    #[test]
    fn it_is_asked_after_5_15_and_60_seconds_then_every_minute() {
        let began = Instant::now();
        for instead in [Instead::Another, Instead::Stereo, Instead::Silence] {
            let mut watch = fallen(refusal(HDMI, instead), began);
            let mut asked_at = Vec::new();
            for _ in 0..6 {
                let after = next(&watch, began);
                asked_at.push(after.as_secs());
                watch.asked(began + after);
            }
            assert_eq!(asked_at, [5, 20, 80, 140, 200, 260]);
        }
    }

    #[test]
    fn a_new_fallback_from_the_same_output_does_not_begin_the_intervals_again() {
        let now = Instant::now();
        let mut watch = fallen(refusal(HDMI, Instead::Silence), now);
        let mut waits = vec![next(&watch, now).as_secs()];
        for _ in 0..3 {
            watch.asked(now);
            watch.fell_back(refusal(HDMI, Instead::Silence), now);
            waits.push(next(&watch, now).as_secs());
        }
        assert_eq!(waits, [5, 15, 60, 60]);
        watch.fell_back(refusal(HEADSET, Instead::Another), now);
        assert_eq!(next(&watch, now), seconds(5));
    }

    #[test]
    fn the_sound_that_plays_is_cut_for_a_yes_only() {
        let mut watch = fallen(refusal(HDMI, Instead::Another), Instant::now());
        for _ in 0..3 {
            assert!(!watch.follows(id(HDMI), false));
            assert!(!watch.follows(None, false));
        }
        assert!(watch.follows(id(HDMI), true));
    }

    #[test]
    fn a_yes_that_the_title_did_not_get_is_not_followed_again_before_a_no() {
        let now = Instant::now();
        let mut watch = fallen(refusal(HDMI, Instead::Another), now);
        assert!(watch.follows(id(HDMI), true));
        for _ in 0..3 {
            watch.fell_back(refusal(HDMI, Instead::Another), now);
            assert!(!watch.follows(id(HDMI), true));
        }
        assert!(!watch.follows(id(HDMI), false));
        assert!(watch.follows(id(HDMI), true));
        assert!(watch.follows(id(HEADSET), true));
        watch.plays(&id(HEADSET), now);
        watch.fell_back(refusal(HEADSET, Instead::Another), now);
        assert!(watch.follows(id(HEADSET), true));
    }

    #[test]
    fn what_windows_says_is_looked_at_at_once_and_the_intervals_begin_again() {
        let now = Instant::now();
        let mut watch = fallen(refusal(HDMI, Instead::Another), now);
        for _ in 0..4 {
            watch.asked(now);
        }
        assert_eq!(next(&watch, now), seconds(60));
        assert!(watch.changed(now));
        assert_eq!(next(&watch, now), SETTLED);
        assert!(watch.changed(now + SETTLED / 2));
        assert_eq!(next(&watch, now), SETTLED);
        let mut waits = Vec::new();
        for _ in 0..4 {
            watch.asked(now);
            waits.push(next(&watch, now).as_secs());
        }
        assert_eq!(waits, [5, 15, 60, 60]);
    }

    #[test]
    fn the_title_is_told_itself_when_nobody_watches() {
        let now = Instant::now();
        assert!(!Watch::new().changed(now));
        let mut watch = fallen(refusal(HDMI, Instead::Another), now);
        assert!(watch.changed(now));
        watch.asking = Some(now);
        assert!(watch.changed(now + STUCK / 2));
        assert!(!watch.changed(now + STUCK));
        watch.asking = None;
        watch.running = false;
        assert!(!watch.changed(now));
        watch.running = true;
        watch.plays(&id(HDMI), now);
        assert!(!watch.changed(now));
    }

    #[test]
    fn an_output_that_refuses_again_soon_after_a_return_is_not_asked_more_often() {
        let now = Instant::now();
        let mut watch = fallen(refusal(HDMI, Instead::Another), now);
        watch.asked(now);
        watch.plays(&id(HDMI), now);
        watch.fell_back(refusal(HDMI, Instead::Another), now + seconds(20));
        assert_eq!(next(&watch, now + seconds(20)), seconds(15));
        watch.asked(now + seconds(35));
        watch.plays(&id(HDMI), now + seconds(35));
        let later = now + seconds(35) + HELD;
        watch.fell_back(refusal(HDMI, Instead::Another), later);
        assert_eq!(next(&watch, later), seconds(5));
    }

    #[test]
    fn an_output_picked_again_by_the_player_is_asked_as_a_new_one() {
        let now = Instant::now();
        let mut watch = fallen(refusal(HDMI, Instead::Another), now);
        for _ in 0..3 {
            watch.asked(now);
        }
        watch.plays(&id(HEADSET), now);
        watch.fell_back(refusal(HDMI, Instead::Another), now);
        assert_eq!(next(&watch, now), seconds(5));
    }

    #[test]
    fn the_same_objects_are_asked_while_the_output_has_the_same_channels() {
        let refused = refusal(HDMI, Instead::Another);
        assert_eq!(refused.objects_for(&id(HDMI), Some(8)), 0x7E);
        assert_eq!(refused.objects_for(&id(HDMI), Some(2)), FRONT_PAIR);
        assert_eq!(refused.objects_for(&id(HEADSET), Some(8)), FRONT_PAIR);
        assert_eq!(Refusal { objects: None, ..refused }.objects_for(&id(HDMI), Some(8)), FRONT_PAIR);
        assert!(on_by(None) && on_by(Some("1")) && !on_by(Some("0")) && !on_by(Some(" Off ")));
    }
}
