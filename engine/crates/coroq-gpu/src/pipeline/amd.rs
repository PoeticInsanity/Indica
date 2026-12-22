// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::translator::Translator;
use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::AmdProfile;
use std::sync::OnceLock;

#[cfg(test)]
mod masked_drops;
#[cfg(test)]
pub(super) mod pictures;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Options {
    roots: bool,
    guard: bool,
    skip_walk: bool,
}

static OPTIONS: OnceLock<Options> = OnceLock::new();

static WAVE_LANES: OnceLock<(u32, u32)> = OnceLock::new();

pub(crate) fn set_wave_lanes(min: u32, max: u32) {
    let _ = WAVE_LANES.set((min, max));
}

fn rdna(vendor: u32, lanes: Option<(u32, u32)>) -> bool {
    vendor == vendor_profile::AMD && lanes == Some((32, 64))
}

pub(crate) fn configure(vendor: u32, device: u32) {
    let (profile, options) = select(vendor, device, |name| std::env::var(name).ok());
    let rdna = rdna(vendor, WAVE_LANES.get().copied());
    let profile = profile.with_rdna(rdna);
    if vendor == vendor_profile::AMD {
        tracing::info!(
            target: "coroq_gpu::host",
            rdna,
            forms = std::env::var("COROQ_RDNA_FLOAT").ok().as_deref().unwrap_or("all"),
            "AMD RDNA float forms: max, min, legacy products, medians and fractions as the card's own \
             instructions on waves of 32 and 64 (COROQ_RDNA_FLOAT: unset all, 0 none, else a set of 1 max/min, \
             2 legacy products, 4 medians, 8 fractions)"
        );
    }
    coroq_shader::emit::set_amd_profile(profile);
    let _ = OPTIONS.set(options);
}

fn select(
    vendor: u32,
    device: u32,
    value: impl Fn(&str) -> Option<String>,
) -> (AmdProfile, Options) {
    let enabled = |lever: Lever| {
        vendor_profile::state(lever, value(lever.switch()).as_deref(), vendor) == Some(true)
    };
    let fades =
        vendor_profile::state_on(Lever::AmdFadeMask, value(Lever::AmdFadeMask.switch()).as_deref(), (vendor, device));
    let profile = AmdProfile::select(
        vendor,
        device,
        enabled(Lever::AmdHeapFirst),
        enabled(Lever::AmdKillExit) && super::amd_arch(device) == super::AmdArch::Rdna2,
        enabled(Lever::AmdUavCoherence),
    )
    .with_fades(fades == Some(true));
    let affected = AmdProfile::select(vendor, device, true, true, true).key() != 0;
    let options = Options {
        roots: affected && enabled(Lever::AmdRoots),
        guard: affected && enabled(Lever::AmdCompilerGuard),
        skip_walk: affected && enabled(Lever::AmdSkipUnbuilt),
    };
    (profile, options)
}

const GLASS_PREPASS: &str = "cad3ecfdcdcf2a7d";

pub(super) fn glass_prepass_left_out(shaders: &[std::sync::Arc<super::Shader>]) -> bool {
    shaders.iter().any(|s| s.hash.eq_ignore_ascii_case(GLASS_PREPASS)) && skips_glass()
}

fn skips_glass() -> bool {
    static SKIP: OnceLock<bool> = OnceLock::new();
    *SKIP.get_or_init(|| {
        let (vendor, device) = crate::host::profile_card();
        let asked = std::env::var("COROQ_AMD_GLASS_PREPASS").ok();
        let skip = glass_skipped(vendor, device, asked.as_deref());
        if vendor == vendor_profile::AMD {
            tracing::info!(skip, device = %format!("{device:#06x}"), "AMD breakable glass prepass (COROQ_AMD_GLASS_PREPASS)");
        }
        skip
    })
}

fn glass_skipped(vendor: u32, device: u32, asked: Option<&str>) -> bool {
    if vendor != vendor_profile::AMD {
        return false;
    }
    let rdna3 = matches!(device, 0x744C | 0x747E | 0x73F0 | 0x7480 | 0x7483 | 0x7499 | 0x749F);
    match asked.map(str::trim) {
        Some("1") => false,
        Some("0") => true,
        _ => !rdna3,
    }
}

#[test]
fn the_glass_prepass_stays_on_rdna3_and_off_amd_cards() {
    assert!(!glass_skipped(0x10DE, 0x2684, None));
    assert!(!glass_skipped(0x1002, 0x744C, None));
    assert!(glass_skipped(0x1002, 0x73BF, None));
    assert!(glass_skipped(0x1002, 0x7550, None));
    assert!(!glass_skipped(0x1002, 0x7550, Some("1")));
    assert!(glass_skipped(0x1002, 0x744C, Some("0")));
    assert!(glass_skipped(0x1002, 0x7550, Some("x")));
}

pub(super) fn roots() -> bool {
    OPTIONS.get().is_some_and(|o| o.roots)
}

pub(super) fn guard() -> bool {
    OPTIONS.get().is_some_and(|o| o.guard)
}

pub(crate) fn skip_walk() -> bool {
    OPTIONS.get().is_some_and(|o| o.skip_walk)
}

fn dialect(t: Translator, p: AmdProfile) -> u8 {
    if t == Translator::Current { p.key() } else { 0 }
}

pub(super) fn rules(t: Translator, p: AmdProfile, base: [u8; 32]) -> [u8; 32] {
    let key = dialect(t, p);
    if key == 0 {
        return base;
    }
    let mut h = blake3::Hasher::new();
    h.update(b"AMD DXIL");
    h.update(coroq_shader::emit::amd_sources());
    h.update(&[key]);
    h.update(&base);
    *h.finalize().as_bytes()
}

pub(super) fn feed_context(h: &mut blake3::Hasher, t: Translator) {
    let key = dialect(t, coroq_shader::emit::amd_profile());
    if key != 0 || roots() {
        h.update(b"AMD PSO");
        h.update(&[key, u8::from(roots())]);
        if key != 0 {
            h.update(coroq_shader::emit::amd_sources());
        }
        if roots() {
            const HOST: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/amd_host.rs"));
            h.update(&HOST);
        }
    }
}

#[test]
fn rdna_hosts_are_amd_cards_with_waves_of_32_and_64() {
    assert!(rdna(vendor_profile::AMD, Some((32, 64))));
    assert!(!rdna(vendor_profile::AMD, Some((64, 64))), "GCN");
    assert!(!rdna(vendor_profile::AMD, None));
    assert!(!rdna(vendor_profile::NVIDIA, Some((32, 32))));
    assert!(!rdna(vendor_profile::INTEL, Some((16, 32))));
}

#[test]
fn mobile_navi_33_uses_the_rdna3_profile() {
    let profile = |id| select(vendor_profile::AMD, id, |_| Some("1".into())).0;
    assert!(super::is_rdna3(vendor_profile::AMD, 0x73f0));
    assert_ne!(profile(0x73f0), AmdProfile::default());
    assert_eq!(profile(0x73f0), profile(0x7480));
    for id in [0x73ef, 0x73f1] {
        assert_ne!(profile(0x73f0), profile(id));
    }
}

#[test]
fn fading_objects_are_masked_on_rdna3_unless_a_switch_says_otherwise() {
    const MASKED: u8 = 128;
    let key = |vendor, id, value: Option<&str>| {
        select(vendor, id, |name| value.filter(|_| name == Lever::AmdFadeMask.switch()).map(str::to_owned)).0.key()
    };
    for (id, rdna3) in [(0x73df, false), (0x744c, true), (0x7480, true), (0x73f0, true), (0x7550, false)] {
        let without = key(vendor_profile::AMD, id, Some("0"));
        assert_eq!(without & MASKED, 0, "{id:#06x}");
        assert_eq!(key(vendor_profile::AMD, id, Some("1")), without | MASKED, "{id:#06x}");
        assert_eq!(key(vendor_profile::AMD, id, None), if rdna3 { without | MASKED } else { without }, "{id:#06x}");
    }
    assert_eq!(key(vendor_profile::NVIDIA, 0x2684, Some("1")), 0);
    assert_eq!(key(vendor_profile::INTEL, 0xe20b, Some("1")), 0);
}

#[test]
fn rx_6000_pixels_leave_at_their_kills_unless_a_switch_says_otherwise() {
    const LEAVES: u8 = 2;
    let key = |id, value: Option<&str>| {
        select(vendor_profile::AMD, id, |name| {
            value.filter(|_| name == Lever::AmdKillExit.switch()).map(str::to_owned)
        })
        .0
        .key()
    };
    for (id, rdna2) in
        [(0x73bf, true), (0x73df, true), (0x7422, true), (0x73f0, false), (0x744c, false), (0x7550, false)]
    {
        let goes_on = key(id, Some("0"));
        assert_ne!(goes_on, 0, "{id:#06x}");
        assert_eq!(goes_on & LEAVES, 0, "{id:#06x}");
        let left = if rdna2 { goes_on | LEAVES } else { goes_on };
        assert_eq!([key(id, None), key(id, Some("1"))], [left; 2], "{id:#06x}");
    }
}

#[test]
fn six_pixel_programs_never_read_their_quads_at_a_kill_unless_asked() {
    use coroq_shader::emit::{Kills, listed_kills};
    const GLASS: u64 = 0xc5d4_ff74_b695_d1f2;
    const GROUND: u64 = 0x43fc_2af1_f709_20f1;
    let forms = |id, asked, at_entry| {
        let profile = select(vendor_profile::AMD, id, |_| None).0;
        [GLASS, GROUND, 1].map(|hash| listed_kills(hash, profile, asked, at_entry))
    };
    let (leave, quads) = (Some(Kills::Leave), Some(Kills::Quads));
    for id in [0x744c, 0x7480, 0x73f0] {
        assert_eq!(forms(id, None, true), [leave, None, None], "{id:#06x}: with the helpers asked at the entry");
        assert_eq!(forms(id, None, false), [leave, leave, None], "{id:#06x}");
    }
    assert_eq!(forms(0x7550, None, false), [leave, leave, None]);
    assert_eq!(forms(0x73df, None, true), [leave, leave, None], "RX 6000 with its other programs going on");
    for (id, former) in [(0x744c, quads), (0x7550, quads), (0x73df, leave)] {
        assert_eq!(forms(id, Some(" Quad-Exclusions "), true), [former, former, None], "{id:#06x}: as before");
        assert_eq!(forms(id, Some("rdna-exclusions"), true), [None, leave, None], "{id:#06x}");
    }
}
