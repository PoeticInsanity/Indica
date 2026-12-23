// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Device;

use crate::host::{card_as, igdext};

const SWITCH: &str = "COROQ_OPENED_CARD_HELD";

static HELD: Mutex<Option<ID3D12Device>> = Mutex::new(None);

pub(super) fn asked() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some();
    std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1")
        && !(set("COROQ_D3D12_DEBUG") || set("COROQ_PIX") || cfg!(feature = "aftermath"))
        && !igdext::asked()
        && card_as::sheet().is_none()
}

pub(in crate::host) fn hold(device: ID3D12Device) {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = Some(device);
}

pub(crate) fn let_go() -> bool {
    HELD.lock().unwrap_or_else(PoisonError::into_inner).take().is_some()
}
