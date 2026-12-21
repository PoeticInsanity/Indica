use std::sync::OnceLock;

pub(crate) fn program_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let at = container.windows(END.len()).position(|w| w == END)?;
    let start = container[..at]
        .iter()
        .rposition(|&b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b':'))
        .map_or(0, |i| i + 1);
    (at - start >= 4).then(|| std::str::from_utf8(&container[start..at]).ok()).flatten()
}

fn bare(name: &str) -> &str {
    let name = name.rsplit(':').next().unwrap_or(name);
    match name.rsplit_once('_') {
        Some((head, tail)) if tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_hexdigit()) => head,
        _ => name,
    }
}

pub(crate) fn in_chain(name: &str) -> bool {
    let n = bare(name);
    let has = |s: &str| n.contains(s);
    has("DepthPyramid")
        || has("DownsampleMinDepth")
        || has("HiZ")
        || has("Hiz")
        || has("BatchCull")
        || has("CullMeshlets")
        || has("CulledMeshlet")
        || has("BatchCSCull")
        || has("BatchNoCull")
        || has("CullMaskPass")
        || n == "CS_Visibility"
        || (n == "CS_DistanceWindowEmissivesCulling" && window_emissives())
}

pub(crate) fn of_container(stage: &str, container: &[u8]) -> bool {
    matches!(stage, "compute" | "pixel") && program_name(container).is_some_and(in_chain)
}

const SHADOW_CASTERS: [&str; 6] =
    ["CascadeShadows", "CachedShadow", "LocalShadow", "TiledShadow", "ShadowRender", "CableShadow"];

pub(crate) fn shadow_caster(container: &[u8]) -> bool {
    let Some(name) = program_name(container) else {
        return false;
    };
    let name = bare(name);
    matches!(name.get(..3), Some("MS_" | "VS_" | "PS_" | "CS_")) && SHADOW_CASTERS.iter().any(|f| name.contains(f))
}

pub(crate) fn shadow_first() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHADOW_FIRST").map_or(true, |v| !matches!(v.trim(), "0" | "off"));
        tracing::info!(
            on,
            "shadows: the base pipelines of the title's shadow casters (cascades, cached, local, tiled, cables) are \
             waited for at their first draw however long, so a shadow map kept across frames never stays without \
             its caster (COROQ_SHADOW_FIRST)"
        );
        on
    })
}

const WINDOW_DRAWS: [&str; 5] =
    ["81749e9de9a48b7b", "5661fc67ffeefd94", "2deec721a63fe8a5", "7bdefdfde461f6e3", "ee41ebc3eb3fbbdc"];

pub(crate) fn window_draw(hash: &str) -> bool {
    WINDOW_DRAWS.contains(&hash) && window_emissives()
}

pub(crate) fn window_emissives() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = window_order_requested(std::env::var("COROQ_WINDOW_EMISSIVE_BARRIER").ok().as_deref());
        tracing::info!(
            on,
            "distant window cull: ordered after the work before it and before the work after it, its program in \
             the culling chain, the five window programs waited for at their first draw \
             (COROQ_WINDOW_EMISSIVE_BARRIER)"
        );
        on
    })
}

fn window_order_requested(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off"))
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_CULL_FIRST").map_or(true, |v| !matches!(v.trim(), "0" | "off"));
        tracing::info!(on, "culling: the title's culling chain waits for its pipelines however long (COROQ_CULL_FIRST)");
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_from_the_container() {
        assert_eq!(
            program_name(b"\0\x01billboard_nobump:CS_RaytracingResolve_a56bfb9c_Wrapped\0"),
            Some("billboard_nobump:CS_RaytracingResolve_a56bfb9c")
        );
        assert_eq!(program_name(b"nothing here"), None);
    }

    #[test]
    fn the_chain_is_known_by_name() {
        for n in [
            "g:CS_InitDepthPyramid3x3_0123abcd",
            "CS_DepthPyramid4",
            "PS_DownsampleMinDepth",
            "CS_InitBatchCullDispatchArgs",
            "CS_BatchCullInitArgs",
            "CS_InitTotalCulledMeshlets",
            "CS_ClearCulledMeshletOffsets",
            "CS_AllocBatchCSCullOutput",
            "x:CS_BatchCullMeshlets_Prev_deadbeef",
            "CS_Tree_BatchCull",
            "CS_Visibility",
            "CS_CullMaskPass",
        ] {
            assert!(in_chain(n), "{n}");
        }
        for n in ["CS_LodBlend", "CS_RaytracingResolve", "PS_Visibility2", "CS_Tonemap_0123abcd"] {
            assert!(!in_chain(n), "{n}");
        }
        assert!(of_container("compute", b"a:CS_Tree_BatchCull_0123abcd_Wrapped"));
        assert!(!of_container("vertex", b"a:CS_Tree_BatchCull_0123abcd_Wrapped"));
    }

    #[test]
    fn shadow_casters_are_known_by_family() {
        for name in [
            "MS_VS_CascadeShadows_draw",
            "VS_ShadowRender",
            "PS_CascadeShadows_texture_alpha",
            "CS_ShadowRenderTiledCascades",
            "PS_LocalShadow",
            "VS_CachedShadow",
            "PS_CableShadow",
        ] {
            assert!(shadow_caster(format!("group:{name}_deadbeef_Wrapped").as_bytes()), "{name}");
        }
        assert!(!shadow_caster(b"ui:PS_FSColorInnerShadow_deadbeef_Wrapped"));
        assert!(!shadow_caster(b"world:VS_CascadeShadows_draw"));
        assert!(!shadow_caster(b"world:MS_WorldMesh_deadbeef_Wrapped"));
    }

    #[test]
    fn the_window_cull_and_its_draws_are_known() {
        assert!(of_container("compute", b"CS_DistanceWindowEmissivesCulling_8ff56a6e_Wrapped"));
        assert!(in_chain("group:CS_DistanceWindowEmissivesCulling_8ff56a6e"));
        assert!(!in_chain("PS_DistantWindowEmissives"));
        assert!(!of_container("pixel", b"PS_DeferredTextured_4dbafe93_Wrapped"));
        for hash in WINDOW_DRAWS {
            assert!(window_draw(hash), "{hash}");
        }
        assert!(!window_draw("7bdefdfde461f6e4"));
        assert!(window_order_requested(None));
        assert!(window_order_requested(Some("1")));
        assert!(!window_order_requested(Some(" OFF ")));
    }
}
