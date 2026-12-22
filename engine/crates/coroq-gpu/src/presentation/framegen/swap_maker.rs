// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::{dlssfg, unlocker, xefg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    Engine,
    Streamline,
    Xess,
}

impl Maker {
    fn words(self) -> &'static str {
        match self {
            Maker::Engine => "the engine's own",
            Maker::Streamline => "NVIDIA Streamline's",
            Maker::Xess => "Intel XeSS's",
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

#[derive(Clone, Copy, Debug, Default)]
pub struct Start {
    pub picked: Picked,
    pub generating: bool,
    pub warp: bool,
    pub streamline: bool,
    pub xess_switch: Option<bool>,
}

impl Start {
    pub fn of(picked: Picked, generating: bool, warp: bool) -> Self {
        Self {
            picked,
            generating,
            warp,
            streamline: false,
            xess_switch: xess_switch(),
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
            return (Maker::Streamline, "DLSS frame generation on an RTX 20 or 30 holds it from the start");
        }
        if self.picked == Picked::Xess {
            match self.xess_switch {
                _ if self.warp => return (Maker::Engine, "Frame Warp is on, and warps only what the engine presents"),
                Some(true) => return (Maker::Xess, "XeSS is the frame generator, with COROQ_XESS_SWAPCHAIN=1"),
                Some(false) => return (Maker::Engine, "COROQ_XESS_SWAPCHAIN=0"),
                None if self.generating => return (Maker::Xess, "XeSS frame generation is on at this start"),
                None => {}
            }
        }
        if self.generating {
            (Maker::Engine, "it presents the pictures DLSS and FSR generate")
        } else {
            (Maker::Engine, "frame generation is off at this start")
        }
    }
}

fn xess_switch() -> Option<bool> {
    static SWITCH: OnceLock<Option<bool>> = OnceLock::new();
    *SWITCH.get_or_init(|| switch_of(std::env::var("COROQ_XESS_SWAPCHAIN").ok().as_deref()))
}

fn switch_of(value: Option<&str>) -> Option<bool> {
    match value.map(str::trim) {
        Some("1" | "on") => Some(true),
        Some("0" | "off") => Some(false),
        _ => None,
    }
}

static START: OnceLock<Start> = OnceLock::new();

pub fn decide() {
    let picked = if xefg::chosen() { Picked::Xess } else { dlssfg::picked() };
    let _ = START.set(Start {
        streamline: unlocker::route_taken(),
        ..Start::now(picked)
    });
}

fn start() -> Start {
    START.get().copied().unwrap_or_default()
}

pub(crate) fn asked() -> Maker {
    start().maker()
}

pub fn waits_for_xess() -> bool {
    asked() != Maker::Xess && Start::now(Picked::Xess).maker() == Maker::Xess
}

pub(crate) fn made_by(maker: Maker) {
    let (asked, why) = start().reasoned();
    if maker == asked {
        tracing::info!(
            target: "coroq_gpu::host",
            "swap chain: {}: {why} (COROQ_XESS_SWAPCHAIN=1 makes Intel's at every start where XeSS is the generator)",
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

    const PICKS: [Picked; 4] = [Picked::Auto, Picked::Dlss, Picked::Fsr, Picked::Xess];
    const SWITCHES: [Option<bool>; 3] = [None, Some(false), Some(true)];

    #[test]
    fn xess_makes_the_swap_chain_where_it_is_the_generator_and_generation_is_on() {
        let (ours, xess) = (Maker::Engine, Maker::Xess);
        for (picked, off, on) in [
            (Picked::Auto, [ours; 3], [ours; 3]),
            (Picked::Dlss, [ours; 3], [ours; 3]),
            (Picked::Fsr, [ours; 3], [ours; 3]),
            (Picked::Xess, [ours, ours, xess], [xess, ours, xess]),
        ] {
            for (generating, made) in [(false, off), (true, on)] {
                let start = Start { picked, generating, ..Start::default() };
                assert_eq!(SWITCHES.map(|xess_switch| Start { xess_switch, ..start }.maker()), made, "{picked:?} {generating}");
            }
        }
    }

    #[test]
    fn frame_warp_and_the_route_of_rtx_20_and_30_leave_xess_no_swap_chain() {
        for picked in PICKS {
            for generating in [false, true] {
                for xess_switch in SWITCHES {
                    let start = Start { picked, generating, xess_switch, ..Start::default() };
                    assert_eq!(Start { warp: true, ..start }.maker(), Maker::Engine);
                    assert_eq!(Start { streamline: true, ..start }.maker(), Maker::Streamline);
                }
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
