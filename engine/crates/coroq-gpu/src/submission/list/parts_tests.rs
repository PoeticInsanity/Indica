// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};

use coroq_shader::RootType;
use coroq_shader::emit::{USER_GROUP_BASE, UserData};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use super::missing_tests::{EVERYTHING, program_with, title_buffer};
use super::*;
use crate::host::HostList;
use crate::memory::host_pools::Pool;
use crate::pipeline::Shader;
use crate::presentation::display::set_title_output;
use crate::submission::draw::Execution;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::indirect::{GROUPS_PER_PART, LAMP_FORMS, TILE_FORMS};
use crate::submission::queue::host_queues::GRAPHICS;

const SWITCH: &str = "COROQ_INDIRECT_SPLIT_TILE_FORMS";
pub(super) const DISPATCH: u32 = 2;
pub(super) const RECORD: u64 = 12;
const MOST_PARTS: u32 = 8;
const MARKS: usize = (MOST_PARTS * GROUPS_PER_PART) as usize + 1;
const UNREAD: u64 = 0x6000_0000_0000_0001;
pub(super) const WITHIN: u32 = 40_000;
const PAST: [u32; 2] = [77_400, 154_800];
const MANY_LAMPS: u32 = 400_000;
const FULL_HD: [u32; 2] = [1920, 1080];
pub(super) const WIDE: [u32; 2] = [3440, 1440];
const WIDEST: [u32; 2] = [7680, 2160];

struct Marked {
    marks: ID3D12Resource,
    records: ID3D12Resource,
    parts: u32,
}

type Marking = (ID3D12RootSignature, ID3D12PipelineState);

thread_local! {
    static MARKED: RefCell<Option<Marked>> = const { RefCell::new(None) };
    static MARKINGS: RefCell<HashMap<(u32, u32), Marking>> = RefCell::new(HashMap::new());
}

fn marking(param: u32, dword: u32) -> Marking {
    MARKINGS.with_borrow_mut(|made| made.entry((param, dword)).or_insert_with(|| new_marking(param, dword)).clone())
}

fn new_marking(param: u32, dword: u32) -> Marking {
    let device = &crate::host::host().expect("the host").device;
    let before: String = (0..param).map(|k| format!("SRV(t{k}), ")).collect();
    let (row, place) = (dword / 4, dword % 4);
    let source = format!(
        "cbuffer Words : register(b0) {{ uint4 words[{rows}]; }}
        RWStructuredBuffer<uint> marks : register(u0);
        [RootSignature(\"{before}RootConstants(num32BitConstants = {count}, b0), UAV(u0)\")]
        [numthreads(1, 1, 1)]
        void main(uint3 group : SV_GroupID) {{ InterlockedAdd(marks[group.x + words[{row}][{place}]], 1u); }}",
        rows = row + 1,
        count = (row + 1) * 4,
    );
    let code = crate::host::compile(&source, s!("main"), s!("cs_5_1")).expect("a program that marks its groups");
    let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, &code) }.expect("its signature");
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    let pipeline = unsafe { device.CreateComputePipelineState(&desc) }.expect("its pipeline");
    (root, pipeline)
}

pub(crate) fn mark_instead(
    list: &HostList,
    signature: &'static ID3D12CommandSignature,
    records: &ID3D12Resource,
    run: Execution,
) -> bool {
    MARKED.with_borrow_mut(|marked| {
        let Some(marked) = marked else { return false };
        let (at, part_of) = run.place_and_parts();
        let (param, dword, parts) = part_of.unwrap_or((0, 0, 1));
        let (root, pipeline) = marking(param, dword);
        let (from, to, bytes) = (records.clone(), marked.records.clone(), u64::from(parts) * RECORD);
        list.list7.global_barrier(EVERYTHING);
        list.list.call(move |l| unsafe { l.CopyBufferRegion(&to, 0, &from, at, bytes) });
        list.list7.global_barrier(EVERYTHING);
        let marks = unsafe { marked.marks.GetGPUVirtualAddress() };
        list.list.call(move |l| unsafe {
            l.SetComputeRootSignature(&root);
            l.SetPipelineState(&pipeline);
            l.SetComputeRoot32BitConstant(param, 0, dword);
            l.SetComputeRootUnorderedAccessView(param + 1, marks);
        });
        list.list.execute_indirect(false, signature, records, None, run);
        list.list7.global_barrier(EVERYTHING);
        marked.parts = parts;
        true
    })
}

pub(crate) fn pipeline(number: u64) -> This {
    let first_group = UserData { index: 0, slot: 0, root: RootType::Other(USER_GROUP_BASE), dword: 0 };
    Shader::pipeline_for_test(vec![program_with(number, vec![first_group])], None).expect("a pipeline")
}

pub(super) struct Title {
    allocator: This,
    pub(super) at: u64,
    marks: (ID3D12Resource, *mut u8),
}

impl Title {
    pub(super) fn new(counts: &[u32]) -> Title {
        let mut allocator: This = std::ptr::null();
        assert_eq!(create_allocator(std::ptr::null(), 0, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let host = crate::host::host().expect("the host");
        let marks = host.shared_buffer(Pool::Bind, MARKS as u64 * 4).expect("a buffer to mark");
        let title = Title { allocator, at: title_buffer(), marks };
        for (k, &groups) in counts.iter().enumerate() {
            unsafe { ((title.at + k as u64 * RECORD) as *mut [u32; 3]).write([groups, 1, 1]) };
        }
        title
    }

    pub(super) fn list(&self) -> This {
        let mut list: This = std::ptr::null();
        let made = create_list(std::ptr::null(), 0, 0, self.allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
        assert!(made == S_OK && !list.is_null());
        list
    }

    pub(super) fn run(&self, k: usize, number: u64) -> (Vec<[u32; 3]>, Vec<u32>) {
        let host = crate::host::host().expect("the host");
        let records = host.read_back_buffer(Pool::Bind, u64::from(MOST_PARTS) * RECORD).expect("a buffer to read");
        unsafe { self.marks.1.write_bytes(0, MARKS * 4) };
        MARKED.set(Some(Marked { marks: self.marks.0.clone(), records: records.clone(), parts: 0 }));
        let list = self.list();
        let program = pipeline(number);
        let at = self.at + k as u64 * RECORD;
        with_recording(list, |host, state| {
            state.set_pipeline(program);
            assert!(state.execute_indirect(host, (DISPATCH, RECORD as u32, 1), at, None, self.at));
        })
        .expect("a list that records");
        assert_eq!(close(list), S_OK);
        let (taken, order) = detach(&[list]);
        host.execute_late(taken, order, GRAPHICS, [0; 2]);
        let sent = crate::host::started();
        let since = Instant::now();
        while crate::host::finished() < sent {
            assert!(since.elapsed() < Duration::from_secs(60), "not landed");
            std::thread::sleep(Duration::from_millis(2));
        }
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
        let parts = MARKED.take().expect("the groups marked").parts as usize;
        let mut from = std::ptr::null_mut();
        let read = unsafe {
            records.Map(0, None, Some(&mut from)).expect("mapped");
            let read = std::slice::from_raw_parts(from.cast::<[u32; 3]>(), parts).to_vec();
            records.Unmap(0, None);
            read
        };
        (read, unsafe { std::slice::from_raw_parts(self.marks.1.cast::<u32>(), MARKS) }.to_vec())
    }
}

pub(super) fn in_parts(groups: u32, parts: u32) -> Vec<[u32; 3]> {
    (0..parts).map(|part| [groups.saturating_sub(part * GROUPS_PER_PART).min(GROUPS_PER_PART), 1, 1]).collect()
}

pub(super) fn once_each(marks: &[u32], groups: u32) -> bool {
    let (run, rest) = marks.split_at(groups as usize);
    run.iter().all(|&mark| mark == 1) && rest.iter().all(|&mark| mark == 0)
}

#[test]
fn every_group_of_the_light_lamp_and_hair_programs_runs_once_past_the_limit() {
    if !is_the_child() {
        for split in ["1", "0"] {
            in_a_process_with(
                module_path!(),
                "every_group_of_the_light_lamp_and_hair_programs_runs_once_past_the_limit",
                true,
                &[("COROQ_COMPILE_COMMIT_GUARD", "0"), (SWITCH, split)],
            );
        }
        return;
    }
    crate::host::install_warp();
    let split = std::env::var(SWITCH).as_deref() != Ok("0");
    let counts = [WITHIN, PAST[0], PAST[1], MANY_LAMPS];
    let title = Title::new(&counts);
    let number = |hash: &&str| u64::from_str_radix(hash, 16).expect("a number");
    let lamps = LAMP_FORMS.iter().map(|hash| (number(hash), true));
    let forms = lamps.chain(TILE_FORMS.iter().map(|hash| (number(hash), false)));

    set_title_output(WIDE);
    let whole = title.run(0, UNREAD);
    assert_eq!(whole.0, [[WITHIN, 1, 1]], "a program left whole reads the title's own numbers");
    assert!(once_each(&whole.1, WITHIN));
    for (number, at_any_size) in forms {
        if !split {
            assert!(title.run(0, number) == whole, "{number:016x}: whole, as before");
            continue;
        }
        set_title_output(FULL_HD);
        let small = title.run(0, number);
        if at_any_size {
            assert_eq!(small.0, in_parts(WITHIN, 4), "{number:016x}");
            assert!(small.1 == whole.1, "{number:016x}");
        } else {
            assert!(small == whole, "{number:016x}: whole where it cannot pass");
        }
        set_title_output(WIDE);
        for (k, &groups) in counts.iter().enumerate().take(3) {
            let (read, marks) = title.run(k, number);
            assert_eq!(read, in_parts(groups, 4), "{number:016x}, {groups} groups");
            assert!(once_each(&marks, groups), "{number:016x}, {groups} groups");
        }
    }
    if split {
        set_title_output(WIDEST);
        let (read, marks) = title.run(3, number(&LAMP_FORMS[0]));
        assert_eq!(read, in_parts(MANY_LAMPS, MOST_PARTS));
        assert!(once_each(&marks, MANY_LAMPS));
    }
}
