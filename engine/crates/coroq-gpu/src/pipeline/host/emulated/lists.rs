// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use coroq_shader::emit::emulated::shared::{Reads, translate_shared};
use coroq_shader::{Container, FourCC};

use super::super::super::translator::{self, Translator};
use super::super::super::{Translated, make, native_half, shader_cache, shader_gate};
use super::super::{GraphicsState, HostPipeline, Shader, take_refusal};
use super::{ContainerBytes, without_mesh};

fn translated(mesh: &Shader) -> Result<(Translated, Reads), String> {
    let container: &[u8] = &mesh.container;
    let plain = || translate_shared(container);
    let rows = || if mesh.fixed_rows { translator::chosen().with_fixed_rows(plain) } else { plain() };
    let afresh = || shader_cache::with_nothing_promoted(rows).map_err(|e| e.to_string());
    let (host, reads) = make::lists::kept::translated(container, mesh.fixed_rows, afresh)?;
    let c = Container::parse(container).map_err(|e| e.to_string())?;
    let code = c.part(FourCC::DXIL).ok_or("no program in it")?.data;
    let programs = coroq_shader::native_programs(code).map_err(|e| e.to_string())?;
    Ok((native_half(host, programs).sealed(), reads))
}

fn vertex(mesh: &Arc<Shader>, translated: Translated) -> Arc<Shader> {
    let none = || OnceLock::from(None);
    Arc::new(Shader {
        stage: "vertex",
        hash: format!("{}.lists", mesh.hash),
        container: ContainerBytes::of(mesh),
        prune: None,
        fp16: 0,
        fixed_rows: mesh.fixed_rows,
        effects: mesh.effects,
        carries: OnceLock::new(),
        translated: OnceLock::from(Some(translated)),
        original: OnceLock::new(),
        quad: none(),
        lean: [none(), none()],
    })
}

pub(super) fn one_at_a_time<T>(stages: &[Arc<Shader>], make: impl FnOnce() -> T) -> T {
    let _scope = shader_gate::scope(stages);
    make()
}

pub(in crate::pipeline) fn twin(
    shaders: &[Arc<Shader>],
    g: &GraphicsState,
    to_the_driver: impl FnOnce(),
) -> Result<(HostPipeline, Reads), String> {
    let [mesh, pixel] = shaders else { return Err("it has no pixel program".into()) };
    if mesh.stage != "mesh" || pixel.stage != "pixel" {
        return Err("it is of another kind".into());
    }
    if translator::chosen() != Translator::Current || mesh.prune.is_some() || mesh.fp16 != 0 {
        return Err("its mesh program is translated otherwise".into());
    }
    let run = || translated(mesh);
    let (translated, reads) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| Err("its translation panicked".into()))?;
    let stages = [vertex(mesh, translated), pixel.clone()];
    to_the_driver();
    let made = one_at_a_time(&stages, || HostPipeline::of_stages(&stages, Some(&without_mesh(g)), false));
    let made = made.map_err(|refusal| {
        let _ = take_refusal();
        refusal.map_or_else(|| "the card refused it".to_owned(), |_| "the card's driver refused it".to_owned())
    })?;
    if made.mesh || made.compute || made.rects || made.slots != 0 || made.stages.len() != 2 {
        return Err("made of vertices, it is of another kind".into());
    }
    Ok((made, reads))
}
