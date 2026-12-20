// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use coroq_game::hooks::CameraCenter;
use coroq_loader::callhook::{self, Regs};

use super::driving::{Memory, Seat, Title};
use super::steering::Kind;
use crate::settings::profile_text::{MouseSettings, VehicleCamera, VehicleKind};

const AUTO_HOLD_US: u64 = 3_000_000;
const MODE_READ_US: u64 = 250_000;
const SEAT_READ_US: u64 = 100_000;
const KINDS: usize = VehicleKind::ALL.len();

static PLACED: OnceLock<CameraCenter> = OnceLock::new();
static AFTER: AtomicUsize = AtomicUsize::new(0);
static MODES: AtomicU16 = AtomicU16::new(0);
static MODE_READ_US_AT: AtomicU64 = AtomicU64::new(0);
static SEATED: AtomicU64 = AtomicU64::new(0);
static SEATED_AT: AtomicU64 = AtomicU64::new(0);
static HELD: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CALLS: RefCell<Vec<(u64, Held)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    center: u64,
    heading: f32,
    pitch: f32,
}

fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64 + 1
}

fn holds(mode: VehicleCamera, moved: bool) -> bool {
    match mode {
        VehicleCamera::Free => true,
        VehicleCamera::Auto => moved,
        VehicleCamera::Console => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Modes {
    all: VehicleCamera,
    kinds: [VehicleCamera; KINDS],
}

impl Modes {
    fn of(m: &MouseSettings) -> Modes {
        Modes { all: m.vehicle_camera, kinds: VehicleKind::ALL.map(|k| m.camera_of(k)) }
    }

    fn bits(self) -> u16 {
        let index = |mode: VehicleCamera| VehicleCamera::ALL.iter().position(|&m| m == mode).unwrap_or(0) as u16;
        self.kinds.iter().enumerate().fold(index(self.all), |bits, (i, &mode)| bits | index(mode) << (2 * (i + 1)))
    }

    fn of_bits(bits: u16) -> Modes {
        let mode = |at: usize| VehicleCamera::ALL[usize::from(bits >> (2 * at) & 3).min(VehicleCamera::ALL.len() - 1)];
        Modes { all: mode(0), kinds: std::array::from_fn(|i| mode(i + 1)) }
    }

    fn any(self, mode: VehicleCamera) -> bool {
        self.all == mode || self.kinds.contains(&mode)
    }

    fn of_seat(self, seat: Seat, kind: Option<VehicleKind>) -> VehicleCamera {
        let mode = kind.map_or(self.all, |k| self.kinds[k.index()]);
        match (seat, kind) {
            (Seat::Passenger, Some(_)) if mode != VehicleCamera::Console => VehicleCamera::Free,
            _ => mode,
        }
    }
}

fn kind_of(vehicle_type: u32) -> VehicleKind {
    match Kind::of(vehicle_type) {
        Kind::Car => VehicleKind::Car,
        Kind::Boat => VehicleKind::Boat,
        Kind::Bike => VehicleKind::Bike,
        Kind::Plane => VehicleKind::Plane,
        Kind::Helicopter => VehicleKind::Helicopter,
    }
}

fn seated() -> (Seat, Option<u32>) {
    let now = now_us();
    if now.saturating_sub(SEATED_AT.load(Ordering::Relaxed)) > SEAT_READ_US {
        SEATED_AT.store(now, Ordering::Relaxed);
        let (seat, vehicle_type) = super::driving::seated_now();
        let typed = vehicle_type.map_or(0, |t| 1 << 32 | u64::from(t));
        SEATED.store(u64::from(seat as u8) << 40 | typed, Ordering::Relaxed);
    }
    let packed = SEATED.load(Ordering::Relaxed);
    let seat = match (packed >> 40) as u8 {
        1 => Seat::Driver,
        2 => Seat::Pilot,
        3 => Seat::Passenger,
        _ => Seat::OnFoot,
    };
    (seat, (packed >> 32 & 1 != 0).then_some(packed as u32))
}

fn modes() -> Modes {
    let now = now_us();
    if now.saturating_sub(MODE_READ_US_AT.load(Ordering::Relaxed)) > MODE_READ_US {
        MODE_READ_US_AT.store(now, Ordering::Relaxed);
        MODES.store(Modes::of(&crate::settings::profile::current().mouse).bits(), Ordering::Relaxed);
    }
    Modes::of_bits(MODES.load(Ordering::Relaxed))
}

pub fn install(center: CameraCenter, base: usize) {
    if !super::mouse::enabled() {
        tracing::info!("vehicle camera: the mouse is off: the title brings the camera back behind the vehicle");
        return;
    }
    let stub = match callhook::after_stub(returned) {
        Ok(stub) => stub,
        Err(e) => {
            tracing::warn!(error = %e, "vehicle camera: not placed (no return stub); the title brings the camera back");
            return;
        }
    };
    let mut at = center;
    at.call_site += base;
    at.update += base;
    if PLACED.set(at).is_err() {
        return;
    }
    AFTER.store(stub, Ordering::Release);
    match unsafe { callhook::redirect_call(at.call_site, at.update, entered) } {
        Ok(()) => tracing::info!(
            modes = ?modes(),
            "vehicle camera: placed: with the mouse the camera stays where it was turned ([mouse] vehicle_camera and \
             <kind>_camera: auto until the mouse rests 3 s, free, console); a controller and a passenger's console \
             choice keep the title's return, a passenger's mouse keeps the view"
        ),
        Err(e) => {
            AFTER.store(0, Ordering::Release);
            tracing::warn!(error = %e, "vehicle camera: the title's call is not the one known; the title brings the camera back");
        }
    }
}

unsafe extern "C" fn entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let after = AFTER.load(Ordering::Acquire);
    if after == 0 {
        return;
    }
    let Ok(Some(held)) = std::panic::catch_unwind(|| to_hold(regs.rcx, regs.rdx)) else {
        return;
    };
    CALLS.with(|c| c.borrow_mut().push((regs.ret, held)));
    regs.ret = after as u64;
}

fn to_hold(center: u64, flag: u64) -> Option<Held> {
    let l = PLACED.get()?;
    if super::kbm_ignore::blocked()
        || super::steering::steering()
        || flag & 0xFF != 0
        || super::prompts::hands() == super::prompts::Hands::Pad
    {
        return None;
    }
    let modes = modes();
    if !modes.any(VehicleCamera::Free) && !modes.any(VehicleCamera::Auto) {
        return None;
    }
    let (seat, vehicle_type) = seated();
    if seat == Seat::OnFoot
        || !holds(modes.of_seat(seat, vehicle_type.map(kind_of)), super::mouse::moved_within(AUTO_HOLD_US))
    {
        return None;
    }
    let m = Title;
    let heading = f32::from_le_bytes(m.bytes(m.object(center + l.heading_at)?)?);
    let pitch = f32::from_le_bytes(m.bytes(m.object(center + l.pitch_at)?)?);
    (heading.is_finite() && pitch.is_finite()).then_some(Held { center, heading, pitch })
}

unsafe extern "C" fn returned(_rax: u64, slot: *mut u64) {
    let Some((ret, held)) = CALLS.with(|c| c.borrow_mut().pop()) else {
        super::hook_stop::lost_return("vehicle_camera::returned");
    };
    unsafe { *slot = ret };
    let _ = std::panic::catch_unwind(|| keep(held));
}

fn keep(held: Held) {
    let Some(l) = PLACED.get() else { return };
    let m = Title;
    let view = view_bytes(held.heading, held.pitch);
    if let Some(output) = m.object(held.center + l.output_at) {
        m.write(output, &view);
    }
    m.write(held.center + l.output_copy_at, &view);
    for (&at, value) in l.springs_at.iter().zip([0.0, 0.0, held.heading, held.pitch]) {
        m.write(held.center + at, &spring_at_rest(value));
    }
    m.write(held.center + l.blend_at, &0f32.to_le_bytes());
    if HELD.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!("vehicle camera: kept where the mouse put it (said once)");
    }
}

fn view_bytes(heading: f32, pitch: f32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&heading.to_le_bytes());
    out[4..8].copy_from_slice(&pitch.to_le_bytes());
    out
}

fn spring_at_rest(value: f32) -> [u8; 0x1C] {
    let mut s = [0u8; 0x1C];
    s[..4].copy_from_slice(&value.to_le_bytes());
    s[0x10..0x14].copy_from_slice(&value.to_le_bytes());
    s[0x18..0x1C].copy_from_slice(&1f32.to_le_bytes());
    s
}
