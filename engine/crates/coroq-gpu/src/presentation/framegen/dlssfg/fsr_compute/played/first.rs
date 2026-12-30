// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::channel;

use super::*;
use crate::diag::long_present::{self, Who};
use crate::presentation::upscale::ngx_for_test as ngx;

const HELD_FOR: Duration = Duration::from_millis(300);
const COUNTED: &str = "COROQ_LONG_PRESENT_MS";
const CALL: &str = "the generator's own call";
const TURN: &str = "the lock on the submissions";

fn plays() {
    let mut title = asking_a_stand_in();
    let host = title.host;
    title.apart = true;
    let presents = |title: &Title, n: u32| {
        let _whole = long_present::begin(Who::Title, n.into());
        title.presents(n)
    };
    let draws = |title: &mut Title, n: u32| {
        title.draws(n as usize % 2, None, n as i32, &vectors);
        *held(&SUBMITTED) = Some(Some(title.inputs()));
    };
    let mut n = 0;
    until("the first picture", || {
        n += 1;
        draws(&mut title, n);
        presents(&title, n).then_some(())
    });
    title.settled();

    ngx::takes_to_generate(HELD_FOR.as_millis() as u32);
    draws(&mut title, n + 1);
    assert!(presents(&title, n + 1));
    ngx::takes_to_generate(0);
    title.settled();

    draws(&mut title, n + 2);
    let (tell, told) = channel();
    let other = std::thread::spawn(move || {
        let _turn = host.turn_for_test();
        tell.send(()).expect("somebody waits for it");
        std::thread::sleep(HELD_FOR);
    });
    told.recv().expect("it is held");
    assert!(presents(&title, n + 2));
    other.join().expect("it was held");
    title.landed();
    title.settled();
    title.ends();
}

fn image(said: &str, nth: u32) -> &str {
    let begins = format!("image {nth} of the first 3 handed to");
    said.lines().find(|line| line.contains(&begins)).unwrap_or_else(|| panic!("{begins}: {said}"))
}

fn took(line: &str, part: &str) -> f64 {
    let after = line.split("handed over in ").nth(1).unwrap_or_else(|| panic!("no parts: {line}"));
    let ms = after.split(&format!("{part} ")).nth(1).map_or("0", |ms| ms.split(' ').next().expect("a number"));
    ms.parse().unwrap_or_else(|_| panic!("{part}: {line}"))
}

#[test]
fn the_first_pictures_after_the_feature_say_what_handing_them_over_took() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "the_first_pictures_after_the_feature_say_what_handing_them_over_took";
    let in_one = |more: &[(&str, &str)]| {
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", more);
        assert!(ended_well, "{said}");
        said
    };
    let said = in_one(&[(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1")]);
    let (long, short) = (HELD_FOR.as_secs_f64() * 1e3 / 2.0, HELD_FOR.as_secs_f64() * 1e3 / 4.0);
    let parts = [1, 2, 3].map(|nth| [CALL, TURN].map(|part| took(image(&said, nth), part)));
    assert!(parts[1][0] >= 2.0 * long && parts[1][1] < short, "the generator took its time: {parts:?}");
    assert!(parts[2][1] >= long && parts[2][0] < short, "another thread had the turn: {parts:?}");
    let said = in_one(&[(SOFTWARE, "1"), (COUNTED, "0")]);
    assert!([1, 2, 3].iter().all(|&nth| !image(&said, nth).contains("handed over in")), "{said}");
}
