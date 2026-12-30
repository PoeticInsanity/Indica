// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: Candy v1.5.1 guide-input wiring for IndicaFX (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

pub(super) mod with_the_middle;

use super::*;
use crate::presentation::framegen::dlssfg::replayed::{Scene, Shot, scenes};
use crate::presentation::upscale::ngx_for_test;

const PAIRS: &str = "COROQ_NR_REPLAY";
const STAND_IN: &str = "stand-in";
const SIZES: [[u32; 2]; 2] = [[1920, 1080], [1280, 720]];
const SMALLER: [[u32; 2]; 2] = [[480, 270], [320, 180]];
const STEP: u32 = 12;
const STEPS: u32 = 16;
const AT_REST: u32 = 24;

const WAYS: [(&str, Told); 6] = [
    ("pixels", Told::Guides(1.0)),
    ("nothing", Told::Nothing),
    ("share", Told::Share),
    ("picture", Told::Picture),
    ("opposite", Told::Guides(-1.0)),
    ("double", Told::Guides(2.0)),
];

#[derive(Clone, Copy)]
enum Told {
    Nothing,
    Guides(f32),
    Picture,
    Share,
}

impl Told {
    fn scale(self, picture: [u32; 2], guides: [u32; 2]) -> [f32; 2] {
        [0, 1].map(|axis| match self {
            Told::Nothing => 1.0,
            Told::Guides(times) => times,
            Told::Picture => picture[axis] as f32 / guides[axis] as f32,
            Told::Share => 1.0 / guides[axis] as f32,
        })
    }
}

struct Seen {
    picture: HostTexture,
    size: [u32; 2],
    inputs: NrInputs,
    still: ID3D12Resource,
}

impl Seen {
    fn new(
        host: &Host,
        [size, guides]: [[u32; 2]; 2],
        picture: impl Fn(u32, u32) -> [u8; 4],
        depth: impl Fn(u32, u32) -> f32,
        vectors: impl Fn(u32, u32) -> [u8; 4],
    ) -> Seen {
        let common = D3D12_RESOURCE_STATE_COMMON;
        let mut bench = Bench::on(host.device.clone());
        let picture = bench.picture(PROXY_FORMAT, size, picture);
        let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, guides, depth);
        let vectors = bench.picture(DXGI_FORMAT_R16G16_FLOAT, guides, vectors);
        let still = bench.picture(DXGI_FORMAT_R16G16_FLOAT, guides, |_, _| [0u8; 4]);
        unsafe { bench.list.ResourceBarrier(&[transition(&picture, PROXY_REST, common)]) };
        bench.read::<u32>(&[]);
        let inputs = NrInputs {
            depth,
            vectors,
            render: guides,
            vectors_size: guides,
            vectors_scale: [1.0; 2],
            vectors_jittered: false,
            reset: false,
            depth_inverted: true,
            serial: 1,
            hold: None,
        };
        Seen { picture: HostTexture::own(picture, common.0 as u32), size, inputs, still }
    }

    fn kept(host: &Host, scene: &Scene, shot: &Shot) -> Seen {
        let word = |bytes: &[u8], width: u32, x: u32, y: u32| -> [u8; 4] {
            let at = (y * (4 * width).next_multiple_of(256) + 4 * x) as usize;
            bytes[at..at + 4].try_into().expect("a texel")
        };
        let [across, guides] = [scene.picture[0], scene.render[0]];
        Seen::new(
            host,
            [scene.picture, scene.render],
            |x, y| word(&shot.picture, across, x, y),
            |x, y| f32::from_le_bytes(word(&shot.depth, guides, x, y)),
            |x, y| word(&shot.vectors, guides, x, y),
        )
    }
}

struct Model {
    set: Set,
    state: State,
}

impl Model {
    fn new(host: &'static Host, size: [u32; 2]) -> Model {
        let tuning = Tuning::DEFAULT;
        let made =
            Made { size, work: size, scale: 1.0, preset: tuning.preset, structure: tuning.local_structure, side: Side::Graphics };
        let making = maker::start(Order { made, tuning, part: Part::Set, shader: false });
        while !making.ended() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let Piece::Set(set) = making.take().expect("its loading ended").expect("the model is made").piece else {
            panic!("a set was asked for")
        };
        Model { set, state: State::new(host).expect("a fence") }
    }

    fn sees(&mut self, host: &Host, seen: &Seen, told: Told, reset: bool) {
        let (color, common) = (&seen.picture.texture, D3D12_RESOURCE_STATE_COMMON);
        let vectors = if matches!(told, Told::Nothing) { &seen.still } else { &seen.inputs.vectors };
        let inputs = NrInputs {
            vectors: vectors.clone(),
            vectors_scale: told.scale(seen.size, seen.inputs.render),
            depth: seen.inputs.depth.clone(),
            hold: None,
            ..seen.inputs
        };
        let frame = Frame { color, output: &self.set.textures.model, inputs: &inputs, size: seen.size, reset };
        let feature = &self.set.features[0].inner;
        let mut result = 0;
        let ran = self.state.run(host, |list| {
            unsafe { list.ResourceBarrier(&[transition(color, common, PROXY_REST)]) };
            result = feature.evaluate(list, |map| set_evaluation(map, &frame, &Tuning::DEFAULT));
            unsafe { list.ResourceBarrier(&[transition(color, PROXY_REST, common)]) };
        });
        assert!(ran && succeeded(result), "{result:#x}");
        drawn(&self.state);
    }

    fn rests_on(&mut self, host: &Host, seen: &Seen) {
        for n in 0..AT_REST {
            self.sees(host, seen, Told::Nothing, n == 0);
        }
    }

    fn made(&self, host: &Host) -> Vec<u8> {
        read(host, &self.set.textures.model, OUTPUT_REST)
    }
}

fn whole_half(whole: u32) -> u16 {
    let power = whole.ilog2();
    ((power + 15) << 10 | (whole << (10 - power) & 0x3ff)) as u16
}

pub(super) fn walked(host: &'static Host, simulated: bool) -> Vec<Vec<u8>> {
    let [size, guides] = if simulated { SMALLER } else { SIZES };
    let motion = u32::from(whole_half(STEP * guides[0] / size[0])).to_le_bytes();
    let far = |_, y| (y as f32 / guides[1] as f32 - 0.45).max(0.0) * 0.05;
    let steps: Vec<Seen> = (0..STEPS)
        .map(|n| Seen::new(host, [size, guides], |x, y| scene(size, x + n * STEP, y), far, |_, _| motion))
        .collect();
    let mut model = Model::new(host, size);
    model.rests_on(host, steps.last().expect("a step"));
    let mut made = vec![model.made(host)];
    for (_, told) in WAYS {
        for (n, seen) in steps.iter().enumerate() {
            model.sees(host, seen, told, n == 0);
        }
        made.push(model.made(host));
    }
    made
}

pub(super) fn replayed(host: &'static Host) -> Vec<Vec<u8>> {
    let folder = PathBuf::from(std::env::var_os(PAIRS).expect(PAIRS));
    for (name, scene) in scenes(&folder) {
        let [before, after] = scene.shots.each_ref().map(|shot| Seen::kept(host, &scene, shot));
        let mut model = Model::new(host, scene.picture);
        let write = |model: &Model, way: &str| {
            std::fs::write(folder.join(format!("{name}-{way}.enhanced")), model.made(host)).expect("written");
        };
        model.rests_on(host, &after);
        write(&model, "rest");
        model.sees(host, &after, Told::Nothing, true);
        write(&model, "alone");
        for (way, told) in WAYS {
            model.rests_on(host, &before);
            model.sees(host, &after, told, false);
            write(&model, way);
        }
        println!("{name}: made");
    }
    Vec::new()
}

pub(super) fn on_the_software_card(part: &str) -> bool {
    [STAND_IN, with_the_middle::PART].contains(&part) || std::env::var(SOFTWARE).is_ok_and(|v| v.trim() == "1")
}

pub(super) fn with_a_stand_in(part: &str) -> bool {
    let simulated = on_the_software_card(part);
    if simulated {
        crate::host::install_warp();
        ngx_for_test::takes_the_place_of_nvidias();
    }
    simulated
}

fn a_part_of_its_own(part: &str) -> Vec<Vec<u8>> {
    let root = std::env::temp_dir().join(format!("coroq-nr-{part}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("a folder");
    std::fs::copy(std::env::current_exe().expect("this program"), root.join(PROGRAM)).expect("its copy");
    let pictures = in_a_process_of_its_own(&root, part, "0");
    std::fs::remove_dir_all(root).expect("its folder");
    pictures
}

fn walks_best_in_pixels_of_the_guides(part: &str, [width, _]: [u32; 2]) {
    let pictures = a_part_of_its_own(part);
    let seen_all_along = 4 * (width - STEPS * STEP) as usize;
    let inside = |picture: &[u8]| -> Vec<u8> {
        picture.chunks(4 * width as usize).flat_map(|row| &row[..seen_all_along]).copied().collect()
    };
    let rest = inside(&pictures[0]);
    let far: Vec<(&str, f64)> =
        WAYS.iter().zip(&pictures[1..]).map(|((way, _), made)| (*way, apart(&inside(made), &rest).0)).collect();
    println!("{part}, from the last picture at rest, mean of 255: {far:.4?}");
    assert!(far.len() == WAYS.len() && far[1..].iter().all(|(_, of)| *of > far[0].1), "{far:?}");
}

#[test]
fn the_motion_is_told_in_pixels_of_the_guides() {
    walks_best_in_pixels_of_the_guides(STAND_IN, SMALLER[0]);
}

#[test]
#[ignore = "runs NVIDIA's model of the package on this machine's RTX 50 over a scene that moves, some seconds"]
fn the_model_reads_the_motion_in_pixels_of_the_guides() {
    walks_best_in_pixels_of_the_guides("walked", SIZES[0]);
}

#[test]
#[ignore = "enhances again, on this machine's RTX 50, what COROQ_NR_REPLAY=<folder> kept of a title, a second for each way"]
fn what_a_title_gave_is_enhanced_again_in_each_way() {
    a_part_of_its_own("replayed");
}
