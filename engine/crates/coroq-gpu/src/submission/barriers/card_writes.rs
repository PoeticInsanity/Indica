// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12GraphicsCommandList7};
use windows::core::Interface;

use super::{
    ACCESS_COMMON, ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier,
    SYNC_ALL, SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING, SYNC_COPY,
};

const SYNC_CLEAR_UAV: u32 = 0x8000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Before {
    Copies,
    Compute,
    Anything,
}

fn barrier(before: Before) -> GlobalBarrier {
    let (sync, access) = match before {
        Before::Copies => (SYNC_COPY, ACCESS_COPY_SOURCE | ACCESS_COPY_DEST),
        Before::Compute => (SYNC_COMPUTE_SHADING, ACCESS_SHADER_RESOURCE | ACCESS_UNORDERED_ACCESS),
        Before::Anything => (SYNC_ALL, ACCESS_COMMON),
    };
    GlobalBarrier {
        sync: [SYNC_ALL_SHADING | SYNC_CLEAR_UAV | SYNC_COPY, sync],
        access: [ACCESS_UNORDERED_ACCESS | ACCESS_COPY_DEST, access],
    }
}

#[track_caller]
pub(crate) fn finish(list: &ID3D12GraphicsCommandList, before: Before) {
    match list.cast::<ID3D12GraphicsCommandList7>() {
        Ok(list7) => super::issue_barriers(&list7, &[barrier(before)], &[]),
        Err(e) => crate::host::fail_hr(e.code(), format_args!("a host list is no ID3D12GraphicsCommandList7 ({e})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_shaders_and_copies_wrote_is_seen_by_what_follows() {
        for (before, sync, access) in [
            (Before::Copies, SYNC_COPY, ACCESS_COPY_SOURCE),
            (Before::Copies, SYNC_COPY, ACCESS_COPY_DEST),
            (Before::Compute, SYNC_COMPUTE_SHADING, ACCESS_SHADER_RESOURCE),
            (Before::Compute, SYNC_COMPUTE_SHADING, ACCESS_UNORDERED_ACCESS),
            (Before::Anything, SYNC_ALL, ACCESS_COMMON),
        ] {
            let b = barrier(before);
            assert!(b.legal_as_global(), "{before:?}");
            assert_eq!(b.sync[0], SYNC_ALL_SHADING | SYNC_CLEAR_UAV | SYNC_COPY);
            assert_eq!(b.access[0], ACCESS_UNORDERED_ACCESS | ACCESS_COPY_DEST);
            assert_eq!(b.sync[1] & sync, sync, "{before:?}");
            assert_eq!(b.access[1] & access, access, "{before:?}");
        }
    }
}
