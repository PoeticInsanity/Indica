// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::D3D12_BARRIER_SYNC_PIXEL_SHADING;

use super::HostList;
use super::vendor_profile::{self, Lever};
use crate::pipeline::host::HostPipeline;
use crate::submission::barriers::{ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_VERTEX_SHADING};

const FIELD_PLANTS: &str = "b09233175cb86373";

const MESH_AND_PIXELS: u32 = SYNC_VERTEX_SHADING | D3D12_BARRIER_SYNC_PIXEL_SHADING.0 as u32;

const ONE_AT_A_TIME: GlobalBarrier =
    GlobalBarrier { sync: [MESH_AND_PIXELS; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };

static WAITED: AtomicBool = AtomicBool::new(false);

fn asked_for(value: Option<&str>, card: (u32, u32)) -> bool {
    vendor_profile::state_on(Lever::MeshOrder, value, card) == Some(true)
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var(Lever::MeshOrder.switch()).ok();
        let on = asked_for(value.as_deref(), vendor_profile::card());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "mesh order: each draw of the plants of the fields waits for the one before it \
             (COROQ_MESH_ORDER: on RX 7000 cards, 0 never, 1 on any card)"
        );
        on
    })
}

fn listed(mesh: Option<&str>) -> bool {
    mesh == Some(FIELD_PLANTS)
}

pub(crate) fn waits(p: &HostPipeline) -> bool {
    on() && listed(p.stages.first().map(|stage| stage.shader.hash.as_str()))
}

pub(crate) fn wait(list: &HostList) {
    list.list7.global_barrier(ONE_AT_A_TIME);
    if !WAITED.load(Relaxed) && !WAITED.swap(true, Relaxed) {
        tracing::info!(target: "coroq_gpu::host", "mesh order: the first draw that waits for the one before it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA, pose};
    use windows::Win32::Foundation::{HANDLE, RECT};
    use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

    const CHILD: &str = "COROQ_TEST_MESH_ORDER_CHILD";
    const SIDE: u32 = 8;
    const DRAWS: u32 = 24;
    const PROGRAM: &str = "
        cbuffer now : register(b0) { uint step; };
        RWByteAddressBuffer cells : register(u0);
        float4 corner(uint id : SV_VertexID) : SV_Position {
            return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, 0, 1);
        }
        void add(float4 at : SV_Position) {
            uint cell = 4 * (uint(at.x) + 8 * uint(at.y));
            cells.Store(cell, cells.Load(cell) * 5 + step * 7 + uint(at.x) + 1);
        }";

    #[test]
    fn the_plants_of_the_fields_are_drawn_one_after_the_other_on_rdna3_alone() {
        let cards = [(AMD, 0x744c), (AMD, 0x7480), (AMD, 0x73df), (AMD, 0x7550), (NVIDIA, 0x2c02), (INTEL, 0xe20b)];
        for card in cards {
            let rdna3 = matches!(card, (AMD, 0x744c | 0x7480));
            for value in [None, Some(""), Some("auto")] {
                assert_eq!(asked_for(value, card), rdna3, "{value:?} on {card:x?}");
            }
            assert!(!asked_for(Some("0"), card) && asked_for(Some(" 1 "), card), "{card:x?}");
        }
        assert!(listed(Some(FIELD_PLANTS)));
        assert!(!listed(Some("06a8af4c912176a2")) && !listed(None));
    }

    fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: u64::from(SIDE * SIDE) * 4,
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

    fn pipeline(device: &ID3D12Device, root: &ID3D12RootSignature) -> ID3D12PipelineState {
        use windows::core::s;
        let compiled = |entry, target| crate::host::compile(PROGRAM, entry, target).expect("compiled");
        let codes = [compiled(s!("corner"), s!("vs_5_1")), compiled(s!("add"), s!("ps_5_1"))];
        let [corner, add] =
            codes.each_ref().map(|c| D3D12_SHADER_BYTECODE { pShaderBytecode: c.as_ptr().cast(), BytecodeLength: c.len() });
        let desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(root) },
            VS: corner,
            PS: add,
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        unsafe { device.CreateGraphicsPipelineState(&desc) }.expect("a pipeline")
    }

    #[test]
    fn a_draw_that_waits_finds_what_the_one_before_it_wrote() {
        if std::env::var_os(CHILD).is_none() {
            let name = concat!(module_path!(), "::a_draw_that_waits_finds_what_the_one_before_it_wrote");
            let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
                .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env(pose::SWITCH, "amd:rdna3")
                .env("COROQ_D3D12_WARP", "1")
                .env_remove(Lever::MeshOrder.switch())
                .output()
                .expect("the test in a process of its own");
            let said = String::from_utf8_lossy(&output.stdout);
            let wrong = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{wrong}", output.status);
            return;
        }
        crate::host::install_warp();
        assert!(on());
        let device: ID3D12Device = crate::host::made().expect("a device").device.clone().into();
        let params =
            [crate::host::root_param_constants(0, 1), crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0)];
        let root = crate::host::root_signature_from_params(&device, &params).expect("a root signature");
        let program = pipeline(&device, &root);
        let writes = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let cells = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, writes, D3D12_RESOURCE_STATE_COMMON);
        let read = buffer(&device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let at = unsafe { cells.GetGPUVirtualAddress() };
        let (signature, state) = (root.clone(), program.clone());
        list.list.call(move |l| unsafe {
            let side = SIDE as f32;
            l.SetGraphicsRootSignature(&signature);
            l.SetPipelineState(&state);
            l.SetGraphicsRootUnorderedAccessView(1, at);
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: side, Height: side, MaxDepth: 1.0, ..Default::default() }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: SIDE as i32, bottom: SIDE as i32 }]);
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        });
        assert!(!WAITED.load(Relaxed));
        for step in 0..DRAWS {
            wait(&list);
            list.list.call(move |l| unsafe {
                l.SetGraphicsRoot32BitConstant(0, step, 0);
                l.DrawInstanced(3, 1, 0, 0);
            });
        }
        assert!(WAITED.load(Relaxed));
        let (from, to) = (cells.clone(), read.clone());
        list.list.call(move |l| unsafe {
            let states = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            l.ResourceBarrier(&[crate::host::transition(&from, states.0, states.1)]);
            l.CopyResource(&to, &from);
        });
        list.close();
        list.join_recording();
        let written = unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            queue.ExecuteCommandLists(&[Some(list.list.direct_list())]);
            queue.Signal(&fence, 1).expect("a signal");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
            let mut data = std::ptr::null_mut();
            read.Map(0, None, Some(&mut data)).expect("mapped");
            std::slice::from_raw_parts(data.cast::<u32>(), (SIDE * SIDE) as usize).to_vec()
        };
        for (n, &cell) in written.iter().enumerate() {
            let x = n as u32 % SIDE;
            let expected = (0..DRAWS).fold(0u32, |cell, step| cell.wrapping_mul(5).wrapping_add(step * 7 + x + 1));
            assert_eq!(cell, expected, "cell {n}");
        }
        drop((program, root));
    }
}
