// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::presentation::framegen::offer::Tier;
use serde_json::Value;

const KEPT: &str = include_str!("../../../../coroq-gpu/src/host/card_as/cards.json");
const TIERS: [Tier; 7] = [Tier::Rtx50, Tier::Rtx40, Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel];

pub(super) struct Card {
    pub word: String,
    pub name: String,
    pub tier: Tier,
    pub gib: f64,
    pub rays: bool,
    pub upscaler: String,
    pub latency: String,
}

impl Card {
    pub fn rtx(&self) -> bool {
        matches!(self.tier, Tier::Rtx20 | Tier::Rtx30 | Tier::Rtx40 | Tier::Rtx50)
    }
}

pub(super) fn that_start() -> Vec<Card> {
    let table: Vec<Value> = serde_json::from_str(KEPT).expect("the table of the simulated cards");
    let word = |of: &Value, key: &str| of[key].as_str().unwrap_or_else(|| panic!("{key}: {of}")).to_owned();
    let cards: Vec<Card> = table
        .iter()
        .filter(|entry| entry["engine"]["starts"] == true)
        .map(|entry| {
            let engine = &entry["engine"];
            let tier = word(engine, "tier");
            Card {
                word: word(entry, "card"),
                name: word(&entry["gpu"], "name"),
                tier: TIERS.into_iter().find(|one| one.word() == tier).unwrap_or_else(|| panic!("{tier}")),
                gib: super::presets::whole_gib(engine["memory_mb"].as_u64().expect("the card's memory")),
                rays: engine["rays"].as_bool().expect("ray tracing or not"),
                upscaler: word(engine, "upscaler"),
                latency: word(engine, "latency"),
            }
        })
        .collect();
    assert!(cards.len() >= 23 && TIERS.iter().all(|tier| cards.iter().any(|card| card.tier == *tier)));
    cards
}
