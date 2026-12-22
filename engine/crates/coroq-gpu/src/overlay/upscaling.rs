// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::panel::system::Upscaler;
use crate::presentation::upscale::{dlss, fsr, xess};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Upscaling {
    Running(Upscaler, usize),
    TitleAa,
    #[default]
    Off,
}

impl Upscaling {
    pub(super) fn sample(previous: &mut [u64; 3]) -> Self {
        Self::observe(
            previous,
            [dlss::evaluated(), fsr::evaluated(), xess::evaluated()],
            dlss::chosen_mode,
            dlss::TITLE_AA_PICK.active(),
        )
    }

    fn observe(
        previous: &mut [u64; 3],
        now: [u64; 3],
        mode: impl FnOnce() -> usize,
        title_aa: bool,
    ) -> Self {
        let before = std::mem::replace(previous, now);
        for (i, backend) in [Upscaler::Dlss, Upscaler::Fsr, Upscaler::Xess]
            .into_iter()
            .enumerate()
        {
            if now[i] != 0 && now[i] != before[i] {
                return Self::Running(backend, mode());
            }
        }
        if title_aa { Self::TitleAa } else { Self::Off }
    }

    pub(super) fn running(self) -> Option<Upscaler> {
        match self {
            Self::Running(backend, _) => Some(backend),
            _ => None,
        }
    }

    pub(super) fn render(self) -> Option<([u32; 4], bool)> {
        self.running().and_then(|_| dlss::last_sizes())
    }
}
