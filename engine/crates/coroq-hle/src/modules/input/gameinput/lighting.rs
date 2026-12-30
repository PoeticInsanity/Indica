// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod gip;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::dualsense::PAD_BLUE;
use crate::settings::profile_text::RestLight;

pub type Rgb = [u8; 3];

pub const WHITE: Rgb = [64; 3];

pub const PERIOD: Duration = Duration::from_millis(17);

const ACTIVE: u32 = 1 << 31;
const TITLE: u32 = ACTIVE | 1 << 29;
const FIXED: u32 = ACTIVE | 2 << 29;
const AMBIENT: u32 = ACTIVE;
const OFF: u32 = 0;
const SOURCE: u32 = 0xE000_0000;
const GENERATION: u32 = 0x1F00_0000;

const RED: Rgb = [0xFF, 0x00, 0x00];
const AMBER: Rgb = [0x94, 0x4F, 0x00];
const MAGENTA: Rgb = [0xF3, 0x30, 0xD9];
const BRIGHT: Rgb = [0xFF; 3];

const PLAYER_ONE: u8 = 0x04;

const fn pack([r, g, b]: Rgb) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

fn rgb(value: u32) -> Rgb {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}

pub fn at_rest(light: RestLight) -> Option<Rgb> {
    Some(match light {
        RestLight::Blue => return None,
        RestLight::Off => [0; 3],
        RestLight::White => [0x60; 3],
        RestLight::Red => [0xA0, 0, 0],
        RestLight::Orange => [0xA0, 0x30, 0],
        RestLight::Green => [0, 0x78, 0],
        RestLight::Purple => [0x50, 0, 0x90],
        RestLight::Pink => [0xA0, 0x10, 0x48],
    })
}

pub fn parse_colour(raw: &str) -> Option<Rgb> {
    let s = raw.trim();
    let named = [
        ("off", [0; 3]),
        ("blue", PAD_BLUE),
        ("red", RED),
        ("amber", AMBER),
        ("orange", AMBER),
        ("magenta", MAGENTA),
        ("pink", MAGENTA),
        ("white", BRIGHT),
    ];
    if let Some((_, colour)) = named.iter().find(|(name, _)| s.eq_ignore_ascii_case(name)) {
        return Some(*colour);
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    coroq_base::hex::number(hex).map(rgb)
}

fn mode(global: Option<&str>, legacy: Option<&str>) -> u32 {
    for raw in [global, legacy].into_iter().flatten() {
        let word = raw.trim();
        if word.eq_ignore_ascii_case("dynamic") {
            return AMBIENT;
        }
        if word.eq_ignore_ascii_case("off") {
            return OFF;
        }
        if let Some(colour) = parse_colour(word) {
            return FIXED | pack(colour);
        }
    }
    AMBIENT
}

fn described(mode: u32) -> String {
    match mode {
        OFF => "off".to_owned(),
        AMBIENT => "dynamic".to_owned(),
        fixed => {
            let [r, g, b] = rgb(fixed);
            format!("#{r:02x}{g:02x}{b:02x}")
        }
    }
}

fn switched_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

fn accent_on() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| switched_on(std::env::var("COROQ_LED_ACCENT").ok().as_deref()));
    *ON
}

static MODES: LazyLock<[u32; 2]> = LazyLock::new(|| {
    let global = std::env::var("COROQ_CONTROLLER_LED").ok();
    let modes = ["COROQ_XBOX_LED", "COROQ_DS_LIGHTBAR"]
        .map(|key| mode(global.as_deref(), std::env::var(key).ok().as_deref()));
    tracing::info!(
        xbox = %described(modes[0]),
        playstation = %described(modes[1]),
        accent = accent_on(),
        "controller lighting (COROQ_CONTROLLER_LED, COROQ_XBOX_LED, COROQ_DS_LIGHTBAR, COROQ_LED_ACCENT)"
    );
    modes
});

static BUS: AtomicU32 = AtomicU32::new(AMBIENT | pack(PAD_BLUE));

fn setting(sony: bool) -> u32 {
    MODES[usize::from(sony)]
}

pub fn color(sony: bool) -> Rgb {
    match setting(sony) {
        AMBIENT => rgb(BUS.load(Relaxed)),
        fixed => rgb(fixed),
    }
}

const fn glow([r, g, b]: Rgb, strength: u8) -> Rgb {
    [r.saturating_add(strength), g.saturating_add(strength / 5), b.saturating_add(strength / 3)]
}

fn accent_shown(frame: u32) -> Option<u8> {
    let frame = frame & !GENERATION;
    (frame & SOURCE == AMBIENT && frame != AMBIENT | pack(PAD_BLUE)).then(|| rgb(frame)[0])
}

pub fn playstation(title: Option<Rgb>, rest: Option<Rgb>) -> Option<Rgb> {
    match setting(true) {
        AMBIENT => accent_shown(BUS.load(Relaxed)).map(|strength| glow(rest.unwrap_or(PAD_BLUE), strength)).or(title),
        fixed => Some(rgb(fixed)),
    }
}

pub fn player_led() -> Option<u8> {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = switched_on(std::env::var("COROQ_DS_PLAYER_LED").ok().as_deref());
        tracing::info!(on, "DualSense: the first player light held on with the light bar's colours (COROQ_DS_PLAYER_LED)");
        on
    });
    (*ON).then(|| if setting(true) == OFF { 0 } else { PLAYER_ONE })
}

fn publish(bus: &AtomicU32, frame: u32, accent: bool) -> bool {
    bus.fetch_update(Relaxed, Relaxed, |last| {
        if (accent && last & SOURCE == TITLE) || last & !GENERATION == frame {
            return None;
        }
        Some(frame | (last.wrapping_add(1 << 24) & GENERATION))
    })
    .is_ok()
}

pub fn title(value: Option<Rgb>) {
    let frame = value.map_or(AMBIENT | pack(PAD_BLUE), |c| TITLE | pack(c));
    if publish(&BUS, frame, false) {
        wake_output();
    }
}

#[derive(Default)]
pub struct Accent {
    strength: u8,
    peak: u8,
    last: Option<Instant>,
}

impl Accent {
    pub fn tick(&mut self, motors: Option<(u16, u16)>) {
        if self.strength == 0 && self.peak == 0 && motors.is_none_or(|m| m == (0, 0)) {
            return;
        }
        if !accent_on() || (setting(false) != AMBIENT && setting(true) != AMBIENT) {
            return;
        }
        if BUS.load(Relaxed) & SOURCE == TITLE {
            self.peak = 0;
            self.strength = 0;
            return;
        }
        let (low, high) = motors.unwrap_or_default();
        self.peak = self.peak.max(((low.max(high) >> 8) as u8).saturating_sub(144));
        if self.strength == 0 && self.peak == 0 {
            return;
        }
        if self.last.is_some_and(|last| last.elapsed() < PERIOD) {
            return;
        }
        self.last = Some(Instant::now());
        let frame = self.step();
        if publish(&BUS, frame, true) {
            wake_output();
        }
    }

    fn step(&mut self) -> u32 {
        self.strength = if self.peak > self.strength {
            self.strength + (self.peak - self.strength).div_ceil(2)
        } else {
            self.strength.saturating_sub(9).max(self.peak)
        };
        self.peak = self.peak.saturating_sub(16);
        AMBIENT | pack(glow(PAD_BLUE, self.strength))
    }
}

static WORKER: OnceLock<thread::Thread> = OnceLock::new();
static STOP: AtomicBool = AtomicBool::new(false);
static HOTPLUG: AtomicBool = AtomicBool::new(true);
static LISTENING: AtomicBool = AtomicBool::new(false);
static FINISHED: OnceLock<Mutex<std::sync::mpsc::Receiver<()>>> = OnceLock::new();

fn wake() {
    if let Some(worker) = WORKER.get() {
        worker.unpark();
    }
}

fn wake_output() {
    if LISTENING.load(Relaxed) && setting(false) == AMBIENT {
        wake();
    }
}

#[cfg(windows)]
pub fn start() {
    if setting(false) == OFF || FINISHED.get().is_some() {
        return;
    }
    let (done, finished) = std::sync::mpsc::channel();
    if FINISHED.set(Mutex::new(finished)).is_err() {
        return;
    }
    let spawned = thread::Builder::new().name("coroq-guide-light".into()).spawn(move || {
        let _ = WORKER.set(thread::current());
        gip::run();
        let _ = done.send(());
    });
    if let Err(e) = spawned {
        tracing::warn!(%e, "controller lighting: no thread for the Xbox pads' Guide button light");
    }
}

pub fn shutdown() {
    if let Some(done) = FINISHED.get()
        && !STOP.swap(true, Relaxed)
    {
        wake();
        let _ = done.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(Duration::from_millis(300));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guide {
    Elite,
    Mono,
    Bluetooth,
}

fn guide(vendor: u16, product: u16) -> Option<Guide> {
    if vendor != 0x045E {
        return None;
    }
    match product {
        0x0B00 => Some(Guide::Elite),
        0x0B05 | 0x0B22 => Some(Guide::Bluetooth),
        0x02D1 | 0x02DD | 0x02E3 | 0x02EA | 0x0B12 => Some(Guide::Mono),
        _ => None,
    }
}

struct Packet {
    bytes: [u8; 25],
    len: usize,
}

impl std::ops::Deref for Packet {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

fn packet(id: [u8; 8], kind: Guide, [r, g, b]: Rgb) -> Option<Packet> {
    let mut bytes = [0u8; 25];
    bytes[..8].copy_from_slice(&id);
    match kind {
        Guide::Elite => {
            bytes[8] = 0x0E;
            bytes[12] = 5;
            bytes[22..].copy_from_slice(&[r, g, b]);
        }
        Guide::Mono => {
            let brightness = (u16::from(r.max(g).max(b)) * 40 / 255) as u8;
            bytes[8] = 0x0A;
            bytes[9] = 0x20;
            bytes[12] = 3;
            bytes[21] = u8::from(brightness != 0);
            bytes[22] = brightness;
        }
        Guide::Bluetooth => return None,
    }
    Some(Packet { len: 20 + usize::from(bytes[12]), bytes })
}

fn announcement(bytes: &[u8]) -> Option<([u8; 8], Guide)> {
    if bytes.len() < 32 || bytes[8] != 2 {
        return None;
    }
    let vendor = u16::from_le_bytes([bytes[28], bytes[29]]);
    let product = u16::from_le_bytes([bytes[30], bytes[31]]);
    let kind = guide(vendor, product)?;
    (kind != Guide::Bluetooth).then(|| (bytes[..8].try_into().unwrap_or_default(), kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_global_mode_wins_and_each_family_keeps_its_own() {
        let xbox = Some("amber");
        let sony = Some("magenta");
        assert_eq!(mode(None, None), AMBIENT);
        assert_eq!(mode(None, xbox), FIXED | 0x944F00);
        assert_eq!(mode(None, sony), FIXED | 0xF330D9);
        for legacy in [xbox, sony] {
            assert_eq!(mode(Some(" dynamic "), legacy), AMBIENT);
            assert_eq!(mode(Some("OFF"), legacy), OFF);
            assert_eq!(mode(Some("#0a10F0"), legacy), FIXED | 0x0A10F0);
            assert_eq!(mode(Some("1\u{e9}234"), legacy), mode(None, legacy));
        }
        assert_eq!(parse_colour("blue"), Some(PAD_BLUE));
        assert_eq!(parse_colour(" White "), Some(BRIGHT));
        assert_eq!(parse_colour(" 0afF01 "), Some([0x0A, 0xFF, 0x01]));
        for text in ["12345", "1234567", "", "#", "##123456", "#+f+f+f", "ff00+1", "#ff00zz", "#ab\u{20ac}d", "\u{e9}\u{e9}\u{e9}"] {
            assert_eq!(parse_colour(text), None, "{text:?}");
        }
        assert_eq!(described(FIXED | 0x0A10F0), "#0a10f0");
        assert!(switched_on(None) && switched_on(Some("1")) && !switched_on(Some(" Off ")) && !switched_on(Some("0")));
    }

    #[test]
    fn the_title_beats_the_accent_even_when_its_next_frame_is_ready() {
        let base = AMBIENT | pack(PAD_BLUE);
        let bus = AtomicU32::new(base);
        let mut accent = Accent { peak: 111, ..Default::default() };
        let first = accent.step();
        let second = accent.step();
        assert!(rgb(first)[0] > 0 && rgb(first)[0] < rgb(second)[0]);
        assert!(publish(&bus, first, true));
        let strength = accent_shown(bus.load(Relaxed)).unwrap();
        assert_eq!(glow(PAD_BLUE, strength), rgb(first));
        let red = TITLE | pack([255, 0, 0]);
        assert!(publish(&bus, red, false));
        assert!(!publish(&bus, red, false));
        assert!(!publish(&bus, second, true));
        let frame = bus.load(Relaxed);
        assert_eq!(frame & GENERATION, 2 << 24);
        assert_eq!(frame & SOURCE, TITLE);
        assert_eq!(rgb(frame), [255, 0, 0]);
        assert_eq!(accent_shown(frame), None);
        assert!(publish(&bus, base, false));
        assert_eq!(accent_shown(bus.load(Relaxed)), None);
        assert!(publish(&bus, second, true));
        for _ in 0..24 {
            accent.step();
        }
        assert_eq!(accent.step(), base);
    }

    #[test]
    fn a_strong_vibration_brightens_whatever_colour_the_pad_rests_in() {
        assert_eq!(glow(PAD_BLUE, 0), PAD_BLUE);
        assert_eq!(glow(PAD_BLUE, 111), [111, 22, 0x40 + 37]);
        assert_eq!(at_rest(RestLight::Blue), None, "the pad's own");
        assert_eq!(at_rest(RestLight::Off), Some([0; 3]));
        let mut colours: Vec<Rgb> = RestLight::ALL.into_iter().filter_map(at_rest).collect();
        for &colour in &colours {
            let bright = glow(colour, 111);
            assert!((0..3).all(|side| bright[side] > colour[side]), "{colour:?} -> {bright:?}");
        }
        assert_eq!(glow([0xFF, 0xF0, 0xFE], 111), [0xFF; 3]);
        colours.sort_unstable();
        colours.dedup();
        assert_eq!(colours.len(), RestLight::ALL.len() - 1, "each its own colour");
    }

    #[test]
    fn the_elite_takes_a_colour_and_the_others_a_brightness() {
        let id = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut announce = [0u8; 32];
        announce[..8].copy_from_slice(&id);
        announce[8] = 2;
        announce[28..].copy_from_slice(&[0x5E, 4, 0, 11]);
        assert_eq!(announcement(&announce), Some((id, Guide::Elite)));
        assert!(announcement(&announce[..31]).is_none());
        let bytes = packet(id, Guide::Elite, [255, 1, 2]).unwrap();
        assert_eq!(&bytes[..8], &id);
        assert_eq!(&bytes[8..], &[0x0E, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 1, 2]);
        assert_eq!(&packet(id, Guide::Mono, [128; 3]).unwrap()[20..], &[0, 1, 20]);
        assert_eq!(guide(0x045E, 0x0B12), Some(Guide::Mono));
        assert_eq!(guide(0x054C, 0x0B00), None);
        for product in [0x0B05, 0x0B22] {
            assert_eq!(guide(0x045E, product), Some(Guide::Bluetooth));
            assert!(packet(id, Guide::Bluetooth, [1; 3]).is_none());
        }
    }
}
