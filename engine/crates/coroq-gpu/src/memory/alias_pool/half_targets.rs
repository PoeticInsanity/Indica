// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R11G11B10_FLOAT;

use super::One;
use super::blocks::{self, Block, Span};

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_from(std::env::var("COROQ_ALIAS_HALF_TARGETS").ok().as_deref());
        tracing::info!(
            on,
            "alias pool half-size targets: {} (COROQ_ALIAS_HALF_TARGETS)",
            if on {
                "each packed float target of half the size of another one is moved, once the pool is packed, to \
                 memory no other member overlaps; every other member stays where it was packed"
            } else {
                "off, such targets overlap other members as packed"
            }
        );
        on
    })
}

fn on_from(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn packed_target(d: &D3D12_RESOURCE_DESC) -> bool {
    d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && d.Format == DXGI_FORMAT_R11G11B10_FLOAT
        && d.Flags == (D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET)
        && d.MipLevels == 1
        && d.DepthOrArraySize == 1
}

fn half_target(one: &One, ones: &[One]) -> bool {
    let d = &one.desc;
    packed_target(d)
        && ones.iter().any(|o| {
            packed_target(&o.desc) && o.desc.Width == 2 * d.Width && u64::from(o.desc.Height) == 2 * u64::from(d.Height)
        })
}

pub(super) fn alone(ones: &[One]) -> Vec<usize> {
    (0..ones.len()).filter(|&i| half_target(&ones[i], ones)).collect()
}

fn apart(ones: &[One], alone: &[usize], most: u64, offsets: &mut [u64], placed: &mut Vec<Block>) -> usize {
    let mut moved = 0;
    for &i in alone {
        let one = &ones[i];
        let free = |there: &[Span], at: u64| there.iter().all(|&(from, to, j)| j == i || to <= at || from >= at + one.size);
        let Some(own) = placed.iter_mut().find(|b| b.there.iter().any(|p| p.2 == i)) else { continue };
        if free(&own.there, offsets[i]) {
            continue;
        }
        own.there.retain(|p| p.2 != i);
        let found = blocks::find(placed, one.heap, one.size, most, |_, there| {
            std::iter::once(0)
                .chain(there.iter().map(|p| p.1.next_multiple_of(one.alignment)))
                .filter(|&at| free(there, at))
                .min()
        });
        let (block, at) = found.unwrap_or((placed.len(), 0));
        blocks::put(placed, (block, at), one.heap, one.size, i);
        offsets[i] = at;
        moved += 1;
    }
    moved
}

pub(super) fn keep_apart(ones: &[One], most: u64, offsets: &mut [u64], placed: &mut Vec<Block>) {
    let alone = alone(ones);
    if alone.is_empty() {
        return;
    }
    let total = |placed: &[Block]| placed.iter().map(|b| super::heap_bytes(ones, &b.there).0).sum::<u64>();
    let before = total(placed);
    let moved = apart(ones, &alone, most, offsets, placed);
    tracing::info!(
        alone = alone.len(),
        moved,
        more_bytes = total(placed).saturating_sub(before),
        "alias pool: the half-size packed float targets overlap no other member (COROQ_ALIAS_HALF_TARGETS)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::PAGE;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32G32B32A32_FLOAT;

    fn target(n: usize, width: u64, height: u32, size: u64) -> One {
        One {
            address: n * PAGE,
            desc: D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: width,
                Height: height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R11G11B10_FLOAT,
                SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            },
            size,
            alignment: PAGE as u64,
            heap: 0,
            start: None,
        }
    }

    #[test]
    fn half_size_packed_targets_overlap_nothing_and_the_rest_stays() {
        let p = PAGE as u64;
        let full = target(0, 1712, 960, 4 * p);
        let half = target(1, 856, 480, p);
        let other = target(2, 854, 480, p);
        let mut wide = target(3, 856, 480, p);
        wide.desc.Format = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let mut read = target(4, 856, 480, p);
        read.desc.Flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let second = target(5, 856, 480, p);
        let ones = [full, half, other, wide, read, second];
        let is: Vec<bool> = ones.iter().map(|o| half_target(o, &ones)).collect();
        assert_eq!(is, [false, true, false, false, false, true]);
        assert!(!half_target(&ones[1], &ones[1..]));

        let mut offsets = vec![0u64; ones.len()];
        let one_block = |there: Vec<Span>| vec![Block { class: 0, there }];
        let mut placed = one_block(ones.iter().enumerate().map(|(i, o)| (0, o.size, i)).collect());
        assert_eq!(apart(&ones, &[1, 5], u64::MAX, &mut offsets, &mut placed), 2);
        assert_eq!(offsets, [0, 4 * p, 0, 0, 0, 5 * p]);
        assert_eq!(apart(&ones, &[1, 5], u64::MAX, &mut offsets, &mut placed), 0);

        let mut offsets = vec![0, 2 * p, 6 * p, 2 * p, 2 * p, 8 * p];
        let mut placed = one_block(vec![
            (0, 4 * p, 0),
            (2 * p, 3 * p, 1),
            (6 * p, 7 * p, 2),
            (2 * p, 3 * p, 3),
            (2 * p, 3 * p, 4),
            (8 * p, 9 * p, 5),
        ]);
        assert_eq!(apart(&ones, &[1, 5], u64::MAX, &mut offsets, &mut placed), 1);
        assert_eq!(offsets, [0, 4 * p, 6 * p, 2 * p, 2 * p, 8 * p]);

        let mut offsets = vec![0u64; ones.len()];
        let mut placed = one_block(ones.iter().enumerate().map(|(i, o)| (0, o.size, i)).collect());
        assert_eq!(apart(&ones, &[1, 5], 5 * p, &mut offsets, &mut placed), 2);
        assert_eq!(offsets, [0, 4 * p, 0, 0, 0, 0]);
        assert_eq!(blocks::block_of(&placed, ones.len()), [0, 0, 0, 0, 0, 1]);
    }
}
