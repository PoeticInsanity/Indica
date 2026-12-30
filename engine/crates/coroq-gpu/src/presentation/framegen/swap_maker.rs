// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::{dlssfg, fsrswap, losses, unlocker, xefg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    Engine,
    Streamline,
    Xess,
    Amd,
}

impl Maker {
    fn words(self) -> &'static str {
        match self {
            Maker::Engine => "the engine's own",
            Maker::Streamline => "NVIDIA Streamline's",
            Maker::Xess => "Intel XeSS's",
            Maker::Amd => "AMD FidelityFX's",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Picked {
    #[default]
    Auto,
    Dlss,
    Fsr,
    Xess,
}

impl Picked {
    pub(super) fn word(self) -> &'static str {
        match self {
            Picked::Auto => "auto",
            Picked::Dlss => "dlss",
            Picked::Fsr => "fsr",
            Picked::Xess => "xess",
        }
    }

    pub(super) fn of_word(word: &str) -> Option<Self> {
        [Picked::Auto, Picked::Dlss, Picked::Fsr, Picked::Xess].into_iter().find(|picked| picked.word() == word)
    }
}

impl From<Option<dlssfg::Generator>> for Picked {
    fn from(asked: Option<dlssfg::Generator>) -> Self {
        match asked {
            None => Picked::Auto,
            Some(dlssfg::Generator::Dlss) => Picked::Dlss,
            Some(dlssfg::Generator::Fsr) => Picked::Fsr,
            Some(dlssfg::Generator::Xess) => Picked::Xess,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Start {
    pub picked: Picked,
    pub generating: bool,
    pub warp: bool,
    pub streamline: bool,
    pub fsr4: bool,
    pub arc: bool,
    pub xess_switch: Option<bool>,
    pub fsr_switch: Option<bool>,
}

impl Start {
    pub fn of(picked: Picked, generating: bool, warp: bool) -> Self {
        Self {
            picked,
            generating,
            warp,
            streamline: false,
            fsr4: false,
            arc: false,
            xess_switch: switch(&XESS_SWITCH, "COROQ_XESS_SWAPCHAIN"),
            fsr_switch: switch(&FSR_SWITCH, "COROQ_FSR_SWAPCHAIN"),
        }
    }

    fn now(picked: Picked) -> Self {
        Self::of(picked, dlssfg::requested(), crate::presentation::framewarp::setting())
    }

    pub fn maker(self) -> Maker {
        self.reasoned().0
    }

    fn reasoned(self) -> (Maker, &'static str) {
        if self.streamline {
            return (Maker::Streamline, "DLSS frame generation through Streamline holds it from the start");
        }
        let first_on_arc = self.arc && self.picked == Picked::Auto;
        if self.picked == Picked::Xess || first_on_arc {
            match self.xess_switch {
                _ if self.warp => return (Maker::Engine, WARPED),
                Some(true) => return (Maker::Xess, "XeSS is the frame generator, with COROQ_XESS_SWAPCHAIN=1"),
                Some(false) => return (Maker::Engine, "COROQ_XESS_SWAPCHAIN=0"),
                None if self.generating && first_on_arc => {
                    return (Maker::Xess, "on Intel Arc, Auto generates with XeSS (COROQ_ARC_XESS_GENERATION: on unless 0)");
                }
                None if self.generating => return (Maker::Xess, "XeSS frame generation is on at this start"),
                None => {}
            }
        }
        let fsr4 = self.fsr4 && self.generating && matches!(self.picked, Picked::Auto | Picked::Fsr);
        match self.fsr_switch {
            _ if fsr4 && self.warp => return (Maker::Engine, WARPED),
            Some(true) => return (Maker::Amd, "COROQ_FSR_SWAPCHAIN=1"),
            _ => {}
        }
        if self.generating {
            (Maker::Engine, "it presents the pictures DLSS and FSR generate")
        } else {
            (Maker::Engine, "frame generation is off at this start")
        }
    }
}

const WARPED: &str = "Frame Warp is on, and warps only what the engine presents";

static XESS_SWITCH: OnceLock<Option<bool>> = OnceLock::new();
static FSR_SWITCH: OnceLock<Option<bool>> = OnceLock::new();

fn switch(held: &OnceLock<Option<bool>>, name: &str) -> Option<bool> {
    *held.get_or_init(|| switch_of(std::env::var(name).ok().as_deref()))
}

fn switch_of(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1" | "on") => Some(true),
        Some("0" | "off") => Some(false),
        _ => None,
    }
}

static START: OnceLock<Start> = OnceLock::new();

pub(super) fn picked_now() -> Picked {
    if xefg::chosen() { Picked::Xess } else { dlssfg::picked() }
}

pub fn decide() {
    let picked = picked_now();
    losses::at_start(picked);
    let _ = START.set(Start {
        streamline: unlocker::route_taken(),
        arc: arc_asks_xess(std::env::var("COROQ_ARC_XESS_GENERATION").ok().as_deref()) && crate::host::adapter::device_is_arc(),
        ..Start::now(picked)
    });
}

fn arc_asks_xess(value: Option<&str>) -> bool {
    switch_of(value) != Some(false)
}

fn start() -> Start {
    START.get().copied().unwrap_or_else(|| Start::of(Picked::Auto, false, false))
}

fn on_this_card() -> Start {
    let start = start();
    Start {
        fsr4: start.generating && fsrswap::card_generates_fsr4(),
        ..start
    }
}

pub(crate) fn takes_xess() -> bool {
    start().maker() == Maker::Xess
}

pub(crate) fn takes_amd() -> bool {
    on_this_card().maker() == Maker::Amd
}

pub fn gives_fsr_to_amd(fsr4: bool) -> bool {
    Start { fsr4, generating: true, ..Start::now(Picked::Fsr) }.maker() == Maker::Amd
}

pub fn amd_driver_can_pace() -> bool {
    fsrswap::taken() && fsrswap::card_generates_fsr4()
}

pub fn waits_for_xess() -> bool {
    !takes_xess() && Start::now(Picked::Xess).maker() == Maker::Xess
}

pub fn auto_prefers_xess() -> bool {
    start().arc
}

pub fn auto_takes_xess(arc: bool) -> bool {
    Start { arc, generating: true, ..Start::now(Picked::Auto) }.maker() == Maker::Xess
}

pub(crate) fn made_by(maker: Maker) {
    let (asked, why) = on_this_card().reasoned();
    if maker == asked {
        tracing::info!(
            target: "coroq_gpu::host",
            "swap chain: {}: {why} (COROQ_XESS_SWAPCHAIN=1 makes Intel's at every start where XeSS is the generator, \
             COROQ_FSR_SWAPCHAIN=1 AMD's)",
            maker.words()
        );
    } else {
        tracing::warn!(
            target: "coroq_gpu::host",
            "swap chain: {}: {}, asked for because {why}, was not made",
            maker.words(),
            asked.words()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWITCHES: [(Option<bool>, Option<bool>); 5] =
        [(None, None), (Some(false), None), (Some(true), None), (None, Some(false)), (None, Some(true))];

    #[test]
    fn the_generator_generation_the_card_and_the_switches_name_one_maker() {
        use Maker::{Amd as A, Engine as E, Xess as X};
        for (picked, generating, made) in [
            (Picked::Auto, false, [E, E, E, E, A]),
            (Picked::Auto, true, [E, E, E, E, A]),
            (Picked::Dlss, false, [E, E, E, E, A]),
            (Picked::Dlss, true, [E, E, E, E, A]),
            (Picked::Fsr, false, [E, E, E, E, A]),
            (Picked::Fsr, true, [E, E, E, E, A]),
            (Picked::Xess, false, [E, E, X, E, A]),
            (Picked::Xess, true, [X, E, X, X, X]),
        ] {
            for fsr4 in [false, true] {
                let start = Start { picked, generating, fsr4, ..Start::default() };
                let makers = SWITCHES.map(|(xess_switch, fsr_switch)| Start { xess_switch, fsr_switch, ..start }.maker());
                assert_eq!(makers, made, "{picked:?} {generating} {fsr4}");
                let routed = SWITCHES.map(|(xess_switch, fsr_switch)| {
                    Start { streamline: true, xess_switch, fsr_switch, ..start }.maker()
                });
                assert_eq!(routed, [Maker::Streamline; 5], "{picked:?} {generating} {fsr4}");
            }
        }
    }

    #[test]
    fn on_intel_arc_auto_generates_with_xess_where_generation_starts_on() {
        use Maker::{Amd as A, Engine as E, Xess as X};
        for (picked, generating, made) in [
            (Picked::Auto, false, [E, E, X, E, A]),
            (Picked::Auto, true, [X, E, X, X, X]),
            (Picked::Dlss, true, [E, E, E, E, A]),
            (Picked::Fsr, true, [E, E, E, E, A]),
            (Picked::Xess, true, [X, E, X, X, X]),
        ] {
            let start = Start { picked, generating, arc: true, ..Start::default() };
            let makers = SWITCHES.map(|(xess_switch, fsr_switch)| Start { xess_switch, fsr_switch, ..start }.maker());
            assert_eq!(makers, made, "{picked:?} {generating}");
        }
        assert!(arc_asks_xess(None) && arc_asks_xess(Some("1")) && !arc_asks_xess(Some("0")));
    }

    #[test]
    fn frame_warp_leaves_xess_no_swap_chain() {
        for (picked, arc) in [(Picked::Xess, false), (Picked::Auto, true)] {
            for generating in [false, true] {
                for xess_switch in [None, Some(false), Some(true)] {
                    let start = Start { picked, arc, generating, warp: true, xess_switch, ..Start::default() };
                    assert_eq!(start.maker(), Maker::Engine);
                }
            }
        }
    }

    #[test]
    fn frame_warp_keeps_fsr_4_on_the_engine_s_presenter() {
        for picked in [Picked::Auto, Picked::Fsr] {
            for fsr_switch in [None, Some(false), Some(true)] {
                let start = Start { picked, generating: true, fsr4: true, warp: true, fsr_switch, ..Start::default() };
                assert_eq!(start.maker(), Maker::Engine, "{picked:?} {fsr_switch:?}");
            }
        }
    }

    #[test]
    fn the_switch_is_on_off_or_unset() {
        for (value, switch) in [
            (None, None),
            (Some(""), None),
            (Some("2"), None),
            (Some(" 1 "), Some(true)),
            (Some("on"), Some(true)),
            (Some("0"), Some(false)),
            (Some("off"), Some(false)),
        ] {
            assert_eq!(switch_of(value), switch, "{value:?}");
        }
    }
}
