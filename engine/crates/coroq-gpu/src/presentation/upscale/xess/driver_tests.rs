// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows::core::Interface;

use super::*;
use crate::presentation::upscale::ahead::PATIENCE;
use crate::presentation::upscale::scene::{self, CASES, COLOR, Card, Case, DEPTH, Frame, OUTPUT, RENDER, Seen, TITLE_FLAGS, VECTORS};

const NAME: &str = "it_draws_the_same_picture_built_ahead_or_at_the_first_picture";
const PART: &str = "COROQ_TEST_XESS_START";
const PROGRAM: &str = "coroq-xess-start.exe";
const LARGE: [[u32; 2]; 2] = [[1712, 960], [2560, 1440]];
const AT_ONCE: Duration = Duration::from_secs(1);
const MOST: Duration = Duration::from_secs(90);

fn native() -> PathBuf {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").expect("run by cargo");
    Path::new(&crate_folder).ancestors().nth(3).expect("the tree").join(r"bin\native")
}

fn upscales(made: &Made, frame: &Frame, vectors_scale: f32, pre_exposure: f32) -> Result<(), String> {
    let api = API.get().expect("the runtime");
    let [color, depth, vectors] = [COLOR, DEPTH, VECTORS].map(|slot| frame.inputs[slot].texture.as_raw());
    let none = null_mut::<c_void>() as This;
    let inputs = Inputs {
        title_list: none,
        color: none,
        depth: none,
        vectors: none,
        exposure: none,
        reactive: none,
        output: none,
        jitter: frame.jitter,
        vectors_scale: [vectors_scale; 2],
        render: frame.render,
        upscale: OUTPUT,
        pre_exposure,
        reset: frame.reset,
        planes: [0.1, 10_000.0],
        fov: 1.0,
    };
    let params = execute_params(&inputs, [color, vectors, depth, null_mut(), null_mut(), frame.output.texture.as_raw()]);
    let handle = made.handle as Handle;
    let [sx, sy] = velocity_scale(inputs.vectors_scale);
    let done = unsafe {
        evaluate(
            true,
            (api.velocity_scale)(handle, sx, sy),
            (api.exposure_multiplier)(handle, exposure_multiplier(inputs.pre_exposure)),
            || (api.execute)(handle, frame.list.as_raw(), &params),
        )
    };
    done.map_err(|(stage, result)| format!("{stage}: {} ({result})", result_words(result)))
}

fn play(card: &Card, made: &Made, case: &Case, name: &str) -> Result<Seen, String> {
    scene::play(card, case, name, |frame| upscales(made, frame, 1.0, 1.0))
}

const AT_ONCE_AT_THE_MOST: u32 = 8;

#[test]
#[ignore = "upscales with the XeSS of COROQ_XESS_PATH, on the card named by COROQ_PREFERRED_PCI or the software card, a minute"]
fn its_answers_are_the_same_however_many_wait_for_the_card() {
    let host = crate::host::host().expect("a card");
    println!("{}", prepare().expect("the runtime"));
    let api = API.get().expect("the runtime");
    let flags = flags_ahead(TITLE_FLAGS, false);
    let card = Card::new(&host.device);
    let answers = |answers: u32, held: bool| {
        let made = Context::new().for_dispatch(api, OUTPUT, flags, RENDER).expect("a context");
        let shares = [1.0, 0.5];
        scene::answered(&card, answers, held, |n, frame| upscales(&made, frame, shares[n as usize % 2], 1.0 + 0.25 * (n % 3) as f32))
            .expect("every answer")
    };
    let mut wrong = Vec::new();
    for count in 2..=AT_ONCE_AT_THE_MOST + 4 {
        let [alone, at_once] = [false, true].map(|held| answers(count, held));
        assert!(alone.windows(2).all(|two| two[0] != two[1]), "nothing moves");
        let apart = alone.iter().zip(&at_once).position(|(alone, at_once)| alone != at_once);
        println!("== {count} answers wait for the card at once: {}", match apart {
            None => "the same as one at a time".to_owned(),
            Some(first) => format!("number {} is the first that is not the same", first + 1),
        });
        wrong.extend(apart.map(|_| count));
    }
    assert!(wrong.iter().all(|&count| count > AT_ONCE_AT_THE_MOST), "{wrong:?}");
}

fn start(ahead: bool) {
    let host = crate::host::host().expect("a card");
    println!("{}", prepare().expect("the runtime"));
    let api = API.get().expect("the runtime");
    let flags = flags_ahead(TITLE_FLAGS, false);
    let ctx = Context::new();
    let began = Instant::now();
    if ahead {
        ctx.begin(TITLE_FLAGS);
        let asked = began.elapsed();
        let ready = ctx.ahead.ends_within(PATIENCE);
        let held = began.elapsed();
        assert!(ctx.ahead.ends_within(MOST));
        println!("asked for in {} ms; a picture that comes at once is held {} ms, ready: {ready}", asked.as_millis(), held.as_millis());
        println!("its programs built in {} ms, without holding any", began.elapsed().as_millis());
        assert!(asked < AT_ONCE && held < PATIENCE + AT_ONCE && !making());
    }
    let began = Instant::now();
    let made = ctx.for_dispatch(api, OUTPUT, flags, RENDER).expect("a context");
    println!("the first picture that needs it waits {} ms", began.elapsed().as_millis());
    let began = Instant::now();
    let [render, output] = LARGE;
    drop(Context::new().for_dispatch(api, output, flags, render).expect("a context"));
    println!("one more context, for {}x{}, in {} ms", output[0], output[1], began.elapsed().as_millis());
    let (card, asked) = (Card::new(&host.device), std::env::var("COROQ_TEST_CASE").unwrap_or_default());
    for case in CASES.iter().filter(|case| case.name.starts_with(&asked)) {
        match play(&card, &made, case, if ahead { "xess-ahead" } else { "xess-first" }) {
            Ok(seen) => println!("drawn: {:22} {seen}", case.name),
            Err(why) => panic!("{}: {why}", case.name),
        }
    }
}

#[test]
#[ignore = "builds XeSS's programs with an empty and then a kept cache of the driver, on the card named by COROQ_PREFERRED_PCI"]
fn it_draws_the_same_picture_built_ahead_or_at_the_first_picture() {
    if let Ok(part) = std::env::var(PART) {
        return start(part == "ahead");
    }
    let root = std::env::temp_dir().join(format!("coroq-xess-start-{}", std::process::id()));
    let mut pictures = Vec::new();
    for part in ["first", "ahead"] {
        let home = root.join(part);
        let folders = [("APPDATA", home.join("Roaming")), ("LOCALAPPDATA", home.join("Local"))];
        for (_, folder) in &folders {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        std::fs::copy(std::env::current_exe().expect("this program"), home.join(PROGRAM)).expect("its copy");
        for cache in ["nothing kept", "kept"] {
            let output = Command::new(home.join(PROGRAM))
                .args(["--exact", &format!("{}::{NAME}", module_path!().split_once("::").expect("a module").1)])
                .args(["--nocapture", "--test-threads=1", "--include-ignored"])
                .envs(folders.clone())
                .env(PART, part)
                .env("COROQ_XESS_MASK", "0")
                .env("COROQ_XESS_PATH", native().join("xess"))
                .output()
                .expect("a process of its own");
            let (said, wrong) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            println!("===== {part}, {cache} by the driver");
            said.lines().filter(|line| line.contains(" ms")).for_each(|line| println!("{line}"));
            assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{wrong}", output.status);
            let drawn = said.lines().filter_map(|line| line.strip_prefix("drawn: "));
            pictures.push(drawn.filter_map(|line| line.rsplit_once(',')).map(|(picture, _)| picture.to_owned()).collect::<Vec<_>>());
        }
    }
    std::fs::remove_dir_all(root).expect("its folders");
    assert!(!pictures[0].is_empty() && pictures.iter().all(|drawn| *drawn == pictures[0]), "{pictures:#?}");
}
