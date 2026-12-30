// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST,
    ID3D12GraphicsCommandList7,
};
use windows::core::Interface;

use super::{Command, Held};
use crate::diag::turns::Turns;
use crate::submission::barriers::card_copy::{BufferBarrier, given_back};
use crate::submission::barriers::{ACCESS_COMMON, ACCESS_COPY_DEST, GlobalBarrier, SYNC_ALL, SYNC_COPY};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_COPIES_ONE_WAIT";
const LINE_EVERY: u64 = 5;

#[cfg(test)]
static NEVER_APART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the game's copies of buffers on the card: {} ({SWITCH}: off by default, 1 on)",
            if on {
                "the wait behind a copy also gives its buffer back, in one call"
            } else {
                "a copy's buffer is given back in a call of its own, before the wait behind the copy"
            }
        );
        on
    })
}

fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

fn covers(wait: &GlobalBarrier) -> bool {
    let from_a_copy = wait.sync[0] & (SYNC_ALL | SYNC_COPY) != 0
        && (wait.access[0] == ACCESS_COMMON || wait.access[0] & ACCESS_COPY_DEST != 0);
    from_a_copy && wait.sync[1] & SYNC_ALL != 0 && wait.access[1] == ACCESS_COMMON
}

fn covered(later: &[Command]) -> bool {
    #[cfg(test)]
    if NEVER_APART.load(Relaxed) {
        return true;
    }
    let between = |command: &&Command| {
        matches!(
            command,
            Command::Transition(_, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) | Command::Named(..)
        )
    };
    match later.iter().find(|command| !between(command)) {
        Some(Command::Global(wait)) => covers(wait),
        Some(Command::Barriers(held)) => held.parts().0.iter().any(covers),
        _ => false,
    }
}

#[derive(Default)]
pub(super) struct Written(Vec<BufferBarrier>);

impl Written {
    pub(super) fn left_to_the_wait(&mut self, command: &Command, later: &[Command]) -> bool {
        let Command::Transition(written, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) = command else {
            return false;
        };
        if !asked() || crate::host::desc_of(written).Dimension != D3D12_RESOURCE_DIMENSION_BUFFER {
            return false;
        }
        let left = on() && covered(later);
        KEPT[usize::from(left)].fetch_add(1, Relaxed);
        if left && !self.0.iter().any(|barrier| barrier.resource == written.as_raw()) {
            self.0.push(given_back(written.as_raw()));
        }
        left
    }

    pub(super) fn given_back(&mut self, command: &Command, list: &ID3D12GraphicsCommandList7) -> bool {
        if self.0.is_empty() {
            return false;
        }
        match command {
            Command::Global(wait) => Held::new(&[*wait], &[]).record_and_give_back(list, &self.0),
            Command::Barriers(held) => held.record_and_give_back(list, &self.0),
            _ => return false,
        }
        self.0.clear();
        true
    }
}

pub(crate) fn second(frames: f64) {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let [apart, left] = KEPT.each_ref().map(|count| count.swap(0, Relaxed));
    if apart + left > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "copies given back, {frames} images: {left} by the wait behind them, {apart} by a call of their own ({SWITCH})"
        );
    }
}
