// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::raytracing::structures;

const SWITCH: &str = "COROQ_RT_ABSENT_FAILED";

fn wanted(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

pub(crate) fn failed() -> bool {
    static ANSWERED: OnceLock<bool> = OnceLock::new();
    structures::setup_failed()
        && !structures::given_up()
        && *ANSWERED.get_or_init(|| {
            let answered = super::on() && wanted(std::env::var(SWITCH).ok().as_deref());
            tracing::warn!(
                on = answered,
                "host ray tracing: asked for, but it could not start: {} ({SWITCH})",
                if answered {
                    "a light of our own stands in for the light of its rays, as while they are held back"
                } else {
                    "what the memory held stays where its rays would have brought their light"
                }
            );
            answered
        })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::super::{InPlace, LIGHT_LEVEL, colour_of_the_hold, light_in_place, records, rgb9e5, set_indoors_source};
    use super::*;
    use crate::raytracing::structures::Standing;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

    #[test]
    fn a_failure_is_answered_unless_told_otherwise() {
        assert!([None, Some(""), Some("1"), Some("on")].into_iter().all(wanted));
        assert!(![Some("0"), Some(" 0 "), Some("OFF")].into_iter().any(wanted));
    }

    #[test]
    fn rooms_and_open_places_are_lit_when_ray_tracing_was_asked_for_and_could_not_start() {
        const CASE: &str = "COROQ_TEST_RAYS_THAT_FAIL";
        static TOLD: AtomicU32 = AtomicU32::new(0);
        if !is_the_child() {
            for (case, setup, answered) in
                [("a room", "fail", "1"), ("open air", "fail", "1"), ("as before", "fail", "0"), ("rays", "", "1")]
            {
                in_a_process_with(
                    module_path!(),
                    "rooms_and_open_places_are_lit_when_ray_tracing_was_asked_for_and_could_not_start",
                    true,
                    &[(CASE, case), ("COROQ_RT_SETUP", setup), (SWITCH, answered), ("COROQ_RT_POSITIONS_MB", "8")],
                );
            }
            return;
        }
        let case = std::env::var(CASE).expect("the case");
        crate::host::install_warp();
        let room = f32::from(u8::from(case != "open air"));
        set_indoors_source(if room == 1.0 { || 1.0 } else { || 0.0 });
        structures::when_the_setup_fails(|| {
            TOLD.fetch_add(1, Relaxed);
        });
        assert!(structures::requested() && structures::queries(), "the software card traces rays, and they are asked for");
        assert_eq!(light_in_place(), None, "nothing failed yet");
        crate::raytracing::bvh::now_hooked(0);
        let [made, again] = [(); 2].map(|()| structures::reserves_blocks().is_some());
        assert_eq!((made, again), (case == "rays", made), "{case}");
        assert_eq!(TOLD.load(Relaxed), u32::from(!made), "{case}: the player is told once");
        let lit = ["a room", "open air"].contains(&case.as_str());
        let light = InPlace { word: rgb9e5(colour_of_the_hold(LIGHT_LEVEL, 1.0, room)), part: 1.0, reflected_too: true };
        assert_eq!(light_in_place(), lit.then_some(light), "{case}");
        assert_eq!(records::least().is_some(), lit, "{case}: what the phone measures");
        assert!(!structures::title_shadows_off(), "{case}: the title's settings stay those of its start");
        assert_eq!(structures::rays_run(), made, "{case}");
        assert_eq!(structures::standing(), if made { Standing::On } else { Standing::SetupFailed }, "{case}");
    }
}
