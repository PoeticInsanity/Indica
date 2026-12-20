// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use coroq_shader::emit::{RrRtBlend, RrStrip};

use super::translator::{self, Translator};
use super::{Shader, Translated};

pub(crate) fn blend() -> RrRtBlend {
    static BLEND: OnceLock<RrRtBlend> = OnceLock::new();
    *BLEND.get_or_init(|| {
        let blend = coroq_shader::emit::rr_rt_blend();
        match blend {
            RrRtBlend::Off => tracing::info!(
                "DLSS Ray Reconstruction: the title's reflection denoisers stay as they are while it denoises \
                 (COROQ_RR_RT_BLEND: off when not set; strip; raw; a cap)"
            ),
            RrRtBlend::Strip(cap) => tracing::info!(
                cap,
                "DLSS Ray Reconstruction: while it denoises, the reflection resolve's history weight is capped and the \
                 reflection spatial filters are left out at full-resolution reflections (COROQ_RR_RT_BLEND: strip \
                 or a cap; off when not set; raw)"
            ),
            RrRtBlend::Raw => tracing::info!(
                "DLSS Ray Reconstruction: while it denoises, the reflection resolve keeps no history and the reflection \
                 spatial filters are left out (COROQ_RR_RT_BLEND=raw)"
            ),
        }
        blend
    })
}

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    match blend() {
        RrRtBlend::Off => {}
        RrRtBlend::Strip(cap) => {
            h.update(b"stripped reflection denoisers, history weight capped at ");
            h.update(&cap.to_bits().to_le_bytes());
        }
        RrRtBlend::Raw => {
            h.update(b"stripped reflection denoisers, raw");
        }
    }
}

pub(crate) fn strip_of(shader: &Shader) -> Option<RrStrip> {
    let hash = u64::from_str_radix(&shader.hash, 16).ok()?;
    let strip = coroq_shader::emit::rr_strip(hash, blend())?;
    if translator::chosen() != Translator::Current {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                "DLSS Ray Reconstruction: the rewritten translator makes no stripped reflection denoisers, the title's \
                 stay bound (COROQ_TRANSLATOR=next; said once)"
            );
        }
        return None;
    }
    Some(strip)
}

type Made = HashMap<(String, bool), Option<Arc<Translated>>>;

static MADE: Mutex<Option<Made>> = Mutex::new(None);

impl Shader {
    pub(crate) fn rr_strip_translated(&self, lean: bool) -> Option<Arc<Translated>> {
        if self.container.is_empty() || self.prune.is_some() || self.fp16 != 0 || self.fixed_rows || self.edited_copy().is_some() {
            tracing::info!(
                hash = %self.hash,
                "stripped reflection denoiser: the program translates in another form, its own stays bound"
            );
            return None;
        }
        let key = (self.hash.clone(), lean);
        if let Some(made) = MADE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key)) {
            return made.clone();
        }
        let zone = coroq_telemetry::zone!("shader translation (stripped reflection denoiser)", "{}", self.hash);
        let done = if lean {
            super::shader_cache::with_nothing_promoted(|| translate(&self.container, blend()))
        } else {
            translate(&self.container, blend())
        };
        drop(zone);
        let made = match done {
            Ok(t) => Some(Arc::new(t)),
            Err(e) => {
                tracing::warn!(
                    hash = %self.hash,
                    error = %e,
                    "stripped reflection denoiser: does not translate, the program's own stays bound"
                );
                None
            }
        };
        MADE.lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .entry(key)
            .or_insert(made)
            .clone()
    }
}

fn translate(container: &[u8], blend: RrRtBlend) -> Result<Translated, String> {
    use coroq_shader::{Container, FourCC};
    crate::submission::descriptor::host::probe_view_limit();
    let c = Container::parse(container).map_err(|e| e.to_string())?;
    let programs = match c.part(FourCC::DXIL) {
        Some(part) => coroq_shader::native_programs(part.data).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let host =
        super::content_cache::retained::lookup(|| super::shader_cache::host_shader_rr_stripped(container, blend))?;
    Ok(super::native_half(host, programs))
}
