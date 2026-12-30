// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::first_call::SWITCH as AHEAD;
use super::*;
use crate::presentation::upscale::ngx_for_test as ngx;

const FIRST_CALL: Duration = Duration::from_millis(400);
const TOLD: u32 = 4;
const GOES_ON: &str = "COROQ_UPSCALER_GOES_ON";
const MAKER: &str = "coroq-fg-make";

fn plays() {
    let ahead = [AHEAD, GOES_ON].iter().all(|switch| std::env::var(switch).as_deref() == Ok("1"));
    let mut title = asking_a_stand_in();
    ngx::takes_to_generate_first(FIRST_CALL.as_millis() as u32);
    let mut longest = Duration::ZERO;
    until("the first picture", || {
        let bare = title.without_interface(0);
        title.draws(0, Some(&bare), 0, &vectors);
        drop(bare);
        *held(&SUBMITTED) = Some(Some(title.inputs()));
        let began = Instant::now();
        let generated = title.presents(0);
        longest = longest.max(began.elapsed());
        generated.then_some(())
    });
    println!("longest: {longest:?}");
    assert_eq!(ngx::first_generated_by() == Some(MAKER), ahead, "{:?}", ngx::first_generated_by());
    assert!(ahead || longest >= FIRST_CALL, "the title's thread waited {longest:?}");
    let resets: Vec<_> = ngx::eyes_told().iter().map(|eye| eye.reset).collect();
    assert_eq!(resets, vec![true; if ahead { 2 } else { 1 }], "the first picture forgets the black one");
    assert_eq!(ngx::generators_made(), 1);
    for n in 1..=TOLD {
        assert!(title.frame(n, false), "picture {n}");
        title.tells(n);
    }
    title.ends();
}

#[test]
fn the_generator_s_first_call_is_not_made_by_the_title_s_thread_and_changes_no_picture() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "the_generator_s_first_call_is_not_made_by_the_title_s_thread_and_changes_no_picture";
    let pictures = [["1", "1"], ["0", "1"], ["1", "0"]].map(|[ahead, goes_on]| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (AHEAD, ahead), (GOES_ON, goes_on)];
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &more);
        assert!(ended_well, "{AHEAD}={ahead}, {GOES_ON}={goes_on}");
        assert_eq!(said.contains("its first call made ahead"), [ahead, goes_on] == ["1", "1"], "{said}");
        said.lines().filter(|line| line.starts_with("picture ")).map(str::to_owned).collect::<Vec<_>>()
    });
    assert_eq!(pictures[0].len(), TOLD as usize);
    assert!(pictures.iter().all(|these| *these == pictures[0]), "the same pictures: {pictures:?}");
}
