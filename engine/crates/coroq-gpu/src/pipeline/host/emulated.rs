// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use coroq_shader::emit::emulated::{self as forms, Form};
use windows::Win32::Graphics::Direct3D12::D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;

use super::super::container_bytes::ContainerBytes;
use super::super::translator::{self, Translator};
use super::{GraphicsState, HostPipeline, Leases, Refusal, Shader};
use crate::host::{Host, host};

const WEIGHTS_SWITCH: &str = "COROQ_BARYCENTRICS_FALLBACK";

fn wanted(value: Option<&str>, lacks: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off") => false,
        Some("force") => true,
        _ => lacks,
    }
}

fn said(card: &str, has: bool, lacks: bool) -> String {
    let yes = |on: bool| if on { "yes" } else { "no" };
    let dropped = if has || lacks { "" } else { "; NOTHING DRAWS THEM ON THIS CARD" };
    format!(
        "barycentric weights: card {card}, weights in pixel programs {}, fallback {} ({WEIGHTS_SWITCH}: auto on cards without \
         them, 0 off, force on any card){dropped}",
        yes(has),
        yes(lacks)
    )
}

pub(crate) fn lacks_weights(host: &Host) -> bool {
    static LACKS: OnceLock<bool> = OnceLock::new();
    *LACKS.get_or_init(|| {
        let has = host.barycentrics();
        let lacks = wanted(std::env::var(WEIGHTS_SWITCH).ok().as_deref(), !has);
        let card = host.card_name().unwrap_or_else(|| "unknown".to_owned());
        tracing::info!("{}", said(&card, has, lacks));
        lacks
    })
}

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    if host().is_some_and(lacks_weights) {
        h.update(b"forms for cards without barycentric weights\0");
        h.update(forms::sources());
        h.update(&super::super::code_digest::EMULATED);
    }
}

fn lock<T>(cell: &Mutex<T>) -> MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

fn is_a_fallback(hash: &str) -> bool {
    hash.split('.').skip(1).any(|part| part == Form::Weights.name())
}

pub(in crate::pipeline) fn within<R>(s: &Shader, run: impl FnOnce() -> R) -> R {
    if is_a_fallback(&s.hash) { forms::with_forms(Form::Weights, run) } else { run() }
}

static PROGRAMS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn count(took: bool) {
    let n = PROGRAMS[usize::from(!took)].fetch_add(1, Relaxed) + 1;
    if took && n.is_power_of_two() {
        tracing::info!(
            programs = n,
            refused = PROGRAMS[1].load(Relaxed),
            "pixel programs made for a card without barycentric weights (said each time their number doubles)"
        );
    }
}

type Made = HashMap<(String, Option<u8>), Option<Arc<Shader>>>;

static MADE: Mutex<Option<Made>> = Mutex::new(None);

fn without_weights(s: &Arc<Shader>) -> Option<Arc<Shader>> {
    let key = (s.hash.clone(), s.effects);
    if let Some(made) = lock(&MADE).as_ref().and_then(|made| made.get(&key)) {
        return made.clone();
    }
    let shader = Arc::new(Shader {
        stage: s.stage,
        hash: format!("{}.{}", s.hash, Form::Weights.name()),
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
    let took = code_of(&shader, |code| forms::takes(code, Form::Weights));
    let mut made = lock(&MADE);
    let made = made.get_or_insert_with(HashMap::new).entry(key).or_insert_with(|| {
        count(took);
        if !took {
            tracing::warn!(
                hash = %s.hash,
                "a pixel program for a card without barycentric weights: refused, its pipelines' draws are dropped"
            );
        }
        took.then_some(shader)
    });
    made.clone()
}

fn code_of(s: &Shader, wanted: impl Fn(&[u8]) -> bool) -> bool {
    s.code(false, false).is_some_and(|code| wanted(&code))
}

type Created = Result<HostPipeline, Option<Refusal>>;

pub(in crate::pipeline) fn pipeline(shaders: &[Arc<Shader>], g: Option<&GraphicsState>, quad: bool) -> Option<Created> {
    let g = g?;
    if lacks_weights(host()?) { pipeline_without_weights(shaders, g, quad) } else { None }
}

pub(super) fn pipeline_without_weights(shaders: &[Arc<Shader>], g: &GraphicsState, quad: bool) -> Option<Created> {
    let find = |stage| shaders.iter().find(|s| s.stage == stage);
    let ps = find("pixel").filter(|ps| code_of(ps, forms::reads_barycentrics))?;
    let refuse = |why| {
        super::refuse(why, shaders);
        Some(Err(super::take_refusal()))
    };
    if translator::chosen() != Translator::Current {
        return refuse("the other translator makes no program for a card without barycentric weights");
    }
    let Some(made) = without_weights(ps) else {
        return refuse("its pixel program has no form without barycentric weights");
    };
    if code_of(&made, forms::wants_corners) {
        if find("mesh").is_some() {
            return refuse("its mesh program does not give the barycentric weights this card lacks");
        }
        if g.topology != D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE {
            return refuse("its pixel program reads barycentric weights, which this card gives in no other way than triangles");
        }
    }
    let with: Vec<_> = shaders.iter().map(|s| if Arc::ptr_eq(s, ps) { made.clone() } else { s.clone() }).collect();
    Some(forms::with_forms(Form::Weights, || HostPipeline::of_stages(&with, Some(g), quad)))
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
