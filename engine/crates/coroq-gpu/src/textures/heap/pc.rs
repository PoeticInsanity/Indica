// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};
use windows::core::{HRESULT, Interface};

use super::ALLOCATOR;

unsafe extern "C" {
    fn coroq_d3d12ma_pc_pools(heaps: *mut c_void, block: u64) -> HRESULT;
    fn coroq_d3d12ma_pc_texture(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
    ) -> HRESULT;
    fn coroq_d3d12ma_pc_held(heaps: *mut c_void, count: *mut u64, held: *mut u64, textures: *mut u64, taken: *mut u64);
}

const BLOCK: u64 = 16 << 20;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = super::fast_search_for(std::env::var("COROQ_PC_TEXTURE_HEAPS").ok().as_deref());
        tracing::info!(
            on,
            heap_mb = BLOCK >> 20,
            "placed textures: those of 1 MB or less that find no room on the card are {} (COROQ_PC_TEXTURE_HEAPS=0: \
             each made alone)",
            if on {
                "placed close together in heaps they share in the PC's memory"
            } else {
                "each made alone in the PC's memory, on 64 KiB at least"
            }
        );
        on
    })
}

pub(super) fn open(allocator: *mut c_void) {
    if !on() {
        return;
    }
    if let Err(error) = unsafe { coroq_d3d12ma_pc_pools(allocator, BLOCK) }.ok() {
        tracing::warn!(%error, "placed textures: no pools for those in the PC's memory: each is made alone there");
    }
}

pub(super) fn texture(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<(ID3D12Resource, u64)> {
    let allocator = ALLOCATOR.get()?;
    let (mut texture, mut bytes) = (std::ptr::null_mut(), 0u64);
    let made =
        unsafe { coroq_d3d12ma_pc_texture(allocator.0, host.device.as_raw(), desc, state.0, &mut texture, &mut bytes) };
    (made.is_ok() && !texture.is_null()).then(|| (unsafe { ID3D12Resource::from_raw(texture) }, bytes))
}

pub(crate) fn held() -> [u64; 4] {
    let mut figures = [0u64; 4];
    if let Some(allocator) = ALLOCATOR.get() {
        let [count, held, textures, taken] = &mut figures;
        unsafe { coroq_d3d12ma_pc_held(allocator.0, count, held, textures, taken) };
    }
    figures
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_STATE_COMMON};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

    use super::super::{in_pc_for_test, is_in_pc, piece_of, texture};
    use super::*;
    use crate::memory::alias_pool::tiles::tests::{Card, every_word};
    use crate::memory::host_pools::streamed_in_pc;

    const SWITCH: &str = "COROQ_PC_TEXTURE_HEAPS";
    const KB: u64 = 1 << 10;

    fn square(side: u32) -> D3D12_RESOURCE_DESC {
        picture(side, side)
    }

    fn picture(width: u32, height: u32) -> D3D12_RESOURCE_DESC {
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        }
    }

    fn alone(host: &crate::host::Host, side: u32) -> u64 {
        unsafe { host.device.GetResourceAllocationInfo(0, &[square(side)]) }.SizeInBytes
    }

    fn made(host: &crate::host::Host, side: u32) -> ID3D12Resource {
        let desc = square(side);
        let texture = in_pc_for_test(|| texture(host, &desc, D3D12_RESOURCE_STATE_COMMON)).expect("a texture in the PC's memory");
        assert!(is_in_pc(&texture) && piece_of(&texture).is_none());
        texture
    }

    fn sixty_six(host: &crate::host::Host) -> Vec<ID3D12Resource> {
        (0..66).map(|i| made(host, if i < 60 { 16 } else { 256 })).collect()
    }

    fn side_by_side_with_their_pictures(host: &crate::host::Host) -> u64 {
        let textures = sixty_six(host);
        let [heaps, bytes, count, taken] = held();
        assert_eq!([heaps, bytes, count], [2, 2 * BLOCK, 66], "one heap for the small ones, one for the others");
        assert_eq!(streamed_in_pc(), taken);

        let large = made(host, 1024);
        assert_eq!(held(), [heaps, bytes, count, taken], "over 1 MB a texture has a heap of its own");
        assert!(streamed_in_pc() >= taken + (4 << 20));
        drop(large);

        let card = Card::new(host);
        let word = |i: usize| 0x0101_0101 * (i as u32 + 1);
        for (i, texture) in textures.iter().enumerate() {
            card.filled_in(host, (texture, 0), D3D12_RESOURCE_STATE_COMMON, word(i));
        }
        for (i, texture) in textures.iter().enumerate() {
            assert!(every_word(&card.read_in(host, (texture, 0), D3D12_RESOURCE_STATE_COMMON), word(i)), "texture {i}");
        }
        drop(textures);
        let [heaps, _, count, left] = held();
        assert!(heaps <= 2, "an empty heap of each kind at most");
        assert_eq!([count, left, streamed_in_pc()], [0; 3]);
        taken - 6 * alone(host, 256)
    }

    #[test]
    fn small_textures_share_heaps_in_the_pc_s_memory_and_keep_their_pictures() {
        let Ok(set) = std::env::var(SWITCH) else {
            for set in ["1", "0"] {
                let child = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", std::thread::current().name().unwrap()])
                    .envs([(SWITCH, set), ("COROQ_D3D12_WARP", "1")])
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&child.stdout);
                assert!(child.status.success() && said.contains("1 passed;"), "{said}{}", String::from_utf8_lossy(&child.stderr));
            }
            return;
        };
        crate::host::install_warp_or_say_why();
        let host = crate::host::host().expect("a device");
        if set == "0" {
            let _textures = sixty_six(host);
            assert_eq!(held(), [0; 4]);
            assert_eq!(streamed_in_pc(), 60 * alone(host, 16) + 6 * alone(host, 256));
        } else {
            assert_eq!(side_by_side_with_their_pictures(host), 60 * 4 * KB, "the small ones on 4 KiB each");
        }
    }

    #[test]
    #[ignore = "runs on the card of this PC"]
    fn this_pcs_card_keeps_the_pictures_of_textures_laid_closer_than_4_kib() {
        let host = crate::host::host().expect("a Direct3D 12 device");
        assert!(super::super::tight_tier(&host.device) > 0, "on 4 KiB: this card, its driver or the runtime (COROQ_TEST_RUNTIME)");
        let taken = side_by_side_with_their_pictures(host);
        println!("60 textures of 1 KiB in {} KiB, {} KiB made alone", taken / KB, 60 * alone(host, 16) / KB);
        assert!(taken < 60 * 4 * KB);
    }

    struct Dice(u64);

    impl Dice {
        fn under(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }

        fn wait(&mut self, mean_ms: f64) -> u64 {
            let part = (self.under(1 << 30) + 1) as f64 / (1u64 << 30) as f64;
            (-part.ln() * mean_ms) as u64
        }
    }

    #[test]
    #[ignore = "a measure, for Windows' software card: what the shared heaps hold beyond their textures, as textures come and go"]
    fn what_the_shared_heaps_hold_beyond_their_textures() {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;

        crate::host::install_warp_or_say_why();
        let host = crate::host::host().expect("a device");
        super::super::allocator(host).expect("an allocator");
        let state = D3D12_RESOURCE_STATE_COMMON;
        for (name, a_second, small_in_1000, stay_ms) in
            [("6 GB, a fast road", 2_700, 967, 5_400.0), ("6 GB, a city", 450, 967, 20_000.0), ("8 GB, a fast road", 60, 220, 5_400.0)]
        {
            let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
            let (mut live, mut ends) = (Vec::<Option<(ID3D12Resource, u64)>>::new(), BinaryHeap::<Reverse<(u64, usize)>>::new());
            let (mut open, mut alone, mut most, mut beyond, mut looks) = (Vec::new(), 0u64, [0u64; 4], 0u64, 0u64);
            for now in 0..90_000u64 {
                while ends.peek().is_some_and(|&Reverse((end, _))| end <= now) {
                    let Reverse((_, at)) = ends.pop().unwrap();
                    alone -= live[at].take().expect("a living texture").1;
                    open.push(at);
                }
                let due = (now + 1) * a_second / 1_000 - now * a_second / 1_000;
                for _ in 0..due {
                    let desc = if dice.under(1_000) < small_in_1000 {
                        square([16, 32, 32, 32, 64][dice.under(5) as usize])
                    } else {
                        picture(512, [128, 256, 384, 512][dice.under(4) as usize])
                    };
                    let whole = unsafe { host.device.GetResourceAllocationInfo(0, &[desc]) }.SizeInBytes;
                    let made = super::texture(host, &desc, state).expect("a texture in the shared heaps").0;
                    let mean = if dice.under(10) == 0 { stay_ms * 6.0 } else { stay_ms * 4.0 / 9.0 };
                    let at = open.pop().unwrap_or(live.len());
                    if at == live.len() {
                        live.push(None);
                    }
                    live[at] = Some((made, whole));
                    ends.push(Reverse((now + 1 + dice.wait(mean), at)));
                    alone += whole;
                }
                if now >= 30_000 && now.is_multiple_of(1_000) {
                    let [heaps, bytes, _, taken] = held();
                    looks += 1;
                    beyond += bytes - taken;
                    if bytes - taken > most[1] - most[2] || most[0] == 0 {
                        most = [heaps, bytes, taken, alone];
                    }
                }
            }
            let mb = |bytes: u64| bytes as f64 / (1u64 << 20) as f64;
            println!(
                "{name}: at the worst {} heaps, {:.0} MB held for {:.0} MB taken, {:.0} MB beyond; on average {:.0} MB beyond; \
                 the same textures made alone: {:.0} MB",
                most[0], mb(most[1]), mb(most[2]), mb(most[1] - most[2]), mb(beyond / looks), mb(most[3])
            );
            drop(live);
            assert_eq!(held()[2..], [0, 0]);
        }
    }
}
