// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use super::Small;
use super::mip_plan::Step;
#[cfg(test)]
use super::order_for_test;
use crate::diag::card_time;
use crate::diag::turns::Turns;
use crate::textures::detile_gpu;
use crate::textures::mips::{Op, UploadCopy};

const LEAST_A_LIST: usize = 64;
const MOST_LISTS: usize = 6;

type Steps<'a> = [Step<'a, Op, ID3D12Resource>];

static TURNS: Turns = Turns::of("COROQ_LEVEL_LISTS");

fn switch_on(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

pub(super) fn several() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_LEVEL_LISTS").ok().as_deref());
        tracing::info!(
            on,
            "mip handles: the copies of many new texture levels are recorded {} (COROQ_LEVEL_LISTS: off by default, 1 on)",
            if on {
                "by several threads, a list each, all sent in the same call in their order"
            } else {
                "by the submitting thread, in one list"
            }
        );
        on
    }) && TURNS.on()
}

#[cfg(test)]
pub(crate) static LEAST_FOR_TEST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(LEAST_A_LIST);
#[cfg(test)]
pub(crate) static LISTS_FOR_TEST: AtomicU64 = AtomicU64::new(0);

pub(super) fn count(steps: usize) -> usize {
    #[cfg(test)]
    return count_of(steps, LEAST_FOR_TEST.load(Relaxed));
    #[cfg(not(test))]
    count_of(steps, LEAST_A_LIST)
}

fn count_of(steps: usize, least: usize) -> usize {
    (steps / least).clamp(1, MOST_LISTS)
}

fn part<T>(all: &[T], part: usize, parts: usize) -> &[T] {
    &all[all.len() * part / parts..all.len() * (part + 1) / parts]
}

struct Shared<'a, 'b>(&'a Steps<'b>);
unsafe impl Sync for Shared<'_, '_> {}

impl<'a, 'b> Shared<'a, 'b> {
    fn part(&self, at: usize, parts: usize) -> &'a Steps<'b> {
        part(self.0, at, parts)
    }
}

pub(super) unsafe fn record(lists: &[Small], steps: &Steps<'_>) -> windows::core::Result<()> {
    let parts = lists.len();
    if parts < 2 {
        unsafe { record_steps(&lists[0].1, steps) };
        return Ok(());
    }
    let (began, timed) = (Instant::now(), card_time::on());
    let refused = Mutex::new(Ok(()));
    let shared = Shared(steps);
    let jobs = lists
        .iter()
        .enumerate()
        .map(|(at, (_, list))| {
            let (refused, shared) = (&refused, &shared);
            Box::new(move || {
                unsafe { record_steps(list, shared.part(at, parts)) };
                if at + 1 < parts
                    && !timed
                    && let Err(e) = unsafe { list.Close() }
                {
                    *refused.lock().unwrap_or_else(|e| e.into_inner()) = Err(e);
                }
            }) as Box<dyn FnOnce() + Send + '_>
        })
        .collect();
    crate::memory::shadow::wide_scoped(jobs);
    if timed {
        for (_, list) in &lists[..parts - 1] {
            card_time::close_engine_list_timing(list);
            unsafe { list.Close()? };
        }
    }
    #[cfg(test)]
    LISTS_FOR_TEST.fetch_add(parts as u64, Relaxed);
    told(parts, steps.len(), began.elapsed());
    refused.into_inner().unwrap_or_else(|e| e.into_inner())
}

unsafe fn record_steps(list: &ID3D12GraphicsCommandList, steps: &Steps<'_>) {
    unsafe {
        detile_gpu::record_wave(
            list,
            steps,
            |step| match step {
                &Step::Upload { op: Op::GpuUpload { prepared, .. }, into: Some(_) } => Some(prepared),
                _ => None,
            },
            |step| match *step {
                Step::Upload { op, into } => record_upload(list, op, into),
                Step::Copy { from, into, subresources } => record_copy(list, from, into, subresources),
            },
        )
    };
}

pub(super) unsafe fn record_upload(list: &ID3D12GraphicsCommandList, op: &Op, into: Option<&ID3D12Resource>) {
    let Some(into) = into else { return };
    match op {
        Op::GpuUpload { prepared, .. } => unsafe { detile_gpu::copy_targets(list, prepared, into) },
        Op::Upload { buffer, copies, .. } => {
            for &UploadCopy { subresource, z, footprint } in copies {
                #[cfg(test)]
                order_for_test::note(order_for_test::Sent::Upload {
                    into: order_for_test::which(into),
                    subresource,
                    size: [footprint.Footprint.Width, footprint.Footprint.Height, footprint.Footprint.RowPitch],
                });
                unsafe {
                    let to = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(into),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: subresource },
                    };
                    let from = D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(buffer),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
                    };
                    list.CopyTextureRegion(&to, 0, 0, z, &from, None);
                }
            }
        }
        Op::Copy { .. } | Op::Shows { .. } => {}
    }
}

pub(super) unsafe fn record_copy(
    list: &ID3D12GraphicsCommandList,
    from: &ID3D12Resource,
    into: &ID3D12Resource,
    subresources: &[(u32, u32)],
) {
    for &(source, destination) in subresources {
        #[cfg(test)]
        order_for_test::note(order_for_test::Sent::Copy {
            from: order_for_test::which(from),
            into: order_for_test::which(into),
            subresources: (source, destination),
        });
        unsafe {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(into),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: destination },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(from),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: source },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        }
    }
}

static TOLD: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

fn told(lists: usize, steps: usize, took: Duration) {
    let took = took.as_micros() as u64;
    TOLD[0].fetch_add(1, Relaxed);
    TOLD[1].fetch_add(lists as u64, Relaxed);
    TOLD[2].fetch_add(steps as u64, Relaxed);
    TOLD[3].fetch_add(took, Relaxed);
    TOLD[4].fetch_max(took, Relaxed);
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some(Instant::now());
    }
    let [sends, lists, steps, us, longest] = TOLD.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::info!(
        target: "coroq_gpu::host",
        "mip handles: {sends} sends of many new texture levels recorded by several threads since the last line: {steps} \
         copies in {lists} lists, {:.1} ms, the longest {:.2} ms (COROQ_LEVEL_LISTS)",
        us as f64 / 1e3,
        longest as f64 / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_more_for_every_so_many_copies() {
        for (steps, lists) in [(0, 1), (1, 1), (127, 1), (128, 2), (191, 2), (192, 3), (384, 6), (5_000, 6)] {
            assert_eq!(count_of(steps, LEAST_A_LIST), lists, "{steps} copies");
        }
    }

    #[test]
    fn the_parts_follow_each_other_and_leave_nothing_out() {
        for steps in 1..700_usize {
            let all: Vec<usize> = (0..steps).collect();
            for parts in 1..=MOST_LISTS.min(steps) {
                let each: Vec<&[usize]> = (0..parts).map(|at| part(&all, at, parts)).collect();
                assert_eq!(each.concat(), all);
                let (least, most) = (steps / parts, steps.div_ceil(parts));
                assert!(each.iter().all(|p| (least..=most).contains(&p.len())), "{steps} in {parts}");
            }
        }
    }

    #[test]
    fn only_a_yes_puts_it_on() {
        assert_eq!([None, Some("0"), Some(""), Some("1"), Some(" on ")].map(switch_on), [false, false, false, true, true]);
    }
}
