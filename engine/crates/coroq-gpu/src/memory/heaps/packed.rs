// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use super::STEP;
use super::slabs::LARGEST;
use crate::submission::descriptor::host::VIEW_SLACK;

const GRAIN: u64 = 256;
const COMMITTED_GRAIN: u64 = 4 << 10;
pub(super) const USE_TIGHT_ALIGNMENT: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAGS(0x400);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    if let Some(&on) = ON.get() {
        return on;
    }
    let Some(host) = crate::host::host() else { return false };
    let value = std::env::var("COROQ_TIGHT_COPIES").ok();
    let asked = asked_for(value.as_deref(), crate::memory::card_budget::up_to_ten_gb());
    if !asked && value.is_none() && crate::memory::ballast::effective_size() == 0 {
        return false;
    }
    *ON.get_or_init(|| {
        let offered = asked && super::slabs::reuse_on() && offered(&host.device);
        tracing::info!(
            on = offered,
            "small copies: {} (COROQ_TIGHT_COPIES; 1: on every card that can, 0: on none, unset: on cards up to 10 GB)",
            if offered {
                "packed on 256 bytes, each with 4 KiB of zeros after it at the most"
            } else if asked {
                "each on 64 KiB: the card, its runtime or COROQ_COPY_SLAB_REUSE=0 does not let them closer"
            } else {
                "each on 64 KiB"
            }
        );
        offered
    })
}

fn asked_for(value: Option<&str>, up_to_ten_gb: bool) -> bool {
    match value.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => up_to_ten_gb,
    }
}

pub(super) fn offered(device: &ID3D12Device) -> bool {
    if crate::textures::heap::tight_tier(device) == 0 {
        return false;
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: packed(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | USE_TIGHT_ALIGNMENT,
        ..Default::default()
    };
    let told = unsafe { device.GetResourceAllocationInfo(0, &[desc]) };
    (1..=GRAIN).contains(&told.Alignment) && told.SizeInBytes <= desc.Width
}

pub(super) fn grain() -> u64 {
    if on() { GRAIN } else { STEP }
}

pub(crate) fn copy_width(len: u64) -> u64 {
    let whole = len.next_multiple_of(STEP);
    if whole <= LARGEST && on() { packed(len) } else { whole }
}

pub(crate) fn packed(len: u64) -> u64 {
    (len + VIEW_SLACK).next_multiple_of(GRAIN).min(len.next_multiple_of(STEP))
}

pub(crate) fn flags(at: u64, width: u64) -> D3D12_RESOURCE_FLAGS {
    if (at | width).is_multiple_of(STEP) || !on() { D3D12_RESOURCE_FLAG_NONE } else { USE_TIGHT_ALIGNMENT }
}

pub(crate) fn committed_bytes(desc: &D3D12_RESOURCE_DESC) -> u64 {
    let grain = if desc.Flags.contains(USE_TIGHT_ALIGNMENT) { COMMITTED_GRAIN } else { STEP };
    desc.Width.next_multiple_of(grain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_copy_has_the_zeros_a_view_may_run_into_and_never_more_than_64_kib_gave() {
        let lengths = [0, 1, 256, 4_096, 61_440, 61_441, 65_536, 65_537];
        assert_eq!(lengths.map(packed), [0, 4_352, 4_352, 8_192, 65_536, 65_536, 65_536, 69_888]);
        for len in 1..3 * STEP {
            let width = packed(len);
            assert!(width.is_multiple_of(GRAIN) && width >= len && width <= len.next_multiple_of(STEP));
            assert!(width >= len + VIEW_SLACK || width == len.next_multiple_of(STEP));
        }
    }

    #[test]
    fn only_a_card_of_ten_gigabytes_or_less_packs_them_unless_asked() {
        assert_eq!([true, false].map(|small| asked_for(None, small)), [true, false]);
        assert_eq!([true, false].map(|small| asked_for(Some(" 1 "), small)), [true; 2]);
        assert_eq!([true, false].map(|small| asked_for(Some("0"), small)), [false; 2]);
    }

    #[test]
    fn a_card_of_ten_gigabytes_or_less_lays_its_small_copies_side_by_side() {
        use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
        const NAME: &str = "a_card_of_ten_gigabytes_or_less_lays_its_small_copies_side_by_side";
        const LENGTHS: [u64; 4] = [2_000, 300, 9_000, 20_000];
        if !is_the_child() {
            let cards = that_are(|card| ["rtx2060", "rtx3070", "rx6700xt", "rtx5080"].contains(&card.word));
            assert_eq!(cards.len(), 4);
            for (card, said) in of_cards(&cards, module_path!(), NAME, &[]) {
                print!("{}: {said}", card.word);
                assert_eq!(said.contains("up to 10 GB: true"), !["rx6700xt", "rtx5080"].contains(&card.word));
            }
            return;
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the host");
        let copies = LENGTHS.map(|len| host.owned_copy_buffer(copy_width(len)).expect("a small copy"));
        let places = copies.each_ref().map(|copy| unsafe { copy.GetGPUVirtualAddress() });
        let (small, offered) = (crate::memory::card_budget::up_to_ten_gb(), offered(&host.device));
        println!("up to 10 GB: {small}, 256 bytes offered: {offered}, small copies packed: {}, at {places:x?}", on());
        assert_eq!(on(), small && offered);
        let taken = if on() { LENGTHS.map(packed) } else { [STEP; 4] };
        assert_eq!(super::super::slabs::SLABS.stats()[0], taken.iter().sum::<u64>());
    }

    #[test]
    fn a_buffer_of_its_own_counts_for_what_it_takes() {
        let mut desc = D3D12_RESOURCE_DESC { Width: 4_352, ..Default::default() };
        assert_eq!(committed_bytes(&desc), STEP);
        desc.Flags = USE_TIGHT_ALIGNMENT;
        assert_eq!(committed_bytes(&desc), 8 << 10);
    }
}
