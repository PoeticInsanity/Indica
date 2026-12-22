// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::HostShader;
use coroq_shader::emit::emulated::samples::{self, Meshes, Pixels};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::*;
use crate::device::object::{Object, This};
use crate::pipeline::make::Pending;
use crate::pipeline::{FUNCTIONS, Pipeline, Slot, Translated};

mod drawn;
mod title;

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

fn derived(s: &Arc<Shader>, make: impl FnOnce() -> HostShader) {
    let host = forms::with_forms(Form::Weights, make);
    assert!(forms::takes(&host.dxil, Form::Weights), "{s:?} has no form without weights");
    let made = shader("pixel", format!("{}.{}", s.hash, Form::Weights.name()), host);
    lock(&MADE).get_or_insert_with(HashMap::new).insert((s.hash.clone(), None), Some(made));
}

fn told(made: Created) -> HostPipeline {
    made.unwrap_or_else(|why| match why {
        Some(Refusal::Host { what, error, debug }) => panic!("{what}: {error}, {}", debug.unwrap_or_default()),
        Some(Refusal::Unsupported(why)) => panic!("{why}"),
        Some(Refusal::Translation { stage, hash, .. }) => panic!("{stage} {hash}: no translation"),
        _ => panic!("no pipeline"),
    })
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

pub(crate) struct Programs {
    pub(crate) asked: Asked,
    shaders: Vec<Arc<Shader>>,
}

impl Programs {
    pub(crate) fn of(asked: Asked) -> Self {
        let Asked { geometry, pixel } = asked;
        let (first, of_primitives) = match geometry {
            Geometry::Groups(mesh) => (shader("mesh", format!("{mesh:?}"), samples::mesh(mesh)), mesh.of_primitives),
            Geometry::Strip => (shader("vertex", "strip".to_owned(), samples::strip()), false),
        };
        let own = || samples::pixel(pixel, of_primitives);
        let ps = shader("pixel", format!("{pixel:?} {of_primitives}"), own());
        if pixel.weighed() {
            derived(&ps, own);
        }
        Programs { asked, shaders: vec![first, ps] }
    }

    pub(crate) fn native(&self) -> This {
        titles(told(HostPipeline::of_stages(&self.shaders, Some(&self.asked.state()), false)))
    }

    pub(crate) fn without_weights(&self) -> This {
        titles(told(self.fallback().expect("a form of its own")))
    }

    fn fallback(&self) -> Option<Created> {
        pipeline_without_weights(&self.shaders, &self.asked.state(), false)
    }

    pub(crate) fn chosen(&self) -> This {
        titles(told(HostPipeline::with_replacements(&self.shaders, Some(&self.asked.state()), false)))
    }
}

pub(crate) fn this_cards_lines() -> [String; 1] {
    let host = host().expect("a device");
    [said(&crate::host::adapter_name().expect("a card"), host.barycentrics(), lacks_weights(host))]
}

#[test]
fn the_journal_says_the_card_and_what_stands_in_for_what_it_lacks() {
    let [lacking, having, left] = [(false, true), (true, false), (false, false)].map(|(has, lacks)| said("Arc A750", has, lacks));
    assert!(lacking.starts_with("barycentric weights: card Arc A750, weights in pixel programs no, fallback yes ("), "{lacking}");
    assert!(having.contains("programs yes, fallback no") && !lacking.contains("NOTHING") && !having.contains("NOTHING"));
    assert!(left.ends_with("NOTHING DRAWS THEM ON THIS CARD"));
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
fn a_program_says_by_its_name_that_it_is_a_fallback() {
    for (name, fallback) in [
        ("0123456789abcdef", false),
        ("0123456789abcdef.rows", false),
        ("0123456789abcdef.weights", true),
        ("0123456789abcdef.weights.fp16-01", true),
        ("weights", false),
    ] {
        assert_eq!(is_a_fallback(name), fallback, "{name}");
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
