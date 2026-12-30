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

fn tag_bit(m: &impl Memory, base: u64, l: &SeatLayout, tag: u32, known: &AtomicU64) -> Option<u32> {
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
    let cached = known.load(Ordering::Relaxed);
    let bit = if cached >> 13 == key >> 13 && cached & 1 == 1 {
        ((cached >> 1) & 0xFFF) as u32
    } else {
        let bit = (0..count).find(|&i| m.u32(hashes + u64::from(i) * 4) == Some(tag))?;
        known.store((key >> 13 << 13) | u64::from(bit & 0xFFF) << 1 | 1, Ordering::Relaxed);
        bit
    };
    (bit < (limit as u32).min(4096)).then_some(bit)
}

fn wheelchair(m: &impl Memory, base: u64, l: &SeatLayout, vehicle: u64) -> bool {
    static BIT: AtomicU64 = AtomicU64::new(0);
    (|| tagged(m, l, tags_of(m, base, l, vehicle)?, tag_bit(m, base, l, l.wheelchair_tag, &BIT)?))().unwrap_or(false)
}

fn drone(m: &impl Memory, base: u64, l: &SeatLayout, vehicle: u64) -> bool {
    static BIT: AtomicU64 = AtomicU64::new(0);
    static NO_TAG_FOR: AtomicU64 = AtomicU64::new(0);
    (|| {
        let tags = tags_of(m, base, l, vehicle)?;
        if NO_TAG_FOR.load(Ordering::Relaxed) == vehicle {
            return None;
        }
        let Some(bit) = tag_bit(m, base, l, l.drone_tag, &BIT) else {
            NO_TAG_FOR.store(vehicle, Ordering::Relaxed);
            return None;
        };
        tagged(m, l, tags, bit)
    })()
    .unwrap_or(false)
}

fn tags_of(m: &impl Memory, base: u64, l: &SeatLayout, vehicle: u64) -> Option<(u64, u64)> {
    let handle = m.u32((vehicle & !0x0F) + l.entity_handle_at)?;
    if handle & l.handle_kind != l.vehicle_kind {
        return None;
    }
    let stride = m.u32(base + l.vehicle_stride as u64)?;
    let (map, pools) = (m.u64(base + l.vehicle_map as u64)?, m.u64(base + l.vehicle_pools as u64)?);
    sized_component(m, handle & l.handle_index, stride, map, pools, l.vehicle_tags)
}

fn tagged(m: &impl Memory, l: &SeatLayout, (tags, size): (u64, u64), bit: u32) -> Option<bool> {
    let word_at = l.tags_at + u64::from(bit >> 5) * 4;
    if word_at.checked_add(4).is_none_or(|end| end > size) {
        return None;
    }
    Some(m.u32(tags + word_at)? >> (bit & 31) & 1 != 0)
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
    if super::truekeys::in_charge() {
        tracing::info!("native keyboard: none: TrueKeys sets the title's actions");
    } else {
        super::native::install(blake3_hex, base);
    }
    super::late::install(blake3_hex, base);
    let hooks = coroq_game::hooks::find_build_hooks(blake3_hex);
    let (Some(seat), Some(look)) = (hooks.and_then(|h| h.seat), hooks.and_then(|h| h.mouse).map(|m| m.look)) else {
        tracing::info!("driving keys: no seat layout for this build: the move keys are the stick in a vehicle too");
        return;
    };
    let _ = PLACED.set(Placed { base: base as u64, seat, look });
    coroq_gpu::presentation::framegen::world_first::set_pause_source(known_paused);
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

fn known_paused() -> bool {
    PLACED.get().is_some_and(|p| p.paused(&Title) == Some(true))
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flown {
    Nothing = 0,
    Aircraft = 1,
    Drone = 2,
}

static FLOWN: AtomicU8 = AtomicU8::new(Flown::Nothing as u8);

fn follow_aircraft(p: &Placed, aircraft: Option<u64>) {
    let now = match aircraft {
        None => Flown::Nothing,
        Some(at) if drone(&Title, p.base, &p.seat, at) => Flown::Drone,
        Some(_) => Flown::Aircraft,
    };
    if FLOWN.swap(now as u8, Ordering::Relaxed) != now as u8 && now == Flown::Drone {
        tracing::info!("flight: a drone: its yaw stays on X and B");
    }
}

pub(crate) fn pilots_aircraft() -> bool {
    FLOWN.load(Ordering::Relaxed) == Flown::Aircraft as u8
}

fn menu_shown() -> bool {
    super::mouse::title::ui_mode() != super::mouse::UiMode::World
}

static CONTEXT: AtomicU8 = AtomicU8::new(Context::OnFoot as u8);

pub(crate) fn last_context() -> Context {
    Context::ALL.get(usize::from(CONTEXT.load(Ordering::Relaxed))).copied().unwrap_or_default()
}

pub(crate) fn context_now() -> Context {
    let Some(p) = PLACED.get() else { return Context::OnFoot };
    let context = p.context(&Title, menu_shown());
    let vehicle = match context {
        Context::Vehicle | Context::Boat | Context::Aircraft => seated(&Title, p.base, &p.seat).1,
        _ => None,
    };
    follow_aircraft(p, vehicle.filter(|_| context == Context::Aircraft));
    let driven = vehicle.and_then(|v| model_type(&Title, &p.seat, v));
    DRIVEN.store(driven.map_or(0, |t| 1 << 32 | u64::from(t)), Ordering::Relaxed);
    if CONTEXT.swap(context as u8, Ordering::Relaxed) != context as u8 {
        tracing::info!(context = context.word(), "keyboard: the layout of this context");
    }
    context
}

pub fn is_on_foot() -> bool {
    installed() && seat_now() == Seat::OnFoot
}

pub(crate) fn seat_now() -> Seat {
    seat_and_vehicle().map_or(Seat::OnFoot, |(_, seat, _)| seat)
}

pub(crate) fn keyboard_seat() -> Seat {
    let Some((p, seat, vehicle)) = seat_and_vehicle() else { return Seat::OnFoot };
    follow_aircraft(p, vehicle.filter(|_| seat == Seat::Pilot && !menu_shown()));
    seat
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

#[cfg(test)]
mod drone_tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;

    const BASE: u64 = 0x1_4000_0000;
    const STRIDE: u32 = 16;

    #[derive(Default)]
    struct Ram {
        bytes: HashMap<u64, u8>,
        reads: Cell<usize>,
    }

    impl Ram {
        fn put(&mut self, at: u64, bytes: &[u8]) {
            self.bytes.extend((at..).zip(bytes.iter().copied()));
        }
    }

    impl Memory for Ram {
        fn bytes<const N: usize>(&self, at: u64) -> Option<[u8; N]> {
            self.reads.set(self.reads.get() + 1);
            let mut out = [0; N];
            for (byte, at) in out.iter_mut().zip(at..) {
                *byte = *self.bytes.get(&at)?;
            }
            Some(out)
        }
    }

    fn layout() -> SeatLayout {
        let hash = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
        coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.seat).unwrap()
    }

    fn world(at: u64, l: &SeatLayout, names: &[u32], tags: u32) -> (Ram, u64) {
        const INDEX: u32 = 3;
        let mut ram = Ram::default();
        let (vehicle, map, pools, elements) = (at, at + 0x1000, at + 0x2000, at + 0x4000);
        let (manager, table, hashes) = (at + 0x3000, at + 0x3100, at + 0x3200);
        let size = l.tags_at + 64;
        ram.put(vehicle + l.entity_handle_at, &(l.vehicle_kind | INDEX).to_le_bytes());
        ram.put(BASE + l.vehicle_stride as u64, &STRIDE.to_le_bytes());
        ram.put(BASE + l.vehicle_map as u64, &map.to_le_bytes());
        ram.put(BASE + l.vehicle_pools as u64, &pools.to_le_bytes());
        ram.put(map + 2 * u64::from(INDEX * STRIDE + l.vehicle_tags as u32), &0u16.to_le_bytes());
        ram.put(pools + 16 * l.vehicle_tags as u64, &elements.to_le_bytes());
        ram.put(pools + 16 * l.vehicle_tags as u64 + 8, &size.to_le_bytes());
        ram.put(elements + l.tags_at, &tags.to_le_bytes());
        ram.put(BASE + l.tag_manager as u64, &manager.to_le_bytes());
        ram.put(manager + 0x10, &table.to_le_bytes());
        ram.put(manager + 0x3C, &64u32.to_le_bytes());
        ram.put(table + 0x14, &(names.len() as u32).to_le_bytes());
        ram.put(table + 0x18, &hashes.to_le_bytes());
        for (name, at) in names.iter().zip((hashes..).step_by(4)) {
            ram.put(at, &name.to_le_bytes());
        }
        (ram, vehicle)
    }

    #[test]
    fn a_drone_is_known_by_its_tag_even_one_given_after_boarding() {
        let l = layout();
        let (mut ram, vehicle) = world(0x1000_0000, &l, &[1, l.wheelchair_tag, l.drone_tag], 0b010);
        assert!(!drone(&ram, BASE, &l, vehicle) && wheelchair(&ram, BASE, &l, vehicle));
        ram.put(vehicle + 0x4000 + l.tags_at, &0b100u32.to_le_bytes());
        assert!(drone(&ram, BASE, &l, vehicle) && !wheelchair(&ram, BASE, &l, vehicle));
    }

    #[test]
    fn a_title_without_the_tag_is_searched_once_an_aircraft() {
        let l = layout();
        let names: Vec<u32> = (1..500).collect();
        let (ram, vehicle) = world(0x2000_0000, &l, &names, u32::MAX);
        assert!(!drone(&ram, BASE, &l, vehicle));
        let searched = ram.reads.replace(0);
        assert!(!drone(&ram, BASE, &l, vehicle));
        assert!(searched > names.len() && ram.reads.get() < 10, "{searched}, then {}", ram.reads.get());
    }
}
