// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_hle::diag::turns::Turns;
use coroq_hle::platform::processors::alone::{self, Alone};

use super::schedule;
use crate::hooks::update_lead;

const SWITCH: &str = "COROQ_LIGHTING_CORE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnCore {
    Never,
    WhileTheUpdateHasTime,
    Always,
}

impl OwnCore {
    fn read(value: Option<&str>) -> OwnCore {
        match value {
            Some(asked) if asked.trim().eq_ignore_ascii_case("auto") => OwnCore::WhileTheUpdateHasTime,
            asked if schedule::switched_on(asked) => OwnCore::Always,
            _ => OwnCore::Never,
        }
    }

    pub(super) fn asked() -> OwnCore {
        let own = OwnCore::read(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on = own != OwnCore::Never,
            "render phases: the lighting phase, when it is whole, {} ({SWITCH}: 1, always; auto, while the title's \
             update is done well before the render thread; off by default)",
            match own {
                OwnCore::Never => "shares its processor core with the title's other threads",
                OwnCore::WhileTheUpdateHasTime => {
                    "has a processor core for itself while the title's update is done well before the render thread"
                }
                OwnCore::Always => "has a processor core for itself while it runs",
            }
        );
        own
    }

    fn wanted(self) -> bool {
        match self {
            OwnCore::Never => false,
            OwnCore::WhileTheUpdateHasTime => update_lead::has_time(),
            OwnCore::Always => true,
        }
    }

    pub(super) fn hold(self) -> Option<Alone> {
        static TURNS: Turns = Turns::of(SWITCH);
        if self.wanted() && TURNS.on() { alone::hold() } else { None }
    }

    pub(super) fn log(self) {
        if self == OwnCore::Never {
            return;
        }
        let kept = alone::kept();
        tracing::info!(
            "render phases: {} lighting phases had a processor core for themselves ({SWITCH}), {:.2} ms each; {} ended \
             on another one, {} gave the core's other processor back before their end, after {} ms; the title's update \
             is done {:.2} ms before the render thread",
            kept.times,
            kept.us as f64 / 1e3 / kept.times.max(1) as f64,
            kept.left,
            kept.let_go,
            alone::LONGEST.as_millis(),
            f64::from(update_lead::mean_us()) / 1e3
        );
    }
}

#[cfg(test)]
mod tests {
    use super::OwnCore::{self, Always, Never, WhileTheUpdateHasTime};

    #[test]
    fn the_rule_is_read_from_the_switch() {
        let read = [None, Some(""), Some("0"), Some("off"), Some("1"), Some(" on "), Some("auto"), Some(" AUTO")]
            .map(OwnCore::read);
        assert_eq!(read, [Never, Never, Never, Never, Always, Always, WhileTheUpdateHasTime, WhileTheUpdateHasTime]);
    }
}
