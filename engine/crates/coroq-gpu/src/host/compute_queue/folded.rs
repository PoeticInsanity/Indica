// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATES, ID3D12Resource};

use crate::host::vendor_profile::{self, Lever};
use crate::submission::barriers::coalesce::Held;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let lever = Lever::FoldBarriers;
        vendor_profile::state(lever, std::env::var(lever.switch()).ok().as_deref(), vendor_profile::vendor()) == Some(true)
    })
}

const MOST: usize = 1024;

#[derive(Clone)]
pub(crate) enum Folded {
    Batch(Held),
    Transition(ID3D12Resource, D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES),
}

#[derive(Default)]
pub(crate) struct FoldLog {
    open: bool,
    items: Vec<Folded>,
}

impl FoldLog {
    pub(crate) fn begin(&mut self) {
        self.items.clear();
        self.open = on();
    }

    pub(crate) fn lose(&mut self) {
        self.open = false;
        self.items = Vec::new();
    }

    pub(crate) fn open(&self) -> bool {
        self.open
    }

    pub(crate) fn push(&mut self, item: Folded) {
        if !self.open {
            return;
        }
        if self.items.len() >= MOST {
            self.lose();
            return;
        }
        self.items.push(item);
    }

    pub(crate) fn items(&self) -> Option<&[Folded]> {
        (self.open && !self.items.is_empty()).then_some(&self.items[..])
    }
}
