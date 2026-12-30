// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Error, Interface, Result};

use super::{root_signature_from_params, transition};

const SHOWN_MISMATCHES: usize = 8;

pub(crate) fn matches(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> Result<bool> {
    let mut support = D3D12_FEATURE_DATA_D3D12_OPTIONS4::default();
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS4,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )?;
    }
    if !support.Native16BitShaderOpsSupported.as_bool() {
        tracing::info!(matched = false, "half-float probe: no native 16-bit shader operations");
        return Ok(false);
    }
    let (shader, expected) = coroq_shader::emit::half_probe();
    let actual = match written(device, queue, &shader, expected.len()) {
        Ok(actual) => actual,
        Err(e) => {
            tracing::info!(matched = false, error = %e, "half-float probe: did not run");
            return Err(e);
        }
    };
    let matched = actual == expected;
    let shown: Vec<String> = actual
        .iter()
        .zip(&expected)
        .enumerate()
        .filter(|(_, (a, e))| a != e)
        .take(SHOWN_MISMATCHES)
        .map(|(i, (a, e))| format!("#{i}: {:#010x} {:#010x}, expected {:#010x} {:#010x}", a[0], a[1], e[0], e[1]))
        .collect();
    tracing::info!(
        matched,
        cases = expected.len(),
        mismatches = %shown.join("; "),
        "half-float probe: native conversions checked"
    );
    Ok(matched)
}

pub(super) fn written<const WORDS: usize>(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    shader: &[u8],
    count: usize,
) -> Result<Vec<[u32; WORDS]>> {
    let output = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: 0,
                RegisterSpace: coroq_shader::emit::ROOT_CBV_SPACE,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let root = root_signature_from_params(device, &[output])?;
    let pso: ID3D12PipelineState = unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: shader.as_ptr().cast(), BytecodeLength: shader.len() },
            ..Default::default()
        })?
    };
    read_back(device, queue, count, |list, written| {
        unsafe {
            list.SetPipelineState(&pso);
            list.SetComputeRootSignature(&root);
            list.SetComputeRootUnorderedAccessView(0, written);
            list.Dispatch(count as u32, 1, 1);
        }
        Ok((root, pso))
    })
}

pub(crate) fn read_back<const WORDS: usize, T>(
    device: &ID3D12Device,
    queue: &ID3D12CommandQueue,
    count: usize,
    record: impl FnOnce(&ID3D12GraphicsCommandList, u64) -> Result<T>,
) -> Result<Vec<[u32; WORDS]>> {
    let size = (count * size_of::<[u32; WORDS]>()) as u64;
    let written = buffer(
        device,
        size,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_STATE_COMMON,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    )?;
    let readback = buffer(
        device,
        size,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_STATE_COPY_DEST,
        D3D12_RESOURCE_FLAG_NONE,
    )?;
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let held = record(&list, written.GetGPUVirtualAddress())?;
        list.ResourceBarrier(&[transition(
            &written,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
        list.CopyBufferRegion(&readback, 0, &written, 0, size);
        list.Close()?;
        let lists = [Some(list.cast::<ID3D12CommandList>()?)];
        let sent = super::queue_lock::serial(|| {
            queue.ExecuteCommandLists(&lists);
            queue.Signal(&fence, 1)
        });
        if let Err(e) = sent {
            std::mem::forget((held, written, readback, allocator, list, lists, fence));
            return Err(e);
        }
        if fence.SetEventOnCompletion(1, HANDLE::default()).is_err() {
            while fence.GetCompletedValue() < 1 {
                std::thread::yield_now();
            }
        }
        device.GetDeviceRemovedReason()?;
        let mut mapped = std::ptr::null_mut();
        let range = D3D12_RANGE { Begin: 0, End: size as usize };
        readback.Map(0, Some(&range), Some(&mut mapped))?;
        if mapped.is_null() {
            readback.Unmap(0, Some(&D3D12_RANGE::default()));
            return Err(Error::empty());
        }
        let words = std::slice::from_raw_parts(mapped.cast::<[u32; WORDS]>(), count).to_vec();
        readback.Unmap(0, Some(&D3D12_RANGE::default()));
        Ok(words)
    }
}

pub(crate) fn buffer(
    device: &ID3D12Device,
    size: u64,
    kind: D3D12_HEAP_TYPE,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Result<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC { Flags: flags, ..crate::memory::alias_pool::buffer_desc(size) };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)? };
    made.ok_or_else(Error::empty)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::ID3D12InfoQueue;
    use windows::core::Interface;

    use crate::host::debug_layer;
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

    #[test]
    fn the_card_is_asked_without_a_word_from_the_debug_layer() {
        const NAME: &str = "the_card_is_asked_without_a_word_from_the_debug_layer";
        if !is_the_child() {
            for card in ["gtx1080ti", "rx6600"] {
                let run = a_process_for(module_path!(), NAME, true)
                    .envs([("COROQ_D3D12_DEBUG", "1"), ("COROQ_CARD_AS", card)])
                    .output()
                    .expect("a process");
                let said = String::from_utf8_lossy(&run.stdout);
                assert!(run.status.success() && said.contains("1 passed"), "{card}: {said}");
            }
            return;
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        if host.device.cast::<ID3D12InfoQueue>().is_err() {
            return println!("no debug layer on this PC");
        }
        host.log_messages();
        assert_eq!(debug_layer::messages(), 0, "messages of Direct3D's debug layer");
    }
}
