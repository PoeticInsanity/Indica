// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::light_hold::{MADE, SWITCH as HOLD};
use super::super::{LIGHT, RADEON, TIMED_ON_A_RYZEN, the_light_may_rest, was_made};
use super::*;
use crate::raytracing::rested;

#[test]
fn one_switch_gives_the_thirteen_timed_on_a_ryzen_back_on_a_radeon_alone() {
    let name = "one_switch_gives_the_thirteen_timed_on_a_ryzen_back_on_a_radeon_alone";
    let runs = |vendor: u32| of_the_cards_of(vendor).map(|form| form.program).collect::<BTreeSet<_>>();
    let waits = |hash: &&str| named(hash).lot.is_some_and(|lot| !lot.unasked_by(AMD));
    let by_themselves: Vec<_> = TIMED_ON_A_RYZEN.into_iter().filter(|hash| !waits(hash)).collect();
    if !is_the_child() {
        assert_eq!(by_themselves.len(), TIMED_ON_A_RYZEN.len() - 4, "four are of the screen");
        assert!(by_themselves.iter().all(|hash| runs(AMD).contains(hash)), "without the switch");
        in_a_process_with(module_path!(), name, true, &[(RADEON, " 0 ")]);
        return;
    }
    let left = ["940c2635dc1312f4", "34fb51b8a0312e82", "f0c91b4d2578f5bf", "8cb27ccf2d50c606", "191ecaed66eea3b1"];
    assert_eq!(runs(AMD), BTreeSet::from(left));
    assert!(TIMED_ON_A_RYZEN.iter().all(|hash| named(hash).on(AMD) == Asked), "each can still be asked for");
    assert!(PROGRAMS.iter().all(|program| program.on(NVIDIA) == Unasked));
    let on_a_geforce = runs(NVIDIA);
    assert!(by_themselves.iter().all(|hash| on_a_geforce.contains(hash)));
}

#[test]
fn the_light_of_the_rays_goes_back_to_the_title_in_every_form_of_ours() {
    let name = "the_light_of_the_rays_goes_back_to_the_title_in_every_form_of_ours";
    let turns = format!("{}:1f", LIGHT.switch);
    let cases: [(&[(&str, &str)], [bool; 3], bool, bool); 5] = [
        (&[], [true; 3], true, false),
        (&[(HOLD, "1")], [true; 3], false, true),
        (&[(LIGHT.switch, "0")], [false; 3], false, false),
        (&[(LIGHT.switch, "0"), (HOLD, "1")], [false; 3], false, false),
        (&[("COROQ_TURNS", turns.as_str())], [true, false, true], false, false),
    ];
    for (given, whole, at_rest, holds) in cases {
        if !is_the_child() {
            let given = [&[(SWITCH, "1")], given].concat();
            in_a_process_with(module_path!(), name, true, &given);
            continue;
        }
        let as_given = |switch: &str| given.iter().find(|(name, _)| *name == switch).map(|(_, value)| *value);
        let asked = |switch: &str| std::env::var(switch).ok();
        if [HOLD, LIGHT.switch, "COROQ_TURNS"].into_iter().any(|switch| asked(switch).as_deref() != as_given(switch)) {
            continue;
        }
        crate::host::install_warp();
        rested::LIGHT.asks();
        let light = named("34fb51b8a0312e82");
        let program = if whole[0] { ours(light) } else { [of_the_title(light)] };
        let pending = Pending::holding(made_of(&program, light.hash));
        let made = pending.made.get().and_then(Option::as_ref).expect("made");
        assert_eq!(the_light_may_rest(), at_rest, "{given:?}");
        assert_eq!(ours_is_wanted(&of_the_title(light)), whole[0], "{given:?}");
        if whole[0] {
            let _ = LOOKS_SHARED_MADE.set(made_of(&ours(&LOOKS_SHARED), light.hash));
        }
        if holds {
            let _ = MADE.set(made_of(&ours(&LIGHT_HOLD), light.hash));
        }
        was_made(&pending, made, Duration::ZERO);
        assert_eq!(MADE.get().is_some(), holds, "{given:?}");
        let in_turns = whole[0] != whole[1];
        assert_eq!(pending.titles.get().is_some_and(Option::is_some), in_turns, "before its first turn: {given:?}");
        let ours_now = [0, 1, 2].map(|turn| {
            crate::diag::turns::of_a_replay(turn);
            runs(of_this_turn(&pending, made))
        });
        assert_eq!(ours_now, whole, "{given:?}");
        return;
    }
    assert!(!is_the_child(), "none of these was played");
}
