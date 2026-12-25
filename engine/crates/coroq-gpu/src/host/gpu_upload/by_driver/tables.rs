// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource};

use super::{Kept, Settled, Way, driver_to_ask, on_the_card, seen_by_the_processor};
use crate::diag::turns::Turns;
use crate::host::Host;
use crate::host::objects::note_buffer;
use crate::memory::by_address::DIRECTORY;
use crate::memory::heaps::window;
use crate::memory::host_pools::Pool;
use crate::submission::descriptor::host::table_sizes;

#[cfg(test)]
mod tests;

pub(super) const SWITCH: &str = "COROQ_TABLES_BY_DRIVER";

const LEFT_TO_OTHERS: u64 = 64 << 20;

const BLOCKS_LEAST: u64 = 16 << 20;

const BLOCKS_MOST: u64 = 64 << 20;

fn tables() -> u64 {
    DIRECTORY + table_sizes().iter().sum::<u64>()
}

fn share(free: u64, tables: u64) -> Option<u64> {
    let room = free.saturating_sub(LEFT_TO_OTHERS) >> 20 << 20;
    (room >= tables + BLOCKS_LEAST).then_some(room.min(tables + BLOCKS_MOST))
}

static SETTLED: OnceLock<Settled> = OnceLock::new();
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static TO_COME: AtomicU64 = AtomicU64::new(0);
static LENT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static ELSEWHERE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn in_the_window(device: &ID3D12Device) -> Result<String, String> {
    let driver = driver_to_ask(device)?;
    let [_, free] = driver.window()?;
    let tables = tables();
    let bytes = share(free, tables).ok_or_else(|| {
        let [least, left] = [tables + BLOCKS_LEAST + LEFT_TO_OTHERS, LEFT_TO_OTHERS].map(|bytes| bytes >> 20);
        format!("{}, and it takes {least}, {left} of them left to others", seen_by_the_processor(&*driver))
    })?;
    let started = Instant::now();
    let heap = on_the_card(&*driver, Way::Window, bytes)?;
    let ms = started.elapsed().as_secs_f64() * 1e3;
    TO_COME.store(tables, Relaxed);
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Kept { heap, bytes });
    Ok(format!(
        "{}, {} MB in {ms:.1} ms, {} of them for the tables; {}",
        Way::Window.name(),
        bytes >> 20,
        tables >> 20,
        seen_by_the_processor(&*driver)
    ))
}

fn ways() -> &'static [Way] {
    match std::env::var(SWITCH).ok().filter(|asked| !asked.trim().is_empty()) {
        Some(asked) => super::ways(Some(&asked), super::super::small_bar()),
        None => super::asked_ways(),
    }
}

fn settle(device: &ID3D12Device, beside_a_window: bool) -> Settled {
    let ways = ways();
    if ways.is_empty() {
        return Settled { way: None, why: format!("{SWITCH} is off") };
    }
    if ways.contains(&Way::Ordinary) && !beside_a_window && super::super::ordinary_heaps_go_on_the_card(device) {
        let why =
            "ordinary upload heaps, which this driver puts there, and the memory directory is now in one".to_owned();
        return Settled { way: Some(Way::Ordinary), why };
    }
    if !ways.contains(&Way::Window) {
        return Settled { way: None, why: "this driver puts ordinary upload heaps there".to_owned() };
    }
    match in_the_window(device) {
        Ok(why) => Settled { way: Some(Way::Window), why },
        Err(why) => Settled { way: None, why },
    }
}

fn way() -> Option<Way> {
    SETTLED.get()?.way
}

pub(super) fn settled(device: &ID3D12Device, beside_a_window: bool) -> Option<Way> {
    SETTLED.get_or_init(|| settle(device, beside_a_window)).way
}

pub(in crate::host::gpu_upload) fn take_the_tables(device: &ID3D12Device) -> bool {
    settled(device, false).is_some()
}

pub(in crate::host::gpu_upload) fn take_the_blocks(device: &ID3D12Device) -> bool {
    settled(device, false) == Some(Way::Window)
}

pub(in crate::host::gpu_upload) fn told() -> (&'static str, String) {
    match SETTLED.get() {
        Some(Settled { way: Some(way), why }) => {
            (way.word(), format!("the processor writes them on the card, in {why}"))
        }
        Some(Settled { way: None, why }) => ("pc", format!("the card reads them in the PC's memory: {why}")),
        None => ("pc", "the card reads them in the PC's memory, as asked".to_owned()),
    }
}

pub(crate) fn in_window() -> bool {
    way() == Some(Way::Window)
}

pub(crate) fn lends_blocks() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    in_window() && super::super::scratch_in_card() && TURNS.on()
}

fn opened() -> bool {
    static OPENED: OnceLock<bool> = OnceLock::new();
    *OPENED.get_or_init(|| {
        let first = KEPT.lock().unwrap_or_else(|e| e.into_inner()).take();
        first.map(|first| window::opened(first.heap, first.bytes)).is_some()
    })
}

#[track_caller]
fn piece(host: &Host, bytes: u64, kept: u64) -> Option<(ID3D12Resource, *mut u8)> {
    let (buffer, data) = opened().then(|| window::buffer(&host.device, Pool::Bind, bytes, kept)).flatten()?;
    note_buffer("written by the processor in the card's window", &buffer, bytes);
    Some((buffer, data))
}

fn count([times, sum]: &[AtomicU64; 2], bytes: u64) {
    times.fetch_add(1, Relaxed);
    sum.fetch_add(bytes, Relaxed);
}

#[track_caller]
pub(crate) fn table(host: &Host, bytes: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if way()? == Way::Ordinary {
        return host.upload_buffer(Pool::Bind, bytes);
    }
    let made = piece(host, bytes, 0);
    let _ = TO_COME.fetch_update(Relaxed, Relaxed, |left| Some(left.saturating_sub(bytes)));
    made
}

#[track_caller]
pub(crate) fn block(host: &Host, bytes: u64) -> Option<(ID3D12Resource, *mut u8)> {
    if !lends_blocks() {
        return None;
    }
    let made = piece(host, bytes, TO_COME.load(Relaxed));
    count(if made.is_some() { &LENT } else { &ELSEWHERE }, bytes);
    made
}

pub(crate) fn lent_again(bytes: u64) {
    count(&LENT, bytes);
}

pub(super) fn line(room: &str) {
    let [bytes, free] = window::held().map(|bytes| bytes >> 20);
    let [[lent, lent_mb], [elsewhere, elsewhere_mb]] =
        [&LENT, &ELSEWHERE].map(|of| [of[0].swap(0, Relaxed), of[1].swap(0, Relaxed) >> 20]);
    tracing::info!(
        "the constants and the tables each draw reads: {} of the {bytes} MB in the card's window are taken; since the \
         last line the lists took {lent} blocks there ({lent_mb} MB) and found no room for {elsewhere} ({elsewhere_mb} \
         MB), which are in the PC's memory; {room} ({SWITCH})",
        bytes - free
    );
}
