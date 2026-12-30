// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{ClampPipeline, check_record_layout, compile_clamp, encode_clamp_dispatches, guard};
use crate::host::vendor_profile::{self, Lever};
use crate::host::{HostList, host};
use crate::memory::host_pools::Pool;
use crate::submission::barriers::{Wait, stages, wait};

pub(crate) mod once;

use once::{Table, Views};

pub(crate) const DRAW: u32 = 0;
pub(crate) const DRAW_STRIDE: u32 = 16;
pub(crate) const MOST_GROUPS: u32 = 65_535;
#[cfg(test)]
pub(crate) const MOST_IN_A_LIST: u32 = 1 << 20;
pub(crate) const AT_ONCE: u32 = 256;
pub(crate) const TRIED_AGAIN: u64 = 60;
const REACH: u64 = 256 << 20;
const GUARDED: u32 = 4;

const LEVER: Lever = Lever::EmulatedCountsWait;

pub(crate) static TURNED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
pub(crate) static BEHIND: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

const HEAD: &str = r#"
StructuredBuffer<uint> groups : register(t0);
StructuredBuffer<uint> asked : register(t1);

uint record_word(uint at) {
    return groups[at];
}
"#;

const BODY: &str = r#"
RWStructuredBuffer<uint> draws : register(u0);
RWStructuredBuffer<uint> told : register(u1);

[numthreads(64, 1, 1)]
void main(uint n : SV_DispatchThreadID) {
    if (n < asked[0]) {
        uint at = asked[2 * n + 1];
        uint watched = asked[2 * n + 2] >> 16;
        uint given = record_word(at);
        uint many = given > 65535 ? 0 : given;
        if (watched != 0) {
            uint before;
            InterlockedAdd(told[3], many, before);
            if (before + many > 1048576) {
                many = 0;
            }
            if (given != 0 && many == 0) {
                InterlockedAdd(told[watched], 1);
            }
        } else if (many != given) {
            told[0] = given;
        } else if (many != 0 && (record_word(at + 1) == 0 || record_word(at + 2) == 0)) {
            told[1] = many;
        }
        draws[4 * n] = asked[2 * n + 2] & 0xffff;
        draws[4 * n + 1] = many;
        draws[4 * n + 2] = 0;
        draws[4 * n + 3] = 0;
    }
}
"#;

fn source() -> String {
    #[cfg(test)]
    if tests::REFUSED.load(Relaxed) {
        return String::new();
    }
    [HEAD, BODY].concat()
}

fn pipeline() -> Option<&'static ClampPipeline> {
    static MADE: OnceLock<ClampPipeline> = OnceLock::new();
    static TRIED: Mutex<(u32, u64)> = Mutex::new((0, 0));
    if let Some(made) = MADE.get() {
        return Some(made);
    }
    let device = &host()?.device;
    let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    let (times, next) = &mut *tried;
    let frame = crate::submission::frame::current();
    if MADE.get().is_none() && frame >= *next {
        match compile_clamp(device, &source(), None) {
            Ok(made) => drop(MADE.set(made)),
            Err(e) => {
                (*times, *next) = (*times + 1, frame + TRIED_AGAIN);
                if times.is_power_of_two() {
                    tracing::warn!(
                        error = %e,
                        times,
                        "indirect mesh records: nothing turns them into draws, they are dropped; tried again every {TRIED_AGAIN} frames"
                    );
                }
            }
        }
    }
    MADE.get()
}

fn told() -> Option<(u64, [u32; 2])> {
    static TOLD: OnceLock<(ID3D12Resource, usize)> = OnceLock::new();
    if TOLD.get().is_none() {
        let (buffer, words) = host()?.shared_buffer(Pool::Bind, 256)?;
        unsafe { words.cast::<[u32; 2]>().write_volatile([0; 2]) };
        drop(TOLD.set((buffer, words as usize)));
    }
    let (buffer, words) = TOLD.get()?;
    Some(unsafe { (buffer.GetGPUVirtualAddress(), (*words as *const [u32; 2]).read_volatile()) })
}

fn say([past, of_a_line]: [u32; 2]) {
    static SAID: [Once; 2] = [const { Once::new() }; 2];
    if past != 0 {
        SAID[0].call_once(|| {
            tracing::warn!("indirect mesh records: one asks for {past} groups, more than the {MOST_GROUPS} of a draw: it draws nothing");
        });
    }
    if of_a_line != 0 {
        SAID[1].call_once(|| {
            tracing::info!(
                "indirect mesh records: one asks for ({of_a_line}, 0, 0) groups and draws {of_a_line}, as the console does; the card's own \
                 mesh shaders would draw none"
            );
        });
    }
}

fn asks_for_all(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim().eq_ignore_ascii_case("all"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waits {
    Never,
    BehindDraws,
    Always,
}

impl Waits {
    fn of(value: Option<&str>, card: (u32, u32)) -> Waits {
        match vendor_profile::state_on(LEVER, value, card) {
            _ if asks_for_all(value) => Waits::Always,
            Some(true) => Waits::BehindDraws,
            _ => Waits::Never,
        }
    }

    fn asked() -> Waits {
        static ASKED: OnceLock<Waits> = OnceLock::new();
        *ASKED.get_or_init(|| {
            let (value, card) = (std::env::var(LEVER.switch()).ok(), vendor_profile::card());
            let waits = Waits::of(value.as_deref(), card);
            let by_hand = asks_for_all(value.as_deref()) || vendor_profile::asked(value.as_deref()).is_some();
            tracing::info!(
                target: "coroq_gpu::host",
                "mesh programs drawn as vertices: the pass that reads their records {}, {} ({}: 0 never, 1 behind draws of the \
                 same run, all before every pass; 1 by default on a Radeon RX 5000, 0 on every other card)",
                match waits {
                    Waits::Never => "starts beside the draws before it",
                    Waits::BehindDraws => "waits for the end of the draws before it where it comes in the middle of a run",
                    Waits::Always => "always waits for the end of the work before it",
                },
                if by_hand { "as the switch asks" } else { "the default on this card" },
                LEVER.switch()
            );
            waits
        })
    }

    fn goes(self, behind: bool) -> bool {
        self == Waits::Always || self == Waits::BehindDraws && behind
    }
}

enum Reads {
    One(u64),
    Several(Table),
}

impl Reads {
    fn number(&self, source: u64, end: u64) -> Option<u32> {
        match self {
            Reads::One(known) => (*known == source).then_some(0),
            Reads::Several(table) => table.number(source, end),
        }
    }
}

struct Batch {
    reads: Reads,
    watched: bool,
    asked: usize,
    draws: ID3D12Resource,
    at: u64,
    most: u32,
    used: u32,
}

#[derive(Default)]
pub(crate) struct Batches {
    open: AtomicBool,
    held: Mutex<Vec<Batch>>,
}

impl Batches {
    #[inline]
    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Relaxed)
    }

    #[inline]
    pub(crate) fn after(&self, work: u32) {
        if self.is_open() && work & !(stages::DRAWN | stages::INDIRECT) != 0 {
            self.close();
        }
    }

    pub(crate) fn close(&self) {
        self.open.store(false, Relaxed);
    }

    pub(crate) fn forget(&self) {
        self.close();
        self.held().clear();
    }

    fn held(&self) -> MutexGuard<'_, Vec<Batch>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Source<'a> = (u64, &'a ID3D12Resource, u64);

fn opened(
    list: &HostList,
    (source, end): (Source, u64),
    records: u32,
    (watched, behind): (bool, bool),
    views: Option<&mut dyn Views>,
) -> Option<Batch> {
    let (made, (told, words)) = (pipeline()?, told()?);
    say(words);
    let told = if watched { list.budget()? } else { told };
    let table = views.and_then(|views| {
        let mut table = Table::new(list, views)?;
        table.takes(views, source, end)?;
        Some(table)
    });
    if table.is_none() {
        once::alone();
    }
    let most = records.max(if table.is_some() { once::COUNTS } else { AT_ONCE });
    let (asked, words) = list.scratch((1 + 2 * u64::from(most)) * 4)?;
    let (draws, at) = list.indirect_slot(u64::from(most) * u64::from(DRAW_STRIDE))?;
    unsafe { words.cast::<[u32; 4]>().write([0; 4]) };
    let target = unsafe { draws.GetGPUVirtualAddress() } + at;
    let waits = Waits::asked().goes(behind);
    if waits {
        wait(list, Wait::ClampBefore);
    }
    for (count, seen) in BEHIND.iter().zip([behind, waits]) {
        count.fetch_add(u64::from(seen), Relaxed);
    }
    if guard::mesh_decided() {
        guard::order_mesh(list);
    }
    match &table {
        Some(table) => table.runs(list, [asked, target, told], most),
        None => encode_clamp_dispatches(made, list, told, &[(source.0, asked, target, [0; 6], most)]),
    }
    wait(list, Wait::ClampAfter);
    let reads = table.map_or(Reads::One(source.0), Reads::Several);
    Some(Batch { reads, watched, asked: words as usize, draws, at, most, used: 0 })
}

fn joined(held: &mut [Batch], source: Source, end: u64, room: impl Fn(&Batch) -> bool, views: &mut dyn Views) -> Option<(usize, u32)> {
    let found = held.iter_mut().enumerate().filter(|(_, batch)| room(batch)).find_map(|(n, batch)| match &mut batch.reads {
        Reads::One(_) => None,
        Reads::Several(table) => Some((n, table.takes(views, source, end)?)),
    })?;
    once::joined();
    Some(found)
}

pub(crate) fn draws_of(
    list: &HostList,
    (corners, watched): (u32, u32),
    (kind, stride, records): (u32, u32, u32),
    (from, at): (&ID3D12Resource, u64),
    mut views: Option<&mut dyn Views>,
) -> Option<(ID3D12Resource, u64, bool)> {
    let bytes = check_record_layout((kind, stride, records), at, None)?;
    let watched = if watched == 0 && guard::mesh_decided() { GUARDED } else { watched };
    let near = at % REACH;
    let (source, end) = ((unsafe { from.GetGPUVirtualAddress() } + (at - near), from, at - near), near + bytes);
    let batches = &list.list.notes().batches;
    let mut held = batches.held();
    if !batches.is_open() {
        held.clear();
    }
    let room = |batch: &Batch| batch.watched == (watched != 0) && batch.most - batch.used >= records;
    let known = |(n, batch): (usize, &Batch)| Some((n, batch.reads.number(source.0, end).filter(|_| room(batch))?));
    let mut found = held.iter().enumerate().find_map(known);
    if found.is_none() && let Some(views) = views.as_deref_mut() {
        found = joined(&mut held, source, end, room, views);
    }
    let (n, number) = match found {
        Some(found) => found,
        None => {
            let batch = opened(list, (source, end), records, (watched != 0, !held.is_empty()), views)?;
            TURNED[1].fetch_add(1, Relaxed);
            let another = !held.is_empty() && held.iter().all(|batch| batch.reads.number(source.0, end).is_none());
            TURNED[2].fetch_add(u64::from(another), Relaxed);
            held.push(batch);
            batches.open.store(true, Relaxed);
            (held.len() - 1, 0)
        }
    };
    let batch = &mut held[n];
    let asked = batch.asked as *mut u32;
    for n in 0..records {
        let word = 1 + 2 * (batch.used + n) as usize;
        unsafe {
            asked.add(word).write(once::named(number, ((near + u64::from(n) * u64::from(stride)) / 4) as u32));
            asked.add(word + 1).write(corners | watched << 16);
        }
    }
    let at = batch.at + u64::from(batch.used) * u64::from(DRAW_STRIDE);
    batch.used += records;
    unsafe { asked.write(batch.used) };
    TURNED[0].fetch_add(1, Relaxed);
    Some((batch.draws.clone(), at, found.is_none()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) static REFUSED: AtomicBool = AtomicBool::new(false);

    const COPY: &str = r#"
StructuredBuffer<uint> from : register(t0);
RWStructuredBuffer<uint> to : register(u0);

[numthreads(64, 1, 1)]
void main(uint n : SV_DispatchThreadID) {
    to[n] = from[n];
}
"#;

    pub(crate) fn copied_by_a_dispatch(list: &HostList, from: &ID3D12Resource, to: &ID3D12Resource) {
        static MADE: OnceLock<ClampPipeline> = OnceLock::new();
        let made = MADE.get_or_init(|| compile_clamp(&host().expect("a device").device, COPY, None).expect("a kernel"));
        let [from, to] = [from, to].map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
        encode_clamp_dispatches(made, list, to, &[(from, from, to, [0; 6], 64)]);
    }

    pub(crate) fn turned() -> [u64; 3] {
        TURNED.each_ref().map(|n| n.swap(0, Relaxed))
    }

    pub(crate) fn behind() -> [u64; 2] {
        BEHIND.each_ref().map(|n| n.swap(0, Relaxed))
    }

    pub(crate) fn told() -> [u32; 2] {
        super::told().expect("words the passes write").1
    }

    #[test]
    fn a_pass_waits_behind_draws_on_an_rx_5000_and_where_the_switch_says() {
        use vendor_profile::{AMD, INTEL, NVIDIA};
        let rx_5000 = [0x7310, 0x7312, 0x731f, 0x7340, 0x7341, 0x7360].map(|device| (AMD, device));
        let others = [
            (AMD, 0x67df),
            (AMD, 0x687f),
            (AMD, 0x73bf),
            (AMD, 0x73df),
            (AMD, 0x73ff),
            (AMD, 0x744c),
            (AMD, 0x7550),
            (AMD, 0),
            (NVIDIA, 0x1b06),
            (NVIDIA, 0x1c03),
            (NVIDIA, 0x1f08),
            (NVIDIA, 0x731f),
            (NVIDIA, 0x2c02),
            (INTEL, 0x56a0),
            (INTEL, 0xe20b),
            (0x1414, 0x8c),
        ];
        let goes = |value, card| [false, true].map(|behind| Waits::of(value, card).goes(behind));
        for value in [None, Some(""), Some("2")] {
            assert!(rx_5000.iter().all(|&card| goes(value, card) == [false, true]), "{value:?}");
            assert!(others.iter().all(|&card| goes(value, card) == [false, false]), "{value:?}");
        }
        for (value, waits) in [("0", [false, false]), (" off ", [false, false]), (" 1 ", [false, true]), ("all", [true, true])] {
            assert!(rx_5000.iter().chain(&others).all(|&card| goes(Some(value), card) == waits), "{value}");
        }
        for (card, says) in [((AMD, 0x731f), "=1"), ((AMD, 0x73df), "=0"), ((NVIDIA, 0x1b06), "=0")] {
            let line = vendor_profile::line(card, |_| None);
            assert!(line.contains(&format!("{}{says}", LEVER.switch())), "{line}");
        }
        let line = vendor_profile::line((AMD, 0x731f), |name| (name == LEVER.switch()).then(|| "0".into()));
        assert!(line.starts_with("vendor profile: amd rdna1 ") && line.contains(&format!("{}=0*", LEVER.switch())), "{line}");
    }

    #[test]
    fn a_batch_ends_with_work_that_may_write_its_records() {
        for (work, stays) in [
            (0, true),
            (stages::DRAWN, true),
            (stages::DRAWN | stages::INDIRECT, true),
            (stages::DISPATCHED, false),
            (stages::DISPATCHED | stages::INDIRECT, false),
            (stages::COPIED, false),
            (stages::EVERY, false),
        ] {
            let batches = Batches::default();
            batches.after(work);
            assert!(!batches.is_open(), "{work:#x}");
            batches.open.store(true, Relaxed);
            batches.after(work);
            assert_eq!(batches.is_open(), stays, "{work:#x}");
        }
    }
}
