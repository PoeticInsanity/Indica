// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::settings::bindings::Context;
use coroq_game::hooks::SeatLayout;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seat {
    OnFoot = 0,
    Driver = 1,
    Pilot = 2,
    Passenger = 3,
}

pub(crate) trait Memory {
    fn bytes<const N: usize>(&self, at: u64) -> Option<[u8; N]>;

    fn u8(&self, at: u64) -> Option<u8> {
        self.bytes::<1>(at).map(|b| b[0])
    }
    fn u16(&self, at: u64) -> Option<u16> {
        self.bytes(at).map(u16::from_le_bytes)
    }
    fn u32(&self, at: u64) -> Option<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }
    fn u64(&self, at: u64) -> Option<u64> {
        self.bytes(at).map(u64::from_le_bytes)
    }
    fn object(&self, at: u64) -> Option<u64> {
        self.u64(at).filter(|&p| shaped(p))
    }
}

fn shaped(p: u64) -> bool {
    p >= 0x1_0000 && p >> 47 == 0 && p & 3 == 0
}

pub(crate) struct Title;

impl Title {
    pub(crate) fn write(&self, at: u64, bytes: &[u8]) -> bool {
        use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        if at < 0x1_0000 || at >> 47 != 0 {
            return false;
        }
        let mut written = 0usize;
        let ok = unsafe { WriteProcessMemory(GetCurrentProcess(), at as *const _, bytes.as_ptr().cast(), bytes.len(), &mut written) };
        ok != 0 && written == bytes.len()
    }
}

impl Memory for Title {
    fn bytes<const N: usize>(&self, at: u64) -> Option<[u8; N]> {
        use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        if at < 0x1_0000 || at >> 47 != 0 {
            return None;
        }
        let mut out = [0u8; N];
        let mut read = 0usize;
        let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), N, &mut read) };
        (ok != 0 && read == N).then_some(out)
    }
}

fn seated(m: &impl Memory, base: u64, l: &SeatLayout) -> (Seat, Option<u64>) {
    let Some(player) = m.object(base + l.local_player as u64) else { return (Seat::OnFoot, None) };
    if m.u8(player + l.entity_type_at) != Some(l.ped_type) {
        return (Seat::OnFoot, None);
    }
    let Some(handle) = m.u32(player + l.entity_handle_at) else { return (Seat::OnFoot, None) };
    let Some(vehicle) = vehicle_of(m, base, l, handle) else { return (Seat::OnFoot, None) };
    if !drives(m, base, l, vehicle, player) {
        return (Seat::Passenger, Some(vehicle));
    }
    if wheelchair(m, base, l, vehicle) {
        return (Seat::Passenger, None);
    }
    (if aircraft(m, l, vehicle) { Seat::Pilot } else { Seat::Driver }, Some(vehicle))
}

pub(crate) fn context_in(m: &impl Memory, base: u64, l: &SeatLayout) -> Context {
    match seated(m, base, l) {
        (Seat::OnFoot, _) | (Seat::Passenger, None) => Context::OnFoot,
        (Seat::Passenger, _) => Context::Passenger,
        (Seat::Pilot, _) => Context::Aircraft,
        (Seat::Driver, Some(vehicle)) if boat(m, l, vehicle) => Context::Boat,
        (Seat::Driver, _) => Context::Vehicle,
    }
}

fn component(m: &impl Memory, index: u32, stride: u32, map: u64, pools: u64, component: usize) -> Option<u64> {
    sized_component(m, index, stride, map, pools, component).map(|(at, _)| at)
}

fn sized_component(m: &impl Memory, index: u32, stride: u32, map: u64, pools: u64, component: usize) -> Option<(u64, u64)> {
    let (stride, component_u32) = (stride as usize, u32::try_from(component).ok()?);
    if !(1..=512).contains(&stride) || component >= stride || map < 0x1_0000 || map >> 47 != 0 || !shaped(pools) {
        return None;
    }
    let slot = m.u16(map + 2 * (u64::from(index) * stride as u64 + u64::from(component_u32)))?;
    if slot == 0xFFFF {
        return None;
    }
    let pool = pools + 16 * u64::from(component_u32);
    let (start, size) = (m.object(pool)?, m.u64(pool + 8)?);
    if !(1..=0x4_0000).contains(&size) {
        return None;
    }
    let at = start.checked_add(u64::from(slot).checked_mul(size)?)?;
    shaped(at).then_some((at, size))
}

fn vehicle_of(m: &impl Memory, base: u64, l: &SeatLayout, handle: u32) -> Option<u64> {
    if handle & l.handle_kind != l.ped_kind || handle & l.handle_index == l.handle_index {
        return None;
    }
    let index = handle & l.handle_index;
    let stride = m.u32(base + l.ped_stride as u64)?;
    let (map, pools) = (m.u64(base + l.ped_map as u64)?, m.u64(base + l.ped_pools as u64)?);
    let is_vehicle = |v: u64| m.u8(v + l.entity_type_at) == Some(l.vehicle_type);
    if let Some(c) = component(m, index, stride, map, pools, l.in_vehicle)
        && m.u32(c + l.in_vehicle_flags_at).is_some_and(|f| f & l.in_vehicle_bit != 0)
        && let Some(v) = m.object(c + l.in_vehicle_at).filter(|&v| is_vehicle(v))
    {
        return Some(v);
    }
    let c = component(m, index, stride, map, pools, l.boarded)?;
    if m.u8(c + l.boarded_flag_at)? & 1 == 0 {
        return None;
    }
    m.object(c + l.boarded_at).filter(|&v| is_vehicle(v))
}

fn drives(m: &impl Memory, base: u64, l: &SeatLayout, vehicle: u64, player: u64) -> bool {
    (|| {
        let handle = m.u32(vehicle + l.entity_handle_at)?;
        if handle & l.handle_kind != l.vehicle_kind {
            return None;
        }
        let kind = u64::from((handle >> l.kind_shift) & 0x1F);
        let entry = base + l.registry as u64 + kind * l.registry_stride as u64;
        let slot = m.u8(entry + l.registry_seats_at as u64)?;
        if slot == 0xFF {
            return None;
        }
        let stride = m.u32(entry + l.registry_count_at as u64)?;
        let (map, pools) = (m.u64(entry + l.registry_map_at as u64)?, m.u64(entry + l.registry_pools_at as u64)?);
        let seats = component(m, handle & l.handle_index, stride, map, pools, usize::from(slot))? + l.seats_at;
        let driver = m.u8(seats + l.driver_seat_at)?;
        if driver > 0x0F {
            return None;
        }
        let reference = m.u32(seats + l.seat_refs_at + 4 * u64::from(driver))?;
        Some(ped_of(m, base, l, reference)? == player)
    })()
    .unwrap_or(false)
}

fn ped_of(m: &impl Memory, base: u64, l: &SeatLayout, reference: u32) -> Option<u64> {
    let index = reference & l.handle_index;
    if index == l.handle_index {
        return None;
    }
    let pool = m.object(base + l.ped_pool as u64).or_else(|| m.object(base + l.ped_pool_other as u64))?;
    let storage = m.object(pool + l.pool_storage_at)?;
    let size = u64::from(m.u32(pool + l.pool_size_at)?);
    let flags = m.object(pool + l.pool_flags_at)?;
    let mask = m.u32(pool + l.pool_mask_at)?;
    if mask == 0 || !(1..=0x4_0000).contains(&size) {
        return None;
    }
    let flag = m.u32(flags + 4 * u64::from(index))?;
    if flag & mask != mask || flag & l.flag_generation != reference & l.ref_generation {
        return None;
    }
    let ped = storage.checked_add(u64::from(index).checked_mul(size)?)?;
    (shaped(ped) && m.u8(ped + l.entity_type_at) == Some(l.ped_type)).then_some(ped)
}

static TAG_BIT: AtomicU64 = AtomicU64::new(0);

fn tag_bit(m: &impl Memory, base: u64, l: &SeatLayout, tag: u32) -> Option<u32> {
    let manager = m.object(base + l.tag_manager as u64)?;
    let table = m.object(manager + 0x10)?;
    let limit = m.u32(manager + 0x3C).map(|v| v as i32)?;
    if limit <= 0 {
        return None;
    }
    let count = m.u32(table + 0x14)?;
    let hashes = m.object(table + 0x18)?;
    if count == 0 || count > 8192 {
        return None;
    }
    let key = (hashes ^ u64::from(count) << 48 ^ u64::from(tag)) | 1;
    let cached = TAG_BIT.load(Ordering::Relaxed);
    let bit = if cached >> 13 == key >> 13 && cached & 1 == 1 {
        ((cached >> 1) & 0xFFF) as u32
    } else {
        let bit = (0..count).find(|&i| m.u32(hashes + u64::from(i) * 4) == Some(tag))?;
        TAG_BIT.store((key >> 13 << 13) | u64::from(bit & 0xFFF) << 1 | 1, Ordering::Relaxed);
        bit
    };
    (bit < (limit as u32).min(4096)).then_some(bit)
}

fn wheelchair(m: &impl Memory, base: u64, l: &SeatLayout, vehicle: u64) -> bool {
    (|| {
        let vehicle = vehicle & !0x0F;
        let handle = m.u32(vehicle + l.entity_handle_at)?;
        if handle & l.handle_kind != l.vehicle_kind {
            return None;
        }
        let stride = m.u32(base + l.vehicle_stride as u64)?;
        let (map, pools) = (m.u64(base + l.vehicle_map as u64)?, m.u64(base + l.vehicle_pools as u64)?);
        let (tags, size) = sized_component(m, handle & l.handle_index, stride, map, pools, l.vehicle_tags)?;
        let bit = tag_bit(m, base, l, l.wheelchair_tag)?;
        let word_at = l.tags_at + u64::from(bit >> 5) * 4;
        if word_at.checked_add(4).is_none_or(|end| end > size) {
            return None;
        }
        Some(m.u32(tags + word_at)? >> (bit & 31) & 1 != 0)
    })()
    .unwrap_or(false)
}

fn aircraft(m: &impl Memory, l: &SeatLayout, vehicle: u64) -> bool {
    model_type(m, l, vehicle).is_some_and(|kind| kind <= 6 && (l.aircraft_types >> kind) & 1 != 0)
}

fn boat(m: &impl Memory, l: &SeatLayout, vehicle: u64) -> bool {
    model_type(m, l, vehicle).is_some_and(|kind| kind < 32 && (l.boat_types >> kind) & 1 != 0)
}

fn model_type(m: &impl Memory, l: &SeatLayout, vehicle: u64) -> Option<u32> {
    let model = m.object((vehicle & !0x0F) + l.model_at)?;
    if m.u8(model + l.model_kind_at)? & 7 != l.vehicle_model {
        return None;
    }
    m.u32(model + l.model_type_at)
}

struct Placed {
    base: u64,
    seat: SeatLayout,
    look: coroq_game::hooks::MouseLook,
}

static PLACED: OnceLock<Placed> = OnceLock::new();

pub fn install(blake3_hex: &str, base: usize) {
    super::native::install(blake3_hex, base);
    let hooks = coroq_game::hooks::find_build_hooks(blake3_hex);
    let (Some(seat), Some(look)) = (hooks.and_then(|h| h.seat), hooks.and_then(|h| h.mouse).map(|m| m.look)) else {
        tracing::info!("driving keys: no seat layout for this build: the move keys are the stick in a vehicle too");
        return;
    };
    let _ = PLACED.set(Placed { base: base as u64, seat, look });
    if let Some(center) = hooks.and_then(|h| h.camera_center) {
        super::vehicle_camera::install(center, base);
    }
    tracing::info!(
        "driving keys: at the wheel of a car, a boat or a bike, the move forward and back keys are the gas and the brake \
         (the triggers); elsewhere the stick"
    );
}

pub(crate) const LEAN_FORWARD: [u8; 2] = [0xA0, 0xA1];
pub(crate) const LEAN_BACK: [u8; 2] = [0xA2, 0xA3];
pub(crate) const HORN_PLACE: u16 = 0x22;
pub(crate) const LIGHTS_PLACE: u16 = 0x23;

pub(crate) fn l3_keys_at_the_wheel() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_l3_keys(std::env::var("COROQ_DRIVE_L3_KEYS").ok().as_deref());
        tracing::info!(
            "driving keys: COROQ_DRIVE_L3_KEYS={} (a lean key bound to the left stick's click presses it at the wheel)",
            u8::from(on)
        );
        on
    })
}

pub(crate) fn parse_l3_keys(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn installed() -> bool {
    PLACED.get().is_some()
}

pub(crate) fn paused_now() -> bool {
    PLACED.get().is_none_or(|p| p.paused(&Title) != Some(false))
}

impl Placed {
    fn seat(&self, m: &impl Memory) -> (Seat, Option<u64>) {
        if self.paused(m) != Some(false) {
            (Seat::OnFoot, None)
        } else {
            seated(m, self.base, &self.seat)
        }
    }

    fn paused(&self, m: &impl Memory) -> Option<bool> {
        let o = &self.look;
        let mut up = false;
        for at in [o.frontend, o.user_pause, o.menu_pause, o.system_pause] {
            up |= m.u8(self.base + at as u64)? != 0;
        }
        Some(up)
    }

    fn context(&self, m: &impl Memory, menu_shown: bool) -> Context {
        match self.paused(m) {
            None => Context::OnFoot,
            Some(true) => Context::Menu,
            Some(false) if menu_shown => Context::Menu,
            Some(false) => context_in(m, self.base, &self.seat),
        }
    }
}

static DRIVEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn driven_type() -> Option<u32> {
    let v = DRIVEN.load(Ordering::Relaxed);
    (v >> 32 != 0).then_some(v as u32)
}

pub(crate) fn context_now() -> Context {
    static LAST: AtomicU8 = AtomicU8::new(Context::OnFoot as u8);
    let Some(p) = PLACED.get() else { return Context::OnFoot };
    let menu_shown = super::mouse::title::ui_mode() != super::mouse::UiMode::World;
    let context = p.context(&Title, menu_shown);
    let driven = match context {
        Context::Vehicle | Context::Boat | Context::Aircraft => {
            seated(&Title, p.base, &p.seat).1.and_then(|v| model_type(&Title, &p.seat, v))
        }
        _ => None,
    };
    DRIVEN.store(driven.map_or(0, |t| 1 << 32 | u64::from(t)), Ordering::Relaxed);
    if LAST.swap(context as u8, Ordering::Relaxed) != context as u8 {
        tracing::info!(context = context.word(), "keyboard: the layout of this context");
    }
    context
}

pub(crate) fn seat_now() -> Seat {
    seat_and_vehicle().map_or(Seat::OnFoot, |(_, seat, _)| seat)
}

pub(crate) fn seated_now() -> (Seat, Option<u32>) {
    let Some((p, seat, vehicle)) = seat_and_vehicle() else { return (Seat::OnFoot, None) };
    (seat, vehicle.and_then(|v| model_type(&Title, &p.seat, v)))
}

fn seat_and_vehicle() -> Option<(&'static Placed, Seat, Option<u64>)> {
    static LAST: AtomicU8 = AtomicU8::new(Seat::OnFoot as u8);
    static WHEELCHAIR: AtomicBool = AtomicBool::new(false);
    let p = PLACED.get()?;
    let (seat, vehicle) = p.seat(&Title);
    let wheelchair = seat == Seat::Passenger && vehicle.is_none();
    if WHEELCHAIR.swap(wheelchair, Ordering::Relaxed) != wheelchair && wheelchair {
        tracing::info!("driving keys: in a wheelchair: the on-foot keys aim and shoot");
    }
    if LAST.swap(seat as u8, Ordering::Relaxed) != seat as u8 {
        tracing::info!(?seat, "driving keys: the player's seat");
    }
    Some((p, seat, vehicle))
}
