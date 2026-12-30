// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use super::*;
use crate::presentation::upscale::ngx_for_test;
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const SWITCH: &str = "COROQ_DLSS_CONTEXT_AHEAD";
const PART: &str = "COROQ_TEST_NGX_ENDS";
const LONG: Duration = Duration::from_secs(60);

fn made() -> *mut c_void {
    let flags = FFX_HDR | FFX_DEPTH_INVERTED | FFX_AUTO_EXPOSURE;
    let desc = [CREATE_UPSCALE as u32, 0, 0, 0, flags, 320, 180, 640, 360, 0];
    let mut context = std::ptr::null_mut();
    assert_eq!(create_context(&mut context, desc.as_ptr().cast(), std::ptr::null()), FFX_OK);
    context
}

fn reset_waits() -> bool {
    should_raise_reset_request(RESET_REQUEST.load(Relaxed), TAKEN.load(Relaxed), asked_for(), true)
}

fn there_after() {
    let over = start::begins_for_test();
    let context = made();
    assert!(start::expected(), "the title made its upscaler and NGX still starts");
    assert!(making(), "whoever looks sees that its features are to come");
    let at = context as usize;
    let picture = std::thread::spawn(move || {
        let ctx = unsafe { &*(at as *const Context) };
        (ahead::there_within(ctx, LONG, false).is_some(), start::expected())
    });
    std::thread::sleep(Duration::from_millis(100));
    assert!(!picture.is_finished(), "a picture that needs DLSS waits for it");
    ngx_for_test::takes_the_place_of_nvidias();
    over(Ok("the stand-in".to_owned()));
    assert_eq!(picture.join().unwrap(), (true, false), "and is made with it");
    let ctx = unsafe { &*context.cast::<Context>() };
    let kinds: Vec<Kind> = ctx.ahead.take().iter().map(|feature| feature.kind).collect();
    assert_eq!(kinds.first(), Some(&Kind::Super));
    assert!(upscaler() == DLSS && !reset_waits() && !making());
}

fn refused_after() {
    let over = start::begins_for_test();
    let context = made();
    assert!(start::expected() && upscaler() == DLSS && !reset_waits());
    over(Err("refused".to_owned()));
    let ctx = unsafe { &*context.cast::<Context>() };
    assert!(ahead::there_within(ctx, LONG, false).is_some() && ctx.ahead.take().is_empty() && !making());
    assert_eq!(upscaler(), DLSS, "the upscaler the title made stays the one in use");
    assert!(reset_waits(), "until its frame reset takes another");
}

fn refused_before() {
    let over = start::begins_for_test();
    assert!(upscaler_of(taken()) == DLSS);
    over(Err("refused".to_owned()));
    made();
    assert!(upscaler() != DLSS && !reset_waits(), "another was chosen from the start");
}

fn waited_for() {
    let over = start::begins_for_test();
    let title = std::thread::spawn(|| (made() as usize, start::expected()));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!title.is_finished(), "as before");
    ngx_for_test::takes_the_place_of_nvidias();
    over(Ok("the stand-in".to_owned()));
    assert!(!title.join().unwrap().1);
}

#[test]
fn the_title_makes_its_upscaler_while_ngx_starts() {
    if is_the_child() {
        crate::host::install_warp();
        reset_hooked(1);
        render_thread_hooked();
        return match std::env::var(PART).as_deref() {
            Ok("there") => there_after(),
            Ok("refused") => refused_after(),
            Ok("refused before") => refused_before(),
            _ => waited_for(),
        };
    }
    for (part, switch) in [("there", "1"), ("refused", "1"), ("refused before", "1"), ("waited for", "0")] {
        let mut child = a_process_for(module_path!(), "the_title_makes_its_upscaler_while_ngx_starts", true);
        let output = child.env(SWITCH, switch).env(PART, part).output().expect("a process of its own");
        let [said, failed] = [&output.stdout, &output.stderr].map(|s| String::from_utf8_lossy(s).into_owned());
        assert!(output.status.success() && said.contains("1 passed"), "{part}: {}\n{said}\n{failed}", output.status);
    }
}
