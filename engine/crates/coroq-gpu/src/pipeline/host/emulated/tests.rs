// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::HostShader;
use coroq_shader::emit::emulated::samples::{self, Meshes, Pixels};
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;
use crate::device::object::{Object, This};
use crate::pipeline::make::Pending;
use crate::pipeline::{FUNCTIONS, Pipeline, Slot, Translated, shader_gate};

mod drawn;
mod driver;
mod title;

const CARD: &str = "COROQ_PREFERRED_PCI";

pub(crate) fn on_warp() -> bool {
    std::env::var_os(CARD).is_none()
}

pub(crate) fn install_the_card() {
    if on_warp() {
        return crate::host::install_warp();
    }
    crate::host::host().expect("a device");
    if crate::host::card_as::sheet().is_some() {
        return;
    }
    let asked = std::env::var(CARD).expect("a card");
    let vendor = asked.split(':').next().and_then(|vendor| u32::from_str_radix(vendor, 16).ok());
    assert_eq!(Some(crate::host::vendor()), vendor, "another card than the one asked for");
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Geometry {
    Groups(Meshes),
    Strip,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub(crate) geometry: Geometry,
    pub(crate) pixel: Pixels,
}

impl Asked {
    pub(crate) fn target(self) -> DXGI_FORMAT {
        match self.pixel {
            Pixels::Blended => DXGI_FORMAT_R16G16B16A16_UNORM,
            _ => DXGI_FORMAT_R32G32B32A32_UINT,
        }
    }

    fn state(self) -> GraphicsState {
        let mut g = GraphicsState::default();
        g.rasterizer.CullMode = D3D12_CULL_MODE_NONE;
        g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        g.targets.NumRenderTargets = 1;
        g.targets.RTFormats[0] = self.target();
        g.samples = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
        g.depth_format = DXGI_FORMAT_D32_FLOAT;
        if self.pixel == Pixels::Blended {
            let target = &mut g.blend.RenderTarget[0];
            target.BlendEnable = true.into();
            target.SrcBlend = D3D12_BLEND_SRC_ALPHA;
            target.DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
        } else {
            g.depth.DepthEnable = true.into();
            g.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
            g.depth.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
        }
        g
    }
}

fn shader(stage: &'static str, hash: String, host: HostShader) -> Arc<Shader> {
    let translated = Translated {
        host,
        used: Vec::new(),
        stores: false,
        stores_by_address: false,
        stores_images: false,
        threads: None,
        replaced: false,
        code: Slot::InPlace(None),
    };
    Arc::new(Shader {
        stage,
        hash,
        container: ContainerBytes::default(),
        prune: None,
        fp16: 0,
        fixed_rows: false,
        effects: None,
        carries: OnceLock::new(),
        translated: OnceLock::from(Some(translated)),
        original: OnceLock::new(),
        quad: OnceLock::new(),
        lean: Default::default(),
    })
}

fn derived(s: &Arc<Shader>, form: Form, corners: u32, make: impl FnOnce() -> HostShader) {
    let host = forms::with_forms(form, make);
    assert!(forms::takes(&host.dxil, form), "{s:?} has no {} form", form.name());
    let shader = shader(stage(form), format!("{}.{}", s.hash, form.name()), host);
    let made = Some(Derived { shader, corners });
    lock(&MADE).get_or_insert_with(HashMap::new).insert((s.hash.clone(), None, form), made);
}

fn reason(why: Option<Refusal>) -> String {
    match why {
        Some(Refusal::Host { what, error, debug }) => format!("{what}: {error}, {}", debug.unwrap_or_default()),
        Some(Refusal::Unsupported(why)) => why.to_owned(),
        Some(Refusal::Translation { stage, hash, form, error }) => {
            format!("{stage} {hash}: no {form}, {}", error.unwrap_or_default())
        }
        Some(Refusal::NoDevice) => "no device".to_owned(),
        None => "put off, Windows has too little memory left".to_owned(),
    }
}

fn told(made: Created) -> HostPipeline {
    made.unwrap_or_else(|why| panic!("{}", reason(why)))
}

fn titles(host: HostPipeline) -> This {
    let pipeline = Pipeline {
        object: Object::new(&FUNCTIONS),
        packet: [0; 8],
        shaders: Vec::new(),
        bound: Default::default(),
        host: Arc::new(Pending::holding(host)),
        quad: OnceLock::new(),
        builder: false,
        forms: OnceLock::new(),
    };
    Box::into_raw(Box::new(pipeline)).cast_const().cast()
}

pub(crate) fn groups_are_vertices() -> bool {
    lacks(host().expect("a device")).meshes
}

pub(in crate::pipeline) fn groups_as_vertices(shaders: &[Arc<Shader>], g: &GraphicsState, corners: u32) -> Option<HostPipeline> {
    let made = HostPipeline::new(shaders, Some(&without_mesh(g)), false)?;
    Some(HostPipeline { mesh: true, emulated: Some(corners), ..made })
}

pub(crate) struct Programs {
    pub(crate) asked: Asked,
    shaders: Vec<Arc<Shader>>,
}

impl Programs {
    pub(crate) fn of(asked: Asked) -> Self {
        let Asked { geometry, pixel } = asked;
        let (first, of_primitives) = match geometry {
            Geometry::Groups(mesh) => {
                let ms = shader("mesh", format!("{mesh:?}"), samples::mesh(mesh));
                derived(&ms, Form::Corner, 3 * mesh.primitives.min(mesh.threads), || samples::mesh(mesh));
                (ms, mesh.of_primitives)
            }
            Geometry::Strip => (shader("vertex", "strip".to_owned(), samples::strip()), false),
        };
        let own = || samples::pixel(pixel, of_primitives);
        let ps = shader("pixel", format!("{pixel:?} {of_primitives}"), own());
        if pixel.weighed() {
            derived(&ps, Form::Weights, 0, own);
        }
        Programs { asked, shaders: vec![first, ps] }
    }

    pub(crate) fn native(&self) -> This {
        titles(told(HostPipeline::of_stages(&self.shaders, Some(&self.asked.state()), false)))
    }

    pub(crate) fn emulated(&self) -> This {
        self.without(Lacks { meshes: true, weights: true })
    }

    pub(crate) fn without_weights(&self) -> This {
        self.without(Lacks { meshes: false, weights: true })
    }

    pub(crate) fn without_meshes(&self) -> This {
        self.without(Lacks { meshes: true, weights: false })
    }

    fn without(&self, lacks: Lacks) -> This {
        let made = pipeline_without(lacks, &self.shaders, &self.asked.state(), false).expect("a form of its own");
        titles(self.checked(lacks, told(made)))
    }

    pub(crate) fn chosen(&self) -> This {
        titles(told(HostPipeline::with_replacements(&self.shaders, Some(&self.asked.state()), false)))
    }

    fn checked(&self, lacks: Lacks, made: HostPipeline) -> HostPipeline {
        assert!(!made.rects, "a pipeline of triangles is not one of rectangles, whatever its geometry stage gives");
        let corners = made.emulated;
        match self.asked.geometry {
            Geometry::Groups(mesh) if lacks.meshes || self.asked.pixel.wants_corners() => {
                assert!(made.mesh && corners == Some(3 * mesh.primitives.min(mesh.threads)));
            }
            Geometry::Groups(_) => assert!(made.mesh && corners.is_none()),
            Geometry::Strip => assert!(!made.mesh && corners.is_none()),
        }
        made
    }
}

pub(crate) fn this_cards_lines() -> [String; 2] {
    let host = host().expect("a device");
    said(&crate::host::adapter_name().expect("a card"), [host.mesh_shaders(), host.barycentrics()], lacks(host), 0)
}

#[test]
fn a_loop_of_the_title_that_may_end_before_a_lanes_last_turn_is_refused() {
    let takes = |cut_short| {
        let mesh = Meshes { first_lane: true, cut_short, ..drawn::FULL };
        forms::takes(&forms::with_forms(Form::Corner, || samples::mesh(mesh)).dxil, Form::Corner)
    };
    assert!(takes(false));
    assert!(!takes(true));
}

#[test]
fn the_journal_says_the_card_and_what_stands_in_for_what_it_lacks() {
    let of = |has: [bool; 2], meshes, weights| said("GTX 1080 Ti", has, Lacks { meshes, weights }, 0);
    let [meshes, weights] = of([false; 2], true, true);
    assert!(meshes.starts_with("mesh programs: card GTX 1080 Ti, mesh shaders no, emulation yes ("), "{meshes}");
    assert!(weights.starts_with("barycentric weights: card GTX 1080 Ti, weights in pixel programs no, fallback yes ("));
    assert!(!meshes.contains("NOTHING") && !weights.contains("NOTHING"));
    let [meshes, weights] = of([true, false], false, true);
    assert!(meshes.contains("mesh shaders yes, emulation no") && weights.contains("programs no, fallback yes"));
    assert!(!meshes.contains("NOTHING"));
    assert!(of([false; 2], false, false).iter().all(|line| line.ends_with("NOTHING DRAWS THEM ON THIS CARD")));
    let [meshes, _] = said("RX 9070", [true; 2], Lacks { meshes: false, weights: false }, 2);
    assert!(meshes.starts_with("mesh programs: card RX 9070, mesh shaders yes, emulation of the 2 programs named ("), "{meshes}");
}

#[test]
fn a_pipeline_made_from_lists_waits_at_the_driver_for_one_that_shares_a_program() {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::time::Duration;
    let of = |stage, name: &str| shader(stage, name.to_owned(), samples::strip());
    let titles = [of("mesh", "a mesh"), of("pixel", "a pixel")];
    let twin_with = |pixel| [of("vertex", "a mesh.lists"), of("pixel", pixel)];
    let _scope = shader_gate::scope(&titles);
    let held = shader_gate::hold().expect("the title's own is at the driver");
    let (told, at_the_driver) = channel();
    std::thread::scope(|threads| {
        let goes = |stages: [Arc<Shader>; 2]| {
            let told = told.clone();
            threads.spawn(move || {
                let in_turn = lists::one_at_a_time(&stages, || shader_gate::hold().is_some());
                told.send(in_turn).expect("the test listens");
            });
        };
        goes(twin_with("another pixel"));
        assert_eq!(at_the_driver.recv_timeout(Duration::from_secs(60)), Ok(true), "it shares nothing");
        goes(twin_with("a pixel"));
        assert_eq!(at_the_driver.recv_timeout(Duration::from_millis(200)), Err(RecvTimeoutError::Timeout));
        drop(held);
        assert_eq!(at_the_driver.recv_timeout(Duration::from_secs(60)), Ok(true));
    });
}

#[test]
fn a_mesh_program_named_is_drawn_as_vertices_on_any_card() {
    for (value, said) in [
        ("", &[][..]),
        ("0", &[]),
        ("force", &[]),
        ("0123456789abcdef", &["0123456789abcdef"]),
        (" 0123456789ABCDEF , fedcba9876543210,123,0123456789abcdeg", &["0123456789abcdef", "fedcba9876543210"]),
    ] {
        assert_eq!(names(value), said, "{value:?}");
        assert_eq!([wanted(Some(value), false), wanted(Some(value), true)], [value == "force", value != "0"], "{value:?}");
    }
    let of = |stage, name: &str| shader(stage, name.to_owned(), samples::strip());
    let asked = names("0123456789abcdef");
    for (stage, name, taken) in [
        ("mesh", "0123456789abcdef", true),
        ("mesh", "0123456789abcdef.rows", true),
        ("mesh", "fedcba9876543210", false),
        ("pixel", "0123456789abcdef", false),
    ] {
        assert_eq!(among(&asked, &of(stage, name)), taken, "{stage} {name}");
        assert!(!among(&[], &of(stage, name)));
    }
}

#[test]
fn only_a_card_that_lacks_them_or_the_switch_asks_for_other_forms() {
    for (value, on_a_card_with, on_a_card_without) in [
        (None, false, true),
        (Some("auto"), false, true),
        (Some("1"), false, true),
        (Some("0"), false, false),
        (Some(" OFF "), false, false),
        (Some("Force"), true, true),
    ] {
        assert_eq!([wanted(value, false), wanted(value, true)], [on_a_card_with, on_a_card_without], "{value:?}");
    }
}

#[test]
fn a_program_says_its_form_by_its_name() {
    for (name, form) in [
        ("0123456789abcdef", None),
        ("0123456789abcdef.rows", None),
        ("0123456789abcdef.corner", Some(Form::Corner)),
        ("0123456789abcdef.weights", Some(Form::Weights)),
        ("0123456789abcdef.weights.fp16-01", Some(Form::Weights)),
        ("0123456789abcdef.prune01234567.corner", Some(Form::Corner)),
        ("corner", None),
    ] {
        assert_eq!(form_of(name), form, "{name}");
    }
}

#[test]
fn a_corner_writes_every_output_once_and_what_its_vertex_writes() {
    use coroq_shader::emit::emulated::probe;
    let few = Meshes { threads: 64, vertices: 24, primitives: 40, ..drawn::FULL };
    let shapes = [
        drawn::FULL,
        few,
        Meshes { counted: true, ..drawn::FULL },
        Meshes { counted: true, of_primitives: true, ..drawn::FULL },
        Meshes { clipped: true, of_primitives: true, ..few },
        Meshes { in_parts: true, ..few },
        Meshes { counted: true, in_parts: true, ..drawn::FULL },
    ];
    for shape in shapes {
        let same = probe::same_mesh_sample(shape, 24, 16).expect("the same outputs");
        assert!(same.corners > 60 && same.left_out > 60 && same.unfinished == 0, "{shape:?}: {same:?}");
    }
}

#[test]
fn the_fallback_computes_what_the_weights_give_and_a_fault_in_it_is_seen() {
    use coroq_shader::emit::emulated::probe;
    for pixel in [Pixels::Unread, Pixels::Thrown, Pixels::Sums, Pixels::Weights] {
        for of_primitives in [false, true] {
            let same = probe::same_sample(pixel, of_primitives, 64).expect("the same values");
            assert_eq!((same.pixels - same.thrown, same.unfinished, same.corners), (64, 0, pixel.wants_corners()), "{pixel:?}");
            let faults = probe::faults_seen_in_sample(pixel, of_primitives, 64).expect("programs with faults");
            assert!(faults.planted > 4 && faults.seen == faults.planted, "{pixel:?}: {faults:?}");
        }
    }
}
