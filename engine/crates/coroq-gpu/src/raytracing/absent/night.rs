// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

const SWITCH: &str = "COROQ_RT_ABSENT_LIGHT_NIGHT";
const KEPT: f32 = 0.015;

fn least() -> f32 {
    static LEAST: OnceLock<f32> = OnceLock::new();
    *LEAST.get_or_init(|| {
        let least = least_from(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            least,
            "uniform light: at night, in a room, {} ({SWITCH})",
            if least > 0.0 { "it keeps at least this part of noon's level" } else { "it goes with the sky's" }
        );
        least
    })
}

fn least_from(value: Option<&str>) -> f32 {
    match value.map(str::trim) {
        Some("off") => 0.0,
        value => value.and_then(|v| v.parse().ok()).filter(|least| (0.0..=1.0).contains(least)).unwrap_or(KEPT),
    }
}

pub(super) fn share(sky: f32, room: Option<f32>) -> f32 {
    room.map_or(sky, |room| raised(sky, room, least()))
}

fn raised(sky: f32, room: f32, least: f32) -> f32 {
    sky + (sky.max(least) - sky) * room
}

#[cfg(test)]
mod tests {
    use super::super::{InPlace, LIGHT_LEVEL, LIGHT_TINT, light_in_place, records, rgb9e5, set_clock_source, set_indoors_source};
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    #[test]
    fn a_room_keeps_a_little_light_unless_told_otherwise() {
        for ours in [None, Some(""), Some("-0.1"), Some("1.1"), Some("nan"), Some("inf"), Some("x")] {
            assert_eq!(least_from(ours), KEPT, "{ours:?}");
        }
        for off in ["0", " 0 ", "0.0", "off"] {
            assert_eq!(least_from(Some(off)), 0.0, "{off}");
        }
        for (asked, least) in [("0.05", 0.05), (" 0.2 ", 0.2), ("1", 1.0)] {
            assert_eq!(least_from(Some(asked)), least, "{asked}");
        }
    }

    #[test]
    fn outdoors_by_day_and_when_off_the_light_is_the_same_to_the_bit() {
        for step in 0..=1000u16 {
            let sky = f32::from(step) / 1000.0;
            for least in [0.0, 0.05, 0.2, 1.0] {
                assert_eq!(raised(sky, 0.0, least).to_bits(), sky.to_bits(), "outdoors, {sky} {least}");
                if sky >= least {
                    for room in [0.0, 0.3, 1.0] {
                        assert_eq!(raised(sky, room, least).to_bits(), sky.to_bits(), "{sky} {room} {least}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_room_at_night_keeps_its_part_and_a_doorway_some_of_it() {
        assert_eq!(raised(0.0, 1.0, 0.05), 0.05);
        assert_eq!(raised(0.0, 0.5, 0.05), 0.025);
        assert!((raised(0.01, 1.0, 0.05) - 0.05).abs() < 1e-7);
        assert_eq!(share(0.3, None), 0.3, "a build whose rooms are not known");
    }

    #[test]
    fn at_night_only_a_room_is_lit() {
        const PLACE: &str = "COROQ_TEST_ROOM_AT_NIGHT";
        if !is_the_child() {
            let places =
                [("room", "", KEPT), ("room", "0.05", 0.05), ("room", "0", 0.0), ("street", "", 0.0), ("unknown", "", 0.0), ("own", "", 0.0)];
            for (place, least, part) in places {
                let own = if place == "own" { "0" } else { "1" };
                let asked = part.to_string();
                in_a_process_with(
                    module_path!(),
                    "at_night_only_a_room_is_lit",
                    false,
                    &[(PLACE, place), (SWITCH, least), ("COROQ_TEST_PART", &asked), ("COROQ_RT_ABSENT_LIGHT_OWN", own)],
                );
            }
            return;
        }
        crate::raytracing::structures::configure(false);
        let place = std::env::var(PLACE).expect("the place");
        let part: f32 = std::env::var("COROQ_TEST_PART").expect("the part").parse().expect("a number");
        match place.as_str() {
            "room" | "own" => set_indoors_source(|| 1.0),
            "street" => set_indoors_source(|| 0.0),
            _ => {}
        }
        set_clock_source(|| {
            let mut clock = [0u8; 32];
            (clock[0x4], clock[0x8], clock[0x10]) = (8, 5, 22);
            Some(clock)
        });
        let word = rgb9e5(LIGHT_TINT.map(|c| c * (LIGHT_LEVEL * part)));
        assert_eq!(word == 0, part == 0.0);
        let alone = if place == "street" { 0.0 } else { 1.0 };
        for _ in 0..3 {
            assert_eq!(light_in_place(), Some(InPlace { word, part: alone, reflected_too: false }), "{place}");
        }
        assert_eq!(records::least(), None, "{place}: what the phone measures follows the sky");
    }
}
