// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use coroq_shader::emit::{mesh_fold, was};

use super::super::Shader;
use super::HostPipeline;

#[cfg(test)]
mod tests;

pub(in crate::pipeline) const CODE: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/mesh_fold_host.rs"));

static UNFOLDED: AtomicU64 = AtomicU64::new(0);

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    if mesh_fold::active() {
        h.update(b"mesh groups in one wave");
        h.update(&was::digest(mesh_fold::sources()));
        h.update(&was::digest(&CODE));
        for switch in mesh_fold::extras() {
            h.update(switch.as_bytes());
            h.update(&[0]);
        }
    }
}

fn mesh(shaders: &[Arc<Shader>]) -> Option<&Arc<Shader>> {
    shaders.iter().find(|s| s.stage == "mesh")
}

pub(super) fn unfolds(shaders: &[Arc<Shader>], first: &windows::core::Error) -> bool {
    let folded = !super::super::guard::stopped()
        && mesh(shaders).is_some_and(|ms| {
            mesh_fold::folds(&ms.container) && ms.translated().is_some_and(|translated| !translated.replaced)
        });
    if folded {
        let count = UNFOLDED.fetch_add(1, Relaxed) + 1;
        tracing::warn!(
            ?shaders,
            %first,
            count,
            "host mesh pipeline: refused with each group in one wave of 32 lanes, made again in waves as before \
             (COROQ_MESH_FOLD=0 keeps every group as before)"
        );
    }
    folded
}

pub(super) fn unfolded(
    shaders: &[Arc<Shader>],
    build: impl FnOnce(&[Arc<Shader>]) -> Option<HostPipeline>,
) -> Option<HostPipeline> {
    let plain: Vec<_> = shaders.iter().map(|s| if s.stage == "mesh" { again(s, format!("{}.unfolded", s.hash)) } else { s.clone() }).collect();
    mesh_fold::without(|| build(&plain))
}

pub(super) fn again(s: &Shader, hash: String) -> Arc<Shader> {
    Arc::new(Shader {
        stage: s.stage,
        hash,
        container: s.container.clone(),
        prune: s.prune.clone(),
        fp16: s.fp16,
        fixed_rows: s.fixed_rows,
        effects: s.effects,
        carries: OnceLock::new(),
        translated: OnceLock::new(),
        original: OnceLock::new(),
        quad: OnceLock::new(),
        lean: Default::default(),
    })
}
