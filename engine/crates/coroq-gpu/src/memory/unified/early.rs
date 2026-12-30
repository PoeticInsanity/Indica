// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Heap;
use windows::core::Error;

use super::slabs::{Section, View};

const MOST: usize = 512 << 20;

pub(crate) struct Early {
    pub(crate) heap: ID3D12Heap,
    _whole: View,
}

static OPENED: Mutex<BTreeMap<usize, Arc<Early>>> = Mutex::new(BTreeMap::new());

fn held() -> MutexGuard<'static, BTreeMap<usize, Arc<Early>>> {
    OPENED.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn open(section: &Section, len: usize) {
    if len > MOST {
        tracing::info!(mb = len >> 20, "the title's memory: a piece this large is not opened to the card");
        return;
    }
    let began = Instant::now();
    let opened = section.seen(0, len).ok_or_else(Error::from_thread).and_then(|whole| {
        let heap = whole.opened(len as u64)?;
        Ok(Early { heap, _whole: whole })
    });
    match opened {
        Ok(early) => {
            tracing::info!(
                mb = len >> 20,
                ms = began.elapsed().as_secs_f64() * 1e3,
                "the title's memory: a piece opened to the card before the title has it"
            );
            held().insert(section.number(), Arc::new(early));
        }
        Err(error) => {
            tracing::warn!(%error, mb = len >> 20, "the title's memory: the host would not open a piece to the card")
        }
    }
}

pub(crate) fn of(section: usize) -> Option<Arc<Early>> {
    held().get(&section).cloned()
}

#[cfg(test)]
pub(crate) fn given_to_another_piece(number: usize, len: usize) {
    let other = Section::new(len).expect("a section");
    open(&other, len);
    let early = held().remove(&other.number()).expect("opened to the card");
    held().insert(number, early);
}

pub(super) fn closed(section: usize) {
    let gone = held().remove(&section);
    if let Some(gone) = gone {
        crate::host::let_go_apart(gone);
    }
}
