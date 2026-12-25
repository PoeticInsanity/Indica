// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::panel::system::Upscaler;
use crate::presentation::framegen::dlssfg;
use crate::presentation::upscale::{dlss, fsr, xess};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    Generation,
    Console,
}

impl For {
    fn now() -> Option<For> {
        if dlss::in_the_consoles_place() {
            Some(For::Console)
        } else {
            (dlss::for_frame_generation() && dlssfg::will_generate()).then_some(For::Generation)
        }
    }
}

fn in_force() -> Option<Upscaler> {
    match dlss::upscaler() {
        dlss::DLSS => Some(Upscaler::Dlss),
        dlss::FSR => Some(Upscaler::Fsr),
        dlss::XESS => Some(Upscaler::Xess),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Upscaling {
    Running(Upscaler, usize),
    TurnedOff(Upscaler, For),
    TitleAa,
    #[default]
    Off,
}

impl Upscaling {
    pub(super) fn sample(previous: &mut [u64; 3]) -> Self {
        Self::observe(
            previous,
            [dlss::evaluated(), fsr::evaluated(), xess::evaluated()],
            in_force(),
            For::now,
            dlss::chosen_mode,
            dlss::TITLE_AA_PICK.active(),
        )
    }

    fn observe(
        previous: &mut [u64; 3],
        now: [u64; 3],
        chosen: Option<Upscaler>,
        kept: impl FnOnce() -> Option<For>,
        mode: impl FnOnce() -> usize,
        title_aa: bool,
    ) -> Self {
        let before = std::mem::replace(previous, now);
        let worked = |&up: &Upscaler| now[up as usize] != 0 && now[up as usize] != before[up as usize];
        let every = [Upscaler::Dlss, Upscaler::Fsr, Upscaler::Xess];
        match chosen.into_iter().chain(every).find(worked) {
            Some(up) => kept().map_or_else(|| Self::Running(up, mode()), |why| Self::TurnedOff(up, why)),
            None if title_aa => Self::TitleAa,
            None => Self::Off,
        }
    }

    pub(super) fn running(self) -> Option<Upscaler> {
        match self {
            Self::Running(backend, _) | Self::TurnedOff(backend, _) => Some(backend),
            _ => None,
        }
    }

    pub(super) fn render(self) -> Option<([u32; 4], bool)> {
        self.running().and_then(|_| dlss::last_sizes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upscaler_the_player_turned_off_says_what_it_still_works_for() {
        let seen = |now: [u64; 3], kept: Option<For>| Upscaling::observe(&mut [7, 7, 7], now, None, || kept, || 1, false);
        assert_eq!(seen([8, 7, 7], None), Upscaling::Running(Upscaler::Dlss, 1));
        assert_eq!(seen([8, 7, 7], Some(For::Generation)), Upscaling::TurnedOff(Upscaler::Dlss, For::Generation));
        assert_eq!(seen([7, 8, 7], Some(For::Console)), Upscaling::TurnedOff(Upscaler::Fsr, For::Console));
        assert_eq!(seen([7, 7, 7], Some(For::Generation)), Upscaling::Off);
        assert_eq!(seen([8, 7, 7], Some(For::Generation)).running(), Some(Upscaler::Dlss));
    }

    #[test]
    fn the_panel_follows_a_change_of_upscaler_at_its_next_look() {
        let mut before = [0; 3];
        let mut look = |now, chosen, mode| Upscaling::observe(&mut before, now, chosen, || None, || mode, false);
        assert_eq!(look([40, 0, 0], Some(Upscaler::Dlss), 1), Upscaling::Running(Upscaler::Dlss, 1));
        assert_eq!(look([80, 0, 0], Some(Upscaler::Dlss), 3), Upscaling::Running(Upscaler::Dlss, 3));
        assert_eq!(look([99, 21, 0], Some(Upscaler::Fsr), 2), Upscaling::Running(Upscaler::Fsr, 2));
        assert_eq!(look([99, 40, 9], Some(Upscaler::Xess), 2), Upscaling::Running(Upscaler::Xess, 2));
        assert_eq!(look([99, 60, 9], Some(Upscaler::Dlss), 2), Upscaling::Running(Upscaler::Fsr, 2));
        assert_eq!(look([99, 60, 9], None, 2), Upscaling::Off);
    }
}
