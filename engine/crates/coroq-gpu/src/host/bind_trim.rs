// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(super) const PRESSURE_WINDOW: u64 = 45;
pub(super) const ALLOCATION_COOLDOWN: u64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrimPressure {
    Calm,
    Target,
    OverBudget,
}

static BIND_TRIMMED_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static BIND_PRESSURE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(super) fn bind_pressure() -> TrimPressure {
    match BIND_PRESSURE.load(Ordering::Relaxed) {
        1 => TrimPressure::Target,
        2 => TrimPressure::OverBudget,
        _ => TrimPressure::Calm,
    }
}

pub(crate) fn bind_trimmed(bytes: u64) {
    BIND_TRIMMED_BYTES.fetch_add(bytes, Ordering::Relaxed);
}

pub(super) fn drain_cold<T>(bin: &mut Vec<T>, count: usize, eligible: fn(&T) -> bool, removed: &mut Vec<T>) {
    if count != 0 {
        removed.extend(bin.extract_if(.., |c| eligible(c)).take(count));
    }
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled_for(std::env::var("COROQ_BIND_SPARE_TRIM").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "idle Bind memory: spare list scratch on the card and spare card constants {} (COROQ_BIND_SPARE_TRIM \
             unset or =1 trims them on a worker; =0 keeps them up to their limits)",
            if on { "trimmed once a second when unused" } else { "kept" }
        );
        on
    })
}

fn enabled_for(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
}

pub(super) fn trim_idle_bind_spares() {
    static PRESSURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !enabled() && !super::objects::release::on() {
        return;
    }
    let figures = crate::memory::card_budget::figures();
    let over = figures.is_some_and(|f| f.budget != 0 && f.used > f.optional_target());
    let pressure = if !PRESSURE.swap(over, Ordering::Relaxed) || !over {
        TrimPressure::Calm
    } else if figures.is_some_and(|f| f.over_budget()) {
        TrimPressure::OverBudget
    } else {
        TrimPressure::Target
    };
    BIND_PRESSURE.store(pressure as u8, Ordering::Relaxed);
    static WORKER: OnceLock<Option<std::sync::mpsc::SyncSender<TrimPressure>>> = OnceLock::new();
    if let Some(worker) = WORKER.get_or_init(|| bind_trim_worker(trim_bind_on_worker)) {
        let _ = worker.try_send(pressure);
    }
}

fn bind_trim_worker(mut trim: impl FnMut(TrimPressure) + Send + 'static) -> Option<std::sync::mpsc::SyncSender<TrimPressure>> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("coroq-bind-trim".into())
        .spawn(move || {
            while let Ok(pressure) = rx.recv() {
                trim(pressure);
            }
        })
        .inspect_err(|e| tracing::warn!(target: "coroq_gpu::host", error = %e, "idle Bind memory: no trim worker"))
        .ok()?;
    Some(tx)
}

fn trim_bind_on_worker(pressure: TrimPressure) {
    let frame = crate::submission::frame::current();
    if super::objects::release::on() {
        drop(super::scratch::sweep_surplus(frame, pressure));
        drop(super::card_constants::sweep_surplus(frame, pressure));
    }
    if enabled() {
        trim_within_caps(frame, pressure);
    }
    let trimmed = BIND_TRIMMED_BYTES.swap(0, Ordering::Relaxed);
    if trimmed != 0 {
        let (releasing, released_by_callers) = super::objects::release::waiting();
        tracing::info!(
            target: "coroq_gpu::host",
            trimmed,
            scratch = super::scratch::SPARE_CARD_BYTES.load(Ordering::Relaxed),
            parked_scratch = super::scratch::SPARE_PARKED_CARD_BYTES.load(Ordering::Relaxed),
            constants = super::card_constants::CARD_CONST_SPARE_BYTES.load(Ordering::Relaxed),
            parked_constants = super::card_constants::CARD_CONST_PARKED_BYTES.load(Ordering::Relaxed),
            releasing,
            released_by_callers,
            indirect = crate::submission::list::idle_indirect_bytes(),
            "idle Bind buffers (bytes)"
        );
    }
}

fn trim_within_caps(frame: u64, pressure: TrimPressure) {
    bind_trimmed(super::scratch::trim_scratch(frame, pressure));
    let shed = super::scratch::shed_pc_spares();
    if shed != 0 {
        tracing::debug!(target: "coroq_gpu::host", shed, "idle list scratch in the PC's memory let go (shared memory pressed)");
    }
    super::scratch::let_go_cold_spares();
    if pressure != TrimPressure::Calm {
        let removed = {
            use super::card_constants::{CARD_CONST_SPARE, CARD_CONST_SPARE_BYTES};
            let mut pool = CARD_CONST_SPARE.lock().unwrap_or_else(|e| e.into_inner());
            let before = pool.bytes;
            let removed = pool.trim(frame);
            CARD_CONST_SPARE_BYTES.store(pool.bytes, Ordering::Relaxed);
            bind_trimmed(before - pool.bytes);
            removed
        };
        drop(removed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        for value in [None, Some("1"), Some(""), Some("on")] {
            assert!(enabled_for(value));
        }
        for value in [Some("0"), Some(" off "), Some("FALSE"), Some("no")] {
            assert!(!enabled_for(value));
        }
    }

    #[test]
    fn drain_cold_takes_eligible_items_from_the_cold_end_only() {
        let mut bin = vec![1, 2, 3, 4, 5, 6];
        let mut removed = Vec::new();
        drain_cold(&mut bin, 2, |n| n % 2 == 0, &mut removed);
        assert_eq!(removed, [2, 4]);
        assert_eq!(bin, [1, 3, 5, 6]);
        drain_cold(&mut bin, 0, |_| true, &mut removed);
        assert_eq!(bin.len(), 4);
    }

    #[test]
    fn pressure_trim_drops_resources_on_worker() {
        use std::sync::mpsc;
        struct Probe(mpsc::Sender<std::thread::ThreadId>);
        impl Drop for Probe {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let (tx, rx) = mpsc::channel();
        let mut pool = super::super::card_constants::CardConstPool::new();
        pool.give(&mut (0..20).map(|_| (Probe(tx.clone()), super::super::card_constants::CARD_CONST_FULL)).collect());
        assert!(pool.trim(45).is_empty());
        let worker = bind_trim_worker(move |_| {
            let removed = pool.trim(135);
            assert!(!removed.is_empty());
            drop(removed);
        })
        .unwrap();
        worker.try_send(TrimPressure::Target).unwrap();
        let dropper = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_ne!(dropper, std::thread::current().id());
        drop(worker);
    }
}
