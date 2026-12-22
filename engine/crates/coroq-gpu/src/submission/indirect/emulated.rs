// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{ClampPipeline, check_record_layout, compile_clamp, encode_clamp_dispatches};
use crate::host::{HostList, host};
use crate::memory::host_pools::Pool;
use crate::submission::barriers::{Wait, stages, wait};

pub(crate) const DRAW: u32 = 0;
pub(crate) const DRAW_STRIDE: u32 = 16;
pub(crate) const MOST_GROUPS: u32 = 65_535;
pub(crate) const AT_ONCE: u32 = 256;
const REACH: u64 = 256 << 20;

pub(crate) static TURNED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

const HLSL: &str = r#"
StructuredBuffer<uint> groups : register(t0);
StructuredBuffer<uint> asked : register(t1);
RWStructuredBuffer<uint> draws : register(u0);
RWStructuredBuffer<uint> told : register(u1);

[numthreads(64, 1, 1)]
void main(uint n : SV_DispatchThreadID) {
    if (n < asked[0]) {
        uint at = asked[2 * n + 1];
        uint many = groups[at];
        if (many > 65535) {
            told[0] = many;
            many = 0;
        } else if (many != 0 && (groups[at + 1] == 0 || groups[at + 2] == 0)) {
            told[1] = many;
        }
        draws[4 * n] = asked[2 * n + 2];
        draws[4 * n + 1] = many;
        draws[4 * n + 2] = 0;
        draws[4 * n + 3] = 0;
    }
}
"#;

fn pipeline() -> Option<&'static ClampPipeline> {
    static MADE: OnceLock<Option<ClampPipeline>> = OnceLock::new();
    MADE.get_or_init(|| {
        compile_clamp(&host()?.device, HLSL)
            .inspect_err(|e| tracing::warn!(error = %e, "indirect mesh records: nothing turns them into draws, they are dropped"))
            .ok()
    })
    .as_ref()
}

fn told() -> Option<(u64, [u32; 2])> {
    static TOLD: OnceLock<Option<(ID3D12Resource, usize)>> = OnceLock::new();
    let (buffer, words) = TOLD
        .get_or_init(|| {
            let (buffer, words) = host()?.shared_buffer(Pool::Bind, 256)?;
            unsafe { words.cast::<[u32; 2]>().write_volatile([0; 2]) };
            Some((buffer, words as usize))
        })
        .as_ref()?;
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

struct Batch {
    source: u64,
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

fn opened(list: &HostList, source: u64, most: u32) -> Option<Batch> {
    let (made, (told, words)) = (pipeline()?, told()?);
    say(words);
    let (asked, table) = list.scratch((1 + 2 * u64::from(most)) * 4)?;
    let (draws, at) = list.indirect_slot(u64::from(most) * u64::from(DRAW_STRIDE))?;
    unsafe { table.cast::<u32>().write(0) };
    let target = unsafe { draws.GetGPUVirtualAddress() } + at;
    encode_clamp_dispatches(made, list, told, &[(source, asked, target, [0; 6], most)]);
    wait(list, Wait::ClampAfter);
    Some(Batch { source, asked: table as usize, draws, at, most, used: 0 })
}

pub(crate) fn draws_of(
    list: &HostList,
    corners: u32,
    (kind, stride, records): (u32, u32, u32),
    (from, at): (&ID3D12Resource, u64),
) -> Option<(ID3D12Resource, u64, bool)> {
    check_record_layout((kind, stride, records), at, None)?;
    let near = at % REACH;
    let source = unsafe { from.GetGPUVirtualAddress() } + (at - near);
    let batches = &list.list.notes().batches;
    let mut held = batches.held();
    if !batches.is_open() {
        held.clear();
    }
    let found = held.iter().position(|batch| batch.source == source && batch.most - batch.used >= records);
    let n = match found {
        Some(n) => n,
        None => {
            TURNED[1].fetch_add(1, Relaxed);
            TURNED[2].fetch_add(u64::from(!held.is_empty() && held.iter().all(|batch| batch.source != source)), Relaxed);
            held.push(opened(list, source, records.max(AT_ONCE))?);
            batches.open.store(true, Relaxed);
            held.len() - 1
        }
    };
    let batch = &mut held[n];
    let asked = batch.asked as *mut u32;
    for n in 0..records {
        let word = 1 + 2 * (batch.used + n) as usize;
        unsafe {
            asked.add(word).write(((near + u64::from(n) * u64::from(stride)) / 4) as u32);
            asked.add(word + 1).write(corners);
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
        let made = MADE.get_or_init(|| compile_clamp(&host().expect("a device").device, COPY).expect("a kernel"));
        let [from, to] = [from, to].map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
        encode_clamp_dispatches(made, list, to, &[(from, from, to, [0; 6], 64)]);
    }

    pub(crate) fn turned() -> [u64; 3] {
        TURNED.each_ref().map(|n| n.swap(0, Relaxed))
    }

    pub(crate) fn told() -> [u32; 2] {
        super::told().expect("words the passes write").1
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
