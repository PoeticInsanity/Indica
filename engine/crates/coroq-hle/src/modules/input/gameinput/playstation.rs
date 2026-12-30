// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER,
    RIGHT_STICK, UP, VIEW, X, Y,
};

use super::route::{DUALSENSE, DUALSHOCK4, SONY};

pub(super) use super::dualsense::Sony;

const DONGLE: u16 = 0x0BA0;

impl Sony {
    pub(super) fn of(vendor: u16, product: u16) -> Option<Sony> {
        if vendor != SONY {
            None
        } else if DUALSHOCK4.contains(&product) {
            Some(Sony::DualShock4)
        } else if DUALSENSE.contains(&product) {
            Some(Sony::DualSense)
        } else {
            None
        }
    }

    #[cfg(windows)]
    pub(super) fn name(self) -> &'static str {
        match self {
            Sony::DualShock4 => "DualShock 4",
            Sony::DualSense => "DualSense",
        }
    }
}

const QUIET_MS: u32 = 500;
const STALL_MS: u32 = 150;

fn patience(samples: bool, silent: u32) -> u32 {
    let left = QUIET_MS.saturating_sub(silent);
    if samples { left.min(STALL_MS) } else { left }
}

const RESEND_FIRST: Duration = Duration::from_millis(250);
const RESEND_MOST: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Retry {
    at: Option<(Instant, Duration)>,
}

impl Retry {
    fn waits(&self, now: Instant) -> bool {
        self.at.is_some_and(|(at, _)| now < at)
    }

    fn failed(&mut self, now: Instant) {
        let pause = self
            .at
            .map_or(RESEND_FIRST, |(_, last)| (last * 2).min(RESEND_MOST));
        self.at = Some((now + pause, pause));
    }

    fn went(&mut self) {
        self.at = None;
    }
}

fn hat(value: u8) -> u32 {
    match value & 0xF {
        0 => UP,
        1 => UP | RIGHT,
        2 => RIGHT,
        3 => RIGHT | DOWN,
        4 => DOWN,
        5 => DOWN | LEFT,
        6 => LEFT,
        7 => LEFT | UP,
        _ => 0,
    }
}

const BUTTONS: [(usize, u8, u32); 11] = [
    (0, 0x10, X),
    (0, 0x20, A),
    (0, 0x40, B),
    (0, 0x80, Y),
    (1, 0x01, LEFT_SHOULDER),
    (1, 0x02, RIGHT_SHOULDER),
    (1, 0x10, VIEW),
    (1, 0x20, MENU),
    (1, 0x40, LEFT_STICK),
    (1, 0x80, RIGHT_STICK),
    (2, 0x02, VIEW),
];

const HOME: (usize, u8) = (2, 0x01);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Report {
    pub pad: PadState,
    pub home: bool,
    pub battery: Option<(u8, bool)>,
    pub headset: Option<bool>,
}

fn headset_of(pad: Sony, report: &[u8], bluetooth: bool) -> Option<bool> {
    let at = match (pad, *report.first()?, bluetooth) {
        (Sony::DualSense, 0x01, false) => 54,
        (Sony::DualSense, 0x31, true) => 55,
        _ => return None,
    };
    Some(report.get(at)? & 0x01 != 0)
}

fn battery_of(pad: Sony, report: &[u8], bluetooth: bool) -> Option<(u8, bool)> {
    match (pad, *report.first()?, bluetooth) {
        (Sony::DualSense, 0x01, false) | (Sony::DualSense, 0x31, true) => {
            let status = *report.get(if bluetooth { 54 } else { 53 })?;
            let level = ((status & 0x0F) * 10 + 5).min(100);
            match status >> 4 {
                0x0 => Some((level, false)),
                0x1 => Some((level, true)),
                0x2 => Some((100, false)),
                _ => None,
            }
        }
        (Sony::DualShock4, id @ (0x01 | 0x11), _) => {
            let status = *report.get(if id == 0x11 { 32 } else { 30 })?;
            let capacity = status & 0x0F;
            if status & 0x10 != 0 {
                match capacity {
                    0..=9 => Some((capacity * 10 + 5, true)),
                    10 => Some((100, true)),
                    11 => Some((100, false)),
                    _ => None,
                }
            } else {
                Some((if capacity < 10 { capacity * 10 + 5 } else { 100 }, false))
            }
        }
        _ => None,
    }
}

fn axis(v: u8) -> f32 {
    let d = f32::from(v) - 128.0;
    if d >= 0.0 { d / 127.0 } else { d / 128.0 }
}

const TRIGGER_END: f32 = 245.0;

fn trigger(v: u8) -> f32 {
    (f32::from(v) / TRIGGER_END).min(1.0)
}

fn offsets(pad: Sony, report_id: u8, bluetooth: bool) -> Option<(usize, usize, usize)> {
    Some(match (pad, report_id, bluetooth) {
        (Sony::DualSense, 0x01, false) => (1, 5, 8),
        (Sony::DualSense, 0x31, true) => (2, 6, 9),
        (Sony::DualSense, 0x01, true) => (1, 8, 5),
        (Sony::DualShock4, 0x01, _) => (1, 8, 5),
        (Sony::DualShock4, 0x11, _) => (3, 10, 7),
        _ => return None,
    })
}

fn raw_clicks(pad: Sony, report: &[u8], bluetooth: bool) -> (bool, bool) {
    let Some((_, _, buttons)) = report.first().and_then(|&id| offsets(pad, id, bluetooth)) else {
        return (false, false);
    };
    if report.len() < buttons + 3 {
        return (false, false);
    }
    let bytes = &report[buttons..buttons + 3];
    (bytes[1] & 0x10 != 0, bytes[2] & 0x02 != 0)
}

fn apply_split_click(state: &mut PadState, create_held: bool) {
    if !create_held {
        state.buttons &= !VIEW;
    }
    state.buttons |= MENU;
}

pub(super) fn read(pad: Sony, report: &[u8], bluetooth: bool) -> Option<Report> {
    let (sticks, triggers, buttons) = offsets(pad, *report.first()?, bluetooth)?;
    let battery = battery_of(pad, report, bluetooth);
    let headset = headset_of(pad, report, bluetooth);
    if report.len() < sticks + 4 || report.len() < triggers + 2 || report.len() < buttons + 3 {
        return None;
    }
    let bytes = &report[buttons..buttons + 3];
    let pad = PadState {
        buttons: BUTTONS
            .iter()
            .filter(|&&(byte, mask, _)| bytes[byte] & mask != 0)
            .fold(hat(bytes[0]), |all, &(_, _, bit)| all | bit),
        left_trigger: trigger(report[triggers]),
        right_trigger: trigger(report[triggers + 1]),
        left_x: axis(report[sticks]),
        left_y: -axis(report[sticks + 1]),
        right_x: axis(report[sticks + 2]),
        right_y: -axis(report[sticks + 3]),
    };
    Some(Report {
        pad,
        home: bytes[HOME.0] & HOME.1 != 0,
        battery,
        headset,
    })
}

fn dongle_empty(report: &[u8]) -> bool {
    report.len() >= 64 && report[0] == 0x01 && report[31] & 0x04 != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Off,
    Auto,
    Alone,
    Both,
}

pub(super) fn mode() -> Mode {
    static MODE: std::sync::LazyLock<Mode> = std::sync::LazyLock::new(|| {
        let value = std::env::var("COROQ_PS_PADS").unwrap_or_default();
        let mode = match value.trim() {
            "0" => Mode::Off,
            v if v.eq_ignore_ascii_case("off") => Mode::Off,
            v if v.eq_ignore_ascii_case("alone") => Mode::Alone,
            v if v.eq_ignore_ascii_case("both") => Mode::Both,
            _ => Mode::Auto,
        };
        tracing::info!(?mode, "PlayStation pads (COROQ_PS_PADS)");
        mode
    });
    *MODE
}

#[cfg(windows)]
mod discovery;

#[cfg(windows)]
pub(super) use discovery::{dualsense_there, hid_paths};

#[cfg(not(windows))]
pub(super) fn dualsense_there() -> bool {
    false
}

#[cfg(windows)]
pub(super) use host::{info, pads, release_all, rumble, seat, status, usb_dualsenses};

#[cfg(windows)]
mod host {
    use std::os::windows::io::{AsRawHandle, OwnedHandle};
    use std::sync::atomic::Ordering;
    use std::sync::{LazyLock, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, GetLastError, HANDLE, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows_sys::Win32::System::IO::{
        CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
    };
    use windows_sys::Win32::System::Threading::CreateEventW;

    use super::super::dualsense::{FREE, Haptics, Hold, Out, Sent, report as out_report};
    use super::super::haptics::in_use::PAD_IN_USE;
    use super::super::haptics::radio::{self, Radio};
    use super::super::haptics::{self, Carrier};
    use super::super::stars::Stars;
    use super::super::{pad_effects, speaker};
    use super::discovery::Reports;
    use super::super::touchpad::{self, TouchpadMode, TouchpadTracker};
    use super::{QUIET_MS, Report, Retry, Sony, apply_split_click, dongle_empty, patience, raw_clicks, read as parse};
    use stream::Stream;

    mod scan;
    mod stream;

    pub(super) const SCAN: Duration = Duration::from_secs(2);

    const WRITE_MS: u32 = 100;

    pub(super) const LIGHT_SETTLE: Duration = Duration::from_millis(3500);

    pub(super) const LIGHT_REFRESH: Duration = Duration::from_secs(1);

    const SPEAKER_REFRESH: Duration = Duration::from_secs(2);

    struct Pad {
        id: u64,
        key: u64,
        kind: Sony,
        product: u16,
        bluetooth: bool,
        path: Vec<u16>,
        input_only: bool,
        mac: Option<[u8; 6]>,
        state: Option<Report>,
        rumble: (u16, u16),
        levels: (f32, f32),
        seated: bool,
        released: bool,
    }

    static RELEASING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub(in super::super) fn release_all(most: std::time::Duration) -> bool {
        RELEASING.store(true, Ordering::SeqCst);
        haptics::silence();
        let until = Instant::now() + most;
        loop {
            if lock().iter().all(|pad| pad.released) {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    static PADS: Mutex<Vec<Pad>> = Mutex::new(Vec::new());

    fn lock() -> std::sync::MutexGuard<'static, Vec<Pad>> {
        PADS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(in super::super) fn pads() -> Vec<(u64, u64, (Sony, Report))> {
        static STARTED: LazyLock<()> = LazyLock::new(|| {
            let spawned = std::thread::Builder::new()
                .name("coroq-ps-pads".into())
                .spawn(|| {
                    loop {
                        scan::refresh();
                        std::thread::sleep(SCAN);
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!(%e, "PlayStation pads: no scan thread, none is read");
            }
        });
        LazyLock::force(&STARTED);
        scan::readings(&lock())
    }

    pub(in super::super) fn info(id: u64) -> Option<(Sony, u16, bool)> {
        lock()
            .iter()
            .find(|pad| pad.id == id)
            .map(|pad| (pad.kind, pad.product, pad.bluetooth))
    }

    pub(in super::super) fn status(id: u64) -> Option<(Sony, bool, Option<(u8, bool)>)> {
        lock()
            .iter()
            .find(|pad| pad.id == id)
            .map(|pad| (pad.kind, pad.bluetooth, pad.state.and_then(|s| s.battery)))
    }

    pub(in super::super) fn rumble(id: u64, low: u16, high: u16, left: f32, right: f32) {
        if let Some(pad) = lock().iter_mut().find(|pad| pad.id == id) {
            pad.rumble = (low, high);
            pad.levels = (left, right);
        }
    }

    pub(in super::super) fn seat(ids: &[u64]) {
        for pad in lock().iter_mut() {
            pad.seated = ids.contains(&pad.id);
        }
    }

    pub(in super::super) fn usb_dualsenses() -> Vec<(u64, bool)> {
        lock()
            .iter()
            .filter(|pad| pad.kind == Sony::DualSense && !pad.bluetooth)
            .map(|pad| (pad.id, pad.seated && !pad.input_only))
            .collect()
    }

    fn write(handle: HANDLE, event: HANDLE, report: &[u8]) -> bool {
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event;
        let mut put = 0;
        let started = unsafe {
            WriteFile(
                handle,
                report.as_ptr(),
                report.len() as u32,
                std::ptr::null_mut(),
                &mut overlapped,
            )
        };
        if started == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
            return false;
        }
        if unsafe { GetOverlappedResultEx(handle, &overlapped, &mut put, WRITE_MS, 0) } != 0 {
            return true;
        }
        unsafe {
            CancelIoEx(handle, &overlapped);
            GetOverlappedResult(handle, &overlapped, &mut put, 1);
        }
        false
    }

    #[derive(Clone, Copy)]
    struct Link {
        pad: Sony,
        dongle: bool,
        bluetooth: bool,
        emulation: Haptics,
    }

    fn reader(device: OwnedHandle, id: u64, link: Link, mut reports: Reports) {
        let handle = device.as_raw_handle();
        let Link {
            pad: kind,
            dongle,
            bluetooth,
            emulation,
        } = link;
        let connected = Instant::now();
        let mut light_at: Option<Instant> = None;
        let (mut speaker_at, mut headset) = (None::<Instant>, None);
        let set = |state: Option<Report>| {
            lock().iter_mut().find(|pad| pad.id == id).map(|pad| {
                pad.state = state;
                (pad.rumble, pad.levels, pad.seated)
            })
        };
        let (event, wrote) = unsafe {
            (
                CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()),
                CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()),
            )
        };
        let mut stream = radio::carries(kind, bluetooth, reports.output, haptics::switch(), haptics::feel())
            .then(|| Stream::start(&device, reports.output, Radio::default()))
            .flatten();
        let mut speaks_by_radio = radio::can_speak(kind, bluetooth, reports.output) && speaker::over_bluetooth();
        let mut sent = Sent::default();
        let (mut wanted, mut levels, mut seated) = ((0u16, 0u16), (0.0f32, 0.0f32), false);
        let mut retry = Retry::default();
        let (mut failures, mut failed_said, mut back_said) = (0u32, false, false);
        let mut reports_sent = 0u64;
        let mut seen: Vec<u8> = Vec::new();
        let mut touch = TouchpadTracker::new();
        let mut pulse: Option<(u32, Instant)> = None;
        let mut stars = Stars::default();
        let why = 'pad: loop {
            if event.is_null() {
                break 'pad "no event";
            }
            let releasing = RELEASING.load(Ordering::SeqCst);
            let (left, right, light) = if releasing {
                (FREE, FREE, None)
            } else {
                pad_effects::for_pad(kind, seated, levels)
            };
            let asked = haptics::Asked {
                kind,
                emulation,
                motors: wanted,
                title: PAD_IN_USE.plays_title(id, super::super::prompts::hands()),
                releasing,
            };
            if speaks_by_radio && stream.is_none() && speaker::wanted() {
                stream = Stream::start(&device, reports.output, Radio::for_speaker_only());
                speaks_by_radio = stream.is_some();
            }
            let carrier = match &stream {
                Some(stream) => Carrier::Radio { radio: &stream.radio, seated },
                None => Carrier::Endpoint { pad: id },
            };
            let plan = haptics::plan_for(carrier, asked, pad_effects::vibration());
            PAD_IN_USE.feels(id, plan.plays_title());
            let plays = match &stream {
                Some(stream) => speaks_by_radio && stream.radio.carries_speaker(),
                None => haptics::audio_for(id),
            };
            let held = kind == Sony::DualSense && seated && !releasing;
            let speaker_volume = (plays && held).then(|| speaker::volume(id, headset)).flatten();
            if speaker_volume.is_none() {
                speaker::leave(id);
            }
            let hold = Hold {
                motors: plan.motors,
                left,
                right,
                light,
                haptics: plan.haptics,
                light_ready: connected.elapsed() >= LIGHT_SETTLE,
                light_stale: light_at.is_some_and(|at| at.elapsed() >= LIGHT_REFRESH),
                player: super::super::lighting::player_led(),
                stars: stars.lamps(held, Instant::now()),
                dim: if held { pad_effects::dim() } else { 0 },
                speaker: speaker_volume,
                speaker_stale: speaker_at.is_some_and(|at| at.elapsed() >= SPEAKER_REFRESH),
            };
            if releasing
                && (reports.output == 0 || sent.next(&hold).is_none())
                && let Some(pad) = lock().iter_mut().find(|pad| pad.id == id)
            {
                pad.released = true;
            }
            let put = |out: &Out, sequence: u8| {
                let send = |sequence| {
                    let report = out_report(kind, bluetooth, sequence, reports.output, out);
                    pad_effects::said_sent(kind, bluetooth, out, &report);
                    write(handle, wrote, &report)
                };
                match &stream {
                    Some(stream) => stream.radio.state(out, send),
                    None => Some(send(sequence)),
                }
            };
            if reports.output > 0
                && !wrote.is_null()
                && !retry.waits(Instant::now())
                && let Some((out, after)) = sent.next(&hold)
                && let Some(went) = put(&out, sent.sequence)
            {
                reports_sent += 1;
                if went {
                    if out.light.is_some() || out.player.is_some() {
                        light_at = Some(Instant::now());
                    }
                    if out.speaker.is_some() {
                        speaker_at = Some(Instant::now());
                    }
                    if out.light_setup {
                        tracing::info!(
                            pad = kind.name(),
                            bluetooth,
                            "a PlayStation pad's light bar follows the title's colours"
                        );
                    }
                    sent = after;
                    retry.went();
                } else {
                    retry.failed(Instant::now());
                }
                if went {
                    if failures > 0 && !back_said {
                        back_said = true;
                        tracing::info!(
                            pad = kind.name(),
                            bluetooth,
                            failures,
                            "a PlayStation pad's output report went out after failing"
                        );
                    }
                    failures = 0;
                } else {
                    failures = failures.saturating_add(1);
                    if !failed_said {
                        failed_said = true;
                        tracing::info!(
                            pad = kind.name(),
                            bluetooth,
                            "a PlayStation pad's output report did not go out"
                        );
                    }
                }
            }
            if speaker_volume.is_some() && sent.speaker == speaker_volume {
                speaker::take(id, bluetooth);
            }
            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            overlapped.hEvent = event;
            let mut got = 0;
            let started = unsafe {
                ReadFile(
                    handle,
                    reports.input.as_mut_ptr(),
                    reports.input.len() as u32,
                    std::ptr::null_mut(),
                    &mut overlapped,
                )
            };
            if started == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
                break 'pad "read failed";
            }
            let mut silent = 0;
            loop {
                let wait = patience(stream.as_ref().is_some_and(|stream| stream.radio.open()), silent);
                let done = unsafe { GetOverlappedResultEx(handle, &overlapped, &mut got, wait, 0) };
                if done != 0 {
                    if got == 0 {
                        break 'pad "read nothing";
                    }
                    break;
                }
                if unsafe { GetLastError() } != WAIT_TIMEOUT {
                    break 'pad "read failed";
                }
                if let Some(stream) = &stream {
                    stream.stalled();
                    if !stream.radio.carries_speaker() {
                        speaker::leave(id);
                    }
                }
                silent += wait;
                if silent < QUIET_MS {
                    continue;
                }
                silent = 0;
                set(None);
                if !reports.keep_reading(&device, kind) {
                    unsafe {
                        CancelIoEx(handle, &overlapped);
                        GetOverlappedResult(handle, &overlapped, &mut got, 1);
                    }
                    break 'pad "not answering";
                }
            }
            if let Some(stream) = &mut stream {
                stream.received(Instant::now());
            }
            let report = &reports.input[..got as usize];
            if let Some(&id) = report.first()
                && !seen.contains(&id)
            {
                seen.push(id);
                let bytes: Vec<String> =
                    report.iter().take(80).map(|b| format!("{b:02x}")).collect();
                tracing::info!(
                    pad = kind.name(),
                    bluetooth,
                    len = report.len(),
                    "PlayStation pad: first report {id:#04x}: {}",
                    bytes.join(" ")
                );
            }
            let state = if dongle && dongle_empty(report) {
                touch.reset();
                pulse = None;
                Some(None)
            } else {
                parse(kind, report, bluetooth).map(|mut state| {
                    let mode = touchpad::mode();
                    let now = Instant::now();
                    if mode != TouchpadMode::Off {
                        let packets = touchpad::parse_report(kind, report, bluetooth);
                        let (create_held, click_held) = raw_clicks(kind, report, bluetooth);
                        let out = touch.update(
                            mode,
                            &packets,
                            click_held,
                            super::super::mouse::title::map_active(),
                            coroq_gpu::overlay::menu_visible(),
                            now,
                        );
                        if out.click_as_menu {
                            apply_split_click(&mut state.pad, create_held);
                        }
                        if seated && touchpad::moves_map() {
                            super::super::mouse::menus::touch_map(out.map_pan, out.map_zoom);
                        }
                        if out.clear_pulse {
                            pulse = None;
                        }
                        if out.pulse_buttons != 0 {
                            pulse = Some((out.pulse_buttons, now + touchpad::PULSE_DURATION));
                        }
                    } else {
                        pulse = None;
                    }
                    match pulse {
                        Some((bits, until)) if now < until => state.pad.buttons |= bits,
                        _ => pulse = None,
                    }
                    Some(state)
                })
            };
            if let Some(state) = state {
                headset = state.and_then(|state: Report| state.headset);
            }
            if let Some(state) = state
                && let Some((asked, asked_levels, in_seat)) = set(state)
            {
                wanted = asked;
                levels = asked_levels;
                seated = in_seat;
            }
        };
        tracing::info!(
            why,
            pad = kind.name(),
            bluetooth,
            reports_sent,
            "PlayStation pad disconnected"
        );
        speaker::leave(id);
        PAD_IN_USE.feels(id, false);
        haptics::gone(id);
        lock().retain(|pad| pad.id != id);
        unsafe {
            for event in [event, wrote] {
                if !event.is_null() {
                    CloseHandle(event);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waits(samples: bool) -> Vec<u32> {
        let mut silent = 0;
        let mut waits = Vec::new();
        while silent < QUIET_MS {
            let wait = patience(samples, silent);
            waits.push(wait);
            silent += wait;
        }
        waits
    }

    #[test]
    fn a_silent_pad_is_asked_after_the_same_time_whatever_it_plays() {
        assert_eq!(waits(false), [QUIET_MS]);
        assert_eq!(waits(true), [150, 150, 150, 50]);
        assert_eq!(patience(true, QUIET_MS), 0);
    }

    #[test]
    fn a_trigger_pulled_to_its_end_gives_exactly_one_and_nothing_in_between_is_lost() {
        let links = [
            (Sony::DualSense, 0x01, false),
            (Sony::DualSense, 0x31, true),
            (Sony::DualSense, 0x01, true),
            (Sony::DualShock4, 0x01, false),
            (Sony::DualShock4, 0x11, true),
        ];
        for (pad, id, bluetooth) in links {
            let pulled = |left: u8, right: u8| {
                let mut report = [0; 78];
                report[0] = id;
                let (_, triggers, _) = offsets(pad, id, bluetooth).expect("a known report");
                (report[triggers], report[triggers + 1]) = (left, right);
                let read = read(pad, &report, bluetooth).expect("a whole report").pad;
                (read.left_trigger, read.right_trigger)
            };
            assert_eq!(pulled(0, 0), (0.0, 0.0));
            for end in 245..=255 {
                assert_eq!(pulled(end, 0), (1.0, 0.0));
                assert_eq!(pulled(0, end), (0.0, 1.0));
            }
            let step = pulled(1, 0).0;
            assert!(step > 0.0);
            for along in 0..245 {
                let (here, next) = pulled(along, along + 1);
                assert!((next - here - step).abs() < 1e-6, "{along}");
            }
        }
    }

    #[test]
    fn a_dualsense_says_whether_headphones_are_plugged_into_it() {
        for (id, bluetooth, at) in [(0x01, false, 54), (0x31, true, 55)] {
            let said = |report: &[u8]| read(Sony::DualSense, report, bluetooth).expect("a whole report").headset;
            let mut report = [0; 78];
            report[0] = id;
            assert_eq!(said(&report), Some(false));
            report[at] = 0x06;
            assert_eq!(said(&report), Some(false), "a microphone is not headphones");
            report[at] = 0x01;
            assert_eq!(said(&report), Some(true));
            assert_eq!(said(&report[..at]), None, "cut before it is said");
        }
        let mut short = [0; 78];
        short[0] = 0x01;
        for (pad, bluetooth) in [(Sony::DualSense, true), (Sony::DualShock4, false), (Sony::DualShock4, true)] {
            assert_eq!(read(pad, &short, bluetooth).expect("a whole report").headset, None);
        }
    }

    #[test]
    fn only_sony_pads_come_to_this_reader() {
        assert_eq!(Sony::of(0x054C, 0x0CE6), Some(Sony::DualSense));
        assert_eq!(Sony::of(0x054C, 0x0DF2), Some(Sony::DualSense));
        assert_eq!(Sony::of(0x054C, 0x09CC), Some(Sony::DualShock4));
        for product in [0x02FD, 0x0B05, 0x0B12, 0x0B13, 0x0B20, 0x0CE6] {
            assert_eq!(Sony::of(0x045E, product), None);
        }
    }
}
