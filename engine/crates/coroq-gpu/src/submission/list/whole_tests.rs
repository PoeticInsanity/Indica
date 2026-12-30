// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::parts_tests::{DISPATCH, RECORD, Title, WIDE, WITHIN, in_parts, once_each, pipeline};
use super::*;
use crate::diag::turns::of_a_replay;
use crate::host::HostList;
use crate::host::middle::{self, fog::rests as fog, kept_for_test};
use crate::presentation::display::set_title_output;
use crate::presentation::middle_image::{Player, turn};
use crate::presentation::upscale::raw_shadows;
use crate::submission::draw::State;
use crate::submission::draw::drops::Why;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::frame::pass_for_test;
use crate::submission::indirect::unwritten::{Hold, KEPT};
use crate::submission::indirect::whole::{self, CARD_FOR_TEST, LEAST, SWITCH};
use crate::submission::indirect::{GROUPS_PER_PART, LAMP_FORMS, TILE_FORMS, counted, numbers};

const CARD: &str = "COROQ_TEST_GROUPS_AT_ONCE";
const PAST: u32 = 129_600;
const COUNTS: [u32; 3] = [WITHIN, GROUPS_PER_PART, PAST];
const GLASS: &str = "34992f2b65a789a5";
const LIGHT: &str = "2dc364df5d3278b8";
const PROBES: &str = "3592426e3e9142d8";
const TILES: [u64; 2] = [0x3932_709b_61f0_74d0, 0x5e7c_d6d3_557a_6c35];
const AFTER_THE_FOG: [&str; 2] = ["1a90e86251be0059", "731a39171b568298"];
const WITH_ROWS: &str = "2561af9577c47289";
const WITH_THE_LIGHT: [&str; 2] = ["5af5bbc0c3267799", "0e90505eff274aa4"];
const WITH_THE_PANES: [&str; 2] = ["f9ed53343e371f47", "9d1d228b02e56a96"];

fn number(hash: &str) -> u64 {
    u64::from_str_radix(hash, 16).expect("a number")
}

fn in_the_child(test: &str, more: &[(&str, &str)]) {
    in_a_process_with(module_path!(), test, true, &[&[("COROQ_COMPILE_COMMIT_GUARD", "0")], more].concat());
}

fn on_a_card_that_takes(most: Option<u32>) -> Title {
    if let Some(most) = most {
        CARD_FOR_TEST.set(most).expect("set once");
    }
    crate::host::install_warp();
    let title = Title::new(&COUNTS);
    set_title_output(WIDE);
    title
}

fn asks_for_a_bound(title: &Title, hash: &str) -> bool {
    let mut asks = false;
    recorded(title, hash, |_, state| asks = state.clamps_in_parts(DISPATCH, 1, false, title.at));
    asks
}

fn recorded(title: &Title, hash: &str, calls: impl FnOnce(&HostList, &mut State)) {
    let list = title.list();
    let program = pipeline(number(hash));
    with_recording(list, |host, state| {
        state.set_pipeline(program);
        calls(host, state);
    })
    .expect("a list that records");
    assert_eq!(close(list), S_OK);
}

fn goes_whole(title: &Title, hash: &str) -> bool {
    let whole = !asks_for_a_bound(title, hash);
    for (k, groups) in COUNTS.into_iter().enumerate() {
        let (read, marks) = title.run(k, number(hash));
        let made = if whole { vec![[groups, 1, 1]] } else { in_parts(groups, 4) };
        assert_eq!(read, made, "{hash}, {groups} groups");
        let run_at_once = groups <= GROUPS_PER_PART;
        assert!((whole && !run_at_once) || once_each(&marks, groups), "{hash}, {groups} groups");
    }
    whole
}

#[test]
fn launches_past_the_limit_go_whole_and_run_each_group_once() {
    if !is_the_child() {
        return in_the_child("launches_past_the_limit_go_whole_and_run_each_group_once", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    for hash in LAMP_FORMS.iter().chain(TILE_FORMS).copied().chain([GLASS, LIGHT]) {
        assert!(goes_whole(&title, hash), "{hash}");
    }
    assert!(!goes_whole(&title, WITH_ROWS), "its rows are cut with it");
}

#[test]
fn launches_run_in_parts_again_after_a_dispatch_was_left_out() {
    if !is_the_child() {
        return in_the_child("launches_run_in_parts_again_after_a_dispatch_was_left_out", &[]);
    }
    let title = on_a_card_that_takes(Some(u32::MAX));
    assert!(goes_whole(&title, GLASS));
    let missing = Hold::begun();
    assert!(!goes_whole(&title, GLASS), "a program is missing");
    drop(missing);
    assert!(goes_whole(&title, GLASS));

    let nowhere = 16 * RECORD;
    recorded(&title, LIGHT, |host, state| {
        assert!(!state.execute_indirect(host, (DISPATCH, RECORD as u32, 1), nowhere, None, nowhere));
        assert_eq!(state.count_dropped(), Why::Numbers);
    });
    assert!(!goes_whole(&title, GLASS), "what it should have written may be read");
    pass_for_test(KEPT);
    assert!(!goes_whole(&title, GLASS), "in the frames after it too");
    pass_for_test(1);
    assert!(goes_whole(&title, GLASS));
}

fn whole_after_a_reset(test: &str, more: &[(&str, &str)]) -> Option<[bool; 3]> {
    if !is_the_child() {
        in_the_child(test, more);
        return None;
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(goes_whole(&title, LIGHT));
    crate::presentation::upscale::dlss::resetting();
    let first = goes_whole(&title, LIGHT);
    pass_for_test(KEPT);
    let last = goes_whole(&title, LIGHT);
    pass_for_test(1);
    Some([first, last, goes_whole(&title, LIGHT)])
}

#[test]
fn launches_run_in_parts_in_the_frames_after_a_reset_of_the_renderer() {
    let whole = whole_after_a_reset("launches_run_in_parts_in_the_frames_after_a_reset_of_the_renderer", &[]);
    assert!(whole.is_none_or(|whole| whole == [false, false, true]), "{whole:?}");
}

#[test]
fn a_program_that_starts_to_run_or_runs_again_goes_in_parts_first() {
    if !is_the_child() {
        return in_the_child("a_program_that_starts_to_run_or_runs_again_goes_in_parts_first", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    whole::NEW_FOR_TEST.store(true, std::sync::atomic::Ordering::Relaxed);
    let whole_after = |frames: u64| {
        for _ in 0..frames {
            pass_for_test(1);
            asks_for_a_bound(&title, LIGHT);
        }
        goes_whole(&title, LIGHT)
    };
    assert_eq!([whole_after(0), whole_after(KEPT - 1), whole_after(1)], [false, false, true]);
    pass_for_test(20);
    assert_eq!([whole_after(0), whole_after(KEPT - 1), whole_after(1)], [false, false, true], "gone, then back");
}

#[test]
fn the_number_of_a_launch_is_the_one_the_title_wrote() {
    let asked = [(numbers::SWITCH, "1"), (SWITCH, "0")];
    if !is_the_child() {
        return in_the_child("the_number_of_a_launch_is_the_one_the_title_wrote", &asked);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    let counts = [0xdead_beef, LEAST, LEAST + 1, 0];
    pass_for_test(1000);
    crate::presentation::upscale::dlss::resetting();
    for (k, groups) in counts.into_iter().enumerate() {
        unsafe { ((title.at + k as u64 * RECORD) as *mut [u32; 3]).write([groups, 1, 1]) };
        title.run(k, number(LIGHT));
    }
    pass_for_test(numbers::LANDED);
    let said = numbers::tests::said_so_far();
    let read = [(counts[0], true), (LEAST, false), (LEAST + 1, true), (0, false)].map(|(n, past)| (number(LIGHT), n, past));
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!((said[0].1, said[0].2.as_slice()), (0, &read[..]));

    unsafe { (title.at as *mut [u32; 3]).write([5, 1, 1]) };
    for _ in 0..20 {
        pass_for_test(1);
        title.run(0, number(LIGHT));
    }
    drop(numbers::tests::said_so_far());
    let said = numbers::tests::said_once_the_card_is_lost();
    assert_eq!(said.len() as u64, numbers::LANDED, "{said:?}");
    assert!(said.iter().all(|(_, _, launches)| launches[..] == [(number(LIGHT), 5, false)]), "{said:?}");
}

#[test]
fn launches_go_whole_after_a_reset_when_asked() {
    let asked = [("COROQ_INDIRECT_NEW_IN_PARTS", "0")];
    let whole = whole_after_a_reset("launches_go_whole_after_a_reset_when_asked", &asked);
    assert!(whole.is_none_or(|whole| whole == [true; 3]), "{whole:?}");
}

#[test]
fn launches_go_whole_while_the_light_rests_where_known_passes_counted_for_them() {
    if !is_the_child() {
        return in_the_child("launches_go_whole_while_the_light_rests_where_known_passes_counted_for_them", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    let others = [LIGHT, PROBES, LAMP_FORMS[0], TILE_FORMS[0], WITH_ROWS];
    let lists = title.at..title.at + 0x80;
    let counted_for = || TILES.iter().for_each(|&pass| counted::ran(pass, |_| Some(lists.clone())));
    whole::rests();
    assert!(!goes_whole(&title, GLASS), "it is not known who counted for it");
    counted_for();
    assert!(goes_whole(&title, GLASS), "counted for by passes that never read what the light left");
    others.into_iter().for_each(|hash| assert!(!goes_whole(&title, hash), "{hash}, though its record is there"));

    let shared = lists.end - 4..lists.end + 0x1000;
    counted::left_unwritten(Some(shared.clone()));
    assert!(!goes_whole(&title, GLASS), "a pass left out would have written over a part of the same memory");
    counted_for();
    counted::left_unwritten(Some(lists.end..shared.end));
    assert!(goes_whole(&title, GLASS), "a pass left out would have written beside it");
    counted::left_unwritten(None);
    assert!(!goes_whole(&title, GLASS), "it is not known where a pass left out would have written");

    counted_for();
    pass_for_test(1);
    assert!(goes_whole(&title, GLASS), "in the frame after");
    pass_for_test(1);
    assert!(!goes_whole(&title, GLASS), "what was counted two frames ago");
    counted_for();
    whole::left_out();
    assert!(!goes_whole(&title, GLASS), "a dispatch was left out for a fault");
    pass_for_test(KEPT + 1);
    assert!([GLASS, LIGHT, PROBES].into_iter().all(|hash| goes_whole(&title, hash)), "the light rests no more");
}

#[test]
fn launches_go_whole_in_an_image_drawn_again_only_where_their_numbers_are_made_in_it_too() {
    if !is_the_child() {
        return in_the_child(
            "launches_go_whole_in_an_image_drawn_again_only_where_their_numbers_are_made_in_it_too",
            &[("COROQ_MIDDLE_IMAGE", "1")],
        );
    }
    let title = on_a_card_that_takes(Some(LEAST));
    let goes_again = |hash: &str| {
        let mut again = true;
        recorded(&title, hash, |host, state| {
            state.execute_indirect(host, (DISPATCH, RECORD as u32, 1), title.at, None, title.at);
            again = host.may_run_again_for_test();
        });
        again
    };
    let counted_for = |[clears, counts]: [u64; 2]| {
        let lists = title.at..title.at + 0x80;
        [clears, counts].into_iter().for_each(|pass| counted::ran(pass, |_| Some(lists.clone())));
    };
    assert!(middle::runs_again());
    kept_for_test(GLASS, "panes");
    kept_for_test(WITH_THE_LIGHT[0], "light");
    kept_for_test(WITH_THE_PANES[0], "panes");
    let numbers = |[clears, counts]: [&str; 2]| [number(clears), number(counts)];

    assert!(!goes_whole(&title, GLASS), "it is not known who made its numbers");
    counted_for(TILES);
    assert!(goes_whole(&title, GLASS), "they are made again");
    assert!(goes_again(GLASS));
    [LIGHT, PROBES, LAMP_FORMS[0], TILE_FORMS[0]].into_iter().for_each(|hash| assert!(!goes_whole(&title, hash), "{hash}"));
    counted_for(numbers(WITH_THE_LIGHT));
    assert!(!goes_whole(&title, GLASS), "nothing clears them in it when the light is taken from the title's");
    counted_for(numbers(WITH_THE_PANES));
    assert!(goes_whole(&title, GLASS), "left out of it with the launch itself");

    turn(Player::Never);
    assert!(!middle::runs_again());
    counted_for(numbers(WITH_THE_LIGHT));
    assert!([GLASS, LIGHT].into_iter().all(|hash| goes_whole(&title, hash)), "no image is drawn again");
    assert!(!goes_again(LIGHT), "and this one cannot be");
}

#[test]
fn launches_run_in_parts_after_a_program_was_left_out_by_name() {
    if !is_the_child() {
        return in_the_child("launches_run_in_parts_after_a_program_was_left_out_by_name", &[("COROQ_SKIP_PIPELINES", LIGHT)]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(goes_whole(&title, GLASS));
    recorded(&title, LIGHT, |host, state| state.dispatch(host, 1, 1, 1, false));
    assert!(!goes_whole(&title, GLASS), "what it should have written may be read");
}

#[test]
fn launches_after_the_fog_run_in_parts_while_it_may_rest() {
    if !is_the_child() {
        return in_the_child("launches_after_the_fog_run_in_parts_while_it_may_rest", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(AFTER_THE_FOG.into_iter().all(|hash| goes_whole(&title, hash)));
    fog::asks();
    for said in [fog::Fog::Runs, fog::Fog::Keeps, fog::Fog::Rests] {
        fog::choose(said);
        assert!(!AFTER_THE_FOG.into_iter().any(|hash| goes_whole(&title, hash)));
        assert!([GLASS, LIGHT, LAMP_FORMS[0]].into_iter().all(|hash| goes_whole(&title, hash)), "nothing of the fog's");
    }
}

#[test]
fn launches_after_the_fog_run_in_parts_while_an_image_in_the_middle_is_turned_off() {
    if !is_the_child() {
        return in_the_child(
            "launches_after_the_fog_run_in_parts_while_an_image_in_the_middle_is_turned_off",
            &[("COROQ_MIDDLE_IMAGE", "1"), ("COROQ_MIDDLE_IMAGE_FOG_RESTS", "1")],
        );
    }
    let title = on_a_card_that_takes(Some(LEAST));
    fog::asks();
    fog::choose(fog::Fog::Keeps);
    assert!(middle::runs_again() && !fog::may_rest() && !fog::followed());
    turn(Player::Never);
    assert!(fog::may_rest() && fog::followed());
    assert!(!AFTER_THE_FOG.into_iter().any(|hash| goes_whole(&title, hash)));
    turn(Player::Always);
    assert!(middle::runs_again() && !fog::may_rest() && !fog::followed());
}

#[test]
fn launches_run_in_parts_while_the_passes_that_clean_the_shadows_are_left_out() {
    if !is_the_child() {
        return in_the_child(
            "launches_run_in_parts_while_the_passes_that_clean_the_shadows_are_left_out",
            &[("COROQ_RAW_SHADOWS", "1")],
        );
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(goes_whole(&title, LAMP_FORMS[0]));
    raw_shadows::took(true);
    assert!(!goes_whole(&title, LAMP_FORMS[0]));
}

#[test]
fn launches_run_in_parts_after_a_list_that_could_not_be_made() {
    if !is_the_child() {
        return in_the_child("launches_run_in_parts_after_a_list_that_could_not_be_made", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(goes_whole(&title, GLASS));
    let list = title.list();
    let of_the_card = unsafe { &mut *list.cast_mut().cast::<List>() }.host.take();
    let ran = |list: This| with_state(list, |host, state| state.dispatch(host, 1, 1, 1, false));
    ran(list);
    assert!(!goes_whole(&title, GLASS), "all it held is missing");
    drop(of_the_card);
}

#[test]
fn launches_run_in_parts_after_a_list_given_up_was_sent_after_all() {
    if !is_the_child() {
        return in_the_child("launches_run_in_parts_after_a_list_given_up_was_sent_after_all", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    let (sent, late) = (title.list(), title.list());
    assert_eq!(claim_or_drop(&[sent]), None);
    assert!(goes_whole(&title, GLASS));
    host_list(late).expect("a list").fence_number().given_up_for_test();
    assert_eq!(claim_or_drop(&[sent, late]), Some(vec![sent]));
    assert!(!goes_whole(&title, GLASS), "all it held is missing");
}

#[test]
fn launches_run_in_parts_after_an_indirect_call_of_an_unknown_shape() {
    if !is_the_child() {
        return in_the_child("launches_run_in_parts_after_an_indirect_call_of_an_unknown_shape", &[]);
    }
    let title = on_a_card_that_takes(Some(LEAST));
    assert!(goes_whole(&title, GLASS));
    let nothing = std::ptr::null();
    execute_indirect(title.list(), nothing, 1, nothing, 0, nothing, 0);
    assert!(!goes_whole(&title, GLASS), "what it should have run is missing");
}

#[test]
fn launches_run_in_parts_as_before_where_whole_ones_are_not_for_them() {
    const NAME: &str = "launches_run_in_parts_as_before_where_whole_ones_are_not_for_them";
    if !is_the_child() {
        let (all, limit, below) = (u32::MAX.to_string(), GROUPS_PER_PART.to_string(), (LEAST - 1).to_string());
        for role in [
            &[][..],
            &[(CARD, limit.as_str())],
            &[(CARD, below.as_str())],
            &[(CARD, all.as_str()), (SWITCH, "0")],
            &[(CARD, all.as_str()), ("COROQ_INDIRECT_GUARD", "1")],
            &[(CARD, all.as_str()), ("COROQ_INDIRECT_MISSING_GUARD", "0")],
            &[(CARD, all.as_str()), ("COROQ_RT_TIER", "0")],
        ] {
            in_the_child(NAME, role);
        }
        return;
    }
    let title = on_a_card_that_takes(std::env::var(CARD).ok().map(|most| most.parse().expect("a count of groups")));
    for hash in [LAMP_FORMS[0], TILE_FORMS[0], GLASS, LIGHT, WITH_ROWS] {
        assert!(!goes_whole(&title, hash), "{hash}");
    }
}

#[test]
fn launches_go_whole_and_in_parts_by_turns() {
    if !is_the_child() {
        let turns = format!("{SWITCH}:1f");
        return in_the_child("launches_go_whole_and_in_parts_by_turns", &[("COROQ_TURNS", &turns)]);
    }
    let title = on_a_card_that_takes(Some(u32::MAX));
    let whole = [0, 1, 2, 3].map(|turn| {
        of_a_replay(turn);
        goes_whole(&title, GLASS)
    });
    assert_eq!(whole, [true, false, true, false]);
}
