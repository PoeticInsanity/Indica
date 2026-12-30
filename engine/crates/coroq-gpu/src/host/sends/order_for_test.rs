// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    Upload { into: usize, subresource: u32, size: [u32; 3] },
    Copy { from: usize, into: usize, subresources: (u32, u32) },
    View { slot: u64, texture: Option<usize> },
}

static SENT: Mutex<Option<Vec<Sent>>> = Mutex::new(None);

pub(crate) fn note(sent: Sent) {
    if let Some(all) = SENT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        all.push(sent);
    }
}

pub(crate) fn listen() {
    *SENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
}

pub(crate) fn heard() -> Vec<Sent> {
    SENT.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(std::mem::take).unwrap_or_default()
}

pub(super) fn which(resource: &ID3D12Resource) -> usize {
    resource.as_raw() as usize
}
