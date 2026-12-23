// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write;
use std::sync::Once;
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::*;
use crate::presentation::upscale::scene::{self, CASES, Card, Case, EXACT, FRAMES, OUTPUT, RENDER, SMALLER, Seen, TITLE_FLAGS};
use crate::submission::draw::city::Said;

const TERMS: Terms = Terms { flags: TITLE_FLAGS, max_render: RENDER, max_upscale: OUTPUT, headers: None };
const HALF: u32 = FRAMES / 2;
const MOST: Duration = Duration::from_secs(150);

struct Played {
    seen: Seen,
    each_ms: Vec<f64>,
    replaced: usize,
}

impl Played {
    fn longest_ms(&self) -> f64 {
        self.each_ms.iter().copied().fold(0.0, f64::max)
    }
}

fn drawing(version: &ffx::Offered, coming: Coming) -> Result<Drawing, u32> {
    let api = ffx::api().expect("the runtime");
    let mut handle = make(api, &TERMS, std::slice::from_ref(version), vec![Some(version.id)])?;
    *last_provider() = runs(&mut handle);
    Ok(Drawing { handle, terms: TERMS, coming })
}

fn play(
    card: &Card,
    drawing: &mut Drawing,
    case: &Case,
    name: &str,
    mut before: impl FnMut(u32, &mut Drawing),
) -> Result<Played, u32> {
    let api = ffx::api().expect("the runtime");
    let (mut each_ms, mut let_go) = (Vec::new(), Vec::new());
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
        before(each_ms.len() as u32, drawing);
        let began = Instant::now();
        let (code, former) = drawing.record(api, &mut dispatch);
        each_ms.push(began.elapsed().as_secs_f64() * 1e3);
        let_go.extend(former);
        if code == ffx::OK { Ok(()) } else { Err(code) }
    })?;
    Ok(Played { seen, each_ms, replaced: let_go.len() })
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
    static LISTENS: Once = Once::new();
    LISTENS.call_once(Said::aloud);
    let began = Instant::now();
    let ready = ffx::prepare().expect("the runtime");
    say(format!("{ready}; ready in {:.0} ms", began.elapsed().as_secs_f64() * 1e3));
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let names: Vec<String> = offered.iter().map(|o| format!("{} ({:#x})", o.name.trim_end(), o.id)).collect();
    say(format!("offered: {}; asked: {:?}; {:?}", names.join(", "), asked_version(), fsr4()));
    offered
}

fn four_and_three(offered: &[ffx::Offered]) -> [ffx::Offered; 2] {
    let four = offered.iter().find(|o| o.is_fsr4()).expect("FSR 4, asked by COROQ_FSR_VERSION=4 or 4-light");
    let three = ffx::before_fsr4(offered)[0];
    [four.clone(), offered.iter().find(|o| Some(o.id) == three).expect("FSR 3").clone()]
}

fn alone(card: &Card, version: &ffx::Offered, case: &Case, name: &str) -> Seen {
    let mut drawing = drawing(version, Coming::of(None)).expect("a context");
    let played = play(card, &mut drawing, case, name, |_, _| ()).expect("drawn");
    say(format!("{name} {}: {}", case.name, played.seen));
    assert_eq!((played.replaced, played.seen.not_numbers), (0, 0));
    assert!((0.95..1.05).contains(&played.seen.mean), "neither black nor burnt");
    played.seen
}

fn drawn_alike(what: &str, seen: &[&Seen], alone: [Seen; 2]) {
    let usual = alone[0].apart(&alone[1]);
    say(format!("{what}: {usual} from one play of FSR 4 alone to the next"));
    for seen in seen {
        let apart = alone[0].apart(seen);
        say(format!("{what}: {apart} from FSR 4 alone"));
        assert!(apart.within(&usual), "{what}");
    }
}

fn draws_now() -> Option<ffx::Offered> {
    last_provider().as_ref().map(|running| running.provider.clone())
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
            let began = Instant::now();
            let played = drawing(version, Coming::of(None)).and_then(|mut drawing| {
                let made_ms = began.elapsed().as_secs_f64() * 1e3;
                play(&card, &mut drawing, case, &version.label(), |_, _| ()).map(|played| (played, made_ms))
            });
            match played {
                Ok((Played { seen, each_ms, .. }, made_ms)) => say(format!(
                    "{name} {:22} {seen}, its context in {made_ms:.0} ms and its programs in {:.0} ms",
                    case.name, each_ms[0]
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
    let [four, three] = four_and_three(&offered);
    let model = asked_version().and_then(|asked| asked.model()).expect("a model");
    let [expected, smaller] = [EXACT, SMALLER].map(|case| alone(&card, &three, &case, &three.label()));
    let [whole, _] = [EXACT, SMALLER].map(|case| alone(&card, &four, &case, &format!("4-{model:?}")));
    assert_ne!(whole.picture, expected.picture);
    let before = by_the_debug_layer();
    for nth in [1, 2, 7] {
        let sent = models::sent();
        let mut drawing = drawing(&four, Coming::of(None)).expect("a context");
        models::break_program(nth);
        let name = format!("4-{model:?}-broken-{nth}");
        let played = play(&card, &mut drawing, &EXACT, &name, |_, _| ()).expect("FSR 3 took over");
        say(format!("program {nth} broken: {}, {} context replaced", played.seen, played.replaced));
        assert_eq!((played.replaced, models::sent() - sent), (1, 0), "nothing of FSR 4 is sent");
        assert_eq!(played.seen.picture, expected.picture, "the same picture as with FSR 3 from the start");
        assert_eq!(draws_now(), Some(three.clone()));
        assert_eq!(fsr4().reason_id, Some(ffx::FSR4_REFUSED));
    }
    for nth in [1, 2, 7] {
        let sent = models::sent();
        let mut drawing = drawing(&four, Coming::of(None)).expect("a context");
        let later = play(&card, &mut drawing, &SMALLER, &format!("4-{model:?}-broken-later-{nth}"), |frame, _| {
            if frame == HALF {
                models::break_program(nth);
            }
        })
        .expect("FSR 3 took over");
        say(format!("program {nth} broken at a change of mode: {}, {} context replaced", later.seen, later.replaced));
        assert_eq!((later.replaced, models::sent() - sent), (1, HALF), "only the pictures before it were sent");
        assert!(later.seen.not_numbers == 0 && later.seen.wrong < smaller.wrong + 1.0, "FSR 3 takes over cleanly");
    }
    FSR4_REFUSED.store(false, Relaxed);
    for nth in [1, 2, 7] {
        models::forget_programs();
        let sent = models::sent();
        let mut drawing = drawing(&three, Coming::of(Some(four.id))).expect("a context");
        let name = format!("4-{model:?}-broken-apart-{nth}");
        let played = play(&card, &mut drawing, &EXACT, &name, |frame, drawing| {
            if frame == HALF {
                models::break_program(nth);
                drawing.coming.begin(&TERMS, None);
                assert!(drawing.coming.ends_within(MOST));
            }
        })
        .expect("FSR 3 goes on");
        say(format!("program {nth} broken while made ready: {}, {} context replaced", played.seen, played.replaced));
        assert_eq!((played.replaced, models::sent() - sent), (0, 0), "nothing of FSR 4 is sent");
        assert_eq!(played.seen.picture, expected.picture, "no picture sees it");
        assert_eq!(fsr4().reason_id, Some(ffx::FSR4_REFUSED));
        FSR4_REFUSED.store(false, Relaxed);
    }
    say(format!("messages of the debug layer: {before:?} before, {:?} after", by_the_debug_layer()));
}

fn made_by_the_title() -> Context {
    let desc = CreateUpscale {
        header: Header::new(ffx::CREATE_UPSCALE),
        flags: TERMS.flags,
        max_render: TERMS.max_render,
        max_upscale: TERMS.max_upscale,
        message: None,
    };
    let (context, code) = create((&raw const desc).cast());
    assert_eq!(code, ffx::OK);
    context
}

fn title(card: &Card, context: &Context, case: &Case, name: &str, before: impl FnMut(u32, &mut Drawing)) -> Played {
    let runtime = context.runtime.as_ref().expect("made");
    let mut live = runtime.context.lock().expect("ours alone");
    let played = play(card, &mut live.drawing, case, name, before).expect("drawn");
    say(format!(
        "{name} {}: {}, {} context let go, the longest picture held the title {:.0} ms, the first {:.0} ms; {} draws",
        case.name,
        played.seen,
        played.replaced,
        played.longest_ms(),
        played.each_ms[0],
        draws_now().map_or_else(|| "nothing".to_owned(), |o| o.label()),
    ));
    assert_eq!(played.seen.not_numbers, 0);
    assert!((0.95..1.05).contains(&played.seen.mean), "neither black nor burnt");
    played
}

fn from_three_to_four(card: &Card, [four, three]: [&ffx::Offered; 2]) -> Context {
    let began = Instant::now();
    let context = made_by_the_title();
    say(format!("the title's context in {:.0} ms", began.elapsed().as_secs_f64() * 1e3));
    assert_eq!(draws_now().as_ref(), Some(three), "FSR 3 draws first");
    let (mut pictures, mut longest) = (0, 0.0f64);
    while draws_now().as_ref() != Some(four) {
        let played = title(card, &context, &EXACT, "until-ready", |_, _| ());
        pictures += played.each_ms.len();
        longest = longest.max(played.longest_ms());
        assert!(began.elapsed() < MOST, "FSR 4 never came");
        assert!(played.replaced <= 1 && !FSR4_REFUSED.load(Relaxed));
    }
    let ready_ms = began.elapsed().as_secs_f64() * 1e3;
    say(format!("FSR 4 draws after {ready_ms:.0} ms and {pictures} pictures, the longest held the title {longest:.0} ms"));
    context
}

#[test]
#[ignore = "draws with FSR 3 while the model of COROQ_FSR_VERSION=4 or 4-light is made ready, on the card of COROQ_PREFERRED_PCI"]
fn fsr_3_draws_until_fsr_4_is_ready_and_no_picture_waits_for_it() {
    let host = crate::host::host().expect("a card");
    let offered = offered();
    let card = Card::new(&host.device);
    let [four, three] = four_and_three(&offered);
    let contexts = contexts_alive();
    let first = from_three_to_four(&card, [&four, &three]);
    let by_title = title(&card, &first, &EXACT, "once-ready", |_, _| ());
    drop(first);

    let second = made_by_the_title();
    assert_eq!(draws_now(), Some(four.clone()), "the mode was made ready before: FSR 4 at once");
    let again = title(&card, &second, &EXACT, "second-context", |_, _| ());
    assert_eq!((again.replaced, by_title.replaced), (0, 0));

    let changed = title(&card, &second, &SMALLER, "another-mode", |frame, _| {
        if frame == HALF {
            models::forget_programs();
        }
    });
    assert!(changed.replaced > 0, "FSR 3 draws from the picture that needs programs nobody made");
    let mut both = changed;
    for _ in 0..4 {
        both = title(&card, &second, &SMALLER, "another-mode-ready", |frame, drawing| {
            assert!(frame % HALF > 0 || drawing.coming.ends_within(MOST));
        });
        if both.replaced == 0 {
            break;
        }
    }
    assert_eq!((both.replaced, draws_now()), (0, Some(four.clone())), "FSR 4 draws both modes in the end");
    drop(second);
    assert_eq!(models::made_here(), 0, "the title's thread never had the driver make a program of FSR 4");

    let mut handed = drawing(&three, Coming::of(Some(four.id))).expect("a context");
    let halfway = play(&card, &mut handed, &EXACT, "ready-halfway", |frame, drawing| {
        if frame == HALF {
            drawing.coming.begin(&TERMS, None);
            assert!(drawing.coming.ends_within(MOST));
        }
    })
    .expect("drawn");
    drop(handed);
    say(format!("ready halfway: {}, {} context let go", halfway.seen, halfway.replaced));
    assert_eq!((halfway.replaced, models::made_here()), (1, 0));

    drop(made_by_the_title());
    models::forget_programs();
    ahead::forget_ready();
    let left = made_by_the_title();
    let making = makes_fsr4_ready();
    drop(left);
    let began = Instant::now();
    while makes_fsr4_ready() || contexts_alive() > contexts {
        assert!(began.elapsed() < MOST, "each context is destroyed in the end");
        std::thread::sleep(Duration::from_millis(5));
    }
    say(format!("a context let go while FSR 4 was made ready ({making}): none left after {:.0} ms", began.elapsed().as_secs_f64() * 1e3));

    models::forget_programs();
    let twice = |case: &Case| std::array::from_fn(|_| alone(&card, &four, case, "4-alone"));
    drawn_alike("made ready", &[&by_title.seen, &again.seen], twice(&EXACT));
    assert!(models::made_here() > 0, "its own programs");
    drawn_alike("after a change of mode", &[&both.seen], twice(&SMALLER));
    let expected = std::array::from_fn(|_| {
        let mut later = Some(drawing(&four, Coming::of(None)).expect("a context").handle);
        let mut expected = drawing(&three, Coming::of(None)).expect("a context");
        let mut let_go = Vec::new();
        let from_nothing = |frame, drawing: &mut Drawing| {
            if frame == HALF {
                let_go.extend(later.take().map(|later| std::mem::replace(&mut drawing.handle, later)));
            }
        };
        play(&card, &mut expected, &EXACT, "expected-halfway", from_nothing).expect("drawn").seen
    });
    drawn_alike("from the picture it takes over", &[&halfway.seen], expected);
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    say(format!("messages of the debug layer: {:?}", by_the_debug_layer()));
}

#[test]
#[ignore = "the same with COROQ_FSR4_GUARD=0, like a driver's own FSR 4, whose programs nobody watches nor keeps"]
fn fsr_4_that_nobody_watches_is_made_ready_too() {
    let host = crate::host::host().expect("a card");
    let offered = offered();
    let card = Card::new(&host.device);
    let [four, three] = four_and_three(&offered);
    let context = from_three_to_four(&card, [&four, &three]);
    let seen = title(&card, &context, &EXACT, "once-ready", |_, _| ()).seen;
    drop(context);
    assert_eq!((models::programs_kept(), models::made_here()), (0, 0), "COROQ_FSR4_GUARD=0");
    drawn_alike("made ready", &[&seen], std::array::from_fn(|_| alone(&card, &four, &EXACT, "4-alone")));
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    say(format!("messages of the debug layer: {:?}", by_the_debug_layer()));
}
