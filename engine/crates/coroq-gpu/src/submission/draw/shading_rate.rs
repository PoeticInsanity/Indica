// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS6, D3D12_SHADING_RATE_2X2,
    D3D12_SHADING_RATE_COMBINER_MAX, D3D12_SHADING_RATE_COMBINER_PASSTHROUGH, D3D12_SHADING_RATE_COMBINER_SUM,
    D3D12_VARIABLE_SHADING_RATE_TIER_1, ID3D12Device,
};

use super::State;
use super::quad::Quad;

const RATES: [u32; 7] = [0, 1, 4, 5, 6, 9, 10];

static ASKED: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static DRAWN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Card {
    None,
    UpTo2,
    UpTo4,
}

fn card(device: &ID3D12Device) -> Card {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS6::default();
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS6, (&raw mut options).cast(), size_of_val(&options) as u32)
    };
    if asked.is_err() || options.VariableShadingRateTier.0 < D3D12_VARIABLE_SHADING_RATE_TIER_1.0 {
        Card::None
    } else if options.AdditionalShadingRatesSupported.as_bool() {
        Card::UpTo4
    } else {
        Card::UpTo2
    }
}

pub fn offered() -> Option<bool> {
    static OFFERED: OnceLock<bool> = OnceLock::new();
    if let Some(&offered) = OFFERED.get() {
        return Some(offered);
    }
    let host = crate::host::made()?;
    Some(*OFFERED.get_or_init(|| card(&host.device) != Card::None))
}

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn followed() -> Card {
    static CARD: OnceLock<Card> = OnceLock::new();
    *CARD.get_or_init(|| {
        let on = asked(std::env::var("COROQ_SHADING_RATE").ok().as_deref());
        let can = crate::host::host().map_or(Card::None, |h| card(&h.device));
        tracing::info!(
            on,
            card = ?can,
            "shading rates: the title's draws {} (COROQ_SHADING_RATE)",
            if on && can != Card::None { "run their pixel shader as often as the title asks" } else { "run it for each pixel" }
        );
        if on { can } else { Card::None }
    })
}

fn of_the_draw(rate: u32, combiners: [u32; 2]) -> u32 {
    let keeps = [D3D12_SHADING_RATE_COMBINER_PASSTHROUGH, D3D12_SHADING_RATE_COMBINER_MAX, D3D12_SHADING_RATE_COMBINER_SUM];
    if RATES.contains(&rate) && combiners.iter().all(|&c| keeps.iter().any(|k| k.0 as u32 == c)) { rate } else { 0 }
}

fn on_card(rate: u32, card: Card) -> u32 {
    match card {
        Card::None => 0,
        Card::UpTo2 => rate.min(D3D12_SHADING_RATE_2X2.0 as u32),
        Card::UpTo4 => rate,
    }
}

fn pixels(rate: usize) -> String {
    format!("{}x{}", 1 << (rate >> 2), 1 << (rate & 3))
}

impl State {
    pub(crate) fn set_shading_rate(&mut self, rate: u32, combiners: [u32; 2]) {
        let asked = of_the_draw(rate, combiners);
        self.shading_rate = 0;
        if asked == 0 {
            return;
        }
        let card = followed();
        if ASKED[asked as usize].fetch_add(1, Relaxed) == 0 {
            tracing::info!(
                "shading rates: the title asks for {} pixels a run of a pixel shader (first time; combiners {combiners:?}); {}",
                pixels(asked as usize),
                if card == Card::None { "not followed (COROQ_SHADING_RATE)" } else { "followed" }
            );
        }
        self.shading_rate = on_card(asked, card);
    }

    pub(super) fn rate_of_draw(&self) -> u32 {
        if self.shading_rate == 0 {
            return 0;
        }
        let by_pixel = self.quad_mask.is_some() && matches!(self.quad_classed, Some((_, Quad::Pixels(..))));
        if by_pixel {
            return 0;
        }
        DRAWN.fetch_add(1, Relaxed);
        self.shading_rate
    }
}

pub(crate) fn second() {
    static SECONDS: AtomicU64 = AtomicU64::new(0);
    if SECONDS.fetch_add(1, Relaxed) % 60 != 59 {
        return;
    }
    let asked: Vec<String> = ASKED
        .iter()
        .enumerate()
        .map(|(rate, n)| (rate, n.load(Relaxed)))
        .filter(|&(_, n)| n != 0)
        .map(|(rate, n)| format!("{} {n}", pixels(rate)))
        .collect();
    if !asked.is_empty() {
        tracing::info!(
            "shading rates, since the start: asked by the title, by pixels a run {}; {} draws recorded at one of them \
             (COROQ_SHADING_RATE)",
            asked.join(", "),
            DRAWN.load(Relaxed)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_no_combiner_can_undo_is_the_draw_s() {
        for rate in RATES {
            for (combiners, keeps) in
                [([0, 0], true), ([0, 3], true), ([4, 3], true), ([1, 0], false), ([0, 1], false), ([2, 0], false), ([0, 2], false)]
            {
                assert_eq!(of_the_draw(rate, combiners), if keeps { rate } else { 0 }, "{rate} {combiners:?}");
            }
            assert_eq!(of_the_draw(rate, [0, 9]), 0);
        }
        for odd in [2, 3, 7, 8, 11, 15, 16, 0x0305, u32::MAX] {
            assert_eq!(of_the_draw(odd, [0, 0]), 0);
        }
    }

    #[test]
    fn the_title_s_rates_are_followed_unless_turned_off() {
        assert_eq!([None, Some("1"), Some(""), Some("0"), Some(" 0 ")].map(asked), [true, true, true, false, false]);
        let mut state = State::default();
        state.set_shading_rate(0, [0, 0]);
        assert_eq!((state.shading_rate, state.rate_of_draw()), (0, 0), "a title that asks for no rate gets none");
    }

    #[test]
    fn a_card_gets_the_coarsest_rate_it_has() {
        for rate in RATES {
            assert_eq!(on_card(rate, Card::None), 0);
            assert_eq!(on_card(rate, Card::UpTo4), rate);
        }
        assert_eq!(RATES.map(|rate| on_card(rate, Card::UpTo2)), [0, 1, 4, 5, 5, 5, 5]);
        assert_eq!([1, 4, 5, 6, 9, 10].map(pixels), ["1x2", "2x1", "2x2", "2x4", "4x2", "4x4"]);
    }

    #[test]
    fn a_fade_by_pixel_keeps_a_run_for_each_pixel() {
        let mut state = State::default();
        assert_eq!(state.rate_of_draw(), 0);
        state.shading_rate = 5;
        assert_eq!(state.rate_of_draw(), 5);
        state.quad_mask = Some(0x1);
        assert_eq!(state.rate_of_draw(), 5);
        state.quad_classed = Some((1, Quad::Whole));
        assert_eq!(state.rate_of_draw(), 5);
        state.quad_classed = Some((1, Quad::Pixels(1, false)));
        assert_eq!(state.rate_of_draw(), 0);
        state.quad_mask = None;
        assert_eq!(state.rate_of_draw(), 5);
        state.clear();
        assert_eq!(state.rate_of_draw(), 0);
    }
}
