// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use super::Shader;

const SUN_TILE_LISTS: [&str; 2] = ["2f03a2df10503cef", "9991e29feaa26e3e"];

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_DIRECT_GUARDS").map_or(true, |v| v.trim() != "0"))
}

pub(in crate::pipeline) fn kept_on_lists(shaders: &[Arc<Shader>]) -> Option<Vec<Arc<Shader>>> {
    if !on() || !coroq_shader::emit::direct_bindings() {
        return None;
    }
    let stages: Vec<(&str, &str, bool)> = shaders.iter().map(|s| (s.stage, s.hash.as_str(), s.fixed_rows)).collect();
    if !keeps_lists(&stages) {
        return None;
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::info!(
            ?shaders,
            "host pipeline: the sun's shadow tile programs read their tables' constants through the lists \
             (COROQ_DIRECT_GUARDS)"
        );
    });
    Some(shaders.iter().map(super::host::zero_word::variant).collect())
}

pub(in crate::pipeline) fn lean_guard(shaders: &[Arc<Shader>]) -> bool {
    if !on() {
        return false;
    }
    let stages: Vec<(&str, &str, bool)> = shaders.iter().map(|s| (s.stage, s.hash.as_str(), s.fixed_rows)).collect();
    if !keeps_lists(&stages) {
        return false;
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::info!(
            ?shaders,
            "host pipeline: the sun's shadow tile programs run their translation with nothing promoted \
             (COROQ_DIRECT_GUARDS)"
        );
    });
    true
}

fn keeps_lists(stages: &[(&str, &str, bool)]) -> bool {
    matches!(stages, [(stage, hash, fixed)] if *stage == "compute" && !*fixed && SUN_TILE_LISTS.contains(hash))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_tile_programs_keep_their_lists() {
        for hash in SUN_TILE_LISTS {
            assert!(keeps_lists(&[("compute", hash, false)]));
            assert!(!keeps_lists(&[("compute", hash, true)]));
        }
    }

    #[test]
    fn other_pipelines_keep_direct_bindings() {
        assert!(!keeps_lists(&[]));
        assert!(!keeps_lists(&[("compute", SUN_TILE_LISTS[0], false), ("compute", SUN_TILE_LISTS[1], false)]));
        assert!(!keeps_lists(&[("compute", "2f03a2df10503cee", false)]));
        for stage in ["vertex", "pixel", "mesh"] {
            for hash in SUN_TILE_LISTS {
                assert!(!keeps_lists(&[(stage, hash, false)]));
            }
        }
    }
}
