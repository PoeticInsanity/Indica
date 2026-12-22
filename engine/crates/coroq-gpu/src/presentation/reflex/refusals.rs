// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use super::Kind;

#[derive(Clone, Copy)]
pub(super) enum Call {
    Mode,
    Sleep,
    Marker(Kind),
}

const NAMES: [&str; 8] =
    ["mode", "sleep", "simulation start", "simulation end", "submit start", "submit end", "present start", "present end"];

pub(super) struct Refusals([AtomicU64; NAMES.len()]);

impl Refusals {
    pub(super) const fn new() -> Self {
        Self([const { AtomicU64::new(0) }; NAMES.len()])
    }

    pub(super) fn note(&self, call: Call) {
        let at = match call {
            Call::Mode => 0,
            Call::Sleep => 1,
            Call::Marker(kind) => 2 + kind as usize,
        };
        self.0[at].fetch_add(1, Relaxed);
    }

    pub(super) fn take(&self, by: &str) -> (u64, String) {
        let counts = self.0.each_ref().map(|count| count.swap(0, Relaxed));
        let named: Vec<String> =
            NAMES.iter().zip(counts).filter(|(_, count)| *count > 0).map(|(name, count)| format!("{name} {count}")).collect();
        let named = if named.is_empty() { String::new() } else { format!(" ({by}: {})", named.join(", ")) };
        (counts.iter().sum(), named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_calls_are_counted_by_name_and_only_once() {
        let refusals = Refusals::new();
        assert_eq!(refusals.take("NVAPI"), (0, String::new()));
        for call in [Call::Sleep, Call::Marker(Kind::PresentStart), Call::Marker(Kind::PresentEnd), Call::Sleep] {
            refusals.note(call);
        }
        assert_eq!(refusals.take("NVAPI"), (4, " (NVAPI: sleep 2, present start 1, present end 1)".to_owned()));
        refusals.note(Call::Mode);
        refusals.note(Call::Marker(Kind::SimulationStart));
        assert_eq!(refusals.take("NVAPI"), (2, " (NVAPI: mode 1, simulation start 1)".to_owned()));
        assert_eq!(refusals.take("NVAPI").0, 0);
    }
}
