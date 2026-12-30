// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port adding the COROQ_SMOOTH_LAMPS denoiser form
// (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use super::{File, ShaderKind, checked};
use crate::pipeline::translator::shadow_tiles;
use std::path::Path;
use std::sync::OnceLock;

#[cfg(test)]
mod on_warp;

const FULL: &str = "07c93bfb77fecebb";
const FULLRES: &str = "4e816e1ef600ddcf";

const FENCED: [&str; 2] = ["96ccb14ef981fd85", "0e64f14fae060d04"];
pub(super) const FENCES_SWITCH: &str = "COROQ_LDS_FENCES";

const DENOISERS: [&str; 2] = ["b1eb5db361c10621", "c07823591d4c66c0"];
pub(super) const MEAN_SWITCH: &str = "COROQ_SHADOW_NINE_MEAN";

fn kernels(linear: bool) -> [(&'static str, &'static [u8]); 2] {
    [
        (
            FULL,
            if linear {
                include_bytes!(concat!(env!("OUT_DIR"), "/full.dxil")).as_slice()
            } else {
                include_bytes!(concat!(env!("OUT_DIR"), "/full_legacy.dxil")).as_slice()
            },
        ),
        (
            FULLRES,
            include_bytes!(concat!(env!("OUT_DIR"), "/fullres.dxil")),
        ),
    ]
}

fn kernel_on(hash: &str) -> bool {
    match hash {
        FULLRES => shadow_tiles::fullres_kernel(),
        FULL => shadow_tiles::all_kernels(),
        _ => false,
    }
}

fn fenced_forms() -> [(&'static str, &'static [u8]); 2] {
    [
        (FENCED[0], include_bytes!(concat!(env!("OUT_DIR"), "/96ccb14ef981fd85_fenced.dxil")).as_slice()),
        (FENCED[1], include_bytes!(concat!(env!("OUT_DIR"), "/0e64f14fae060d04_fenced.dxil")).as_slice()),
    ]
}

fn smooth_lamps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_off(std::env::var("COROQ_SMOOTH_LAMPS").ok().as_deref());
        tracing::info!(on, "ray-traced lamp shadows: plane-aware 5x5 filter (COROQ_SMOOTH_LAMPS=0 for Poisson)");
        on
    })
}

fn denoiser_forms(smooth: bool) -> [(&'static str, &'static [u8]); 2] {
    [
        (DENOISERS[0], if smooth {
            include_bytes!(concat!(env!("OUT_DIR"), "/b1eb5db361c10621_smooth.dxil")).as_slice()
        } else {
            include_bytes!(concat!(env!("OUT_DIR"), "/b1eb5db361c10621_mean.dxil")).as_slice()
        }),
        (DENOISERS[1], include_bytes!(concat!(env!("OUT_DIR"), "/c07823591d4c66c0_mean.dxil")).as_slice()),
    ]
}

fn on_unless_off(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn fences() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = on_unless_off(std::env::var(FENCES_SWITCH).ok().as_deref());
        let atlas = coroq_shader::shadow_atlas::enabled();
        let on = asked && atlas;
        tracing::info!(
            on,
            "ray-traced local shadows: the Eighth and Quarter traces' four-word reductions meet at group barriers on \
             32-lane hosts ({FENCES_SWITCH}=0: the installed files{})",
            if asked && !atlas { "; left out: the atlas order is off" } else { "" }
        );
        on
    })
}

fn nine_mean() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = on_unless_off(std::env::var(MEAN_SWITCH).ok().as_deref());
        let atlas = coroq_shader::shadow_atlas::enabled();
        let on = asked && atlas;
        tracing::info!(
            on,
            "ray-traced local shadows: the two Poisson-disc denoisers store the mean of nine values where the \
             installed files store their sum ({MEAN_SWITCH}=0: the installed files{})",
            if asked && !atlas { "; left out: the atlas order is off" } else { "" }
        );
        on
    })
}

fn alternate(hash: &str, bytes: &[u8], installed: Option<&File>) -> Result<File, String> {
    let name = format!("embedded/{hash}.compute.dxil");
    let mut file = checked(
        Path::new(&name),
        bytes.to_vec(),
        "compute",
        ShaderKind::Compute,
    )?;
    let base = installed.ok_or("missing ray pass")?;
    let needs_interface = hash == FULL || FENCED.contains(&hash);
    let needs_views = !DENOISERS.contains(&hash);
    if (needs_views && base.views.is_empty()) || (needs_interface && (!base.heap || base.interface.is_none())) {
        return Err("missing structure declarations".to_owned());
    }
    file.views.clone_from(&base.views);
    file.heap = base.heap;
    file.interface.clone_from(&base.interface);
    Ok(file)
}

fn embedded(
    cells: &'static [OnceLock<Option<File>>; 2],
    forms: [(&'static str, &'static [u8]); 2],
    hash: &str,
    installed: Option<&File>,
    what: &'static str,
) -> Option<&'static File> {
    let index = forms.iter().position(|&(h, _)| h == hash)?;
    if forms[index].1.is_empty() {
        return None;
    }
    cells[index]
        .get_or_init(|| {
            alternate(hash, forms[index].1, installed)
                .map_err(|why| {
                    tracing::warn!(hash, %why, "{what} unavailable: the installed file runs");
                })
                .ok()
        })
        .as_ref()
}

pub(super) fn select(hash: &str, stage: &str, installed: Option<&File>) -> Option<&'static File> {
    if stage != "compute" {
        return None;
    }
    if FENCED.contains(&hash) {
        static FILES: [OnceLock<Option<File>>; 2] = [const { OnceLock::new() }; 2];
        if !fences() {
            return None;
        }
        return embedded(&FILES, fenced_forms(), hash, installed, "local shadow trace with group barriers");
    }
    if DENOISERS.contains(&hash) {
        static FILES: [OnceLock<Option<File>>; 2] = [const { OnceLock::new() }; 2];
        if !nine_mean() {
            return None;
        }
        if hash == DENOISERS[0] && smooth_lamps() {
            static SMOOTH: OnceLock<Option<File>> = OnceLock::new();
            let lamp = SMOOTH.get_or_init(|| {
                alternate(hash, denoiser_forms(true)[0].1, installed)
                    .map_err(|why| tracing::warn!(hash, %why, "lamp filter unavailable, trying the mean of nine"))
                    .ok()
            });
            if lamp.is_some() {
                return lamp.as_ref();
            }
        }
        return embedded(&FILES, denoiser_forms(false), hash, installed, "local shadow denoiser");
    }
    if !kernel_on(hash) {
        return None;
    }
    static FILES: [OnceLock<Option<File>>; 2] = [const { OnceLock::new() }; 2];
    let forms = kernels(coroq_shader::shadow_atlas::enabled());
    let index = forms.iter().position(|&(h, _)| h == hash)?;
    FILES[index]
        .get_or_init(|| {
            alternate(hash, forms[index].1, installed)
                .map_err(|why| {
                    tracing::warn!(hash, %why, "whole-tile kernel unavailable");
                })
                .ok()
        })
        .as_ref()
}

fn feed(h: &mut blake3::Hasher, label: &[u8], forms: impl IntoIterator<Item = (&'static str, &'static [u8])>) {
    h.update(label);
    for (hash, bytes) in forms {
        if !bytes.is_empty() {
            h.update(hash.as_bytes());
            h.update(&coroq_shader::emit::was::digest(blake3::hash(bytes).as_bytes()));
        }
    }
}

pub(in crate::pipeline) fn feed_build(h: &mut blake3::Hasher) {
    feed(h, b"whole-tile kernels, linear shadow atlas ", kernels(true));
    feed(h, b"whole-tile kernels ", kernels(false));
    feed(h, b"local shadow denoisers, the mean of nine ", denoiser_forms(false));
    feed(h, b"local shadow denoisers, plane-aware ", denoiser_forms(true));
    feed(h, b"local shadow traces with group barriers ", fenced_forms());
}

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    for (hash, bytes) in kernels(coroq_shader::shadow_atlas::enabled()) {
        if kernel_on(hash) && !bytes.is_empty() {
            h.update(hash.as_bytes());
            h.update(&coroq_shader::emit::was::digest(blake3::hash(bytes).as_bytes()));
        }
    }
    if nine_mean() {
        feed(h, b"local shadow denoisers ", denoiser_forms(smooth_lamps()));
    }
    if fences() {
        feed(h, b"local shadow traces with group barriers ", fenced_forms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fences_and_the_mean_are_on_unless_turned_off() {
        assert!(on_unless_off(None));
        assert!(on_unless_off(Some("1")));
        assert!(on_unless_off(Some(" on ")));
        assert!(!on_unless_off(Some("0")));
        assert!(!on_unless_off(Some(" OFF")));
        assert_ne!(MEAN_SWITCH, FENCES_SWITCH);
    }

    #[test]
    fn each_embedded_form_was_compiled() {
        for (hash, bytes) in fenced_forms().into_iter().chain(denoiser_forms(false)).chain(denoiser_forms(true)) {
            assert!(!DENOISERS.contains(&hash) || !FENCED.contains(&hash));
            assert!(hash != FULL && hash != FULLRES);
            if bytes.is_empty() {
                continue;
            }
            assert_eq!(&bytes[..4], b"DXBC", "{hash}");
        }
        let [(_, a), (_, b)] = denoiser_forms(false);
        let [(_, smooth), (_, half)] = denoiser_forms(true);
        assert_ne!(a, smooth);
        assert_eq!(b, half);
        if !a.is_empty() && !b.is_empty() {
            assert_ne!(a, b);
        }
    }

    #[test]
    fn each_kernel_has_its_own_gate() {
        assert!(!kernel_on("96ccb14ef981fd85"));
        assert!(!kernel_on("b1eb5db361c10621"));
    }
}
