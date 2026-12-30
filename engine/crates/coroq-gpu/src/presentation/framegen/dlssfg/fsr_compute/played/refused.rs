// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::framegen::unlocker;
use crate::presentation::upscale::ngx_for_test as ngx;

const AGAIN: &str = "COROQ_REFUSED_AGAIN_MS";
const FIRST: Duration = Duration::from_millis(200);
const LONG_ENOUGH: Duration = Duration::from_secs(4);

fn plays() {
    let again = std::env::var(AGAIN).as_deref() != Ok("0");
    ngx::refuses_to_make(2);
    let mut title = asking_a_stand_in();
    let mut n = 0;
    let mut frame = |title: &mut Title| {
        n += 1;
        title.frame(n, false)
    };
    until("the first refusal", || {
        assert!(!frame(&mut title), "generated without a feature");
        (ngx::left_to_refuse() == 1).then_some(())
    });
    let refused = Instant::now();
    let mut back = None;
    while back.is_none() && refused.elapsed() < LONG_ENOUGH {
        back = frame(&mut title).then(|| refused.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("the first generated picture after two refusals: {back:?}");
    assert_eq!(back.is_some(), again, "{} left to refuse", ngx::left_to_refuse());
    if let Some(back) = back {
        assert!(back >= 3 * FIRST, "asked again without a wait");
        let rest = asked_again::Rest::after(None, Instant::now());
        held(&PRESENTING).as_mut().expect("a presenter").resting = Some(rest);
        assert!(!frame(&mut title), "no textures, and it rests");
        until("the pictures after the rest", || frame(&mut title).then_some(()));
        assert!(rest.over(Instant::now()));
        title.settled();
    }
    title.ends();
}

#[test]
fn a_generator_that_could_not_be_made_is_asked_for_again_and_generates() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "a_generator_that_could_not_be_made_is_asked_for_again_and_generates";
    let ended_well = ["200", "0"].map(|first| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (AGAIN, first)];
        in_a_process_of_its_own(module_path!(), test, "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}

fn plays_with_busy_lists() {
    let again = std::env::var(AGAIN).as_deref() != Ok("0");
    let mut title = asking_a_stand_in();
    let mut n = 0;
    let mut frame = |title: &mut Title| {
        n += 1;
        title.frame(n, false)
    };
    until("the first generated picture", || frame(&mut title).then_some(()));
    title.settled();
    let ours = |busy: bool| {
        for own in &held(&PRESENTING).as_ref().expect("a presenter").lists {
            unsafe { if busy { own.list.Reset(&own.allocator, None) } else { own.list.Close() } }.expect("a list of ours");
        }
    };
    ours(true);
    let since = Instant::now();
    assert!(!frame(&mut title), "no list of ours can be written");
    ours(false);
    assert_eq!(GAVE_UP[Generator::Dlss.index()].get().is_none(), again);
    if again {
        until("the pictures after it", || frame(&mut title).then_some(()));
        println!("the first generated picture after a list that did not run: {:?}", since.elapsed());
        assert!(since.elapsed() >= FIRST, "asked again without a wait");
        title.settled();
    }
    title.ends();
}

#[test]
fn a_list_of_ours_that_does_not_run_once_does_not_end_the_generation() {
    if std::env::var_os(CHILD).is_some() {
        return plays_with_busy_lists();
    }
    let test = "a_list_of_ours_that_does_not_run_once_does_not_end_the_generation";
    let ended_well = ["200", "0"].map(|first| in_a_process_of_its_own(module_path!(), test, "0", &[(SOFTWARE, "1"), (AGAIN, first)]).1);
    assert_eq!(ended_well, [true; 2]);
}

const BACK: &str = "COROQ_MFG_UNLOCKER_BACK_TO_2X";

fn plays_above_its_own_count() {
    let back = std::env::var(BACK).as_deref() != Ok("0");
    unlocker::set_outcome(unlocker::Outcome { loaded: true, reason_id: "loaded", reason: String::new(), tier: "rtx40" });
    ngx::generates_at_most(1);
    let mut title = asking_a_stand_in();
    assert_eq!(offered_by(Generator::Dlss), Ok(unlocker::MOST_GENERATED));
    ask(3);
    assert_eq!(given_each(), 3);
    let mut n = 0;
    until("the end of the refusals", || {
        n += 1;
        title.frame(n, false);
        let given_up = GAVE_UP[Generator::Dlss.index()].get().is_some();
        (given_up || ngx::evaluated()[0] != 0).then_some(())
    });
    println!("the refusals are over at frame {n}: {:?}", offered_by(Generator::Dlss));
    if back {
        assert_eq!((offered_by(Generator::Dlss), generated_each(), given_each(), asked()), (Ok(1), 1, 1, 3));
        for _ in 0..FAILURES_TO_GIVE_UP {
            n += 1;
            assert!(title.frame(n, false), "frame {n}");
        }
        title.settled();
    } else {
        assert!(offered_by(Generator::Dlss).is_err() && ngx::evaluated()[0] == 0);
        assert_eq!((given_each(), asked()), (0, 3));
    }
    title.ends();
}

#[test]
fn a_limit_that_was_not_lifted_leaves_the_cards_own_count() {
    if std::env::var_os(CHILD).is_some() {
        return plays_above_its_own_count();
    }
    let test = "a_limit_that_was_not_lifted_leaves_the_cards_own_count";
    let ended_well = ["1", "0"].map(|back| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (BACK, back)];
        in_a_process_of_its_own(module_path!(), test, "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}
