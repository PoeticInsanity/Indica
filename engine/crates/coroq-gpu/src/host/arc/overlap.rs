// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH;

use crate::host::HostList;
use crate::host::vendor_profile::{self, Lever};
use crate::submission::barriers::stages::{DISPATCHED, INDIRECT};
use crate::submission::draw::{Execution, find_signature};

const RECORD: u32 = size_of::<[u32; 3]>() as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Overlap {
    Off,
    Skinning,
    Phases,
    All,
}

thread_local! {
    static IN_SKINNING: Cell<bool> = const { Cell::new(false) };
}

static RECORDED: AtomicBool = AtomicBool::new(false);

fn asked_for(value: Option<&str>, card: (u32, u32)) -> Overlap {
    let named = |name: &str| value.is_some_and(|v| v.trim().eq_ignore_ascii_case(name));
    if named("all") {
        return Overlap::All;
    }
    if named("skinning") {
        return Overlap::Skinning;
    }
    match vendor_profile::state_on(Lever::ArcDispatchOverlap, value, card) {
        Some(true) => Overlap::Phases,
        _ => Overlap::Off,
    }
}

fn overlap() -> Overlap {
    static OVERLAP: OnceLock<Overlap> = OnceLock::new();
    *OVERLAP.get_or_init(|| {
        let value = std::env::var(Lever::ArcDispatchOverlap.switch()).ok();
        let overlap = asked_for(value.as_deref(), vendor_profile::card());
        tracing::info!(
            target: "coroq_gpu::host",
            ?overlap,
            "Arc dispatch overlap: the title's dispatches recorded as indirect ones, which an Intel card runs side \
             by side where it runs direct ones one by one (COROQ_ARC_DISPATCH_OVERLAP: those of the skinning and of \
             the ray-tracing structures on Intel cards, 1 on any card, 0 none, skinning the first alone, all every one)"
        );
        overlap
    })
}

fn goes_indirect(overlap: Overlap, in_skinning: bool, groups: [u32; 3]) -> bool {
    let chosen = match overlap {
        Overlap::Off => false,
        Overlap::Skinning | Overlap::Phases => in_skinning,
        Overlap::All => true,
    };
    chosen && !groups.contains(&0)
}

pub fn follows_skinning() -> bool {
    matches!(overlap(), Overlap::Skinning | Overlap::Phases)
}

pub fn skinning_alone() -> bool {
    overlap() == Overlap::Skinning
}

pub fn in_skinning(now: bool) -> bool {
    let before = IN_SKINNING.replace(now);
    if before != now {
        crate::tape::note(crate::tape::Hook::Skinning, &[u64::from(now)], &[]);
    }
    before
}

pub(crate) fn within_skinning() -> bool {
    IN_SKINNING.get()
}

pub(crate) fn dispatch(list: &HostList, groups: [u32; 3]) {
    if goes_indirect(overlap(), IN_SKINNING.get(), groups) && record(list, groups) {
        return;
    }
    let [x, y, z] = groups;
    list.list.dispatch_groups(x, y, z);
}

fn record(list: &HostList, groups: [u32; 3]) -> bool {
    if list.list.has_counterpart() {
        return false;
    }
    let Some(signature) = find_signature(D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH.0 as u32, RECORD) else {
        return false;
    };
    let Some((records, at, _, data)) = list.scratch_view_words(u64::from(RECORD)) else {
        return false;
    };
    unsafe { data.cast::<[u32; 3]>().write_unaligned(groups) };
    list.list.notes().next_call(DISPATCHED | INDIRECT);
    list.list.execute_indirect(false, signature, &records, None, Execution::once(at));
    if !RECORDED.load(Relaxed) && !RECORDED.swap(true, Relaxed) {
        tracing::info!(target: "coroq_gpu::host", ?groups, "Arc dispatch overlap: the first dispatch recorded as an indirect one");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA, pose};
    use crate::submission::barriers::{ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING, record_global};
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

    const CHILD: &str = "COROQ_TEST_DISPATCH_OVERLAP_CHILD";
    const CELLS: u32 = 16 << 10;
    const STEPS: u32 = 48;
    const ORDER: GlobalBarrier =
        GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
    const PROGRAM: &str = "
        cbuffer now : register(b0) { uint step; };
        RWByteAddressBuffer cells : register(u0);
        [numthreads(4, 2, 1)]
        void main(uint3 id : SV_DispatchThreadID) {
            uint at = 4 * (id.x + 32 * (id.y + 16 * id.z));
            cells.Store(at, cells.Load(at) * 5 + step * 7 + id.x + 1);
        }";

    #[test]
    fn two_phases_overlap_on_intel_alone_unless_a_switch_says_otherwise() {
        let cards = [(INTEL, 0xe20b), (INTEL, 0x56a0), (INTEL, 0x64a0), (AMD, 0x744c), (NVIDIA, 0x2c02), (0x1414, 0x8c)];
        for card in cards {
            let usual = if card.0 == INTEL { Overlap::Phases } else { Overlap::Off };
            for value in [None, Some(""), Some("auto")] {
                assert_eq!(asked_for(value, card), usual, "{value:?} on {card:x?}");
            }
            assert_eq!(asked_for(Some("0"), card), Overlap::Off, "{card:x?}");
            assert_eq!(asked_for(Some(" 1 "), card), Overlap::Phases, "{card:x?}");
            assert_eq!(asked_for(Some(" Skinning"), card), Overlap::Skinning, "{card:x?}");
            assert_eq!(asked_for(Some("All"), card), Overlap::All, "{card:x?}");
        }
    }

    #[test]
    fn an_empty_dispatch_and_one_outside_the_skinning_stay_direct() {
        for in_skinning in [false, true] {
            assert!(!goes_indirect(Overlap::Off, in_skinning, [5, 1, 1]));
            for phases in [Overlap::Skinning, Overlap::Phases] {
                assert_eq!(goes_indirect(phases, in_skinning, [5, 1, 1]), in_skinning);
            }
            assert!(goes_indirect(Overlap::All, in_skinning, [5, 1, 1]));
            for empty in [[0, 1, 1], [1, 0, 1], [1, 1, 0]] {
                assert!(!goes_indirect(Overlap::Phases, in_skinning, empty));
                assert!(!goes_indirect(Overlap::All, in_skinning, empty));
            }
        }
        assert!(!in_skinning(true));
        assert!(in_skinning(false));
    }

    fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(CELLS) * 4,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.expect("a buffer");
        made.expect("a buffer")
    }

    struct Bench {
        device: ID3D12Device,
        root: ID3D12RootSignature,
        program: ID3D12PipelineState,
    }

    impl Bench {
        fn new() -> Self {
            let device: ID3D12Device = crate::host::made().expect("a device").device.clone().into();
            let root = crate::host::root_signature_from_params(
                &device,
                &[
                    crate::host::root_param_constants(0, 1),
                    crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
                ],
            )
            .expect("a root signature");
            let code = crate::host::compile(PROGRAM, windows::core::s!("main"), windows::core::s!("cs_5_1")).expect("compiled");
            let program = unsafe {
                device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                    ..Default::default()
                })
            }
            .expect("a pipeline");
            Bench { device, root, program }
        }

        fn cells(&self, send: impl Fn(&HostList, [u32; 3])) -> (Vec<u32>, u64) {
            let cells = buffer(
                &self.device,
                D3D12_HEAP_TYPE_DEFAULT,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COMMON,
            );
            let read = buffer(&self.device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
            let list = crate::host::made().expect("a device").new_list().expect("a list");
            let (root, program, at) = (self.root.clone(), self.program.clone(), unsafe { cells.GetGPUVirtualAddress() });
            list.list.call(move |l| unsafe {
                l.SetComputeRootSignature(&root);
                l.SetPipelineState(&program);
                l.SetComputeRootUnorderedAccessView(1, at);
            });
            for step in 0..STEPS {
                list.list.set_compute_word(0, step, 0);
                send(&list, [step % 9, 1 + step % 8, 1 + step % 5]);
                list.list.call(|l| record_global(l, ORDER));
            }
            let taken = list.scratch_kept();
            let (from, to) = (cells.clone(), read.clone());
            list.list.call(move |l| unsafe {
                l.ResourceBarrier(&[crate::host::transition(
                    &from,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                l.CopyBufferRegion(&to, 0, &from, 0, u64::from(CELLS) * 4);
            });
            list.close();
            list.join_recording();
            unsafe {
                let queue: ID3D12CommandQueue =
                    self.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
                let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
                queue.ExecuteCommandLists(&[Some(list.list.direct_list())]);
                queue.Signal(&fence, 1).expect("a signal");
                fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
                let mut data = std::ptr::null_mut();
                read.Map(0, None, Some(&mut data)).expect("mapped");
                let values = std::slice::from_raw_parts(data.cast::<u32>(), CELLS as usize).to_vec();
                read.Unmap(0, None);
                (values, taken)
            }
        }
    }

    fn as_a_card_of(maker: &str) {
        let name = concat!(module_path!(), "::overlapped_dispatches_write_what_direct_ones_write");
        let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
            .env(CHILD, maker)
            .env(pose::SWITCH, maker)
            .env("COROQ_D3D12_WARP", "1")
            .env_remove(Lever::ArcDispatchOverlap.switch())
            .output()
            .expect("the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{maker}: {}\n{said}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn overlapped_dispatches_write_what_direct_ones_write() {
        let Ok(maker) = std::env::var(CHILD) else {
            return ["intel", "amd", "nvidia"].into_iter().for_each(as_a_card_of);
        };
        crate::host::install_warp();
        let bench = Bench::new();
        let (direct, taken) = bench.cells(|list, [x, y, z]| list.list.dispatch_groups(x, y, z));
        assert_eq!(taken, 0, "a direct dispatch takes no scratch memory");
        assert!(direct.iter().filter(|&&cell| cell != 0).count() > 1000);

        let intel = maker == "intel";
        assert_eq!((follows_skinning(), skinning_alone()), (intel, false));
        let (outside, taken) = bench.cells(dispatch);
        assert_eq!(outside, direct);
        assert_eq!((taken, RECORDED.load(Relaxed)), (0, false), "outside the skinning");

        let (skinned, taken) = bench.cells(|list, groups| {
            in_skinning(true);
            dispatch(list, groups);
            in_skinning(false);
        });
        assert_eq!(skinned, direct);
        assert_eq!((taken > 0, RECORDED.load(Relaxed)), (intel, intel), "in the skinning");

        let (empty, taken) = bench.cells(|list, [x, y, _]| {
            in_skinning(true);
            dispatch(list, [x, y, 0]);
            in_skinning(false);
        });
        assert!(empty.iter().all(|&cell| cell == 0));
        assert_eq!(taken, 0, "an empty dispatch");
    }
}
