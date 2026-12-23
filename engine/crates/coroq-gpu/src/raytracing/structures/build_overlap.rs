// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::LazyLock;
use windows::Win32::Graphics::Direct3D12::*;

use super::{barriers_before, bottom_then_top_barrier, first_builds, note_bottom_then_top};
use crate::host::vendor_profile::{self, Lever};

pub(super) fn enabled() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| wanted(std::env::var("COROQ_RT_BUILD_OVERLAP").ok().as_deref()));
    *ON
}

fn wanted(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(super) fn max_batch() -> u32 {
    static MOST: LazyLock<u32> = LazyLock::new(|| {
        let (vendor, device) = vendor_profile::card();
        let most = batch_of(std::env::var("COROQ_RT_MAX_BATCH").ok().as_deref(), vendor_profile::rt_max_batch(vendor, device));
        tracing::info!(
            most,
            "host ray tracing: {} (COROQ_RT_MAX_BATCH: the most builds between two barriers, 0 no limit; 4 on RDNA 2 \
             cards by default)",
            if most == 0 {
                "the builds of a call wait on each other only where their memory meets or the level changes".to_owned()
            } else {
                format!("at most {most} builds of a call run side by side before a barrier")
            }
        );
        most
    });
    *MOST
}

fn batch_of(value: Option<&str>, default: u32) -> u32 {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

pub(super) fn order_position_copies() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let switch = Lever::RtOrderPositionCopies.switch();
        let on = vendor_profile::state_on(Lever::RtOrderPositionCopies, std::env::var(switch).ok().as_deref(), vendor_profile::card())
            == Some(true);
        tracing::info!(
            on,
            "host ray tracing: {} ({switch}: 1 on, 0 off; RDNA 2 cards by default)",
            if on {
                "the position copies of a build call finish behind a barrier before its first build"
            } else {
                "the builds of a call may start beside its position copies"
            }
        );
        on
    });
    *ON
}

pub(super) fn guest_bytes(at: u64, left: u64, all: &[u64], requested: u64, overlap: bool) -> u64 {
    if overlap {
        requested.min(left)
    } else {
        all.iter()
            .filter(|&&s| s > at)
            .min()
            .map_or(left, |&next| (next - at).min(left))
    }
}

#[derive(Clone, Copy)]
pub(super) enum Scratch {
    Guest { at: u64, gpu: u64 },
    Engine { offset: u64 },
}

pub(super) struct Build {
    pub(super) desc: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC,
    pub(super) job: usize,
    pub(super) slot: Option<u32>,
    pub(super) scratch: Scratch,
    pub(super) scratch_bytes: u64,
    pub(super) dest_bytes: u64,
}

#[derive(Default)]
struct Ranges(BTreeMap<u64, u64>);

impl Ranges {
    fn overlaps(&self, at: u64, bytes: u64) -> bool {
        bytes != 0
            && self
                .0
                .range(..at.saturating_add(bytes))
                .next_back()
                .is_some_and(|(_, &end)| end > at)
    }

    fn insert(&mut self, at: u64, bytes: u64) {
        if bytes != 0 {
            self.0.insert(at, at.saturating_add(bytes));
        }
    }
}

#[derive(Default)]
struct Writes {
    guest: Ranges,
    gpu: Ranges,
}

impl Writes {
    fn before(&mut self, build: &Build, wait: bool) -> bool {
        let scratch = build.desc.ScratchAccelerationStructureData;
        let dest = build.desc.DestAccelerationStructureData;
        let bytes = build.scratch_bytes;
        let overlap = !wait
            && (self.gpu.overlaps(dest, build.dest_bytes)
                || self.gpu.overlaps(scratch, bytes)
                || matches!(build.scratch, Scratch::Guest { at, .. } if self.guest.overlaps(at, bytes)));
        if wait || overlap {
            *self = Self::default();
        }
        if let Scratch::Guest { at, .. } = build.scratch {
            self.guest.insert(at, bytes);
        }
        self.gpu.insert(scratch, bytes);
        self.gpu.insert(dest, build.dest_bytes);
        overlap
    }
}

#[derive(Default)]
struct Run {
    builds: u32,
}

impl Run {
    fn full(&self, most: u32) -> bool {
        most != 0 && self.builds >= most
    }

    fn next(&mut self, waited: bool) {
        self.builds = if waited { 1 } else { self.builds + 1 };
    }
}

pub(super) unsafe fn record(
    list: &ID3D12GraphicsCommandList4,
    builds: &mut [Build],
    base: u64,
    post_gpu: u64,
    (overlap, most): (bool, u32),
    close: bool,
    (between, after): (&[D3D12_RESOURCE_BARRIER], &[D3D12_RESOURCE_BARRIER]),
) -> (u64, u64) {
    let waits = barriers_before(
        builds
            .iter()
            .map(|b| b.desc.Inputs.Type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL),
        bottom_then_top_barrier(),
    );
    let mut writes = (overlap && builds.len() > 1).then(Writes::default);
    let mut run = Run::default();
    let (mut count, mut limited) = (0, 0);
    for (build, wait) in builds.iter_mut().zip(waits) {
        build.desc.ScratchAccelerationStructureData = match build.scratch {
            Scratch::Guest { gpu, .. } => gpu,
            Scratch::Engine { offset } => base + offset,
        };
        let info =
            build.slot.map(
                |s| D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                    DestBuffer: post_gpu + 8 * u64::from(s),
                    InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
                },
            );
        let full = !wait && run.full(most);
        let extra = writes.as_mut().is_some_and(|w| w.before(build, wait || full));
        unsafe {
            if wait || extra || full {
                list.ResourceBarrier(between);
                if wait {
                    note_bottom_then_top();
                } else if full {
                    limited += 1;
                } else {
                    count += 1;
                }
            }
            first_builds::recorded(&build.desc.Inputs, || {
                list.BuildRaytracingAccelerationStructure(&build.desc, info.as_ref().map(std::slice::from_ref))
            });
        }
        run.next(wait || extra || full);
    }
    if close {
        unsafe { list.ResourceBarrier(after) };
    }
    (count, limited)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waits(most: u32, n: usize, hazards: &[usize]) -> Vec<bool> {
        let mut run = Run::default();
        (0..n)
            .map(|k| {
                let full = run.full(most);
                let waited = full || hazards.contains(&k);
                run.next(waited);
                waited
            })
            .collect()
    }

    #[test]
    fn a_limit_puts_a_barrier_after_each_full_run_of_builds() {
        for most in [0u32, 1, 4] {
            let shown = waits(most, 135, &[]);
            for (n, waited) in shown.iter().enumerate() {
                assert_eq!(*waited, most != 0 && n != 0 && n % most as usize == 0, "most {most}, build {n}");
            }
        }
    }

    #[test]
    fn a_hazard_barrier_starts_a_new_run() {
        assert_eq!(waits(2, 5, &[1]), [false, true, false, true, false]);
        assert_eq!(waits(4, 9, &[2]), [false, false, true, false, false, false, true, false, false]);
    }

    #[test]
    fn the_limit_reads_a_count_and_keeps_the_default_otherwise() {
        assert_eq!(batch_of(None, 4), 4);
        assert_eq!(batch_of(Some(" 8 "), 4), 8);
        assert_eq!(batch_of(Some("0"), 4), 0);
        assert_eq!(batch_of(Some("-1"), 4), 4);
        assert_eq!(batch_of(Some("auto"), 0), 0);
    }
}
