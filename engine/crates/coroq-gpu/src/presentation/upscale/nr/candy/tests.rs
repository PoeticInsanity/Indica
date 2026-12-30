// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of CandyFX pre-frame-generation processing as IndicaFX
// from Candy v1.5.1 (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy is the
// upstream project; Candy-LARP / LMB / larp-more-better v0.8.1 lineage and Beer by Foxhound
// attribution are retained from the Candy source. Road/frame-generation detail is wired
// through dlssfg::detail. Indica defaults keep the layer off; raw reflections come from Coroq's own Beer path.

use super::*;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_UNKNOWN,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory4};

fn buffer_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    }
}

type Failed = windows::core::Result<()>;

struct Bench {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: std::cell::Cell<u64>,
}

impl Bench {
    fn new() -> windows::core::Result<Bench> {
        // SAFETY: plain creation of host objects.
        unsafe {
            let factory = CreateDXGIFactory1::<IDXGIFactory4>()?;
            // The software adapter runs everywhere; COROQ_TEST_ADAPTER=0 takes the first card.
            let adapter: IDXGIAdapter = match std::env::var("COROQ_TEST_ADAPTER") {
                Ok(n) => factory.EnumAdapters(n.parse().unwrap())?,
                Err(_) => factory.EnumWarpAdapter()?,
            };
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
            let device = device.unwrap();
            let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(Bench { device, queue, fence, sent: Default::default() })
        }
    }

    fn run(&self, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Failed {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        // SAFETY: everything recorded outlives the blocking wait.
        unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList =
                self.device.CreateCommandList(0, kind, &allocator, None)?;
            record(&list);
            list.Close()?;
            self.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            self.sent.set(self.sent.get() + 1);
            self.queue.Signal(&self.fence, self.sent.get())?;
            self.fence.SetEventOnCompletion(self.sent.get(), Default::default())
        }
    }

    fn buffer(&self, bytes: u64, upload: bool) -> windows::core::Result<ID3D12Resource> {
        let (heap, state) = if upload {
            (D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ)
        } else {
            (D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST)
        };
        let mut made = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Flags: D3D12_RESOURCE_FLAG_NONE,
                    ..buffer_desc(bytes)
                },
                state,
                None,
                &mut made,
            )?;
        }
        Ok(made.unwrap())
    }

    fn texture(&self, [w, h]: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
        let mut made = None;
        // SAFETY: plain creation of a texture.
        unsafe {
            self.device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: u64::from(w),
                    Height: h,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                state,
                None,
                &mut made,
            )?;
        }
        Ok(made.unwrap())
    }

    fn copy(&self, list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, buffer: &ID3D12Resource, up: bool) {
        // SAFETY: both live until the list has run; the buffer was sized by `pitch`.
        unsafe {
            let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            self.device.GetCopyableFootprints(&texture.GetDesc(), 0, 1, 0, Some(&mut footprint), None, None, None);
            let flat = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            let image = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let (to, from) = if up { (&image, &flat) } else { (&flat, &image) };
            list.CopyTextureRegion(to, 0, 0, 0, from, None);
        }
    }

    /// A texture at shader read holding `texels`, row by row.
    fn filled<T: Copy>(&self, size: [u32; 2], format: DXGI_FORMAT, texels: &[T]) -> windows::core::Result<ID3D12Resource> {
        assert_eq!(texels.len(), size[0] as usize * size[1] as usize);
        let made = self.texture(size, format, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let row = size[0] as usize * size_of::<T>();
        let pitch = row.next_multiple_of(256);
        let buffer = self.buffer((pitch * size[1] as usize) as u64, true)?;
        // SAFETY: rows of `row` bytes inside a mapped buffer of `pitch` a row.
        unsafe {
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at))?;
            for (y, line) in texels.chunks_exact(size[0] as usize).enumerate() {
                std::ptr::copy_nonoverlapping(line.as_ptr().cast::<u8>(), at.cast::<u8>().add(y * pitch), row);
            }
            buffer.Unmap(0, None);
        }
        self.run(|list| {
            self.copy(list, &made, &buffer, true);
            // SAFETY: the texture is in the state it was made in.
            unsafe {
                list.ResourceBarrier(&[transition(&made, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            }
        })?;
        Ok(made)
    }

    /// What `pass` makes of the inputs, unquantized.
    fn graded(&self, pass: &Pass, inputs: [&ID3D12Resource; 3], neural: [Option<&ID3D12Resource>; 2], size: [u32; 2], constants: &Constants) -> windows::core::Result<Vec<[f32; 4]>> {
        self.graded_pair(pass, inputs, neural, size, constants).map(|p| p.0)
    }

    fn graded_pair(
        &self, pass: &Pass, inputs: [&ID3D12Resource; 3], neural: [Option<&ID3D12Resource>; 2],
        size: [u32; 2], constants: &Constants,
    ) -> windows::core::Result<(Vec<[f32; 4]>, Option<ID3D12Resource>)> {
        let uav = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let target = self.texture(size, DXGI_FORMAT_R32G32B32A32_FLOAT, uav)?;
        let light = (pass.writes == 2).then(|| self.texture(size, DXGI_FORMAT_R8G8_UNORM, uav)).transpose()?;
        let pitch = (size[0] as usize * 16).next_multiple_of(256);
        let buffer = self.buffer((pitch * size[1] as usize) as u64, false)?;
        self.run(|list| {
            let [picture, motion, history] = inputs;
            // SAFETY: the inputs rest at shader read; the wait in `run` keeps all alive.
            unsafe {
                let mut targets = vec![(&target, DXGI_FORMAT_R32G32B32A32_FLOAT)];
                if let Some(light) = &light {
                    targets.push((light, DXGI_FORMAT_R8G8_UNORM));
                }
                pass.dispatch_to(
                    list,
                    0,
                    [
                        Some((picture, picture.GetDesc().Format)),
                        neural[0].map(|made| (made, DXGI_FORMAT_R32G32B32A32_FLOAT)),
                        neural[1].map(|made| (made, made.GetDesc().Format)),
                        Some((motion, DXGI_FORMAT_R16G16_FLOAT)),
                        Some((history, DXGI_FORMAT_R8G8B8A8_UNORM)),
                    ],
                    &targets,
                    constants,
                    size,
                );
                list.ResourceBarrier(&[transition(&target, uav, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                if let Some(light) = &light {
                    list.ResourceBarrier(&[transition(light, uav, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
                }
            }
            self.copy(list, &target, &buffer, false);
        })?;
        let mut out = Vec::with_capacity((size[0] * size[1]) as usize);
        // SAFETY: rows of `size[0]` texels inside the mapped buffer.
        unsafe {
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at))?;
            for y in 0..size[1] as usize {
                out.extend_from_slice(std::slice::from_raw_parts(at.cast::<u8>().add(y * pitch).cast(), size[0] as usize));
            }
            buffer.Unmap(0, Some(&D3D12_RANGE::default()));
        }
        Ok((out, light))
    }
}

/// xorshift, 0 to 1.
fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / 16_777_216.0
}

fn half(v: f32) -> u16 {
    // Enough for the small whole and quarter steps used here.
    if v == 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    ((bits >> 16 & 0x8000) + ((bits >> 23 & 0xff) - 112 << 10) + (bits >> 13 & 0x3ff)) as u16
}

#[test]
#[ignore = "needs the original's sources: COROQ_CANDY_ORIGINAL=<…/crates/larp-gpu/src>"]
fn every_pixel_is_the_original_s() -> Failed {
    let bench = Bench::new()?;
    let folder = PathBuf::from(std::env::var_os("COROQ_CANDY_ORIGINAL").expect("COROQ_CANDY_ORIGINAL"));
    let original = ["transfer.hlsl", "dlss/nr/shader.hlsl", "candy_grade.hlsl"].map(|name| fs::read_to_string(folder.join(name)).unwrap()).join("\n");
    let whole = Pass::of(&bench.device, &original, READS, WORDS, VIEWS).unwrap();
    let local = grade_pass(&bench.device, SHADER).unwrap();
    let wide = Pass::of(&bench.device, WIDE_SHADER, READS, WORDS, VIEWS).unwrap();
    let mut seed = 0x9e37_79b9;
    // Both ring widths of `candy_grade` (the taller picture takes the wider).
    for size in [[97, 61], [64, 1800]] {
        let count = (size[0] * size[1]) as usize;
        // Flat, dark and noisy parts, hard edges and single bright pixels.
        let picture: Vec<[f32; 4]> = (0..count)
            .map(|i| {
                let (x, y) = (i as u32 % size[0], i as u32 / size[0]);
                let base = (x / 16) as f32 / 7.0 * if y / 12 % 3 == 0 { 0.08 } else { 1.0 };
                let grain = if y / 20 % 2 == 0 { 0.02 } else { 0.3 };
                let spark = if random(&mut seed) > 0.995 { 0.9 } else { 0.0 };
                let mut c = || (base + spark + grain * (random(&mut seed) - 0.5)).clamp(0.0, 1.0);
                [c(), c(), c(), 1.0]
            })
            .collect();
        let past: Vec<[u8; 4]> = picture
            .iter()
            .map(|p| p.map(|v| ((v + 0.02 * (random(&mut seed) - 0.5)).clamp(0.0, 1.0) * 255.0) as u8))
            .collect();
        let vectors: Vec<[u16; 2]> = (0..count)
            .map(|i| if i % 5 < 3 { [0; 2] } else { [half((i % 7) as f32 - 3.0), half((i % 4) as f32 * 0.25)] })
            .collect();
        let inputs = [
            &bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &picture)?,
            &bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vectors)?,
            &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &past)?,
        ];
        let srgb = |v: f32| if v < 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        let encoded: Vec<[f32; 4]> = picture.iter().map(|p| p.map(srgb)).collect();
        let proxies = [
            bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &picture)?,
            bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &encoded)?,
        ];
        let model: Vec<[f32; 4]> =
            picture.iter().map(|p| p.map(|v| (v + 0.2 * (random(&mut seed) - 0.5)).clamp(0.0, 1.0))).collect();
        let model = bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &model)?;
        let mut settings = vec![DEFAULT];
        // One spatial control at a time: each alone must still fetch the neighbours.
        for only in [10, 11, 16, 17, 19, 32] {
            let mut fx = DEFAULT;
            for (i, neutral) in [(10, 1.0), (11, 1.0), (16, 0.0), (17, 0.0), (19, 0.0), (32, 0.0)] {
                fx[i] = if i == only { neutral + 0.2 } else { neutral };
            }
            settings.push(fx);
        }
        for _ in 0..12 {
            settings.push(std::array::from_fn(|i| {
                clamped(i, random(&mut seed) * if i == 28 { 9500.0 } else { 1.5 })
            }));
        }
        for (n, mut fx) in settings.into_iter().enumerate() {
            fx[14] = 1.0;
            fx[NATURAL] = 0.0; // compare the original grade with no colour protection
            for (hdr, src_srgb, history_valid) in [(0, 1, 1), (0, 0, 0), (1, 0, 1)] {
                let constants = Constants {
                    mode: 2, hdr, src_srgb, steps: 0, src: size, work: size,
                    white: 203.0, max_ratio: MAX_RATIO, peak: 800.0, history_valid,
                    vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
                };
                let a = bench.graded(&whole, inputs, [None; 2], size, &constants)?;
                let grade = if hdr == 1 { &wide } else { &local };
                let b = bench.graded(grade, inputs, [None; 2], size, &constants)?;
                assert_ne!(a, picture, "the grade did nothing");
                assert!(a.iter().chain(&b).flatten().all(|v| v.is_finite()));
                let off = a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                // A hundredth of a 10-bit step: only the compiler's rounding.
                assert!(off < 1.0e-5, "{size:?}, settings {n}, hdr {hdr}: off by {off}");

                // On DLSS 5's picture: the original does it in the model's resolve, ours after it. HDR's proxy is not made here.
                if hdr == 1 {
                    continue;
                }
                let model = [&proxies[src_srgb as usize], &model];
                let at = |on: f32| {
                    let mut fx = fx;
                    fx[ENABLED] = on;
                    Constants { mode: 1, fx, ..constants }
                };
                let resolved = bench.graded(&whole, inputs, model.map(Some), size, &at(0.0))?;
                let resolved = bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &resolved)?;
                let a = bench.graded(&whole, inputs, model.map(Some), size, &at(1.0))?;
                let c = bench.graded(&local, inputs, [Some(&resolved), None], size, &at(1.0))?;
                assert_ne!(c, b, "DLSS 5's picture was not read");
                let off = a.iter().flatten().zip(c.iter().flatten()).map(|(a, c)| (a - c).abs()).fold(0.0, f32::max);
                // A tenth of an 8-bit step.
                assert!(off < 4.0e-4, "{size:?}, settings {n}, on DLSS 5: off by {off}");
            }
        }
    }
    Ok(())
}

#[test]
fn what_is_neutral_leaves_the_picture_and_the_defaults_sharpen_it() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    let size = [64, 64];
    let picture: Vec<[f32; 4]> = (0..size[0] * size[1])
        .map(|i| [if (i % 64 / 4 + i / 64 / 4) % 2 == 0 { 0.42 } else { 0.5 }; 3])
        .map(|[r, g, b]| [r, g, b, 1.0])
        .collect();
    let inputs = [
        &bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &picture)?,
        &bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; 4096])?,
        &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &vec![[0u8; 4]; 4096])?,
    ];
    let drawn = |fx| {
        let constants = Constants {
            mode: 2, hdr: 0, src_srgb: 0, steps: 0, src: size, work: size, white: 203.0, max_ratio: MAX_RATIO,
            peak: 800.0, history_valid: 0, vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
        };
        bench.graded(&pass, inputs, [None; 2], size, &constants)
    };
    let mut active = DEFAULT;
    active[ENABLED] = 1.0;
    let mut neutral = active;
    for (i, value) in [(16, 0.0), (17, 0.0), (18, 0.0), (19, 0.0), (23, 0.0), (24, 0.0), (27, 0.0), (29, 1.0), (32, 0.0), (33, 0.0)] {
        neutral[i] = value;
    }
    let far = |a: &[[f32; 4]]| a.iter().flatten().zip(picture.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(far(&drawn(neutral)?) < 1.0e-4);
    let spread = |a: &[[f32; 4]]| {
        let of = |f: fn(f32, f32) -> f32, from| a.iter().map(|p| p[1]).fold(from, f);
        of(f32::max, 0.0) - of(f32::min, 1.0)
    };
    let sharper = drawn(active)?;
    assert!(spread(&sharper) > spread(&picture) * 1.05, "{} {}", spread(&sharper), spread(&picture));
    Ok(())
}

#[test]
fn a_slope_loses_its_steps_and_what_is_drawn_stays() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    let size = [256, 512];
    let stored = |v: f32| (v * 255.0).round() / 255.0;
    // Left a dark sky: some steps from top to bottom. Right the same with a structure of two steps on it.
    for steps in [16.0, 8.0, 4.0] {
        let slope = |i: u32| (30.0 + steps * (i / 256) as f32 / 512.0) / 255.0;
        let mut seed = 0x9e37_79b9;
        let picture: Vec<[f32; 4]> = (0..size[0] * size[1])
            .map(|i| {
                let drawn = if i % 256 < 128 { 0.0 } else { 4.0 * (random(&mut seed) - 0.5) / 255.0 };
                let v = stored(slope(i) + drawn);
                [v, v, v, 1.0]
            })
            .collect();
        let count = picture.len();
        let inputs = [
            &bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &picture)?,
            &bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; count])?,
            &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &vec![[0u8; 4]; count])?,
        ];
        let drawn = |soft| {
            let mut fx = DEFAULT;
            fx[ENABLED] = 1.0;
            for (i, value) in [(16, 0.0), (17, 0.0), (18, 0.0), (19, 0.0), (23, 0.0), (24, 0.0), (27, 0.0), (29, 1.0), (32, 0.0), (33, 0.0), (SOFT, soft)] {
                fx[i] = value;
            }
            let constants = Constants {
                mode: 2, hdr: 0, src_srgb: 0, steps: 255, src: size, work: size, white: 203.0, max_ratio: MAX_RATIO,
                peak: 800.0, history_valid: 0, vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
            };
            bench.graded(&pass, inputs, [None; 2], size, &constants)
        };
        // What the eye makes of it: the mean of 16x8 pixels, in steps, against the slope before it was stored. Away from the borders.
        let far = |a: &[[f32; 4]]| {
            let mut most = 0.0f32;
            for y in (48..456).step_by(8) {
                for x in (0..80).step_by(16) {
                    let all = (0..128).map(|n| (y + n / 16) * 256 + x + n % 16);
                    let off: f32 = all.map(|i| stored(a[i as usize][1]) - slope(i)).sum();
                    most = most.max((off / 128.0 * 255.0).abs());
                }
            }
            most
        };
        let (plain, soft) = (drawn(0.0)?, drawn(1.0)?);
        println!("{steps}: {} of a step before, {} after", far(&plain), far(&soft));
        assert!(far(&plain) > 0.3 && far(&soft) < 0.6 * far(&plain), "{steps}: {} {}", far(&plain), far(&soft));
        let kept = (0..count).filter(|i| i % 256 >= 170).map(|i| (soft[i][1] - picture[i][1]).abs() * 255.0);
        let (moved, all) = kept.fold((0, 0), |(moved, all), off| (moved + usize::from(off > 0.52), all + 1));
        println!("{moved} of {all} of the structure changed by more than the half step");
        assert!(moved * 50 < all, "{moved} of {all}");
    }
    Ok(())
}

#[test]
fn a_failed_shader_is_not_compiled_again_on_the_next_picture() -> Failed {
    let bench = Bench::new()?;
    let mut slot = None;
    assert!(cached_pass(&mut slot, &bench.device, "invalid shader").is_err());
    assert!(cached_pass(&mut slot, &bench.device, SHADER).is_err());
    slot = None;
    assert!(cached_pass(&mut slot, &bench.device, SHADER).is_ok());
    Ok(())
}

#[test]
fn values_stay_in_their_bounds_and_it_is_off_until_asked() {
    assert_eq!(held(&ASKED)[ENABLED], 0.0);
    assert_eq!(DEFAULT[ENABLED], 0.0);
    assert_eq!(DEFAULT[SUN_MAP], 0.0);
    assert_eq!(DEFAULT[ROAD], 0.0);
    // Raw-reflection slots stay in the fixed shader array; they are no longer menu-driven.
    assert_eq!(DEFAULT[0], 0.0);
    assert_eq!(DEFAULT[3].to_bits(), 0.15_f32.to_bits());
    assert_eq!(DEFAULT[7], 0.0);
    assert_eq!(DEFAULT[38], 0.0);
    assert!((0..40).filter(|&i| ![5, 7, 15].contains(&i)).all(|i| clamped(i, DEFAULT[i]) == DEFAULT[i]));
    assert_eq!([clamped(16, 7.0), clamped(17, -7.0), clamped(28, 0.0), clamped(29, f32::NAN)], [1.0, -1.0, 3500.0, DEFAULT[29]]);
    // Without a picture of ours no motion vectors are asked for, and the layer allocates or compiles nothing until asked.
    assert_eq!(guide_epoch(), epoch());
    assert_eq!(standing(), Standing::Off);
    assert!(held(&GRADE).is_none() && held(&PASS).is_none() && held(&WIDE_PASS).is_none());
    assert!(!GUIDES.load(Relaxed));
}

#[test]
fn pictures_go_through_it_frame_by_frame_and_come_back_when_it_is_switched() {
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    let name = "pictures_go_through_it_frame_by_frame_and_come_back_when_it_is_switched";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let queue = unsafe { host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
    let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let bench = Bench { device: host.device.clone(), queue, fence, sent: Default::default() };
    let common = D3D12_RESOURCE_STATE_COMMON;
    let of = |size: [u32; 2]| {
        let texels: Vec<[u8; 4]> = (0..size[0] * size[1])
            .map(|i| if (i % size[0] / 4 + i / size[0] / 4) % 2 == 0 { [90, 100, 110, 255] } else { [120, 130, 140, 255] })
            .collect();
        let made = bench.filled(size, PROXY_FORMAT, &texels).expect("a picture");
        bench.run(|list| unsafe {
            list.ResourceBarrier(&[transition(&made, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, common)]);
        }).expect("a list");
        (HostTexture::own(made, common.0 as u32), texels)
    };
    let read = |picture: &HostTexture, size: [u32; 2]| {
        while held(&GRADE).as_mut().is_some_and(|g| g.state.reap() < g.state.sent) {
            std::thread::yield_now();
        }
        let pitch = (size[0] as usize * 4).next_multiple_of(256);
        let buffer = bench.buffer((pitch * size[1] as usize) as u64, false).expect("a buffer");
        bench.run(|list| bench.copy(list, &picture.texture, &buffer, false)).expect("a copy");
        let mut out: Vec<[u8; 4]> = Vec::new();
        unsafe {
            let mut at = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut at)).expect("mapped");
            for y in 0..size[1] as usize {
                out.extend_from_slice(std::slice::from_raw_parts(at.cast::<u8>().add(y * pitch).cast(), size[0] as usize));
            }
            buffer.Unmap(0, None);
        }
        out
    };
    let spread = |a: &[[u8; 4]]| a.iter().map(|p| p[1]).max().unwrap() - a.iter().map(|p| p[1]).min().unwrap();

    let small = [128, 96];
    let (shown, texels) = of(small);
    assert!(present(host, &shown, None, small, PROXY_FORMAT).is_none(), "off until asked");
    ask([(ENABLED, 1.0)]);
    let mut before = None;
    // More frames than there are descriptors.
    for n in 0..40 {
        let drawn = present(host, &shown, None, small, PROXY_FORMAT).unwrap_or_else(|| panic!("frame {n}: {:?}", standing()));
        assert!(drawn.after.is_none() && drawn.picture.texture != shown.texture);
        assert_ne!(before.replace(drawn.picture.texture.clone()), Some(drawn.picture.texture.clone()), "two take turns");
        if n % 13 == 0 {
            let graded = read(&drawn.picture, small);
            assert!(spread(&graded) > spread(&texels), "frame {n}: {} {}", spread(&graded), spread(&texels));
        }
    }
    assert_eq!(standing(), Standing::Active);

    // With an upscaler the title's motion vectors reach it under its own mark, and the picture before is used from then on.
    let present_of = |grade: &Mutex<Option<Grade>>| held(grade).as_ref().map(|g| (g.state.last_serial, g.state.gap));
    dlss::taken_for_test(dlss::DLSS);
    assert!(present(host, &shown, None, small, PROXY_FORMAT).is_some());
    assert_eq!((present_of(&GRADE), guide_epoch()), (Some((0, true)), u64::MAX));
    for serial in 1..4 {
        let depth = bench.filled(small, DXGI_FORMAT_R32_FLOAT, &vec![0.5f32; 128 * 96]).expect("depth");
        let vectors = bench.filled(small, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; 128 * 96]).expect("vectors");
        crate::presentation::framegen::dlssfg::submit_for_nr([depth, vectors], small, serial);
        assert!(present(host, &shown, None, small, PROXY_FORMAT).is_some());
        assert_eq!(present_of(&GRADE), Some((serial, false)));
    }

    // Another size, then off: the textures are let go of once the card is through.
    let large = [160, 90];
    let (wide, texels) = of(large);
    let settled = |shown, size| loop {
        if let Some(drawn) = present(host, shown, None, size, PROXY_FORMAT) {
            return drawn;
        }
        std::thread::yield_now();
    };
    assert!(spread(&read(&settled(&wide, large).picture, large)) > spread(&texels));
    ask([(ENABLED, 0.0)]);
    while held(&GRADE).is_some() {
        assert!(present(host, &wide, None, large, PROXY_FORMAT).is_none());
    }
    assert_eq!((standing(), guide_epoch()), (Standing::Off, epoch()));

    // DLSS 5 wanted but without a picture: the title's is graded, and the motion vectors stay the model's.
    ask([(ENABLED, 1.0)]);
    super::super::ask(true);
    let guides = |serial| {
        let depth = bench.filled(large, DXGI_FORMAT_R32_FLOAT, &vec![0.5f32; 160 * 90]).expect("depth");
        let vectors = bench.filled(large, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; 160 * 90]).expect("vectors");
        crate::presentation::framegen::dlssfg::submit_for_nr([depth, vectors], large, serial);
    };
    guides(10);
    assert!(present(host, &wide, None, large, PROXY_FORMAT).is_some());
    assert_eq!((standing(), guide_epoch()), (Standing::Active, epoch()));
    let theirs = crate::presentation::framegen::dlssfg::take_for_nr(epoch()).expect("the model's");

    // On its picture: the light is the model's, the hue the title's.
    let made: Vec<[u8; 4]> = texels.iter().map(|p| [p[0] + 90, p[1] + 40, p[2], 255]).collect();
    let made = bench.filled(large, PROXY_FORMAT, &made).expect("DLSS 5's picture");
    bench.run(|list| unsafe {
        list.ResourceBarrier(&[transition(&made, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, common)]);
    }).expect("a list");
    let made = Arc::new(HostTexture::own(made, common.0 as u32));
    let neural = |serial| {
        let guides = Some(NrInputs { serial, ..theirs.clone() });
        Some(Enhanced { picture: made.clone(), after: Some((bench.fence.clone(), bench.sent.get())), guides })
    };
    let title = read(&present(host, &wide, None, large, PROXY_FORMAT).expect("graded").picture, large);
    for serial in 11..51 {
        let drawn = present(host, &wide, neural(serial), large, PROXY_FORMAT).expect("a picture");
        assert!(drawn.after.is_none() && drawn.picture.texture != made.texture, "frame {serial}");
        assert_eq!(present_of(&GRADE), Some((serial, false)));
        if serial % 13 == 0 {
            let graded = read(&drawn.picture, large);
            assert!(graded.iter().all(|p| p[0] < p[1] && p[1] < p[2]), "frame {serial}: {:?}", graded[0]);
            assert!(graded.iter().zip(&title).all(|(now, was)| now[1] > was[1]), "frame {serial}: {:?} {:?}", graded[0], title[0]);
        }
    }

    // Switched off, DLSS 5's picture goes on as it came.
    ask([(ENABLED, 0.0)]);
    let kept = present(host, &wide, neural(60), large, PROXY_FORMAT).expect("DLSS 5's");
    assert!(kept.after.is_some() && kept.picture.texture == made.texture);
}

#[test]
fn skin_and_highlights_keep_their_colour_without_muting_the_sky() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    // Linear SDR patches. The warm patch is skin coloured, the blue patch has the same exposure.
    let size = [64, 16];
    let row = [[0.38, 0.22, 0.15, 0.75], [0.12, 0.26, 0.46, 0.75], [0.94, 0.86, 0.81, 0.75], [0.0, 0.0, 0.0, 0.75]];
    let picture: Vec<[f32; 4]> = (0..1024).map(|i| {
        match i {
            0..512 => row[i / 16 % 4],
            512..768 => [0.92, 0.23, 0.18, 0.75],
            // Yellow just below and above white at 1.2 gain.
            _ => {
                let v = if i % 2 == 0 { 0.87318 } else { 0.87338 };
                [v, v, 0.32, 0.75]
            }
        }
    }).collect();
    let inputs = [
        &bench.filled(size, DXGI_FORMAT_R32G32B32A32_FLOAT, &picture)?,
        &bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; 1024])?,
        &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &vec![[0u8; 4]; 1024])?,
    ];
    let run = |on, saturation, vibrance, gain| {
        let mut fx = DEFAULT;
        fx[ENABLED] = 1.0;
        for (i, v) in [
            (NATURAL, on), (8, gain), (9, gain), (16, 0.), (17, 0.), (18, 0.), (19, 0.), (23, 0.), (24, 0.),
            (26, saturation), (27, vibrance), (29, 1.), (32, 0.),
        ] {
            fx[i] = v;
        }
        let c = Constants { mode: 2, hdr: 0, src_srgb: 1, steps: 0, src: size, work: size, white: 203.0, max_ratio: MAX_RATIO,
            peak: 500.0, history_valid: 0, vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0 };
        bench.graded(&pass, inputs, [None; 2], size, &c)
    };
    let (a, b) = (run(0., 1.18, 0.55, 1.)?, run(1., 1.18, 0.55, 1.)?);
    let lin = |v: f32| if v < 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    for i in [8, 24, 40, 56] {
        let delta = |p: [f32; 4]| (lin(p[0]) - lin(p[2])).abs() - (picture[i][0] - picture[i][2]).abs();
        let y = |p: [f32; 4]| lin(p[0]) * 0.2126 + lin(p[1]) * 0.7152 + lin(p[2]) * 0.0722;
        println!("patch {i} added chroma {} -> {}, Y {} -> {}", delta(a[i]), delta(b[i]), y(a[i]), y(b[i]));
        assert_eq!(b[i][3], picture[i][3]);
        assert!((y(a[i]) - y(b[i])).abs() < 0.0001);
        if i == 8 || i == 40 {
            assert!(delta(b[i]) > 0.0 && delta(b[i]) < delta(a[i]) * 0.8);
        } else {
            assert_eq!(a[i], b[i]);
        }
    }
    let yellow = run(1., 1.18, 0.55, 1.2)?;
    assert!((yellow[900][2] - yellow[901][2]).abs() < 1.0 / 255.0, "blue must not jump at white");
    // A bright red sign would otherwise clip. Preserve source saturation and luma.
    assert!(a[600][0] >= 1.0 && b[600][0] < 1.0);
    assert!(lin(b[600][0]) > picture[600][0]);
    let y = |p: [f32; 4]| p[0] * 0.2126 + p[1] * 0.7152 + p[2] * 0.0722;
    assert!((y(b[600].map(lin)) - y(picture[600])).abs() < 0.0001);
    assert_eq!(run(0., 1., 0., 1.)?, run(1., 1., 0., 1.)?);
    assert_eq!(run(0., 0.8, 0., 1.)?, run(1., 0.8, 0., 1.)?);
    Ok(())
}

#[test]
fn shared_sdr_curve_matches_individual_samples_including_partial_tiles() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    let size = [257, 129];
    let count = (size[0] * size[1]) as usize;
    let picture: Vec<[u8; 4]> = (0..count).map(|i| [i as u8, (i / 9) as u8, (i * 13) as u8, 193]).collect();
    let inputs = [
        &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &picture)?,
        &bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vec![[0u16; 2]; count])?,
        &bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &picture)?,
    ];
    let run = |steps| {
        let mut fx = DEFAULT;
        fx[ENABLED] = 1.0;
        fx[SOFT] = 0.0;
        fx[NATURAL] = 1.0;
        let c = Constants {
            mode: 2, hdr: 0, src_srgb: 0, steps, src: size, work: size, white: 203.0, max_ratio: MAX_RATIO,
            peak: 500.0, history_valid: 1, vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
        };
        bench.graded(&pass, inputs, [None; 2], size, &c)
    };
    let (a, b) = (run(0)?, run(255)?);
    let error = a.iter().flatten().zip(b.iter().flatten()).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    println!("maximum SDR error in codes: {}", error * 255.0);
    assert!(a.iter().chain(&b).flatten().all(|v| v.is_finite()));
    assert!(error < 0.01 / 255.0);
    Ok(())
}

#[test]
fn short_glints_settle_but_lamps_lines_and_motion_survive() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    let size = [111, 63]; // both last thread groups are partial
    let at = |x: usize, y: usize| y * 111 + x;
    let count = 111 * 63;
    let dark = [76, 76, 76, 191u8];
    let lit = [230, 230, 230, 191u8];
    let mut scene = vec![dark; count];
    let mut motion = vec![[0u16; 2]; count];
    for (x, width, height) in [(16, 2, 1), (32, 2, 2), (48, 3, 3), (64, 18, 18), (90, 2, 2), (7, 4, 4), (97, 5, 5)] {
        for y in 16..16 + height {
            scene[at(x, y)..at(x + width, y)].fill(lit);
        }
    }
    for i in 0..31 {
        scene[at(i + 10, 44)] = lit;
        scene[at(i + 55, 30 + i)] = lit;
        scene[at(i + 31, 47 + i / 2)] = lit;
    }
    for y in 16..18 {
        for x in [1, 2, 20, 21, 33, 34, 46, 47] {
            scene[at(x, y + 16)] = lit;
        }
    }
    // A subpixel vector samples the dark neighbour of a steady point.
    motion[at(91, 16)][0] = half(0.5);
    scene[at(88, 34)] = lit;
    motion[at(88, 34)][0] = half(0.75);
    motion[at(20, 32)][0] = half(1.0);
    motion[at(33, 32)][0] = 0x7e00; // invalid must not pass as still
    motion[at(49, 32)][0] = half(4.0); // moving edge beside a stationary surface
    let picture = bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, &scene)?;
    let vectors = bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &motion)?;
    let mut fx = DEFAULT;
    fx[ENABLED] = 1.0;
    fx[SOFT] = 0.0;
    fx[NATURAL] = 1.0;
    let c = Constants {
        mode: 2, hdr: 0, src_srgb: 0, steps: 255, src: size, work: size,
        white: 203.0, max_ratio: MAX_RATIO, peak: 500.0, history_valid: 1,
        vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
    };
    let run = |history: &[[u8; 4]], params: Constants| -> windows::core::Result<Vec<[u8; 4]>> {
        let past = bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, history)?;
        let pixels = bench.graded(&pass, [&picture, &vectors, &past], [None; 2], size, &params)?;
        assert!(pixels.iter().flatten().all(|v| v.is_finite()));
        Ok(pixels.into_iter().map(|p| p.map(|x| (255.0 * x).round() as u8)).collect())
    };
    let mut past = vec![dark; count];
    let base = run(&past, Constants { history_valid: 0, ..c })?;
    for y in 16..18 {
        let row = at(90, y)..at(92, y);
        past[row.clone()].copy_from_slice(&base[row]); // history contains the graded light
    }
    past[at(88, 34)] = base[at(88, 34)];
    let first = run(&past, c)?;
    for (x, width, height) in [(16, 2, 1), (32, 2, 2), (48, 3, 3)] {
        for y in 16..16 + height {
            for i in at(x, y)..at(x + width, y) {
                assert!(first[i][0] > dark[0] && base[i][0].saturating_sub(first[i][0]) > 30,
                    "glint at {i}: {} vs {}", first[i][0], base[i][0]);
            }
        }
        assert_eq!(first[at(x - 1, 16)], base[at(x - 1, 16)]);
    }
    for (x, y) in [(64, 16), (72, 22), (22, 44), (68, 43), (90, 16), (88, 34), (91, 16), (1, 32), (20, 32), (33, 32), (46, 32)] {
        assert_eq!(first[at(x, y)], base[at(x, y)], "protected at {x},{y}");
    }
    for i in 0..31 {
        let index = at(i + 31, 47 + i / 2);
        assert_eq!(first[index], base[index], "shallow line at {i}");
    }
    for (x, width) in [(7, 4), (97, 5)] {
        for y in 16..16 + width {
            let row = at(x, y)..at(x + width, y);
            assert_eq!(first[row.clone()], base[row]);
        }
    }
    assert!(first.iter().all(|p| p[3] == 191));
    for setting in [32, 33] {
        let mut off = c;
        off.fx[setting] = 0.0;
        assert_eq!(run(&past, off)?[at(32, 16)], base[at(32, 16)]);
    }
    let jittered = run(&past, Constants { steady_vectors: 0.0, ..c })?;
    assert_eq!(jittered[at(32, 16)], base[at(32, 16)]);
    let mut held = first.clone();
    for _ in 0..4 {
        held = run(&held, c)?;
    }
    let after_gap = run(&vec![dark; count], c)?;
    for i in [at(16, 16), at(32, 16), at(49, 17)] {
        assert_eq!(after_gap[i], first[i]);
        assert!(held[i][0].abs_diff(base[i][0]) <= 1, "lamp {i} stayed dim");
    }
    Ok(())
}

// SDR values measured at (2304,1042) in the parking lot. Replay their contrast
// as an input fixture: these were screen values, not the game's raw colours.
#[test]
fn the_repeating_road_flash_dies_but_a_steady_light_returns() -> Failed {
    let bench = Bench::new()?;
    let pass = grade_pass(&bench.device, SHADER).unwrap();
    let size = [37, 27];
    let count = 37 * 27;
    let at = |x: usize, y: usize| y * 37 + x;
    let mut surface = vec![[75, 65, 53, 201u8]; count];
    let mut seed = 127u32;
    for px in &mut surface {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let y = 52 + ((seed >> 24) % 98) as u8;
        *px = [y + 10, y, y - 10, 201];
    }
    let before = [[83,83,149,149], [91,71,66,66], [73,63,73,79], [91,89,75,66]];
    let flash = [[71,148,215,195], [199,171,243,231], [221,242,227,232], [213,222,223,185]];
    let mut lit = surface.clone();
    for y in 0..4 {
        for x in 0..4 {
            let i = at(14+x, 10+y);
            let v = before[y][x];
            surface[i] = [v+10, v, v-10, 201];
            let f = flash[y][x];
            lit[i] = [f-4, f, f+5, 201];
        }
    }
    let mut fx = DEFAULT;
    fx[ENABLED] = 1.0;
    fx[NATURAL] = 1.0;
    let params = Constants {
        mode: 2, hdr: 0, src_srgb: 0, steps: 255, src: size, work: size,
        white: 203.0, max_ratio: MAX_RATIO, peak: 500.0, history_valid: 1,
        vectors_size: size, vectors_scale: [1.0; 2], fx, steady_vectors: 1.0,
    };
    // Feed the shader's own RG8 output into the next dispatch.
    let run = |current: &[[u8; 4]], past: &[[u8; 4]], raw: Option<&ID3D12Resource>, c: Constants, speed: f32|
        -> windows::core::Result<(Vec<[u8; 4]>, ID3D12Resource)> {
        let image = bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, current)?;
        let prior = bench.filled(size, DXGI_FORMAT_R8G8B8A8_UNORM, past)?;
        let motion = bench.filled(size, DXGI_FORMAT_R16G16_FLOAT, &vec![[half(speed), 0]; count])?;
        let (pixels, light) = bench.graded_pair(&pass, [&image, &motion, &prior], [None, raw], size, &c)?;
        let rgba = pixels.into_iter().map(|p| p.map(|x| (255.0 * x).round() as u8)).collect();
        Ok((rgba, light.unwrap()))
    };
    let cut = Constants { history_valid: 0, ..params };
    let (base, street) = run(&surface, &surface, None, cut, 0.)?;
    let (full, _) = run(&lit, &base, Some(&street), cut, 0.)?;
    let (first, bright) = run(&lit, &base, Some(&street), params, 0.)?;
    let (second, _) = run(&lit, &first, Some(&bright), params, 0.)?;
    let i = at(15, 12);
    println!("road G: before {}, unfiltered {}, one frame {}, two frames {}", base[i][1], full[i][1], first[i][1], second[i][1]);
    assert!(full[i][1] > 210 && first[i][1].abs_diff(base[i][1]) <= 12, "one-frame glint");
    for y in 10..14 {
        for x in 14..18 {
            let j = at(x,y);
            if full[j][1].saturating_sub(base[j][1]) >= 75 {
                assert!(first[j][1].abs_diff(base[j][1]) <= 20, "glint at {x},{y}: {} vs {}", first[j][1], base[j][1]);
                assert!(second[j][1].abs_diff(full[j][1]) <= 2, "steady light at {x},{y}");
            }
        }
    }
    assert!(first.iter().all(|p| p[3] == 201));
    let (dark_again, plain) = run(&surface, &first, Some(&bright), params, 0.)?;
    assert!(dark_again[i][1].abs_diff(base[i][1]) <= 2);
    let (again, _) = run(&lit, &dark_again, Some(&plain), params, 0.)?;
    assert!(again[i][1].abs_diff(base[i][1]) <= 12);
    let (moving, _) = run(&lit, &base, Some(&street), params, 2.)?;
    assert!(moving[i][1].abs_diff(full[i][1]) <= 2);
    for side in [6, 7, 9] {
        let mut lamp = surface.clone();
        for y in 10..10 + side {
            lamp[at(12, y)..at(12 + side, y)].fill([245, 245, 245, 201]);
        }
        let (on, _) = run(&lamp, &base, Some(&street), params, 0.)?;
        for y in 10..10 + side {
            assert!(on[at(12, y)..at(12 + side, y)].iter().all(|p| p[1] > 220), "dim core in {side} pixel lamp");
        }
    }
    // A neighbouring grain darkens by 24 codes between frames. The
    // filter must not mistake it for a moving particle and pass the flash.
    let mut noisy = lit.clone();
    for c in &mut noisy[at(11, 12)][..3] {
        *c -= 24;
    }
    let (quiet, _) = run(&noisy, &base, Some(&street), params, 0.)?;
    assert!(quiet[i][1].abs_diff(base[i][1]) <= 12);

    // A small light slides over static ground, but has no motion vector of its own.
    let spot = |x: usize| {
        let mut pixels = surface.clone();
        for y in 10..12 {
            pixels[at(x, y)..at(x + 2, y)].fill([245, 245, 245, 201]);
        }
        pixels
    };
    let (last, raw) = run(&spot(12), &base, Some(&street), params, 0.)?;
    let (next, _) = run(&spot(15), &last, Some(&raw), params, 0.)?;
    for y in 10..12 {
        assert!(next[at(15, y)..at(17, y)].iter().all(|p| p[1] > 220));
    }

    // Two neighbouring glints can trade places like a moving particle. Replay
    // displayed luma at (3366,1391), then repeat it at the same screen position.
    let sample = |values: [[u8; 6]; 3]| {
        let mut pixels = surface.clone();
        for (dy, row) in values.iter().enumerate() {
            for (dx, &v) in row.iter().enumerate() {
                pixels[at(14 + dx, 11 + dy)] = [v, v, v, 201];
            }
        }
        pixels
    };
    let road = sample([[65,66,66,59,59,60], [65,56,61,63,60,54], [74,82,77,73,67,63]]);
    let right = sample([[67,65,59,109,223,219], [67,53,56,108,221,220], [74,82,72,92,142,135]]);
    let left = sample([[198,235,237,140,53,61], [163,238,235,141,49,54], [68,87,95,70,66,66]]);
    let (ground, start) = run(&road, &road, None, cut, 0.)?;
    let (a, a_raw) = run(&right, &ground, Some(&start), params, 0.)?;
    let (b, b_raw) = run(&left, &a, Some(&a_raw), params, 0.)?;
    let (mut prev, mut raw) = run(&road, &b, Some(&b_raw), params, 0.)?;
    for _ in 0..29 {
        (prev, raw) = run(&road, &prev, Some(&raw), params, 0.)?;
    }
    let (c, c_raw) = run(&right, &prev, Some(&raw), params, 0.)?;
    let (repeat, d_raw) = run(&left, &c, Some(&c_raw), params, 0.)?;
    let (steady, _) = run(&left, &repeat, Some(&d_raw), params, 0.)?;
    let (unfiltered, _) = run(&left, &ground, None, cut, 0.)?;
    println!("adjacent G: base {}, first {}, repeat {}, steady {}", ground[i][1], b[i][1], repeat[i][1], steady[i][1]);
    assert!(repeat[i][1].abs_diff(ground[i][1]) <= 12, "repeated neighbouring glint");
    assert!(steady[i][1].abs_diff(unfiltered[i][1]) <= 2, "steady light after a glint");
    // A light turning on over two frames must reach its final level.
    let mut rising = road.clone();
    rising[i] = [145, 145, 145, 201];
    let (middle, middle_raw) = run(&rising, &ground, Some(&start), params, 0.)?;
    rising[i] = [225, 225, 225, 201];
    let (high, _) = run(&rising, &middle, Some(&middle_raw), params, 0.)?;
    let (target, _) = run(&rising, &ground, None, cut, 0.)?;
    assert!(high[i][1].abs_diff(target[i][1]) <= 2, "light ramp {} vs {}", high[i][1], target[i][1]);

    // A real spot crossing the marked location needs to stay visible too.
    let mut crossing = road.clone();
    for y in 11..13 {
        crossing[at(15, y)..at(17, y)].fill([245, 245, 245, 201]);
    }
    let (passing, _) = run(&crossing, &c, Some(&c_raw), params, 0.)?;
    assert!(passing[i][1] > 220, "moving spot on a marked pixel");

    // Repeat a smooth moving point with slightly different coverage.
    let mut moving_spot = crossing.clone();
    for (x, y, v) in [(15,11,245), (16,11,244), (15,12,243), (16,12,242)] {
        moving_spot[at(x,y)] = [v,v,v,201];
    }
    let (passing, _) = run(&moving_spot, &c, Some(&c_raw), params, 0.)?;
    assert!(passing[i][1] > 220, "moving gradient on marked ground");

    // A ramp or a steady centre with a noisy neighbour must be released
    // even on a previously marked pixel.
    rising[i] = [145,145,145,201];
    let (middle, middle_raw) = run(&rising, &prev, Some(&raw), params, 0.)?;
    rising[i] = [225,225,225,201];
    let (high, _) = run(&rising, &middle, Some(&middle_raw), params, 0.)?;
    assert!(high[i][1].abs_diff(target[i][1]) <= 2, "marked lamp ramp");
    let mut noisy_light = left.clone();
    noisy_light[at(16,12)] = [227,227,227,201];
    let (stays, _) = run(&noisy_light, &repeat, Some(&d_raw), params, 0.)?;
    assert!(stays[i][1].abs_diff(unfiltered[i][1]) <= 3, "noisy lamp neighbour");

    // Discard the screen-space classification on a cut or when the surface moves.
    for (state, speed) in [(cut, 0.), (params, 1.)] {
        let (reset, reset_raw) = run(&right, &prev, Some(&raw), state, speed)?;
        let (after, _) = run(&left, &reset, Some(&reset_raw), params, 0.)?;
        assert!(after[i][1] > 210, "stale glint after reset");
    }

    // A real particle retracing its path must not write a dark trail.
    // Repeated thin lines should also stay bright, including their ends.
    let mut trail = spot(15);
    for x in 7..26 {
        trail[at(x, x / 2 + 7)] = [245, 245, 245, 201];
        trail[at(x, 5)] = [245, 245, 245, 201];
    }
    let mut trail_prev = base.clone();
    let mut history = street.clone();
    for _ in 0..2 {
        let (start, start_raw) = run(&spot(12), &trail_prev, Some(&history), params, 0.)?;
        let (drawn, end_raw) = run(&trail, &start, Some(&start_raw), params, 0.)?;
        for (j, p) in trail.iter().enumerate() {
            if p[1] == 245 {
                assert!(drawn[j][1] > 220, "repeated point or line at {j}");
            }
        }
        (trail_prev, history) = run(&surface, &drawn, Some(&end_raw), params, 0.)?;
    }
    // Alternating highlights five pixels apart only touch the outer
    // ring. Compare successive passes, including a textured slanted line.
    let mut tracks = spot(15);
    for x in 7..29 {
        let j = at(x, 6 + x / 2);
        for channel in &mut tracks[j][..3] {
            *channel += 80;
        }
    }
    let mut last_point = base.clone();
    let mut previous = street.clone();
    let mut reference = Vec::new();
    for cycle in 0..3 {
        let (off, off_raw) = run(&spot(10), &last_point, Some(&previous), params, 0.)?;
        (last_point, previous) = run(&tracks, &off, Some(&off_raw), params, 0.)?;
        if cycle == 0 {
            reference = last_point.clone();
        } else {
            for j in 0..count {
                if tracks[j] != surface[j] {
                    assert!(last_point[j][1].abs_diff(reference[j][1]) <= 3, "alternating light at {j}");
                }
            }
        }
    }
    // With CandyFX off, a fixed point in the intersection cycled through
    // these displayed values. A single impulse test misses the bright tail.
    let samples = [95u8,96,208,94,97,95,93,96,93,184,236,218,109,94,93,96,
                   94,230,243,114,193,96,95,123,95,97,97,94,98,96,95,97];
    let mut stamp = surface.clone();
    let mut shown = base.clone();
    let mut history = street.clone();
    let mut ceiling = 0u8;
    for cycle in 0..3 {
        for &v in &samples {
            for (dx, dy, offset) in [(0,0,0), (1,0,4), (0,1,7), (1,1,9)] {
                let t = v - offset;
                stamp[at(15+dx, 12+dy)] = [t, t, t, 201];
            }
            (shown, history) = run(&stamp, &shown, Some(&history), params, 0.)?;
            if cycle == 2 {
                ceiling = ceiling.max(shown[i][1]);
            }
        }
    }
    let floor = shown[i][1];
    println!("recurrent cluster G: floor {floor}, peak {ceiling}");
    assert!(ceiling <= floor + 36, "multi-frame flash {floor} -> {ceiling}");
    let (on, light) = run(&lit, &shown, Some(&history), params, 0.)?;
    let (steady, _) = run(&lit, &on, Some(&light), params, 0.)?;
    assert!(steady[i][1].abs_diff(full[i][1]) <= 2, "lamp after a cluster");

    // A second visit after the marker has expired behaves like the first.
    for _ in 0..70 {
        (prev, raw) = run(&road, &prev, Some(&raw), params, 0.)?;
    }
    let (a, a_raw) = run(&right, &prev, Some(&raw), params, 0.)?;
    let (after, _) = run(&left, &a, Some(&a_raw), params, 0.)?;
    assert!(after[i][1] > 210, "expired glint");
    Ok(())
}
