// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::fmt::Write as _;
use std::fs::File;
use std::process::Command;
use std::ptr::null_mut;
use std::time::Duration;

use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, span};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;

use super::*;
use crate::presentation::upscale::dlss::{self, Map, Ngx, Params, succeeded};
use crate::presentation::upscale::scene::{self, COLOR, Card, DEPTH, FRAMES, Frame, NOISY, OUTPUT, RENDER, Seen, Texture, VECTORS};
use crate::presentation::upscale::{nr, rr};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const NAME: &str = "this_card_draws_the_same_pictures_with_the_lighter_kernels";
const FOLDER: &str = "COROQ_TEST_INT8_PICTURES";
const MOST: Duration = Duration::from_secs(270);
const READY_WITHIN: Duration = Duration::from_secs(200);
const CLOSE: [f64; 2] = [35.0, 30.0];

const SUPER: i32 = 1;
const QUALITY: i32 = 2;
const HDR_LOW_VECTORS_INVERTED_DEPTH: i32 = 1 | 2 | 8;

struct Said;

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, "{value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl tracing::Subscriber for Said {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::INFO
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line(String::new());
        event.record(&mut line);
        if ["INT8", "NGX", "host device: card"].iter().any(|word| line.0.contains(word)) {
            println!("{} {}", event.metadata().level(), line.0);
        }
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

struct Model {
    name: &'static str,
    network: u8,
    feature: i32,
    letters: &'static CStr,
}

const MODELS: [Model; 3] = [
    Model { name: "reconstruction-f", network: b'F', feature: rr::FEATURE, letters: c"RayReconstruction.Hint.Render.Preset.Quality" },
    Model { name: "super-resolution-m", network: b'M', feature: SUPER, letters: c"DLSS.Hint.Render.Preset.Quality" },
    Model { name: "super-resolution-l", network: b'L', feature: SUPER, letters: c"DLSS.Hint.Render.Preset.Quality" },
];

struct Guides {
    diffuse: Texture,
    specular: Texture,
    normals: Texture,
    world_to_view: [f32; 16],
    view_to_clip: [f32; 16],
}

impl Guides {
    fn new(card: &Card) -> Guides {
        let halves = |of: &dyn Fn(f32, f32) -> [f32; 4]| {
            card.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, 8, |x, y, to| {
                let of = of((x as f32 + 0.5) / RENDER[0] as f32, (y as f32 + 0.5) / RENDER[1] as f32);
                for (to, v) in to.chunks_exact_mut(2).zip(of) {
                    to.copy_from_slice(&scene::half(v).to_le_bytes());
                }
            })
        };
        let (near, far, half) = (0.1, 1000.0, (30f32).to_radians().tan());
        let (across, up) = (1.0 / (half * OUTPUT[0] as f32 / OUTPUT[1] as f32), 1.0 / half);
        let (a, b) = (near / (far - near), near * far / (far - near));
        Guides {
            diffuse: halves(&|u, v| {
                let [r, g, b] = scene::scene(u, v).map(|c| c.min(1.0) * 0.8);
                [r, g, b, 1.0]
            }),
            specular: halves(&|_, _| [0.05, 0.05, 0.05, 1.0]),
            normals: halves(&|u, v| {
                let [x, y] = [(u * 20.0).sin() * 0.3, (v * 15.0).cos() * 0.3];
                let long = (x * x + y * y + 1.0).sqrt();
                [x / long, y / long, 1.0 / long, 0.3 + 0.5 * u]
            }),
            world_to_view: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
            view_to_clip: [across, 0.0, 0.0, 0.0, 0.0, up, 0.0, 0.0, 0.0, 0.0, a, -1.0, 0.0, 0.0, b, 0.0],
        }
    }
}

struct Feature {
    params: *mut Params,
    handle: *mut c_void,
}

impl Feature {
    fn new(card: &Card, ngx: &Ngx, model: &Model) -> Feature {
        let mut params = null_mut();
        assert!(succeeded(unsafe { (ngx.allocate)(&mut params) }) && !params.is_null(), "a parameter map");
        let map = Map { params, layout: ngx.layout };
        let sizes = [(c"Width", RENDER[0]), (c"Height", RENDER[1]), (c"OutWidth", OUTPUT[0]), (c"OutHeight", OUTPUT[1])];
        for (name, value) in [(c"CreationNodeMask", 1), (c"VisibilityNodeMask", 1)].into_iter().chain(sizes) {
            map.set_u32(name, value);
        }
        map.set_i32(c"PerfQualityValue", QUALITY);
        map.set_i32(c"DLSS.Feature.Create.Flags", HDR_LOW_VECTORS_INVERTED_DEPTH);
        map.set_i32(c"DLSS.Enable.Output.Subrects", 0);
        map.set_i32(c"FreeMemOnReleaseFeature", 1);
        map.set_u32(model.letters, u32::from(model.network - b'A') + 1);
        if model.feature == rr::FEATURE {
            map.set_i32(c"DLSS.Denoise.Mode", rr::DENOISE_MODE_UNIFIED);
            map.set_u32(c"DLSS.Roughness.Mode", rr::ROUGHNESS_PACKED);
            map.set_u32(c"DLSS.Use.HW.Depth", rr::DEPTH_HARDWARE);
        }
        let (mut handle, mut result) = (null_mut(), 0);
        card.timed(|list| result = unsafe { (ngx.create)(list.as_raw(), model.feature, params, &mut handle) });
        assert!(succeeded(result) && !handle.is_null(), "{}: not made ({result:#x})", model.name);
        Feature { params, handle }
    }

    fn evaluate(&self, ngx: &Ngx, frame: &Frame, guides: Option<&Guides>) -> Result<(), String> {
        let map = Map { params: self.params, layout: ngx.layout };
        let read = |slot: usize| frame.inputs[slot].texture.as_raw();
        for (name, texture) in [
            (c"Color", read(COLOR)),
            (c"Depth", read(DEPTH)),
            (c"MotionVectors", read(VECTORS)),
            (c"Output", frame.output.texture.as_raw()),
            (c"ExposureTexture", null_mut()),
        ] {
            map.set_resource(name, texture);
        }
        if let Some(guides) = guides {
            map.set_resource(c"DLSS.Input.DiffuseAlbedo", guides.diffuse.texture.as_raw());
            map.set_resource(c"DLSS.Input.SpecularAlbedo", guides.specular.texture.as_raw());
            map.set_resource(c"GBuffer.Normals", guides.normals.texture.as_raw());
            map.set_resource(c"GBuffer.Roughness", null_mut());
            map.set_pointer(c"WorldToViewMatrix", guides.world_to_view.as_ptr().cast());
            map.set_pointer(c"ViewToClipMatrix", guides.view_to_clip.as_ptr().cast());
        }
        for (name, value) in [
            (c"Jitter.Offset.X", frame.jitter[0]),
            (c"Jitter.Offset.Y", frame.jitter[1]),
            (c"MV.Scale.X", 1.0),
            (c"MV.Scale.Y", 1.0),
            (c"Sharpness", 0.0),
            (c"DLSS.Pre.Exposure", 1.0),
            (c"DLSS.Exposure.Scale", 1.0),
            (c"FrameTimeDeltaInMsec", 16.7),
        ] {
            map.set_f32(name, value);
        }
        map.set_u32(c"DLSS.Render.Subrect.Dimensions.Width", frame.render[0]);
        map.set_u32(c"DLSS.Render.Subrect.Dimensions.Height", frame.render[1]);
        map.set_i32(c"Reset", i32::from(frame.reset));
        let result = unsafe { (ngx.evaluate)(frame.list.as_raw(), self.handle, self.params, null_mut()) };
        succeeded(result).then_some(()).ok_or_else(|| format!("not evaluated ({result:#x})"))
    }
}

fn wait_for(desk: &Desk, performance: bool) -> Vec<usize> {
    let began = Instant::now();
    loop {
        if let Some(lighter) = desk.lighter(performance).filter(|_| desk.a_picture_begins() != u8::MAX) {
            println!("performance {performance}: {lighter:?} lighter passes ready after {} ms more", began.elapsed().as_millis());
            return lighter;
        }
        assert!(began.elapsed() < READY_WITHIN && opened().is_some(), "not ready: {:?}", state());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn draw() {
    tracing::subscriber::set_global_default(Said).expect("the only subscriber");
    let host = crate::host::host().expect("a Direct3D 12 device");
    choose(Choice::Precision);
    println!("{}", dlss::prepare().expect("NGX"));
    let Opened { way, desk } = opened().expect("the lighter kernels");
    println!("{way:?}, {:?}", state());
    let ngx = dlss::ngx().expect("NGX");
    let lighter = [false, true].map(|performance| {
        choose(if performance { Choice::Performance } else { Choice::Precision });
        wait_for(desk, performance)
    });
    let card = Card::new(&host.device);
    let guides = Guides::new(&card);
    let mut wrong = Vec::new();
    for model in &MODELS {
        let at = NETWORKS.iter().position(|&network| network == model.network).expect("a known network");
        if lighter.iter().any(|lighter| lighter[at] == 0) {
            println!("{}: not made ready, not drawn", model.name);
            continue;
        }
        let feature = Feature::new(&card, ngx, model);
        let guides = (model.feature == rr::FEATURE).then_some(&guides);
        let mut play = |choice: Choice, name: &str| -> Seen {
            choose(choice);
            let before = desk.counts();
            let name = format!("{}-{name}", model.name);
            let seen = scene::play(&card, &NOISY, &name, |frame| feature.evaluate(ngx, frame, guides));
            let seen = seen.unwrap_or_else(|why| panic!("{name}: {why}"));
            let now = desk.counts();
            let passes = [now.ours - before.ours, now.theirs - before.theirs].map(|count| count as f64 / f64::from(FRAMES));
            println!("{name:32} {seen}; {} lighter passes and {} of NVIDIA's a picture", passes[0], passes[1]);
            let wanted = choice.performance().map_or(0, |performance| lighter[usize::from(performance)][at]);
            let surprises = now.out_of_order + now.other_size - before.out_of_order - before.other_size;
            if passes[0] != wanted as f64 || surprises != 0 || now.refused.is_some() || seen.not_numbers != 0 {
                wrong.push(format!("{name}: {wanted} lighter passes wanted, {surprises} surprises, {now:?}"));
            }
            seen
        };
        let own = play(Choice::Off, "own");
        let ours = [play(Choice::Precision, "precision"), play(Choice::Performance, "performance")];
        let again = play(Choice::Off, "own-again");
        println!("{:32} {:.1} dB between two plays of NVIDIA's own, {}", model.name, own.decibels(&again), own.apart(&again));
        for (ours, (least, name)) in ours.iter().zip(CLOSE.into_iter().zip(["precision", "performance"])) {
            let close = own.decibels(ours);
            println!("{:32} {close:.1} dB between NVIDIA's own and {name} ({least} at least), {}", model.name, own.apart(ours));
            if close < least || own.picture == ours.picture {
                wrong.push(format!("{}, {name}: {close:.1} dB", model.name));
            }
        }
    }
    println!("{}", line().unwrap_or_default());
    println!("{}", if wrong.is_empty() { "YES".to_owned() } else { format!("NO: {}", wrong.join("; ")) });
    nr::clean_exit(0);
    assert!(wrong.is_empty());
}

fn repeated(list: &ID3D12GraphicsCommandList, from: &ID3D12Resource, to: &ID3D12Resource) {
    let place = |texture: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    let (read, written) = (D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
    let (source, target) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    let turned = |[of_read, of_written]: [[D3D12_RESOURCE_STATES; 2]; 2]| {
        let barriers = [(from, of_read), (to, of_written)].map(|(texture, [was, is])| crate::host::transition(texture, was, is));
        unsafe { list.ResourceBarrier(&barriers) };
    };
    turned([[read, source], [written, target]]);
    for y in (0..OUTPUT[1]).step_by(RENDER[1] as usize) {
        for x in (0..OUTPUT[0]).step_by(RENDER[0] as usize) {
            let [right, bottom] = [RENDER[0].min(OUTPUT[0] - x), RENDER[1].min(OUTPUT[1] - y)];
            let part = D3D12_BOX { left: 0, top: 0, front: 0, right, bottom, back: 1 };
            unsafe { list.CopyTextureRegion(&place(to), x, y, 0, &place(from), Some(&part)) };
        }
    }
    turned([[source, read], [target, written]]);
}

#[test]
fn the_same_scene_and_weights_go_through_the_software_card() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_same_scene_and_weights_go_through_the_software_card", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let card = Card::new(&host.device);
    let mut laid = Laid::default();
    let weights = [(5_000_000, 3u32), (17, 5), (300_000, 7)].map(|(bytes, seed): (u32, u32)| -> Vec<u8> {
        (0..bytes).map(|at| (at.wrapping_mul(0x9E37_79B1).wrapping_add(seed) >> 24) as u8).collect()
    });
    let places = weights.each_ref().map(|weights| laid.add(weights) as usize);
    let there = laid.to_the_card(host).expect("sent");
    assert_eq!(unsafe { there.GetGPUVirtualAddress() } % 4096, 0);
    let read = card.read(&there, laid.len());
    for (at, weights) in places.into_iter().zip(&weights) {
        assert!(read[at..at + weights.len()] == weights[..], "{at}");
    }
    let guides = Guides::new(&card);
    for from in [None, Some(&guides.diffuse), Some(&guides.specular), Some(&guides.normals)] {
        let seen = scene::play(&card, &NOISY, "software", |frame| -> Result<(), String> {
            repeated(frame.list, &from.unwrap_or(&frame.inputs[COLOR]).texture, &frame.output.texture);
            Ok(())
        });
        let seen = seen.expect("drawn");
        println!("{seen}");
        assert!(seen.not_numbers == 0 && seen.mean > 0.01);
    }
}

#[test]
#[ignore = "runs NVIDIA's DLSS of the package on this machine's RTX card with its own kernels then the lighter ones, some minutes"]
fn this_card_draws_the_same_pictures_with_the_lighter_kernels() {
    if std::env::var_os(FOLDER).is_some() {
        return draw();
    }
    let root = std::env::temp_dir().join(format!("coroq-int8-card-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("a folder");
    let said = root.join("said.txt");
    let into = File::create(&said).expect("its words");
    let mut child = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", &format!("{}::{NAME}", module_path!().split_once("::").expect("a module").1)])
        .args(["--nocapture", "--test-threads=1", "--include-ignored"])
        .env(FOLDER, &root)
        .stderr(into.try_clone().expect("its words"))
        .stdout(into)
        .spawn()
        .expect("a process of its own");
    let began = Instant::now();
    let ended = loop {
        match child.try_wait().expect("its end") {
            Some(status) => break status.success(),
            None if began.elapsed() > MOST => {
                child.kill().expect("stopped");
                child.wait().expect("its end");
                break false;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let words = String::from_utf8_lossy(&std::fs::read(&said).expect("its words")).into_owned();
    println!("{words}\nafter {} s", began.elapsed().as_secs());
    assert!(ended && words.contains("1 passed"));
    std::fs::remove_dir_all(root).expect("its folder");
}
