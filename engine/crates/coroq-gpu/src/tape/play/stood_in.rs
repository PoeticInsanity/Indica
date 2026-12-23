// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::card_as::parts;

const COMPUTE: &[u8] = include_bytes!("stood_in/compute.dxil");
const VERTEX: &[u8] = include_bytes!("../../host/card_as/programs/vertex.dxil");
const MESH: &[u8] = include_bytes!("../../host/card_as/programs/mesh.dxil");

static ON: AtomicBool = AtomicBool::new(false);

pub(super) fn from_now_on() {
    ON.store(true, Relaxed);
}

fn code(program: &'static [u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: program.as_ptr().cast(), BytecodeLength: program.len() }
}

pub(crate) fn compute(desc: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Option<ManuallyDrop<D3D12_COMPUTE_PIPELINE_STATE_DESC>> {
    ON.load(Relaxed).then(|| {
        let mut with = ManuallyDrop::new(unsafe { std::ptr::read(desc) });
        with.CS = code(COMPUTE);
        with
    })
}

pub(crate) fn graphics(desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Option<ManuallyDrop<D3D12_GRAPHICS_PIPELINE_STATE_DESC>> {
    ON.load(Relaxed).then(|| {
        let mut with = ManuallyDrop::new(unsafe { std::ptr::read(desc) });
        with.VS = code(VERTEX);
        [with.PS, with.DS, with.HS, with.GS] = [D3D12_SHADER_BYTECODE::default(); 4];
        if with.PrimitiveTopologyType == D3D12_PRIMITIVE_TOPOLOGY_TYPE_PATCH {
            with.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        }
        with
    })
}

pub(crate) struct Stream {
    _bytes: Vec<u64>,
    pub(crate) desc: D3D12_PIPELINE_STATE_STREAM_DESC,
}

pub(crate) fn stream(desc: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Option<Stream> {
    ON.load(Relaxed).then(|| {
        let mut bytes = vec![0u64; desc.SizeInBytes.div_ceil(size_of::<u64>())];
        let from = desc.pPipelineStateSubobjectStream.cast::<u8>().cast_const();
        unsafe { from.copy_to_nonoverlapping(bytes.as_mut_ptr().cast(), desc.SizeInBytes) };
        let desc = D3D12_PIPELINE_STATE_STREAM_DESC { pPipelineStateSubobjectStream: bytes.as_mut_ptr().cast(), ..*desc };
        for (kind, part) in unsafe { parts(&desc) } {
            let program = match kind {
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS => code(VERTEX),
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS => code(MESH),
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS => code(COMPUTE),
                D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
                | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
                | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
                | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
                | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS => D3D12_SHADER_BYTECODE::default(),
                _ => continue,
            };
            unsafe { part.cast::<D3D12_SHADER_BYTECODE>().write(program) };
        }
        Stream { _bytes: bytes, desc }
    })
}
