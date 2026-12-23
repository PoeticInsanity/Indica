// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const FOLDER: &str = "COROQ_COST_PROGRAMS";
const VALUES: usize = 64;
const PAIRS: usize = VALUES * VALUES;
const TERM: usize = VALUES;
const FACTOR: usize = VALUES + 1;
const FREE: usize = 256;
const ROWS: u64 = (FREE * size_of::<u32>()) as u64;

struct Program {
    pipeline: ID3D12PipelineState,
    root: ID3D12RootSignature,
}

struct Given {
    words: ID3D12Resource,
    views: ID3D12DescriptorHeap,
}

fn given() -> Vec<u32> {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 32) as u32
    };
    let edges = [
        0.0,
        f32::from_bits(1),
        f32::from_bits(0x007f_ffff),
        f32::MIN_POSITIVE,
        1e-20,
        0.5,
        1.0,
        3.0,
        1e20,
        f32::MAX,
        f32::INFINITY,
        f32::NAN,
    ];
    let mut all: Vec<u32> = edges.iter().flat_map(|v| [v.to_bits(), (-v).to_bits()]).collect();
    all.resize_with(VALUES, || {
        let word = next();
        (word & 0x807f_ffff) | (100 + (word >> 23) % 56) << 23
    });
    all.extend([0f32.to_bits(), 1f32.to_bits()]);
    all.resize(FREE, 0);
    all.resize_with(2 * FREE, || (0.25 + (next() >> 9) as f32 / 16_777_216.0).to_bits());
    all
}

fn flushed(v: f32) -> f32 {
    if v.is_subnormal() { 0f32.copysign(v) } else { v }
}

fn kept(a: f32, b: f32) -> f32 {
    if a == 0.0 || b == 0.0 { 0.0 } else { flushed(a * b) }
}

fn larger(a: f32, b: f32) -> f32 {
    let first = b.is_nan() || a > b || (a == b && b.is_sign_negative());
    if first { a } else { b }
}

fn smaller(a: f32, b: f32) -> f32 {
    -larger(-a, -b)
}

type Rule = fn(f32, f32) -> f32;

const RULES: [(&str, Rule); 5] = [
    ("pairs-max-", larger),
    ("pairs-min-", smaller),
    ("pairs-maxzero-", |a, _| larger(a, 0.0)),
    ("pairs-minzero-", |a, _| smaller(a, 0.0)),
    ("pairs-", kept),
];

fn apart(rule: Rule, given: &[u32], written: &[u32]) -> [usize; 2] {
    let mut count = [0; 2];
    let value = |bits: u32| flushed(f32::from_bits(bits));
    for (i, bits) in written.iter().enumerate() {
        let (want, got) = (rule(value(given[i / VALUES]), value(given[i % VALUES])), value(*bits));
        if want.to_bits() != got.to_bits() && !(want.is_nan() && got.is_nan()) {
            count[usize::from(want != got)] += 1;
        }
    }
    count
}

impl Bench {
    fn program(&self, code: &[u8]) -> Program {
        let root = unsafe { self.device.CreateRootSignature(0, code) }.unwrap_or_else(|_| self.root.clone());
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        Program { pipeline: unsafe { self.device.CreateComputePipelineState(&desc) }.expect("a pipeline"), root }
    }

    fn holding(&self, words: &[u32]) -> Given {
        let bytes = size_of_val(words) as u64;
        let [upload, made] = [D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_DEFAULT].map(|kind| buffer(&self.device, kind, bytes));
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(words.as_ptr(), mapped.cast(), words.len());
            upload.Unmap(0, None);
        }
        self.run(|l| unsafe { l.CopyBufferRegion(&made, 0, &upload, 0, bytes) });
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let views: ID3D12DescriptorHeap = unsafe {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: 4,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            };
            self.device.CreateDescriptorHeap(&desc).expect("a heap")
        };
        let view = |format, buffer| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: buffer },
        };
        let count = words.len() as u32;
        let rows = D3D12_BUFFER_SRV { NumElements: count / 4, ..Default::default() };
        let buffers = [
            (0, view(DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV { NumElements: count, Flags: D3D12_BUFFER_SRV_FLAG_RAW, ..Default::default() })),
            (2, view(DXGI_FORMAT_UNKNOWN, D3D12_BUFFER_SRV { StructureByteStride: 16, ..rows })),
            (3, view(DXGI_FORMAT_R32G32B32A32_FLOAT, rows)),
        ];
        unsafe {
            let constants = D3D12_CONSTANT_BUFFER_VIEW_DESC {
                BufferLocation: made.GetGPUVirtualAddress() + ROWS,
                SizeInBytes: ROWS as u32,
            };
            let first = views.GetCPUDescriptorHandleForHeapStart();
            let step = self.device.GetDescriptorHandleIncrementSize(kind) as usize;
            let place = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first.ptr + i * step };
            for (i, desc) in &buffers {
                self.device.CreateShaderResourceView(&made, Some(desc), place(*i));
            }
            self.device.CreateConstantBufferView(Some(&constants), place(1));
        }
        Given { words: made, views }
    }

    fn bound(&self, l: &ID3D12GraphicsCommandList7, program: &Program, from: &Given) {
        unsafe {
            let words = from.words.GetGPUVirtualAddress();
            l.SetDescriptorHeaps(&[Some(from.views.clone())]);
            l.SetComputeRootSignature(&program.root);
            l.SetComputeRoot32BitConstants(0, WORDS, [0u32; WORDS as usize].as_ptr().cast(), 0);
            l.SetComputeRootConstantBufferView(1, words + ROWS);
            l.SetComputeRootShaderResourceView(2, words);
            l.SetComputeRootShaderResourceView(3, words);
            l.SetComputeRootUnorderedAccessView(4, self.written.GetGPUVirtualAddress());
            l.SetPipelineState(&program.pipeline);
        }
    }

    fn pairs(&self, program: &Program, from: &Given) -> Vec<u32> {
        let bytes = (PAIRS * size_of::<u32>()) as u64;
        let read = buffer(&self.device, D3D12_HEAP_TYPE_READBACK, bytes);
        self.run(|l| unsafe {
            self.bound(l, program, from);
            l.Dispatch((PAIRS / 64) as u32, 1, 1);
            record_global(l, EVERYTHING);
            l.CopyBufferRegion(&read, 0, &self.written, 0, bytes);
        });
        let mut words = vec![0; PAIRS];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            read.Map(0, None, Some(&mut mapped)).expect("mapped");
            std::ptr::copy_nonoverlapping(mapped.cast(), words.as_mut_ptr(), PAIRS);
            read.Unmap(0, None);
        }
        words
    }

    fn screens(&self, program: &Program, from: &Given) -> f64 {
        self.warm();
        self.cost(&program.pipeline, self.size.items, &|l, i| unsafe {
            if i == 0 {
                self.bound(l, program, from);
            }
            l.Dispatch(PICTURE[0].div_ceil(8), PICTURE[1].div_ceil(8), 1);
        })
    }
}

#[test]
fn a_product_that_keeps_zero_is_told_from_the_plain_one() {
    let all = given();
    let made = |rule: Rule| -> Vec<u32> {
        (0..PAIRS).map(|i| rule(f32::from_bits(all[i / VALUES]), f32::from_bits(all[i % VALUES])).to_bits()).collect()
    };
    assert_eq!(all.len(), 2 * FREE);
    assert_eq!([all[TERM], all[FACTOR]], [0, 1f32.to_bits()]);
    assert_eq!(apart(kept, &all, &made(|a, b| kept(flushed(a), flushed(b)))), [0, 0]);
    let [signs, others] = apart(kept, &all, &made(|a, b| a * b));
    assert!(signs > 0 && others > 0, "{signs} {others}");
    let flushed_first = |a: f32, b: f32| {
        let (a, b) = (flushed(a), flushed(b));
        (if b == 0.0 { 0.0 } else { a }) * (if a == 0.0 { 0.0 } else { b })
    };
    let [signs, others] = apart(kept, &all, &made(flushed_first));
    assert!(signs > 0 && others == 0, "{signs} {others}");
}

#[test]
fn the_larger_and_the_smaller_tell_the_zeros_apart() {
    let zeros = [0f32, -0f32];
    for (a, b) in [(zeros[0], zeros[1]), (zeros[1], zeros[0])] {
        assert_eq!([larger(a, b), smaller(a, b)].map(f32::to_bits), zeros.map(f32::to_bits));
    }
    assert_eq!([larger(2.0, 1.0), larger(1.0, 2.0), smaller(2.0, 1.0), smaller(1.0, 2.0)], [2.0, 2.0, 1.0, 1.0]);
    for rule in [larger as Rule, smaller] {
        assert_eq!([rule(f32::NAN, 1.0), rule(1.0, f32::NAN)], [1.0, 1.0]);
        assert!(rule(f32::NAN, f32::NAN).is_nan());
    }
    let all = given();
    let either: Vec<u32> = (0..PAIRS)
        .map(|i| {
            let [a, b] = [all[i / VALUES], all[i % VALUES]].map(f32::from_bits);
            (if a > b || b.is_nan() { a } else { b }).to_bits()
        })
        .collect();
    let [signs, others] = apart(larger, &all, &either);
    assert!(signs > 0 && others == 0, "{signs} {others}");
}

#[test]
fn a_program_is_timed_and_its_products_are_read() {
    let _alone = crate::host::software_device_alone();
    let source = "
ByteAddressBuffer given : register(t0);
RWByteAddressBuffer written : register(u0);
[numthreads(64, 1, 1)]
void plain(uint id : SV_DispatchThreadID) {
    precise float r = asfloat(given.Load((id >> 6) * 4)) * asfloat(given.Load((id & 63) * 4));
    written.Store((id & 4095) * 4, asuint(r));
}
[numthreads(64, 1, 1)]
void guarded(uint id : SV_DispatchThreadID) {
    float2 v = float2(asfloat(given.Load((id >> 6) * 4)), asfloat(given.Load((id & 63) * 4)));
    precise float r = v.x == 0 || v.y == 0 ? 0 : v.x * v.y;
    written.Store((id & 4095) * 4, asuint(r));
}
cbuffer small : register(b0) { uint4 nothing[2]; };
cbuffer near : register(b1) { uint4 row[64]; };
[RootSignature(\"RootConstants(num32BitConstants = 8, b0), CBV(b1), SRV(t0), SRV(t1), UAV(u0)\")]
[numthreads(64, 1, 1)]
void constants(uint id : SV_DispatchThreadID) {
    written.Store((id & 4095) * 4, row[(id & 255) / 4 + nothing[0].x][id & 3]);
}
";
    let bench = Bench::new(device(None), Size { items: 1, lists: 1, runs: 1, warm: Duration::ZERO });
    let all = given();
    let from = bench.holding(&all);
    let [plain, guarded, constants] = [s!("plain"), s!("guarded"), s!("constants")]
        .map(|entry| bench.program(&compile(source, entry, s!("cs_5_1")).expect("a shader")));
    assert!(plain.root == bench.root && constants.root != bench.root);
    assert_eq!(bench.pairs(&constants, &from)[..FREE], all[FREE..]);
    assert_eq!(apart(kept, &all, &bench.pairs(&guarded, &from)), [0, 0]);
    let [signs, others] = apart(kept, &all, &bench.pairs(&plain, &from));
    assert!(signs > 0 && others > 0, "{signs} {others}");
    assert!(bench.screens(&plain, &from) > 0.0);
}

#[test]
#[ignore = "times the compute programs of the folder COROQ_COST_PROGRAMS on the card, run alone with --ignored --nocapture"]
fn what_the_programs_of_a_folder_cost_the_card() {
    let folder = std::env::var_os(FOLDER).expect("COROQ_COST_PROGRAMS names a folder");
    let mut files: Vec<std::path::PathBuf> =
        std::fs::read_dir(folder).expect("a folder").map(|entry| entry.expect("an entry").path()).collect();
    files.retain(|path| path.extension().is_some_and(|kind| kind == "dxil"));
    files.sort();
    let card = chosen();
    let items = if card == 0 { 16 } else { 4 };
    let bench = Bench::new(device(Some(card)), Size { items, lists: 4, runs: 9, warm: Duration::from_millis(150) });
    let all = given();
    let from = bench.holding(&all);
    for path in files {
        let name = path.file_stem().expect("a name").to_string_lossy().into_owned();
        let pipeline = bench.program(&std::fs::read(&path).expect("a program"));
        if let Some((_, rule)) = RULES.iter().find(|(start, _)| name.starts_with(start)) {
            let [signs, others] = apart(*rule, &all, &bench.pairs(&pipeline, &from));
            println!("{name}: {others} of {PAIRS} pairs apart from the console's rule, {signs} more by the sign of a zero alone");
        } else {
            println!("{name}: {:.1} us a screen of {}x{}", bench.screens(&pipeline, &from) / 1e3, PICTURE[0], PICTURE[1]);
        }
    }
}
