// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write;
use std::time::Instant;

use windows::core::Interface;

use super::*;
use crate::presentation::upscale::scene::{self, CASES, Card, Case, OUTPUT, RENDER, Seen, TITLE_FLAGS};

fn play(card: &Card, version: &ffx::Offered, case: &Case) -> Result<(Seen, f64), u32> {
    let api = ffx::api().expect("the runtime");
    let mut asked = OverrideVersion { header: Header::new(ffx::OVERRIDE_VERSION), version_id: version.id };
    let mut backend = ffx::backend().expect("a device");
    backend.header.next = &mut asked.header;
    let create = CreateUpscale {
        header: Header { kind: ffx::CREATE_UPSCALE, next: &mut backend.header },
        flags: TITLE_FLAGS,
        max_render: RENDER,
        max_upscale: OUTPUT,
        message: Some(log_runtime_message as Message),
    };
    let mut context: ffx::Context = std::ptr::null_mut();
    let began = Instant::now();
    let result = unsafe { (api.create)(&mut context, &create.header as *const _ as *mut _, std::ptr::null()) };
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    if result != ffx::OK {
        return Err(result);
    }
    let seen = scene::play(card, case, &version.label(), |frame| {
        let mut resources = [ffx::Resource::NONE; 7];
        for (slot, texture) in INPUT_SLOTS.into_iter().zip(frame.inputs) {
            resources[slot] = ffx::resource(&texture.texture, ffx::STATE_COMPUTE_READ);
        }
        resources[OUTPUT_SLOT] = ffx::resource(&frame.output.texture, ffx::STATE_UNORDERED_ACCESS);
        let dispatch = DispatchUpscale {
            header: Header::new(ffx::DISPATCH_UPSCALE),
            command_list: frame.list.as_raw(),
            resources,
            jitter: frame.jitter,
            vectors_scale: [1.0; 2],
            render: RENDER,
            upscale: OUTPUT,
            sharpen: 0,
            sharpness: 0.0,
            frame_ms: 16.7,
            pre_exposure: 1.0,
            reset: u8::from(frame.first),
            planes: [0.1, 10_000.0],
            fov: 1.0,
            meters: 1.0,
            flags: 0,
        };
        match unsafe { (api.dispatch)(&mut context, &dispatch.header) } {
            ffx::OK => Ok(()),
            code => Err(code),
        }
    });
    assert_eq!(unsafe { (api.destroy)(&mut context, std::ptr::null()) }, ffx::OK);
    seen.map(|seen| (seen, made_ms))
}

#[test]
#[ignore = "draws with each FSR version of the driver of the card named by COROQ_PREFERRED_PCI"]
fn each_version_offered_draws_the_scene() {
    let say = |line: String| {
        println!("{line}");
        let _ = std::io::stdout().flush();
    };
    let host = crate::host::host().expect("a card");
    say(ffx::prepare().expect("the runtime"));
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let names: Vec<String> = offered.iter().map(|o| format!("{} ({:#x})", o.name.trim_end(), o.id)).collect();
    say(format!("offered: {}", names.join(", ")));
    say(format!("frame generation: {:?}", ffx::versions(ffx::CREATE_FRAMEGENERATION).iter().map(|o| o.name.clone()).collect::<Vec<_>>()));
    say(format!("by default: {:?}, {:?}", preferred(&offered).map(|o| o.label()), fsr4()));
    let asked = std::env::var("COROQ_TEST_FSR").unwrap_or_default();
    let case = std::env::var("COROQ_TEST_CASE").unwrap_or_default();
    let card = Card::new(&host.device);
    for version in offered.iter().filter(|o| o.label().starts_with(&asked)) {
        for case in CASES.iter().filter(|c| c.name.starts_with(&case)) {
            say(format!("{} {} started", version.name.trim_end(), case.name));
            match play(&card, version, case) {
                Ok((seen, made_ms)) => {
                    say(format!("{} {:22} {seen}, its context in {made_ms:.0} ms", version.name.trim_end(), case.name));
                }
                Err(code) => say(format!("{} {} refused: {code}", version.name.trim_end(), case.name)),
            }
        }
    }
}
