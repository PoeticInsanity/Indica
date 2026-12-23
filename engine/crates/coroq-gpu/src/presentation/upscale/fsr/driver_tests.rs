// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write;
use std::time::Instant;

use windows::core::Interface;

use super::*;
use crate::presentation::upscale::scene::{self, CASES, Card, Case, EXACT, FRAMES, OUTPUT, RENDER, SMALLER, Seen, TITLE_FLAGS};

const TERMS: Terms = Terms { flags: TITLE_FLAGS, max_render: RENDER, max_upscale: OUTPUT, headers: None };

struct Played {
    seen: Seen,
    made_ms: f64,
    first_ms: f64,
    replaced: usize,
}

fn play(
    card: &Card,
    version: &ffx::Offered,
    terms: &Terms,
    case: &Case,
    name: &str,
    mut before: impl FnMut(),
) -> Result<Played, u32> {
    let api = ffx::api().expect("the runtime");
    let began = Instant::now();
    let mut handle = make(api, terms, std::slice::from_ref(version), vec![Some(version.id)])?;
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    runs(&mut handle);
    let (mut first_ms, mut replaced) = (None, Vec::new());
    let seen = scene::play(card, case, name, |frame| {
        let mut resources = [ffx::Resource::NONE; 7];
        for (slot, texture) in INPUT_SLOTS.into_iter().zip(frame.inputs) {
            resources[slot] = ffx::resource(&texture.texture, ffx::STATE_COMPUTE_READ);
        }
        resources[OUTPUT_SLOT] = ffx::resource(&frame.output.texture, ffx::STATE_UNORDERED_ACCESS);
        let mut dispatch = DispatchUpscale {
            header: Header::new(ffx::DISPATCH_UPSCALE),
            command_list: frame.list.as_raw(),
            resources,
            jitter: frame.jitter,
            vectors_scale: [1.0; 2],
            render: frame.render,
            upscale: OUTPUT,
            sharpen: 0,
            sharpness: 0.0,
            frame_ms: 16.7,
            pre_exposure: 1.0,
            reset: u8::from(frame.reset),
            planes: [0.1, 10_000.0],
            fov: 1.0,
            meters: 1.0,
            flags: 0,
        };
        before();
        let began = Instant::now();
        let (code, refused) = record(api, &mut handle, terms, &mut dispatch);
        first_ms.get_or_insert(began.elapsed().as_secs_f64() * 1e3);
        replaced.extend(refused);
        if code == ffx::OK { Ok(()) } else { Err(code) }
    })?;
    Ok(Played { seen, made_ms, first_ms: first_ms.unwrap_or_default(), replaced: replaced.len() })
}

fn say(line: String) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn by_the_debug_layer() -> (u64, Option<String>) {
    let first_error = crate::host::host().expect("a card").log_messages();
    (crate::host::debug_layer::messages(), first_error)
}

fn offered() -> Vec<ffx::Offered> {
    let began = Instant::now();
    let ready = ffx::prepare().expect("the runtime");
    say(format!("{ready}; ready in {:.0} ms", began.elapsed().as_secs_f64() * 1e3));
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let names: Vec<String> = offered.iter().map(|o| format!("{} ({:#x})", o.name.trim_end(), o.id)).collect();
    say(format!("offered: {}; asked: {:?}; {:?}", names.join(", "), asked_version(), fsr4()));
    offered
}

#[test]
#[ignore = "draws with each FSR version of the driver of the card named by COROQ_PREFERRED_PCI"]
fn each_version_offered_draws_the_scene() {
    let host = crate::host::host().expect("a card");
    let offered = offered();
    say(format!("frame generation: {:?}", ffx::versions(ffx::CREATE_FRAMEGENERATION).iter().map(|o| o.name.clone()).collect::<Vec<_>>()));
    say(format!("by default: {:?}", preferred(&offered).map(|o| o.label())));
    let asked = std::env::var("COROQ_TEST_FSR").unwrap_or_default();
    let case = std::env::var("COROQ_TEST_CASE").unwrap_or_default();
    let card = Card::new(&host.device);
    for version in offered.iter().filter(|o| o.label().starts_with(&asked)) {
        for case in CASES.iter().filter(|c| c.name.starts_with(&case)) {
            let name = version.name.trim_end();
            say(format!("{name} {} started", case.name));
            match play(&card, version, &TERMS, case, &version.label(), || ()) {
                Ok(Played { seen, made_ms, first_ms, .. }) => say(format!(
                    "{name} {:22} {seen}, its context in {made_ms:.0} ms and its programs in {first_ms:.0} ms",
                    case.name
                )),
                Err(code) => say(format!("{name} {} refused: {code}", case.name)),
            }
            say(format!("messages of the debug layer: {:?}", by_the_debug_layer()));
        }
    }
}

#[test]
#[ignore = "draws with the model of COROQ_FSR_VERSION=4 or 4-light on the card of COROQ_PREFERRED_PCI, whose programs it breaks"]
fn a_refused_program_of_fsr_4_sends_nothing_and_fsr_3_draws_the_same_picture() {
    let host = crate::host::host().expect("a card");
    let offered = offered();
    let card = Card::new(&host.device);
    let find = |wanted: Option<u64>| offered.iter().find(|o| Some(o.id) == wanted).expect("offered").clone();
    let four = offered.iter().find(|o| o.is_fsr4()).expect("FSR 4, asked by COROQ_FSR_VERSION=4 or 4-light").clone();
    let three = find(ffx::before_fsr4(&offered)[0]);
    let model = asked_version().and_then(|asked| asked.model()).expect("a model");
    let alone = |version: &ffx::Offered, case: &Case, name: &str| {
        let played = play(&card, version, &TERMS, case, name, || ()).expect("drawn");
        say(format!("{name} {}: {}", case.name, played.seen));
        assert_eq!((played.replaced, played.seen.not_numbers), (0, 0));
        assert!((0.95..1.05).contains(&played.seen.mean), "neither black nor burnt");
        played.seen
    };
    let [expected, smaller] = [EXACT, SMALLER].map(|case| alone(&three, &case, &three.label()));
    let [whole, _] = [EXACT, SMALLER].map(|case| alone(&four, &case, &format!("4-{model:?}")));
    assert_ne!(whole.picture, expected.picture);
    let before = by_the_debug_layer();
    for nth in [1, 2, 7] {
        let sent = models::sent();
        models::break_program(nth);
        let played = play(&card, &four, &TERMS, &EXACT, &format!("4-{model:?}-broken-{nth}"), || ()).expect("FSR 3 took over");
        say(format!("program {nth} broken: {}, {} context replaced", played.seen, played.replaced));
        assert_eq!((played.replaced, models::sent() - sent), (1, 0), "nothing of FSR 4 is sent");
        assert_eq!(played.seen.picture, expected.picture, "the same picture as with FSR 3 from the start");
        assert_eq!(last_provider().as_ref().map(|r| r.provider.clone()), Some(three.clone()));
        assert_eq!(fsr4().reason_id, Some(ffx::FSR4_REFUSED));
    }
    for nth in [1, 2, 7] {
        let (sent, mut drawn) = (models::sent(), 0);
        let later = play(&card, &four, &TERMS, &SMALLER, &format!("4-{model:?}-broken-later-{nth}"), || {
            if drawn == FRAMES / 2 {
                models::break_program(nth);
            }
            drawn += 1;
        })
        .expect("FSR 3 took over");
        say(format!("program {nth} broken at a change of mode: {}, {} context replaced", later.seen, later.replaced));
        assert_eq!((later.replaced, models::sent() - sent), (1, FRAMES / 2), "only the pictures before it were sent");
        assert!(later.seen.not_numbers == 0 && later.seen.wrong < smaller.wrong + 1.0, "FSR 3 takes over cleanly");
    }
    say(format!("messages of the debug layer: {before:?} before, {:?} after", by_the_debug_layer()));
}
