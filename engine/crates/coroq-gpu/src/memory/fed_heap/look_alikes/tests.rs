// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use super::*;
use crate::host::{Host, compile, root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::memory::host_pools::Pool;
use crate::submission::descriptor::host::HostHeap;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const READS_BY_ITSELF: &str = "
cbuffer Asked : register(b0) { uint low; uint high; };
ByteAddressBuffer directory : register(t0);
RWByteAddressBuffer told : register(u0);
RWByteAddressBuffer faults : register(u1);
RWByteAddressBuffer memory[1024] : register(u2);
[numthreads(1, 1, 1)]
void main()
{
    uint page = min((high & 0xFF) << 16 | low >> 16, 0x1FFFFF);
    uint2 entry = directory.Load2(page * 8);
    if (entry.x == 0)
        faults.Store((page % 4095 + 1) * 4, page);
    told.Store4(0, memory[entry.x].Load4(entry.y + (low & 0xFFFF)));
    told.Store(16, entry.x == 0);
}";

pub(in super::super) struct ByItself {
    host: &'static Host,
    views: HostHeap,
    layout: ID3D12RootSignature,
    program: ID3D12PipelineState,
    told: (ID3D12Resource, *const u32),
}

impl ByItself {
    pub(in super::super) fn new(host: &'static Host) -> Self {
        let copies = [D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            NumDescriptors: 1024,
            BaseShaderRegister: 2,
            ..Default::default()
        }];
        let table = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: copies.as_ptr() },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let parameters = [
            root_param_constants(0, 2),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 1),
            table,
        ];
        let layout = root_signature_from_params(&host.device, &parameters).expect("a root signature");
        let code = compile(READS_BY_ITSELF, s!("main"), s!("cs_5_1")).expect("the reading program");
        let program = unsafe {
            host.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&layout),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })
        };
        let (told, words) = host.shared_buffer(Pool::Bind, 32).expect("a buffer to tell in");
        Self {
            host,
            views: HostHeap::new(false, 2048).expect("a heap of views"),
            layout,
            program: program.expect("the reading program"),
            told: (told, words.cast_const().cast()),
        }
    }

    pub(in super::super) fn read(&self, address: u64) -> Option<[u32; 4]> {
        let list = self.host.new_list().expect("a list");
        let ready = by_address::ready(&list, &self.views, &[address], &[], false).expect("the memory's directory");
        let asked = [address as u32, (address >> 32) as u32];
        unsafe {
            list.list.SetDescriptorHeaps(&[Some(self.views.heap.clone())]);
            list.list.SetComputeRootSignature(&self.layout);
            list.list.SetPipelineState(&self.program);
            list.list.SetComputeRoot32BitConstants(0, 2, asked.as_ptr().cast(), 0);
            list.list.SetComputeRootShaderResourceView(1, ready.directory);
            list.list.SetComputeRootUnorderedAccessView(2, self.told.0.GetGPUVirtualAddress());
            list.list.SetComputeRootUnorderedAccessView(3, ready.faults);
            list.list.SetComputeRootDescriptorTable(4, self.views.gpu_handle(ready.base));
            list.list.Dispatch(1, 1, 1);
        }
        list.close();
        self.host.execute(&[&list]);
        assert!(crate::host::idle(), "the card is there");
        let told: [u32; 5] = std::array::from_fn(|n| unsafe { self.told.1.add(n).read_volatile() });
        let words = [told[0], told[1], told[2], told[3]];
        assert!(told[4] == 0 || words == [0; 4], "no copy of that page, and yet {words:x?}");
        (told[4] == 0).then_some(words)
    }
}

#[test]
fn what_lies_beside_two_words_stops_at_the_ends() {
    let words: Vec<u32> = (0..12).collect();
    let beside = |k: usize| around(words.len(), k, |k| words[k]);
    assert_eq!(beside(5), [vec![1, 2, 3, 4], vec![7, 8, 9, 10]]);
    assert_eq!(beside(0), [vec![], vec![2, 3, 4, 5]]);
    assert_eq!(beside(2), [vec![0, 1], vec![4, 5, 6, 7]]);
    assert_eq!(beside(9), [vec![5, 6, 7, 8], vec![11]]);
    assert_eq!(beside(10), [vec![6, 7, 8, 9], vec![]]);
}

#[test]
fn a_word_that_looks_like_an_address_is_told_with_its_place_and_its_neighbours() {
    if !is_the_child() {
        let name = "a_word_that_looks_like_an_address_is_told_with_its_place_and_its_neighbours";
        return in_a_process_of_its_own(module_path!(), name, false);
    }
    const CARD: usize = 0x242_0006_0000;
    let mut words = vec![0x11u32; 64];
    let at = words.as_ptr() as usize;
    let told = |from: usize, to: usize| in_what_is_told((at + from * WORD, at + to * WORD), Event::Material);
    told(0, 64);
    assert_eq!(found(), 0, "nothing lies on the card's side yet");
    BLOCK.set(0x2cb3_0000, CARD, 0xb60_0000);
    told(0, 64);
    assert_eq!(found(), 0);
    (words[21], words[22]) = (0x05b6_0000, 0x242);
    told(0, 21);
    told(0, 22);
    told(22, 64);
    assert_eq!(found(), 0, "each word alone");
    told(20, 64);
    in_what_was_read(at, &words);
    assert_eq!(found(), 2, "whatever its place, on 8 bytes or not");
    let looked = COUNTS[LOOKED].load(Relaxed);
    assert_eq!(looked, [63, 63, 20, 21, 41, 43, 63].iter().map(|words| words * WORD as u64).sum::<u64>());

    let beside = || around(64, 21, |k| words[k]);
    let lies = (Event::Material, (at + 14 * WORD, at + 30 * WORD));
    assert_eq!(
        seen(at + 21 * WORD, [words[21], words[22]], beside(), Some(lies)),
        format!(
            "the words 05b60000 00000242 look like 0x24205b60000, 0x32630000 into the heap (no part of the heap); they lie at \
             {0:#x}, {0:#x} into the heap (no part of the heap), 0x1c into a block or a table of a material of 0x40 bytes, \
             between [00000011, 00000011, 00000011, 00000011] and [00000011, 00000011, 00000011, 00000011]",
            at + 21 * WORD
        )
    );
    assert!(seen(at + 21 * WORD, [words[21], words[22]], beside(), None).contains(", read back from the card, between "));
}

#[test]
fn a_program_is_never_given_an_address_of_the_card_s_side() {
    if !is_the_child() {
        let name = "a_program_is_never_given_an_address_of_the_card_s_side";
        return in_a_process_of_its_own(module_path!(), name, false);
    }
    const TITLE: u64 = 0x2cb3_0000;
    const CARD: u64 = 0x242_0006_0000;
    const LEN: u64 = 0xb60_0000;
    let given = |address: u64| read_by_a_program(address);
    assert_eq!(given(CARD + 64), CARD + 64, "nothing lies on the card's side yet");
    BLOCK.set(TITLE as usize, CARD as usize, LEN as usize);
    for into in [0, 0x3f1_c29c, LEN - 1] {
        assert_eq!(given(CARD + into), TITLE + into);
        assert_eq!(given(TITLE + into), TITLE + into);
    }
    for outside in [0xd_c7e0_0000, CARD - 1, CARD + LEN, u64::MAX] {
        assert_eq!(given(outside), outside);
    }
    let told = [BROUGHT_BACK, OUT_OF_REACH].map(|count| COUNTS[count].load(Relaxed));
    assert_eq!(told, [3, 0], "one past what they reach is only told of once such a program ran");
    line();
}
