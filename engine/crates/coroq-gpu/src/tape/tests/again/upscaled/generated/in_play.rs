// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const GOES_ON: &str = "COROQ_UPSCALER_GOES_ON";
const FIRST_CALL_AHEAD: &str = "COROQ_FG_FIRST_CALL_AHEAD";
const WAITED: &str = "turn the generated images on in play, each image waiting for the part being made";
const WITHOUT: &str = "turn the generated images on in play, each image going on without the part being made";
const FIRST_CALLED_HERE: &str = "turn the generated images on in play, the first call on the part taking long";
const FIRST_CALLED_AHEAD: &str = "turn the generated images on in play, the first call on the part taking long and made ahead";
const FIRST_CALL_MS: u32 = 600;
const BACK: &str = " is back, after the images shown without it";
const MADE_IN_MS: u32 = 600;
const BEFORE: u64 = 6;
const LONGEST: Duration = Duration::from_millis(250);
const WAITED_FOR: Duration = Duration::from_millis(490);
const SHOWN_MEANWHILE: usize = 6;
const GENERATED_IN_A_ROW: usize = 3;

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    [GOES_ON, FIRST_CALL_AHEAD].into_iter().for_each(|switch| _ = child.env_remove(switch));
    if [WAITED, WITHOUT, FIRST_CALLED_HERE, FIRST_CALLED_AHEAD].contains(&role) {
        child.envs([("COROQ_FG_PRESENT_QUEUE", "1"), ("COROQ_FG_HISTORY_BREAKS", "0"), ("COROQ_FG_HANG_FALLBACK", "0")]);
        child.env(ROOM, "wait").env(GOES_ON, if role == WAITED { "0" } else { "1" });
        child.env(FIRST_CALL_AHEAD, if role == FIRST_CALLED_AHEAD { "1" } else { "0" });
    }
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    called: Duration,
    waited: Duration,
    whole: Duration,
    pictures: usize,
    upscaled: bool,
    during_the_first_call: bool,
}

fn seen(player: &Player, image: u64) -> Seen {
    let (began, upscaled) = (Instant::now(), ngx_for_test::evaluated()[0]);
    let under_way = ngx_for_test::the_first_call_is_under_way();
    SENT.store(image, Ordering::Relaxed);
    crate::diag::capture::world_drawn_for_test();
    player.draws(image, Drawn::given(image), place_of(image));
    let (called, upscaled) = (began.elapsed(), ngx_for_test::evaluated()[0] != upscaled);
    let pictures = player.shows().len();
    let during_the_first_call = pictures > 0 && under_way && ngx_for_test::the_first_call_is_under_way();
    let seen = Seen { called, waited: ngx_lock::longest_wait(), whole: began.elapsed(), pictures, upscaled, during_the_first_call };
    println!("image {image}: {seen:?}");
    seen
}

fn turned_on_in_play(role: &str) {
    let goes_on = role != WAITED;
    let first_call = [FIRST_CALLED_HERE, FIRST_CALLED_AHEAD].contains(&role).then_some(role == FIRST_CALLED_AHEAD);
    let player = Player::new((By::TheTitle, 1));
    dlssfg::ask(0);
    player.scene.begins();
    player.gives_a_still_one();
    assert_eq!(player.shows().len(), 1);
    let before: Vec<Seen> = (1..=BEFORE).map(|image| seen(&player, image)).collect();
    assert!(before.iter().all(|seen| seen.upscaled && seen.pictures == 1), "{before:?}");
    ngx_for_test::takes_to_make_a_generator(MADE_IN_MS);
    if first_call.is_some() {
        ngx_for_test::takes_to_generate_first(FIRST_CALL_MS);
    }
    if first_call == Some(true) {
        ngx_for_test::holds_the_first_call();
    }
    dlssfg::ask(1);
    let (asked, mut after) = (Instant::now(), Vec::<Seen>::new());
    let mut without = 0;
    while !ends_with_generated(&after) {
        assert!(asked.elapsed() < TOO_LONG, "nothing is generated: {after:?}");
        after.push(seen(&player, BEFORE + 1 + after.len() as u64));
        without = after.iter().filter(|seen| !seen.upscaled).count();
        if without >= SHOWN_MEANWHILE {
            ngx_for_test::the_generator_may_be_made();
        }
        if after.iter().filter(|seen| seen.during_the_first_call).count() >= SHOWN_MEANWHILE {
            ngx_for_test::the_first_call_may_end();
        }
    }
    let first = after.iter().position(|seen| seen.pictures == 2).expect("generated");
    let (meanwhile, then) = after.split_at(first);
    let longest = after.iter().map(|seen| seen.waited).max().expect("an image");
    println!(
        "== {} images shown while the part was made, {without} of them without the upscaler, the longest wait {longest:?}, the longest call {:?}, {:?} from one to the next at most; generated {:?} after it was asked for",
        meanwhile.len(),
        after.iter().map(|seen| seen.called).max(),
        meanwhile.iter().map(|seen| seen.whole).max(),
        after[..=first].iter().map(|seen| seen.whole).sum::<Duration>()
    );
    assert!(then.iter().all(|seen| seen.upscaled && seen.pictures == 2), "{then:?}");
    assert_eq!(ngx_for_test::generators_made(), 1);
    let ahead = u32::from(first_call == Some(true));
    assert_eq!(ngx_for_test::evaluated_without_being_let_through(), ahead, "a part asked for meanwhile would hold that image up");
    if let Some(ahead) = first_call {
        let (by, stop) = (ngx_for_test::first_generated_by(), after.iter().map(|seen| seen.whole).max().expect("an image"));
        let during = after.iter().filter(|seen| seen.during_the_first_call).count();
        println!("== its first call by {by:?}, {during} images shown while it was under way, the longest image {stop:?}");
        assert_eq!(by == Some("coroq-fg-make"), ahead, "{by:?}");
        assert!(ahead || stop >= Duration::from_millis(FIRST_CALL_MS.into()), "{after:?}");
        assert!(if ahead { during >= SHOWN_MEANWHILE } else { during == 0 }, "{during} images: {after:?}");
    } else if goes_on {
        assert!(longest < LONGEST, "{after:?}");
    } else {
        assert!(after[0].whole + after[1].called >= WAITED_FOR && !after[1].upscaled, "{after:?}");
    }
    crate::host::host().expect("a card").log_messages();
}

fn ends_with_generated(images: &[Seen]) -> bool {
    images.iter().rev().take_while(|seen| seen.pictures == 2).count() >= GENERATED_IN_A_ROW
}

#[test]
fn no_image_in_play_waits_for_a_generator_that_takes_long_to_make() {
    const NAME: &str = "no_image_in_play_waits_for_a_generator_that_takes_long_to_make";
    if let Some((role, _)) = role() {
        return turned_on_in_play(&role);
    }
    for told in told_by(&format!("upscaled::generated::in_play::{NAME}"), [WAITED, WITHOUT]) {
        told.lines().filter(|line| line.contains("== ") || line.contains(BACK)).for_each(|line| println!("{line}"));
        assert_eq!(told.matches(BACK).count(), 1, "{told}");
        without_a_fault(&told);
    }
}

#[test]
fn no_image_in_play_waits_for_the_first_call_on_the_part_that_generates() {
    const NAME: &str = "no_image_in_play_waits_for_the_first_call_on_the_part_that_generates";
    if let Some((role, _)) = role() {
        return turned_on_in_play(&role);
    }
    for told in told_by(&format!("upscaled::generated::in_play::{NAME}"), [FIRST_CALLED_HERE, FIRST_CALLED_AHEAD]) {
        told.lines().filter(|line| line.contains("== ") || line.contains(BACK)).for_each(|line| println!("{line}"));
        without_a_fault(&told);
    }
}
