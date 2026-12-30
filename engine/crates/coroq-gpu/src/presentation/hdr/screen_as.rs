// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::{Luminance, Screen};

const SWITCH: &str = "COROQ_HDR_AS";

fn peak_in(value: &str) -> Option<f32> {
    value.trim().parse::<u32>().ok().filter(|nits| (100..=10_000).contains(nits)).map(|nits| nits as f32)
}

fn peak() -> Option<f32> {
    static PEAK: OnceLock<Option<f32>> = OnceLock::new();
    *PEAK.get_or_init(|| {
        let value = std::env::var(SWITCH).ok().filter(|value| !value.trim().is_empty())?;
        let peak = peak_in(&value);
        match peak {
            Some(nits) => tracing::warn!(nits, "HDR: every screen passes for an HDR one that bright: simulated, for tests only ({SWITCH})"),
            None => tracing::warn!(value = %value, "HDR: {SWITCH} takes a peak from 100 to 10000 nits; the screens stay what they are"),
        }
        peak
    })
}

pub(super) fn on() -> bool {
    peak().is_some()
}

pub(super) fn passed(screen: Screen) -> Screen {
    match peak() {
        Some(peak) => Screen { hdr: true, luminance: Luminance { max: peak, full_frame: peak, ..Luminance::CONSOLE_DEFAULT }, ..screen },
        None => screen,
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{SWITCH as AS, passed, peak_in};
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    const EXPECTED: &str = "COROQ_TEST_HDR_AS";

    #[test]
    fn a_peak_is_a_number_of_nits_a_screen_can_show() {
        for (value, peak) in [("270", Some(270.0)), (" 1000 ", Some(1000.0)), ("100", Some(100.0)), ("10000", Some(10_000.0))] {
            assert_eq!(peak_in(value), peak, "{value}");
        }
        for value in ["", "99", "10001", "-400", "400.5", "on", "0"] {
            assert_eq!(peak_in(value), None, "{value}");
        }
    }

    #[test]
    fn an_sdr_screen_passes_for_an_hdr_one_unless_hdr_is_off() {
        let name = "an_sdr_screen_passes_for_an_hdr_one_unless_hdr_is_off";
        if !is_the_child() {
            for (screen_as, hdr, expected) in
                [("270", "", "on 270"), ("1000", "auto", "auto 1000"), ("270", "0", "off"), ("50", "", "as it is"), ("", "", "as it is")]
            {
                in_a_process_with(module_path!(), name, false, &[(AS, screen_as), (SWITCH, hdr), (EXPECTED, expected)]);
            }
            return;
        }
        let expected = std::env::var(EXPECTED).expect("what is expected");
        let real = tests::screen(false, 270.0);
        let screen = passed(real.clone());
        let decision = decide(asked(), Some(&screen), &[], peak_asked(), black_asked());
        if let Some((mode @ ("on" | "auto"), nits)) = expected.split_once(' ') {
            let nits: f32 = nits.parse().expect("a peak");
            let given = decision.given.expect("an HDR screen");
            assert_eq!((given.max, given.full_frame, decision.known_peak()), (nits, nits, Some(nits as u32)));
            assert_eq!((asked().word(), &screen.name, screen.monitor), (mode, &real.name, real.monitor));
        } else {
            assert_eq!((decision.given, asked()), (None, Mode::Off));
            assert_eq!(screen == real, expected == "as it is");
        }
    }
}
