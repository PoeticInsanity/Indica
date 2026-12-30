// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use coroq_shader::emit::emulated::{self as forms, Form, Forms};
use coroq_shader::emit::was;
use windows::Win32::Graphics::Direct3D12::*;

use super::super::container_bytes::ContainerBytes;
use super::super::translator::{self, Translator};
use super::{GraphicsState, HostPipeline, Leases, Refusal, Shader, depth_bias, mesh_raster};
use crate::host::{Host, host};

pub(in crate::pipeline) mod lists;

const MESH_SWITCH: &str = "COROQ_MESH_EMULATION";
const WEIGHTS_SWITCH: &str = "COROQ_BARYCENTRICS_FALLBACK";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lacks {
    pub(super) meshes: bool,
    pub(super) weights: bool,
}

impl Lacks {
    fn any(self) -> bool {
        self.meshes || self.weights
    }
}

fn wanted(value: Option<&str>, lacks: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => false,
        Some("force") => true,
        _ => lacks,
    }
}

fn names(value: &str) -> Vec<String> {
    let names = value.split(',').map(|name| name.trim().to_ascii_lowercase());
    names.filter(|name| name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit())).collect()
}

fn named() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| names(&std::env::var(MESH_SWITCH).unwrap_or_default()))
}

fn among(names: &[String], s: &Shader) -> bool {
    s.stage == "mesh" && names.iter().any(|name| s.hash.split('.').next() == Some(name))
}

fn said(card: &str, [meshes, weights]: [bool; 2], lacks: Lacks, named: usize) -> [String; 2] {
    let yes = |on: bool| if on { "yes" } else { "no" };
    let dropped = |has: bool, made: bool| if has || made { "" } else { "; NOTHING DRAWS THEM ON THIS CARD" };
    let emulated = match named {
        1.. if !lacks.meshes => format!("of the {named} programs named"),
        _ => yes(lacks.meshes).to_owned(),
    };
    [
        format!(
            "mesh programs: card {card}, mesh shaders {}, emulation {emulated} ({MESH_SWITCH}: auto on cards without mesh \
             shaders, 0 off, force on any card, or the programs' names, on any card too){}",
            yes(meshes),
            dropped(meshes, lacks.meshes)
        ),
        format!(
            "barycentric weights: card {card}, weights in pixel programs {}, fallback {} ({WEIGHTS_SWITCH}: auto on cards \
             without them, 0 off, force on any card){}",
            yes(weights),
            yes(lacks.weights),
            dropped(weights, lacks.weights)
        ),
    ]
}

pub(crate) fn lacks(host: &Host) -> Lacks {
    static LACKS: OnceLock<Lacks> = OnceLock::new();
    *LACKS.get_or_init(|| {
        let asked = |switch: &str, has: bool| wanted(std::env::var(switch).ok().as_deref(), !has);
        let has = [host.mesh_shaders(), host.barycentrics()];
        let lacks = Lacks { meshes: asked(MESH_SWITCH, has[0]), weights: asked(WEIGHTS_SWITCH, has[1]) };
        let card = host.card_name().unwrap_or_else(|| "unknown".to_owned());
        for line in said(&card, has, lacks, named().len()) {
            tracing::info!("{line}");
        }
        lacks
    })
}

pub(in crate::pipeline) fn stands_in() -> bool {
    [MESH_SWITCH, WEIGHTS_SWITCH].iter().any(|name| std::env::var_os(name).is_some())
        || host().map(lacks).is_some_and(Lacks::any)
}

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    let Some(lacks) = host().map(lacks).filter(|lacks| lacks.any()) else { return };
    h.update(b"forms for cards without mesh shaders or barycentrics\0");
    h.update(&[u8::from(lacks.meshes), u8::from(lacks.weights)]);
    h.update(&was::digest(forms::sources()));
    h.update(&was::digest(&super::super::code_digest::EMULATED));
}

fn lock<T>(cell: &Mutex<T>) -> MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

fn stage(form: Form) -> &'static str {
    if form == Form::Weights { "pixel" } else { "vertex" }
}

const NAMED: [Form; 2] = [Form::Weights, Form::Corner];

fn form_of(hash: &str) -> Option<Form> {
    hash.split('.').skip(1).find_map(|part| NAMED.into_iter().find(|form| form.name() == part))
}

pub(in crate::pipeline) fn within<R>(s: &Shader, run: impl FnOnce() -> R) -> R {
    match form_of(&s.hash) {
        Some(form) => forms::with_forms(form, run),
        None => run(),
    }
}

static PROGRAMS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn count(took: bool) {
    let n = PROGRAMS[usize::from(!took)].fetch_add(1, Relaxed) + 1;
    if took && n.is_power_of_two() {
        tracing::info!(
            programs = n,
            refused = PROGRAMS[1].load(Relaxed),
            "programs made for a card without mesh shaders or barycentrics (said each time their number doubles)"
        );
    }
}

#[derive(Clone)]
struct Derived {
    shader: Arc<Shader>,
    corners: u32,
}

type Made = HashMap<(String, Option<u8>, Form), Option<Derived>>;

static MADE: Mutex<Option<Made>> = Mutex::new(None);

fn made_as(s: &Arc<Shader>, form: Form) -> Option<Derived> {
    let key = (s.hash.clone(), s.effects, form);
    if let Some(made) = lock(&MADE).as_ref().and_then(|made| made.get(&key)) {
        return made.clone();
    }
    let shader = Arc::new(Shader {
        stage: stage(form),
        hash: format!("{}.{}", s.hash, form.name()),
        container: ContainerBytes::of(s),
        prune: s.prune.clone(),
        fp16: s.fp16,
        fixed_rows: s.fixed_rows,
        effects: s.effects,
        carries: OnceLock::new(),
        translated: OnceLock::new(),
        original: OnceLock::new(),
        quad: OnceLock::new(),
        lean: Default::default(),
    });
    let code = forms::with_forms(form, || shader.code(false, false));
    let corners = match form {
        Form::Weights => Some(0),
        Form::Corner => forms::groups(&s.container).ok().map(|groups| 3 * groups.primitives),
    };
    let took = corners.filter(|_| code.is_some_and(|code| forms::takes(&code, form)));
    let mut made = lock(&MADE);
    let made = made.get_or_insert_with(HashMap::new).entry(key).or_insert_with(|| {
        count(took.is_some());
        if took.is_none() {
            tracing::warn!(
                stage = s.stage,
                hash = %s.hash,
                form = form.name(),
                "a program for a card without mesh shaders or barycentrics: refused, its pipelines' draws are dropped"
            );
        }
        took.map(|corners| Derived { shader, corners })
    });
    made.clone()
}

type Created = Result<HostPipeline, Option<Refusal>>;

pub(in crate::pipeline) fn pipeline(shaders: &[Arc<Shader>], g: Option<&GraphicsState>, quad: bool) -> Option<Created> {
    let g = g?;
    let mut lacks = lacks(host()?);
    lacks.meshes |= shaders.iter().any(|s| among(named(), s));
    if lacks.any() { pipeline_without(lacks, shaders, g, quad) } else { None }
}

fn code_of(s: &Shader, wanted: fn(&[u8]) -> bool) -> bool {
    s.code(false, false).is_some_and(|code| wanted(&code))
}

pub(super) fn pipeline_without(
    lacks: Lacks,
    shaders: &[Arc<Shader>],
    g: &GraphicsState,
    quad: bool,
) -> Option<Created> {
    let find = |stage| shaders.iter().find(|s| s.stage == stage);
    let mesh = find("mesh");
    let weighed = find("pixel").filter(|ps| lacks.weights && code_of(ps, forms::reads_barycentrics));
    if weighed.is_none() && !(lacks.meshes && mesh.is_some()) {
        return None;
    }
    let refuse = |why| {
        super::refuse(why, shaders);
        Some(Err(super::take_refusal()))
    };
    if translator::chosen() != Translator::Current {
        return refuse("the other translator makes no program for a card without mesh shaders or barycentrics");
    }
    let mut with = shaders.to_vec();
    let mut replace = |s: &Arc<Shader>, by: Arc<Shader>| with.iter_mut().filter(|x| Arc::ptr_eq(x, s)).for_each(|x| *x = by.clone());
    let mut corners = false;
    if let Some(ps) = weighed {
        let Some(made) = made_as(ps, Form::Weights) else {
            return refuse("its pixel program has no form without barycentric weights");
        };
        corners = code_of(&made.shader, forms::wants_corners);
        replace(ps, made.shader);
    }
    let mesh = mesh.filter(|_| lacks.meshes || corners);
    if corners && mesh.is_none() && g.topology != D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE {
        return refuse("its pixel program reads barycentric weights, which this card gives in no other way than triangles");
    }
    let mut of_a_group = None;
    if let Some(ms) = mesh {
        let Some(made) = made_as(ms, Form::Corner) else {
            return refuse("its mesh program does not run as a vertex program");
        };
        of_a_group = Some(made.corners);
        replace(ms, made.shader);
    }
    let asked = Forms { mesh: mesh.map(|_| Form::Corner), weights: weighed.is_some() };
    let made = |g| forms::with_forms(asked, || HostPipeline::of_stages(&with, Some(g), quad));
    if of_a_group.is_none() {
        return Some(made(g));
    }
    Some(made(&without_mesh(g)).map(|p| HostPipeline { mesh: true, emulated: of_a_group, other_form: None, ..p }))
}

fn without_mesh(g: &GraphicsState) -> GraphicsState {
    GraphicsState {
        blend: g.blend,
        sample_mask: g.sample_mask,
        rasterizer: mesh_raster::rasterizer(g.rasterizer, mesh_raster::conservative_kept()),
        title_bias: depth_bias::TitleBias::default(),
        depth: g.depth,
        depth_bounds: g.depth_bounds,
        inputs: Vec::new(),
        names: Vec::new(),
        strip_cut: D3D12_INDEX_BUFFER_STRIP_CUT_VALUE_DISABLED,
        topology: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        targets: g.targets,
        depth_format: g.depth_format,
        samples: g.samples,
    }
}

pub(super) fn corner_stage(codes: &Leases, stage: &mut Option<Vec<u8>>) {
    if !forms::asked().weights {
        return;
    }
    let (Some(first), Some(ps)) = (codes.get(0), codes.get(1).filter(|ps| forms::wants_corners(ps))) else { return };
    match forms::corners_gs(first, ps) {
        Ok(gs) => *stage = Some(gs),
        Err(e) => tracing::warn!(error = %e, "barycentric weights: no geometry stage gives them, the pipeline is refused"),
    }
}

#[cfg(test)]
pub(crate) mod tests;
