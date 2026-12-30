// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::framegen::world_first;

const LATER: &str = "COROQ_GENERATOR_WORLD_S";
const LONG: Duration = Duration::from_secs(1);
const IMAGES: u32 = 40;

fn plays() {
    let later = std::env::var(LATER).as_deref() != Ok("0");
    let mut title = asking_a_stand_in();
    title.apart = true;
    let made = || FEATURES[Generator::Dlss.index()].load(Relaxed);
    let mut n = 0;
    let mut frame = |title: &mut Title| {
        n += 1;
        world_first::image();
        title.frame(n, false)
    };
    let before = (0..IMAGES).filter(|_| { std::thread::sleep(Duration::from_millis(5)); frame(&mut title) }).count();
    println!("before the world is drawn: {before} of {IMAGES} images generated for, {} features made", made());
    assert_eq!([before == 0, made() == 0, generated_each() == 0], [later; 3]);
    assert!(requested() && will_generate(), "it is still asked for");
    assert_eq!(asked_for_streamline().1 == 0, later, "what the runtimes of the others are told");
    assert_eq!([requested_now(), will_generate_now()], [!later; 2]);
    crate::diag::capture::world_drawn_for_test();
    let drawn = Instant::now();
    until("the first generated picture", || frame(&mut title).then_some(()));
    let first = drawn.elapsed();
    println!("the first one {first:?} after the world");
    assert_eq!(first >= LONG, later);
    assert!(requested_now() && will_generate_now() && made() == 1);
    (0..4).for_each(|_| assert!(frame(&mut title)));
    crate::diag::capture::world_left_for_test();
    let loading = (0..IMAGES).filter(|_| frame(&mut title)).count();
    println!("while it loads: {loading} of {IMAGES} images generated for");
    assert_eq!(loading < IMAGES as usize, later, "{loading}");
    crate::diag::capture::world_drawn_for_test();
    let back = Instant::now();
    until("a generated picture after the loading screen", || frame(&mut title).then_some(()));
    let first = back.elapsed();
    println!("the first one {first:?} after the world is back");
    assert_eq!(first >= LONG, later);
    assert!(requested_now() && will_generate_now());
    assert_eq!(made(), 1, "what makes the images is kept");
    title.settled();
    title.ends();
}

#[test]
fn told_to_wait_for_the_world_no_feature_is_made_and_no_picture_is_generated_until_it_is_drawn() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "told_to_wait_for_the_world_no_feature_is_made_and_no_picture_is_generated_until_it_is_drawn";
    for later in ["1", "0"] {
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &[(SOFTWARE, "1"), (LATER, later)]);
        assert!(ended_well, "{said}");
        for line in ["held until the world", "let go, the world has been drawn", "a loading screen;", "goes on after the loading screen"] {
            assert_eq!(said.matches(line).count(), usize::from(later == "1"), "{line}: {said}");
        }
        for line in ["is made or turned on", "image 1 of the first 3", "image 2 of the first 3", "image 3 of the first 3"] {
            assert_eq!(said.matches(line).count(), 1, "{line}: {said}");
        }
        assert!(!said.contains("image 4 of the first 3"), "{said}");
    }
}
