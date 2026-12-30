// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod card;
mod clock;
mod event;
mod methods;
mod pack;
mod pages;
mod picture;
mod play;
mod record;
mod room;
mod surroundings;
mod taps;

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

pub use clock::{counter_for, give_counter};
pub use crate::host::alone::Sends;
pub use crate::host::frame_time::played::CardTime;
pub use picture::{Difference, Likeness, Picture};
pub use play::{Again, Apart, Compared, Cost, OnTheCard, Plane, Played, Player, Reads};
pub use record::{attach, start};
pub use surroundings::Surroundings;
pub(crate) use card::Run;
pub(crate) use play::{replaying, stood_in};
pub(crate) use record::{note, note_memory, shown};
pub(crate) use room::{Room, given_back, of_the_title};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub(crate) enum Hook {
    Reserved = 0x1000,
    TableFilled,
    ObjectGone,
    Registered,
    ObjectLetGo,
    ObjectLocked,
    ObjectWritten,
    BytesChanged,
    TakenWritten,
    TakenLetGo,
    HeapWritten,
    CardsOwn,
    PieceMade,
    PieceFilled,
    PieceGone,
    Final,
    FinalEnded,
    FinalOriginEnded,
    RootLearned,
    HandleView,
    SlotFreed,
    TextureShown,
    TextureLeft,
    Phase,
    Skinning,
    Landed,
    Unlocking,
    VideoPlane,
    SkyShare,
    TextureReady,
    StructuresBuilt,
    StructureCopied,
    StructuresEnded,
    Seen,
}

impl Hook {
    const ALL: [Hook; 34] = [
        Hook::Reserved,
        Hook::TableFilled,
        Hook::ObjectGone,
        Hook::Registered,
        Hook::ObjectLetGo,
        Hook::ObjectLocked,
        Hook::ObjectWritten,
        Hook::BytesChanged,
        Hook::TakenWritten,
        Hook::TakenLetGo,
        Hook::HeapWritten,
        Hook::CardsOwn,
        Hook::PieceMade,
        Hook::PieceFilled,
        Hook::PieceGone,
        Hook::Final,
        Hook::FinalEnded,
        Hook::FinalOriginEnded,
        Hook::RootLearned,
        Hook::HandleView,
        Hook::SlotFreed,
        Hook::TextureShown,
        Hook::TextureLeft,
        Hook::Phase,
        Hook::Skinning,
        Hook::Landed,
        Hook::Unlocking,
        Hook::VideoPlane,
        Hook::SkyShare,
        Hook::TextureReady,
        Hook::StructuresBuilt,
        Hook::StructureCopied,
        Hook::StructuresEnded,
        Hook::Seen,
    ];

    fn of(id: u16) -> Option<Hook> {
        Hook::ALL.into_iter().find(|&hook| hook as u16 == id)
    }

    fn always(self) -> bool {
        matches!(self, Hook::Reserved | Hook::ObjectGone)
    }
}

#[inline]
pub fn on() -> bool {
    record::phase() != record::OFF
}

#[inline]
pub(crate) fn taking() -> bool {
    record::phase() == record::EVERYTHING
}

#[inline]
pub(crate) fn telling() -> bool {
    on() || replaying()
}

#[inline]
pub(crate) fn landing(at: usize, from: *const u8, len: usize) {
    if taking() {
        record::landing(at, from as usize, &[(0, len)]);
    }
}

#[inline]
pub(crate) fn landing_runs(at: usize, from: *const u8, runs: impl Iterator<Item = (usize, usize)>) {
    if taking() {
        record::landing(at, from as usize, &runs.collect::<Vec<_>>());
    }
}

#[inline]
pub(crate) fn lands() -> Option<record::Landing> {
    record::seeing().then(record::Landing::begins)
}

#[inline]
pub(crate) fn seen(at: *const u8, len: usize) {
    if record::seeing() {
        let seen = if replaying() { play::read } else { record::seen };
        seen(at as usize, len);
    }
}

#[inline]
pub(crate) fn scratched(at: u64, len: u64) {
    if replaying() {
        play::scratched(at, len);
    }
}

pub fn on_software_card() -> Result<(), String> {
    crate::host::on_software_card()
}

pub fn on_card(number: &str) -> Result<(), String> {
    crate::host::on_card(number)
}

pub fn driver() -> u64 {
    crate::host::driver_version().unwrap_or_default()
}

pub(crate) fn holds_the_title() -> bool {
    clock::is_stopped()
}

pub fn sends() -> Option<Sends> {
    crate::host::alone::sends()
}

static NOTHING_SENT: AtomicBool = AtomicBool::new(false);

pub fn waits_by_origin() {
    crate::submission::barriers::origins::line(1);
}

pub fn send_nothing(on: bool) {
    NOTHING_SENT.store(on, Relaxed);
}

#[inline]
pub(crate) fn nothing_sent() -> bool {
    NOTHING_SENT.load(Relaxed)
}

pub(crate) fn software_device_made(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) {
    if nothing_sent() {
        play::touched::by_the_software_card(device);
    }
}

pub(crate) fn contents_dropped() {
    if nothing_sent() {
        play::touched::emptied();
    }
}

#[inline]
pub(crate) fn seen_by_windows(ends: [*const u8; 2], len: usize) {
    if nothing_sent() {
        ends.into_iter().for_each(|at| play::touched::whole(at as usize, len));
    }
}

static WITHOUT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn went_without_its_program() {
    if replaying() {
        WITHOUT.fetch_add(1, Relaxed);
    }
}

pub fn without_their_program() -> u64 {
    WITHOUT.load(Relaxed)
}

pub fn passes_in_order() -> Option<String> {
    use crate::host::pass_order;
    pass_order::on().then(|| pass_order::tally::line(1))
}

pub fn passes_told() {
    crate::diag::card_time::profile_report();
}

pub fn passes_taken() -> HashMap<String, f64> {
    crate::diag::card_time::passes_taken()
}

pub fn turn(switches_off: u32) {
    crate::diag::turns::of_a_replay(switches_off);
}

pub fn takes_turns(switch: &str) -> bool {
    crate::diag::turns::taken(switch)
}

static IMAGES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

pub fn title_image(base: usize, size: usize) {
    IMAGES.lock().unwrap_or_else(|e| e.into_inner()).push((base, size));
}

fn areas() -> Vec<(usize, usize)> {
    let mut areas = crate::memory::regions::reservations();
    areas.extend_from_slice(&IMAGES.lock().unwrap_or_else(|e| e.into_inner()));
    areas.extend(room::used());
    areas
}

#[cfg(test)]
mod tests;
