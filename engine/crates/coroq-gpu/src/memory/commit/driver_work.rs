// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BACKGROUND_PROCESSING_MODE, D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED,
    D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK, D3D12_MEASUREMENTS_ACTION,
    D3D12_MEASUREMENTS_ACTION_KEEP_ALL, ID3D12Device6,
};
use windows::core::{BOOL, Interface};

use coroq_base::binds::telling_the_driver;

use super::driver_training::{self, Training};
use super::room::{self, Room};

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        super::margin_caps_on() && hold_asked(std::env::var("COROQ_DRIVER_BACKGROUND_HOLD").ok().as_deref())
    })
}

fn in_world() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        driver_training::training() != Training::Kept
            && hold_asked(std::env::var("COROQ_DRIVER_BACKGROUND_IN_WORLD").ok().as_deref())
    })
}

fn hold_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"))
}

fn always() -> bool {
    use crate::host::vendor_profile::{self, Lever};
    static ALWAYS: OnceLock<bool> = OnceLock::new();
    *ALWAYS.get_or_init(|| {
        let value = std::env::var(Lever::DriverBackgroundAlways.switch()).ok();
        vendor_profile::state(Lever::DriverBackgroundAlways, value.as_deref(), vendor_profile::vendor()) == Some(true)
    })
}

pub(super) fn held(r: &Room, was: bool) -> bool {
    room::margin_pressed(r.margin_mb, r.limit_mb, was)
}

pub(super) const PERIOD: Duration = Duration::from_millis(250);

static HELD: AtomicBool = AtomicBool::new(false);
static MARGIN: AtomicBool = AtomicBool::new(false);
static REFUSED: AtomicBool = AtomicBool::new(false);
static CHANGES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static AVAILABLE: AtomicU8 = AtomicU8::new(NOT_ASKED);
static ANSWER: AtomicI32 = AtomicI32::new(0);
const NOT_ASKED: u8 = 0;
const TAKEN: u8 = 1;
const NO_DEVICE6: u8 = 2;
const REFUSED_BY: u8 = 3;

pub(crate) fn state() -> (bool, u64) {
    (HELD.load(Relaxed), CHANGES[0].load(Relaxed))
}

pub(crate) fn availability() -> String {
    if !on() && !always() && !in_world() {
        return "never asked for (COROQ_DRIVER_BACKGROUND_IN_WORLD, COROQ_DRIVER_BACKGROUND_HOLD: off unless 1)".to_owned();
    }
    match AVAILABLE.load(Relaxed) {
        TAKEN => "the device takes it".to_owned(),
        NO_DEVICE6 => "unavailable: the device has no ID3D12Device6".to_owned(),
        REFUSED_BY => format!("unavailable: the device refuses it, {}", answer_name(ANSWER.load(Relaxed))),
        _ => "not asked yet".to_owned(),
    }
}

pub fn report_line() -> String {
    let (held, holds) = state();
    let said = report_words(held, holds, &availability());
    match driver_training::report_words() {
        Some(tuning) => format!("{said}; {tuning}"),
        None => said,
    }
}

fn report_words(held: bool, holds: u64, availability: &str) -> String {
    let now = if held { "held" } else { "allowed" };
    format!("{now} at the stop, held {holds} times since the start; {availability}")
}

const ONLY_IN_DEVELOPER_MODE: u32 = 0x887A_002D;

pub(super) fn answer_name(code: i32) -> String {
    let name = match code as u32 {
        ONLY_IN_DEVELOPER_MODE => "DXGI_ERROR_SDK_COMPONENT_MISSING: Windows takes the hold only in developer mode",
        0x887A_0004 => "DXGI_ERROR_UNSUPPORTED",
        0x8000_4001 => "E_NOTIMPL",
        0x8007_0057 => "E_INVALIDARG",
        0x887A_0005 => "DXGI_ERROR_DEVICE_REMOVED",
        _ => "",
    };
    if name.is_empty() { format!("{:#010x}", code as u32) } else { format!("{:#010x} {name}", code as u32) }
}

pub(super) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if !on() && !always() && !in_world() && !super::reserve::on() && driver_training::training() == Training::Driver {
        return;
    }
    STARTED.call_once(|| {
        let made = std::thread::Builder::new().name("coroq-commit-watch".to_owned()).spawn(|| {
            let mut probed = !on() && !always() && !in_world();
            if probed {
                tracing::info!(
                    "driver background work: left to the driver (COROQ_DRIVER_BACKGROUND_IN_WORLD=1 holds it while the \
                     world is drawn, COROQ_DRIVER_BACKGROUND_HOLD=1 under the commit margin's threshold)"
                );
            }
            let mut tuning = driver_training::Watch::default();
            loop {
                if !probed {
                    probed = probe();
                }
                std::thread::sleep(PERIOD);
                let mut r = super::caps::room_now();
                if super::reserve::look(&r) {
                    r = super::caps::room_now();
                }
                if probed && (on() || in_world()) && !always() && !REFUSED.load(Relaxed) {
                    evaluate(&r);
                }
                if probed {
                    tuning.look(&r);
                }
            }
        });
        if let Err(e) = made {
            tracing::warn!(
                error = %e,
                "commit margin: no thread for the commit reserve and the driver's background work \
                 (COROQ_COMMIT_RESERVE_MB, COROQ_DRIVER_BACKGROUND_HOLD)"
            );
        }
    });
}

pub(super) fn device6() -> Result<ID3D12Device6, bool> {
    let host = crate::host::host().ok_or(false)?;
    host.device.cast::<ID3D12Device6>().map_err(|_| true)
}

pub(super) fn tell(
    device: &ID3D12Device6,
    mode: D3D12_BACKGROUND_PROCESSING_MODE,
    action: D3D12_MEASUREMENTS_ACTION,
    more: Option<*mut BOOL>,
) -> windows::core::Result<()> {
    telling_the_driver(|| unsafe { device.SetBackgroundProcessingMode(mode, action, None, more) })
}

fn probe() -> bool {
    let device = match device6() {
        Ok(d) => d,
        Err(false) => return false,
        Err(true) => {
            AVAILABLE.store(NO_DEVICE6, Relaxed);
            REFUSED.store(true, Relaxed);
            tracing::warn!(
                "driver background work: it cannot be held: the device has no ID3D12Device6 \
                 (COROQ_DRIVER_BACKGROUND_HOLD, COROQ_DRIVER_BACKGROUND_IN_WORLD)"
            );
            return true;
        }
    };
    let set = |mode| tell(&device, mode, D3D12_MEASUREMENTS_ACTION_KEEP_ALL, None);
    if always() {
        match set(D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK) {
            Ok(()) => {
                AVAILABLE.store(TAKEN, Relaxed);
                HELD.store(true, Relaxed);
                CHANGES[0].fetch_add(1, Relaxed);
                tracing::info!(
                    "driver background work: held for the whole run (COROQ_DRIVER_BACKGROUND_ALWAYS: on Intel cards, \
                     0 off, 1 on)"
                );
            }
            Err(e) => refused_at_probe(e.code().0),
        }
        return true;
    }
    match set(D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK)
        .and_then(|()| set(D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED))
    {
        Ok(()) => {
            AVAILABLE.store(TAKEN, Relaxed);
            tracing::info!(
                margin = on(),
                in_world = in_world(),
                "driver background work: the device takes its hold: held {}, allowed elsewhere (menus, loading, the \
                 preparation), looked at every {} ms (COROQ_DRIVER_BACKGROUND_IN_WORLD, COROQ_DRIVER_BACKGROUND_HOLD)",
                hold_words(on(), in_world()),
                PERIOD.as_millis()
            );
        }
        Err(e) => refused_at_probe(e.code().0),
    }
    true
}

fn hold_words(margin: bool, world: bool) -> &'static str {
    match (margin, world) {
        (true, true) => "while the world is drawn and under the commit margin's threshold",
        (false, true) => "while the world is drawn",
        (true, false) => "under the commit margin's threshold",
        (false, false) => "never",
    }
}

fn refused_at_probe(code: i32) {
    ANSWER.store(code, Relaxed);
    AVAILABLE.store(REFUSED_BY, Relaxed);
    REFUSED.store(true, Relaxed);
    let text = format!(
        "driver background work: the device refuses its hold ({}): the runtime's background threads keep compiling \
         for the driver during play; the driver work line measures them (COROQ_DRIVER_BACKGROUND_IN_WORLD, \
         COROQ_DRIVER_BACKGROUND_HOLD, COROQ_DRIVER_WORK_LOG)",
        answer_name(code)
    );
    if code as u32 == ONLY_IN_DEVELOPER_MODE {
        tracing::info!("{text}");
    } else {
        tracing::warn!("{text}");
    }
}

const SETTLE: Duration = Duration::from_secs(5);

pub(super) fn world_now() -> bool {
    static SEEN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let drawn_for = crate::diag::capture::world_drawn_for();
    if drawn_for.is_some_and(|d| d >= SETTLE) {
        *seen = Some(std::time::Instant::now());
    }
    world_held(drawn_for, seen.map(|at| at.elapsed()))
}

fn world_held(drawn_for: Option<Duration>, since_seen: Option<Duration>) -> bool {
    drawn_for.is_some_and(|d| d >= SETTLE) || since_seen.is_some_and(|s| s < SETTLE)
}

fn wanted(margin: bool, world_on: bool, world_drawn: bool) -> bool {
    margin || (world_on && world_drawn)
}

fn evaluate(r: &Room) {
    let margin = on() && held(r, MARGIN.load(Relaxed));
    MARGIN.store(margin, Relaxed);
    let drawn = world_now();
    let now = wanted(margin, in_world(), drawn);
    if now == HELD.load(Relaxed) {
        return;
    }
    let Ok(device) = device6() else {
        return;
    };
    let mode = if now {
        D3D12_BACKGROUND_PROCESSING_MODE_DISABLE_BACKGROUND_WORK
    } else {
        D3D12_BACKGROUND_PROCESSING_MODE_ALLOWED
    };
    match tell(&device, mode, D3D12_MEASUREMENTS_ACTION_KEEP_ALL, None) {
        Ok(()) => {
            HELD.store(now, Relaxed);
            CHANGES[usize::from(!now)].fetch_add(1, Relaxed);
            tracing::info!(
                margin,
                world = drawn,
                "driver background work (the driver's later compiles of the live pipelines on the runtime's \
                 threads) {}: margin {} MB, its threshold {} MB, {} of {} MB committed \
                 (COROQ_DRIVER_BACKGROUND_IN_WORLD, COROQ_DRIVER_BACKGROUND_HOLD)",
                if now { "held" } else { "allowed again" },
                r.margin_mb,
                room::threshold_mb(r.limit_mb),
                r.committed_mb,
                r.limit_mb,
            );
        }
        Err(e) => {
            ANSWER.store(e.code().0, Relaxed);
            AVAILABLE.store(REFUSED_BY, Relaxed);
            REFUSED.store(true, Relaxed);
            tracing::warn!(
                "driver background work: the device refused its hold ({}); it stays the driver's \
                 (COROQ_DRIVER_BACKGROUND_IN_WORLD, COROQ_DRIVER_BACKGROUND_HOLD)",
                answer_name(e.code().0)
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{answer_name, hold_asked, report_words, wanted, world_held};
    use std::time::Duration;

    #[test]
    fn the_hold_follows_the_world_or_the_margin() {
        assert!(!wanted(false, true, false));
        assert!(wanted(false, true, true));
        assert!(!wanted(false, false, true));
        assert!(wanted(true, false, false));
        assert!(wanted(true, true, false));
    }

    #[test]
    fn the_world_counts_after_five_seconds_drawn_and_until_five_seconds_gone() {
        let s = Duration::from_secs;
        assert!(!world_held(None, None));
        assert!(!world_held(Some(s(4)), None));
        assert!(world_held(Some(s(5)), Some(s(0))));
        assert!(world_held(None, Some(s(4))));
        assert!(!world_held(None, Some(s(5))));
        assert!(!world_held(Some(s(1)), Some(s(9))));
    }

    #[test]
    fn a_report_says_when_windows_wants_developer_mode() {
        let missing = answer_name(0x887A_002D_u32 as i32);
        assert!(missing.starts_with("0x887a002d ") && missing.ends_with("only in developer mode"));
        let refused = report_words(false, 0, &format!("unavailable: the device refuses it, {missing}"));
        assert!(refused.starts_with("allowed at the stop, held 0 times since the start; ") && refused.contains(&missing));
        assert_eq!(
            report_words(true, 2, "the device takes it"),
            "held at the stop, held 2 times since the start; the device takes it"
        );
        assert!(!answer_name(0x8000_4001_u32 as i32).contains("developer mode"));
    }

    #[test]
    fn the_driver_is_left_to_itself_unless_asked() {
        for left in [None, Some(""), Some(" "), Some(" 0 "), Some("Off"), Some("false"), Some("no")] {
            assert!(!hold_asked(left), "{left:?}");
        }
        for asked in ["1", " on ", "true"] {
            assert!(hold_asked(Some(asked)), "{asked}");
        }
    }
}
