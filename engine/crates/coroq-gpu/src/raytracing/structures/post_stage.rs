// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use super::SizeReadback;
use crate::host::vendor_profile::{self, Lever};
use crate::host::{Host, transition};
use crate::memory::host_pools::Pool;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let switch = Lever::RtStagePostBuild.switch();
        let on = vendor_profile::state_on(Lever::RtStagePostBuild, std::env::var(switch).ok().as_deref(), vendor_profile::card())
            == Some(true);
        tracing::info!(
            on,
            "host ray tracing: compacted sizes {} ({switch}: 1 on, 0 off; RDNA 2 cards by default)",
            if on {
                "written by the card into a buffer of its own memory, cleared on every run of the list, then copied \
                 into the buffer the processor reads"
            } else {
                "written by the card straight into the buffer the processor reads"
            }
        );
        on
    })
}

pub(super) struct Staging {
    buffer: ID3D12Resource,
    zeros: &'static ID3D12Resource,
}

pub(super) struct SizeQueries {
    pub(super) mapped: Arc<SizeReadback>,
    pub(super) staging: Option<Staging>,
}

impl SizeQueries {
    pub(super) fn gpu(&self) -> &ID3D12Resource {
        self.staging.as_ref().map_or(&self.mapped.resource, |s| &s.buffer)
    }

    pub(super) fn staged(&self) -> Option<&ID3D12Resource> {
        self.staging.as_ref().map(|s| &s.buffer)
    }

    pub(super) fn before(&self, list: &ID3D12GraphicsCommandList, slots: u32) -> D3D12_RESOURCE_BARRIER {
        let Some(staging) = &self.staging else {
            return transition(&self.mapped.resource, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        };
        let bytes = 8 * u64::from(slots);
        if bytes == 0 {
            return transition(&staging.buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        }
        for (offset, len) in chunks(bytes, crate::memory::shadow::ZEROS_LEN) {
            unsafe { list.CopyBufferRegion(&staging.buffer, offset, staging.zeros, 0, len) };
        }
        transition(&staging.buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)
    }

    pub(super) fn finish(&self, list: &ID3D12GraphicsCommandList, slots: u32, keep: impl Fn(&ID3D12Resource)) {
        keep(&self.mapped.resource);
        let Some(staging) = &self.staging else { return };
        keep(&staging.buffer);
        keep(staging.zeros);
        if slots > 0 {
            unsafe { list.CopyBufferRegion(&self.mapped.resource, 0, &staging.buffer, 0, 8 * u64::from(slots)) };
        }
    }
}

pub(super) fn chunks(bytes: u64, most: u64) -> impl Iterator<Item = (u64, u64)> {
    let most = most.max(8);
    (0..bytes.div_ceil(most)).map(move |n| {
        let offset = n * most;
        (offset, (bytes - offset).min(most))
    })
}

pub(super) fn make(host: &Host, bytes: u64) -> Option<(ID3D12Resource, *mut u8, Staging)> {
    let zeros = crate::memory::shadow::zeros_buffer()?;
    let buffer = host.uav_buffer(Pool::RayTracing, bytes)?;
    crate::host::name(&buffer, || "host ray tracing: compacted sizes, card side".into());
    let resource = host.read_back_buffer(Pool::RayTracing, bytes)?;
    let mut data = std::ptr::null_mut();
    unsafe { resource.Map(0, None, Some(&mut data)) }.ok()?;
    if data.is_null() {
        return None;
    }
    Some((resource, data.cast(), Staging { buffer, zeros }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clear_covers_the_published_prefix_in_pieces_of_the_zero_buffer() {
        let most = 0x1_0000;
        assert_eq!(chunks(0, most).count(), 0);
        assert_eq!(chunks(8, most).collect::<Vec<_>>(), [(0, 8)]);
        assert_eq!(chunks(most, most).collect::<Vec<_>>(), [(0, most)]);
        assert_eq!(chunks(most + 8, most).collect::<Vec<_>>(), [(0, most), (most, 8)]);
        let pieces: Vec<_> = chunks(3 * most + 16, most).collect();
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces.iter().map(|p| p.1).sum::<u64>(), 3 * most + 16);
        assert!(pieces.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0));
    }
}
