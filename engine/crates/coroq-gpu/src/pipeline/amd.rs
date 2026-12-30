// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::AmdArch;
use super::translator::Translator;
use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::{AmdProfile, Generation, was};
use std::sync::OnceLock;

#[cfg(test)]
mod masked_drops;
#[cfg(test)]
pub(super) mod pictures;
#[cfg(test)]
mod replacements;

pub(crate) const REPLACE_EXCLUDED: [&str; 3] = ["191ecaed66eea3b1", "2561af9577c47289", "a1bf269d5b19f025"];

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
    coroq_shader::emit::set_host_conservative(vendor_profile::mesh_conservative((vendor, device)));
    let _ = OPTIONS.set(options);
}

fn own_card(device: u32) -> bool {
    (0x7300..=0x75FF).contains(&device)
}

fn generation(vendor: u32, device: u32, integrated: Option<&str>) -> Option<Generation> {
    let known = own_card(device) || vendor_profile::state(Lever::AmdIntegrated, integrated, vendor) == Some(true);
    if vendor != vendor_profile::AMD || !known {
        return None;
    }
    match super::amd_arch(device) {
        AmdArch::Rdna1 | AmdArch::Rdna2 => Some(Generation::Rdna2),
        AmdArch::Rdna3 => Some(Generation::Rdna3),
        AmdArch::Rdna4 => Some(Generation::Rdna4),
        AmdArch::Gcn | AmdArch::Unknown => None,
    }
}

#[cfg(test)]
pub(super) fn default_profile(vendor: u32, device: u32) -> AmdProfile {
    select(vendor, device, |_| None).0
}

fn select(
    vendor: u32,
    device: u32,
    value: impl Fn(&str) -> Option<String>,
) -> (AmdProfile, Options) {
    let Some(generation) = generation(vendor, device, value(Lever::AmdIntegrated.switch()).as_deref()) else {
        return Default::default();
    };
    let enabled = |lever: Lever| {
        vendor_profile::state(lever, value(lever.switch()).as_deref(), vendor) == Some(true)
    };
    let fades =
        vendor_profile::state_on(Lever::AmdFadeMask, value(Lever::AmdFadeMask.switch()).as_deref(), (vendor, device));
    let leaves = if own_card(device) {
        enabled(Lever::AmdKillExit)
    } else {
        vendor_profile::asked(value(Lever::AmdKillExit.switch()).as_deref()) == Some(true)
    };
    let profile =
        AmdProfile::select(generation, enabled(Lever::AmdHeapFirst), leaves, enabled(Lever::AmdUavCoherence))
            .with_fades(fades == Some(true));
    let options = Options {
        roots: enabled(Lever::AmdRoots),
        guard: enabled(Lever::AmdCompilerGuard),
        skip_walk: enabled(Lever::AmdSkipUnbuilt),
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
        let [asked, integrated] =
            ["COROQ_AMD_GLASS_PREPASS", Lever::AmdIntegrated.switch()].map(|name| std::env::var(name).ok());
        let skip = glass_skipped(vendor, generation(vendor, device, integrated.as_deref()), asked.as_deref());
        if vendor == vendor_profile::AMD {
            tracing::info!(skip, device = %format!("{device:#06x}"), "AMD breakable glass prepass (COROQ_AMD_GLASS_PREPASS)");
        }
        skip
    })
}

fn glass_skipped(vendor: u32, generation: Option<Generation>, asked: Option<&str>) -> bool {
    if vendor != vendor_profile::AMD {
        return false;
    }
    match asked.map(str::trim) {
        Some("1") => false,
        Some("0") => true,
        _ => generation != Some(Generation::Rdna3),
    }
}

#[test]
fn the_glass_prepass_stays_on_rdna3_and_off_amd_cards() {
    let skipped = |vendor, device, asked: Option<&str>| glass_skipped(vendor, generation(vendor, device, None), asked);
    assert!(!skipped(0x10DE, 0x2684, None));
    for id in [0x744C, 0x747E, 0x73F0, 0x7480, 0x7483, 0x7499, 0x749F, 0x7470, 0x1900, 0x1586] {
        assert!(!skipped(0x1002, id, None), "{id:#06x}");
        assert!(skipped(0x1002, id, Some("0")), "{id:#06x}");
    }
    for id in [0x73BF, 0x7550, 0x164E, 0x1681] {
        assert!(skipped(0x1002, id, None) && skipped(0x1002, id, Some("x")), "{id:#06x}");
        assert!(!skipped(0x1002, id, Some("1")), "{id:#06x}");
    }
    assert!(glass_skipped(0x1002, generation(0x1002, 0x1900, Some("0")), None), "as before for an integrated chip");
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
    if t == Translator::Current { was::amd(p.key()) } else { 0 }
}

pub(super) fn rules(t: Translator, p: AmdProfile, base: [u8; 32]) -> [u8; 32] {
    let key = dialect(t, p);
    if key == 0 {
        return base;
    }
    let mut h = blake3::Hasher::new();
    h.update(b"AMD DXIL");
    h.update(&was::digest(coroq_shader::emit::amd_sources()));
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
            h.update(&was::digest(coroq_shader::emit::amd_sources()));
        }
        if roots() {
            const HOST: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/amd_host.rs"));
            h.update(&was::digest(&HOST));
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
fn an_integrated_radeon_takes_the_forms_of_its_generation() {
    use vendor_profile::AMD;
    let of = |id, switch: Option<(Lever, &str)>| {
        select(AMD, id, |name| switch.filter(|(lever, _)| name == lever.switch()).map(|(_, value)| value.to_owned()))
    };
    let kills = |value| Some((Lever::AmdKillExit, value));
    for id in 0..=0xFFFF {
        let card = match super::amd_arch(id) {
            AmdArch::Rdna1 | AmdArch::Rdna2 => 0x73DF,
            AmdArch::Rdna3 => 0x744C,
            AmdArch::Rdna4 => 0x7550,
            _ => 0,
        };
        for value in ["0", "1"] {
            assert_eq!(of(id, kills(value)), of(card, kills(value)), "{id:#06x}");
        }
        let alone = if own_card(id) { of(id, None) } else { Default::default() };
        assert_eq!(of(id, Some((Lever::AmdIntegrated, "0"))), alone, "{id:#06x}");
        assert_eq!(of(id, None), of(card, if own_card(id) { None } else { kills("0") }), "{id:#06x}");
    }
    for id in [0x163F, 0x164E, 0x1681, 0x13C0, 0x15BF, 0x1900, 0x1586] {
        let (profile, options) = of(id, None);
        assert!(profile.key() != 0 && options.roots && options.guard && options.skip_walk, "{id:#06x}");
    }
    assert_eq!(of(0, None).0.key(), 0);
}

#[test]
fn an_rx_5000_takes_the_forms_and_the_guards_of_an_rx_6000() {
    use vendor_profile::AMD;
    let of = |id, value: Option<&str>| select(AMD, id, |_| value.map(str::to_owned));
    for id in [0x7310, 0x731f, 0x7340, 0x7360] {
        assert_eq!(super::amd_arch(id), AmdArch::Rdna1, "{id:#06x}");
        for value in [None, Some("0"), Some("1")] {
            assert_eq!(of(id, value), of(0x73df, value), "{id:#06x}: {value:?}");
        }
        let (profile, options) = of(id, None);
        assert!(profile.key() != 0 && options.roots && options.guard && options.skip_walk, "{id:#06x}");
    }
    for id in [0x67df, 0x687f] {
        assert_eq!(of(id, None), Default::default(), "{id:#06x}: a card before them, which the engine refuses");
    }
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
    for id in [0x163f, 0x164e, 0x1681, 0x13c0] {
        let goes_on = key(id, Some("0"));
        assert_eq!([key(id, None), key(id, Some("1"))], [goes_on, goes_on | LEAVES], "{id:#06x}: an integrated chip");
    }
}

#[test]
fn rx_9000_keeps_the_waves_of_64_lanes_that_run_faster_there() {
    use coroq_shader::emit::whole_waves;
    const FOG: u64 = 0xe10b_afd8_8a74_67ad;
    let kept = |vendor, id, asked| {
        let profile = select(vendor, id, |_| None).0;
        [FOG, 1].map(|hash| whole_waves(hash, profile, asked))
    };
    for id in [0x7550, 0x7590] {
        assert_eq!(kept(vendor_profile::AMD, id, None), [true, false], "{id:#06x}");
        for asked in ["0", " 1 "] {
            assert_eq!(kept(vendor_profile::AMD, id, Some(asked)), [false; 2], "{id:#06x}: {asked}");
        }
    }
    for id in [0x731f, 0x73df, 0x744c, 0x7480, 0x164e] {
        assert_eq!(kept(vendor_profile::AMD, id, None), [false; 2], "{id:#06x}");
        assert_eq!(kept(vendor_profile::AMD, id, Some("64")), [true, false], "{id:#06x}");
    }
    assert_eq!(kept(vendor_profile::NVIDIA, 0x2684, None), [false; 2]);
}

#[test]
fn six_pixel_programs_never_read_their_quads_at_a_kill_unless_asked() {
    use coroq_shader::emit::{Kills, listed_kills};
    const GLASS: u64 = 0xc5d4_ff74_b695_d1f2;
    const GROUND: u64 = 0x43fc_2af1_f709_20f1;
    const CUT_OUT: u64 = 0xc10e_7d95_d826_6d2a;
    const OWN_VIEWS: [u64; 3] = [0x35df_f737_5942_8365, 0x59b1_ba49_4f18_c894, 0xb375_6505_5f2f_7d3b];
    let forms = |id, asked, at_entry, marked| {
        let profile = select(vendor_profile::AMD, id, |_| None).0;
        let of = |hash| listed_kills(hash, profile, asked, at_entry, marked);
        assert_eq!(of(1), None, "{id:#06x}: a program of no list");
        assert_eq!(OWN_VIEWS.map(of), [of(OWN_VIEWS[0]); 3], "{id:#06x}");
        [GLASS, OWN_VIEWS[0], GROUND, CUT_OUT].map(of)
    };
    let (leave, quads) = (Some(Kills::Leave), Some(Kills::Quads));
    for id in [0x744c, 0x7480, 0x73f0, 0x73df, 0x1681] {
        assert_eq!(forms(id, None, true, true), [None; 4], "{id:#06x}: to the end like the others");
    }
    assert_eq!(forms(0x7550, None, true, true), [None, None, leave, leave], "RX 9000: two losses with no cause found");
    for (id, former) in [(0x744c, quads), (0x7550, quads)] {
        for (at_entry, marked) in [(false, true), (true, false)] {
            assert_eq!(forms(id, None, at_entry, marked), [leave; 4], "{id:#06x}: {at_entry} {marked}");
        }
        assert_eq!(forms(id, Some(" Quad-Exclusions "), true, true), [former; 4], "{id:#06x}: as before");
        assert_eq!(forms(id, Some("rdna-exclusions"), true, true), [None, leave, leave, leave], "{id:#06x}");
    }
}
