// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: Candy v1.5.1 guide-input wiring for IndicaFX (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

mod moving;
pub(crate) mod queued;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, span};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::HSTRING;

use super::choices::Mode;
use super::*;
use crate::presentation::upscale::rr::bench::Bench;

const FOLDER: &str = "COROQ_TEST_NR_PICTURES";
const TRIAL: &str = "COROQ_DLSS_NR_AS_RTX40";
const TEXT_ON_SCREEN: &str = "__NGX_SHOW_INDICATOR";
const SOFTWARE: &str = "COROQ_D3D12_WARP";
const PROGRAM: &str = "coroq-nr-card.exe";
const UNLOCKER: &str = r"mfg-unlocker\MFGUnlocker.dll";
const UNLOCKER_SETTINGS: &str = "RTX40MFG-UI.ini";
const PICTURES: u64 = 300;
const WARM: usize = 100;
const PLAYED: u32 = 40;

const FULL: [u32; 2] = [2560, 1440];
const SMALLER: [u32; 2] = [1920, 1080];
const SMALL: [u32; 2] = [1280, 720];
const MODELS: [([u32; 2], u32); 4] = [(FULL, 0), (FULL, 1), (FULL, 2), (SMALL, 0)];

static CARD_US: Mutex<Vec<f64>> = Mutex::new(Vec::new());

struct Said;

struct Line(String);

impl Visit for Line {
    fn record_f64(&mut self, field: &Field, value: f64) {
        if field.name() == "gpu_eval_us" {
            held(&CARD_US).push(value);
        }
        self.record_debug(field, &value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, "{value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl tracing::Subscriber for Said {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::DEBUG
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line(String::new());
        event.record(&mut line);
        let told = ["DLSS 5", "NGX", "host device: card"].iter().any(|word| line.0.contains(word));
        if told && !line.0.contains("GPU timing") {
            println!("{} {}", event.metadata().level(), line.0);
        }
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

fn native() -> PathBuf {
    let from_cargo = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let crate_folder = from_cargo.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    crate_folder.ancestors().nth(3).expect("the tree").join(r"bin\native")
}

fn scene([width, height]: [u32; 2], x: u32, y: u32) -> [u8; 4] {
    let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
    let grain = (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D) >> 24;
    let grain = grain as f32 / 255.0 - 0.5;
    let disc = |cx: f32, cy: f32, r: f32| ((u - cx) * 1.777).hypot(v - cy) < r;
    let [r, g, b] = if disc(0.3, 0.55, 0.16) {
        let shade = 1.0 - ((u - 0.27) * 1.777).hypot(v - 0.5) * 3.0;
        [0.80 * shade, 0.58 * shade, 0.46 * shade]
    } else if v < 0.45 {
        [0.35 + 0.3 * v, 0.55 + 0.3 * v, 0.85]
    } else if (x / 48 + y / 48) % 2 == 0 && u > 0.55 {
        [0.62, 0.60, 0.56]
    } else {
        [0.22 + 0.1 * u, 0.30 + 0.08 * v, 0.14]
    };
    [r, g, b, 1.0].map(|c| ((c + 0.04 * grain).clamp(0.0, 1.0) * 255.0) as u8)
}

pub(crate) struct Shown {
    size: [u32; 2],
    pub(crate) picture: HostTexture,
    guides: [ID3D12Resource; 2],
}

impl Shown {
    fn new(host: &Host, size: [u32; 2]) -> Shown {
        Shown::moved(host, size, 0)
    }

    pub(crate) fn moved(host: &Host, size: [u32; 2], by: u32) -> Shown {
        let common = D3D12_RESOURCE_STATE_COMMON;
        let mut bench = Bench::on(host.device.clone());
        let picture = bench.picture(PROXY_FORMAT, size, |x, y| scene(size, x + by, y));
        let far = |_, y| (y as f32 / size[1] as f32 - 0.45).max(0.0) * 0.05;
        let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, size, far);
        let still = bench.picture(DXGI_FORMAT_R16G16_FLOAT, size, |_, _| [0u16; 2]);
        unsafe { bench.list.ResourceBarrier(&[transition(&picture, PROXY_REST, common)]) };
        bench.read::<u32>(&[]);
        Shown { size, picture: HostTexture::own(picture, common.0 as u32), guides: [depth, still] }
    }

    fn inputs(&self) -> NrInputs {
        let [depth, vectors] = self.guides.clone();
        NrInputs {
            depth,
            vectors,
            render: self.size,
            vectors_size: self.size,
            vectors_scale: [1.0; 2],
            vectors_jittered: false,
            reset: false,
            depth_inverted: true,
            serial: 1,
            hold: None,
        }
    }
}

pub(crate) fn read(host: &Host, texture: &ID3D12Resource, rest: D3D12_RESOURCE_STATES) -> Vec<u8> {
    let before = Bench::on(host.device.clone());
    unsafe { before.list.ResourceBarrier(&[transition(texture, rest, PROXY_REST)]) };
    let texels = before.read::<[u8; 4]>(&[texture]).concat().concat();
    let after = Bench::on(host.device.clone());
    unsafe { after.list.ResourceBarrier(&[transition(texture, PROXY_REST, rest)]) };
    after.read::<u32>(&[]);
    texels
}

fn checked(taken: u32) {
    let said = unlock::report_line();
    println!("{said}");
    let whole = format!("{taken} rebuilt modules taken by the driver, 9 needed");
    assert!(unlock::way() == Way::Native || said.ends_with(&whole), "not all the kernels are those of an RTX 40's way");
}

fn draw(folder: &Path) {
    tracing::subscriber::set_global_default(Said).expect("the only subscriber");
    let part = folder.file_name().and_then(|name| name.to_str()).expect("a part");
    let simulated = moving::with_a_stand_in(part);
    let host = crate::host::host().expect("a Direct3D 12 device");
    begin_run(folder.join("session"), "test");
    if part == "beside" {
        unsafe { LoadLibraryW(&HSTRING::from(native().join(UNLOCKER).as_path())) }.expect("MFG Unlocker");
    }
    if !simulated {
        dlss::prepare().expect("NGX");
    }
    let offered = loop {
        match runtime::check(host) {
            Some(offered) => break offered,
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    offered.expect("DLSS 5 is offered");
    let pictures: Vec<Vec<u8>> = match part {
        "models" => MODELS.into_iter().map(|(size, preset)| measured(host, size, preset, 9)).collect(),
        "beside" => vec![measured(host, FULL, 0, 9)],
        "text" => vec![measured(host, FULL, 0, 10)],
        "walked" | "stand-in" => moving::walked(host, simulated),
        "replayed" => moving::replayed(host),
        "with-the-middle" => moving::with_the_middle::played(host),
        _ => played(host),
    };
    for (at, picture) in pictures.iter().enumerate() {
        std::fs::write(folder.join(at.to_string()), picture).expect("written");
    }
    if part == "models" && unlock::way() != Way::Native {
        assert_eq!(unlock::every_program_is_found(host.device.as_raw()), [15, 120, 120]);
    }
    clean_exit(0);
}

fn measured(host: &'static Host, size: [u32; 2], preset: u32, taken: u32) -> Vec<u8> {
    let tuning = Tuning { preset, ..Tuning::DEFAULT };
    let made = Made { size, work: size, scale: 1.0, preset, structure: tuning.local_structure, side: Side::Graphics };
    let making = maker::start(Order { made, tuning, part: Part::Set, shader: false });
    while !making.ended() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let Piece::Set(set) = making.take().expect("its loading ended").expect("the model is made").piece else {
        panic!("a set was asked for")
    };
    let shown = Shown::new(host, size);
    let inputs = shown.inputs();
    let (color, common) = (&shown.picture.texture, D3D12_RESOURCE_STATE_COMMON);
    let (feature, model) = (&set.features[0].inner, &set.textures.model);
    let mut state = State::new(host).expect("a fence");
    let mut timer = state.timer.take().expect("the card's clock");
    for n in 0..PICTURES {
        let mut result = 0;
        let ran = state.run(host, |list| {
            unsafe { list.ResourceBarrier(&[transition(color, common, PROXY_REST)]) };
            timer.mark(list, 0);
            timer.mark(list, 1);
            let frame = Frame { color, output: model, inputs: &inputs, size, reset: n == 0 };
            result = feature.evaluate(list, |map| set_evaluation(map, &frame, &tuning));
            timer.mark(list, 2);
            timer.mark(list, 3);
            unsafe { list.ResourceBarrier(&[transition(color, PROXY_REST, common)]) };
        });
        assert!(ran && succeeded(result), "picture {n}: {result:#x}");
        drawn(&state);
        timer.submitted(state.sent, n, false);
        timer.reap(state.sent);
    }
    let mut times = std::mem::take(&mut *held(&CARD_US)).split_off(WARM);
    times.sort_unstable_by(f64::total_cmp);
    let [least, middle, most] = [0, times.len() / 2, times.len() - 1].map(|at| times[at] / 1e3);
    println!("model {preset} at {size:?}: {middle:.2} ms of the card in the middle, {least:.2} to {most:.2}");
    checked(taken);
    read(host, model, OUTPUT_REST)
}

fn drawn(state: &State) {
    unsafe { state.fence.SetEventOnCompletion(state.sent, HANDLE::default()) }.expect("drawn");
}

fn played(host: &'static Host) -> Vec<Vec<u8>> {
    let on = Choices { mode: Mode::On, ..Choices::DEFAULT };
    let off = Choices::DEFAULT;
    let other_model = Choices { tuning: Tuning { preset: 1, ..Tuning::DEFAULT }, ..on };
    let [full, smaller] = [FULL, SMALLER].map(|size| Shown::new(host, size));
    let mut serial = 0;
    let steps = [
        ("turned on", &full, on),
        ("turned off", &full, off),
        ("turned on again", &full, on),
        ("a smaller picture", &smaller, on),
        ("the first size again", &full, on),
        ("half the working size", &full, Choices { scale: 0.5, ..on }),
        ("turned off at that size", &full, off),
        ("on again with a smaller picture", &smaller, Choices { scale: 0.5, ..on }),
        ("another model", &full, other_model),
        ("two passes", &full, Choices { passes: 2, ..on }),
        ("the first one again", &full, on),
    ];
    dlss::ask_upscaler(Some(dlss::DLSS));
    steps.into_iter().filter_map(|(name, shown, choices)| step(host, &mut serial, name, shown, choices)).collect()
}

fn step(host: &'static Host, serial: &mut u64, name: &str, shown: &Shown, choices: Choices) -> Option<Vec<u8>> {
    let work = work_size(shown.size, choices.scale);
    let (preset, structure) = (choices.tuning.preset, choices.tuning.local_structure);
    let side = beside::side(host, choices.mode);
    let wanted = Made { size: shown.size, work, scale: choices.scale, preset, structure, side };
    choose(choices);
    let began = Instant::now();
    let mut with_it = 0;
    let last = loop {
        assert!(began.elapsed() < Duration::from_secs(30), "{name}: {}", status());
        *serial += 1;
        crate::presentation::framegen::dlssfg::submit_for_nr(shown.guides.clone(), shown.size, *serial);
        let enhanced = present(host, &shown.picture, shown.size, PROXY_FORMAT);
        let state = held(&STATE);
        let Some(now) = state.as_ref() else {
            if choices.mode == Mode::Off {
                println!("{name}: given back in {} ms", began.elapsed().as_millis());
                assert_eq!(standing(), Standing::Off);
                return None;
            }
            continue;
        };
        drawn(now);
        let live = now.live.as_ref().is_some_and(|live| live.made == wanted && live.passes() == choices.passes);
        with_it = if live && enhanced.is_some() { with_it + 1 } else { 0 };
        if with_it == PLAYED {
            break enhanced;
        }
        drop(state);
        std::thread::sleep(Duration::from_millis(2));
    };
    println!("{name}: {} ms, {}", began.elapsed().as_millis(), status());
    assert_eq!(standing(), Standing::Active);
    checked(9);
    last.map(|shown| read(host, &shown.picture.texture, D3D12_RESOURCE_STATE_COMMON))
}

fn in_a_process_of_its_own(root: &Path, part: &str, as_rtx40: &str) -> Vec<Vec<u8>> {
    let folder = root.join(if as_rtx40 == "0" { "shipped" } else { "rebuilt" }).join(part);
    std::fs::create_dir_all(&folder).expect("a folder");
    let output = Command::new(root.join(PROGRAM))
        .args(["--exact", &format!("{}::{NAME}", module_path!().split_once("::").expect("a module").1)])
        .args(["--nocapture", "--test-threads=1", "--include-ignored"])
        .envs([(FOLDER, folder.clone()), ("COROQ_DLSS_PATH", native().join("streamline"))])
        .envs(["CONFIG", "STATUS"].map(|file| (format!("RTX_MFG_{file}_PATH"), folder.join(file))))
        .envs(moving::on_the_software_card(part).then_some((SOFTWARE, "1")))
        .envs([("COROQ_DLSS_NR", "1"), (TRIAL, as_rtx40), (TEXT_ON_SCREEN, if part == "text" { "1024" } else { "0" })])
        .output()
        .expect("a process of its own");
    let (said, wrong) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    println!("===== {part}, {TRIAL}={as_rtx40}\n{said}\n{wrong}");
    assert!(output.status.success() && said.contains("1 passed"), "{}", output.status);
    (0..).map_while(|at: u32| std::fs::read(folder.join(at.to_string())).ok()).collect()
}

pub(crate) fn apart(a: &[u8], b: &[u8]) -> (f64, u8) {
    let each = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    let (sum, most) = each.fold((0u64, 0), |(sum, most), d| (sum + u64::from(d), d.max(most)));
    (sum as f64 / a.len() as f64, most)
}

fn same(name: &str, a: &[Vec<u8>], b: &[Vec<u8>]) {
    let apart: Vec<(f64, u8)> = a.iter().zip(b).map(|(a, b)| apart(a, b)).collect();
    println!("{name}: {} pictures, apart by {apart:?} (mean and most, of 255)", apart.len());
    assert!(!a.is_empty() && a.len() == b.len() && apart.iter().all(|(_, most)| *most <= 2), "{name}");
}

const NAME: &str = "this_card_draws_the_same_dlss_5_with_the_kernels_made_for_it";

#[test]
#[ignore = "runs NVIDIA's model of the package on this machine's RTX 50, as shipped and as on an RTX 40, one or two minutes"]
fn this_card_draws_the_same_dlss_5_with_the_kernels_made_for_it() {
    if let Some(folder) = std::env::var_os(FOLDER) {
        return draw(Path::new(&folder));
    }
    let root = std::env::temp_dir().join(format!("coroq-nr-card-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("a folder");
    std::fs::copy(std::env::current_exe().expect("this program"), root.join(PROGRAM)).expect("its copy");
    std::fs::copy(native().join(UNLOCKER_SETTINGS), root.join(UNLOCKER_SETTINGS)).expect("MFG Unlocker's settings");
    let both = |part: &str| ["0", "1"].map(|as_rtx40| in_a_process_of_its_own(&root, part, as_rtx40));
    let [models, rebuilt] = both("models");
    same("each model and size", &models, &rebuilt);
    let input: Vec<u8> = (0..FULL[1]).flat_map(|y| (0..FULL[0]).flat_map(move |x| scene(FULL, x, y))).collect();
    assert!(apart(&models[0], &input).0 > 0.5, "the model changes the picture");
    let [beside, rebuilt] = both("beside");
    same("with MFG Unlocker loaded first", &[&models[0], &models[0]].map(Clone::clone), &[beside, rebuilt].concat());
    let [text, rebuilt] = both("text");
    same("NVIDIA's text on the picture", &text, &rebuilt);
    assert!(apart(&models[0], &text[0]).1 > 50, "the text is there");
    let [play, rebuilt] = both("play");
    same("turned off and on, other sizes", &play, &rebuilt);
    assert_eq!(play.len(), 9);
    let again = [&play[1], &play[3], &play[8]].map(Clone::clone);
    same("the first picture again", &[(); 3].map(|()| play[0].clone()), &again);
    std::fs::remove_dir_all(root).expect("its folder");
}
