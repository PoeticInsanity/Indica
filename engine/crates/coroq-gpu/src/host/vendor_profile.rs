// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use Setting::{Auto, Off, On};

use crate::pipeline::AmdArch;

pub(crate) const AMD: u32 = 0x1002;

pub(crate) const INTEL: u32 = 0x8086;

pub(crate) const NVIDIA: u32 = 0x10de;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Maker {
    Amd,
    Intel,
    Nvidia,
    Other,
}

impl Maker {
    pub(crate) fn of(vendor: u32) -> Self {
        match vendor {
            AMD => Self::Amd,
            INTEL => Self::Intel,
            NVIDIA => Self::Nvidia,
            _ => Self::Other,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Nvidia => "nvidia",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Setting {
    On,
    Off,
    Auto,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lever {
    AmdHeapFirst,
    AmdKillExit,
    AmdFadeMask,
    AmdUavCoherence,
    AmdRoots,
    AmdCompilerGuard,
    AmdSkipUnbuilt,
    AmdIntegrated,
    Dred,
    SendEarly,
    IndirectGuard,
    HeapReleaseThread,
    EvacuationApart,
    BarrierBracketInto,
    TilesAfterCopies,
    StagePublishOrder,
    SubmitHelps,
    PrecompileDriverBgFree,
    VendorLatency,
    ArcDred,
    ArcExposureWait,
    ArcDispatchOverlap,
    ArcTableAtomics,
    ArcRawCounters,
    ArcRtUpdates,
    RtDropUnbuilt,
    BarrierMerge,
    BarrierSkipReads,
    TransitionRuns,
    CoalesceListBarriers,
    QueueLayerBarriers,
    CoalesceMixedBarriers,
    CoalesceRepeatBarriers,
    RtCompactPrebuilt,
    GiUltraWater,
    RtParallelBlas,
    FoldBarriers,
    IndirectMeshGuard,
    ArcPermBytes,
    ArcMedianBits,
    ArcTexelMax,
    ArcWideForms,
    ArcLastWaits,
    ArcAnyWidth,
    ArcMaskedTargets,
    AliasShare,
    DriverBackgroundAlways,
    PrepPerExe,
    PrepRtBuilds,
    RtOrderPositionCopies,
    RtStagePostBuild,
    RtFullTlas,
    RtBrokenPoints,
    MeshConservative,
    MeshOrder,
    TickPace,
    PresentQueueWake,
    WholePictureLooks,
    TriangleLists,
    EmulatedCountsWait,
    MiddleImage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Chip {
    Rdna1,
    Rdna2,
    Rdna3,
    Rdna4,
    Blackwell,
    Battlemage,
}

impl Chip {
    fn maker(self) -> Maker {
        match self {
            Self::Rdna1 | Self::Rdna2 | Self::Rdna3 | Self::Rdna4 => Maker::Amd,
            Self::Blackwell => Maker::Nvidia,
            Self::Battlemage => Maker::Intel,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Rdna1 => "rdna1",
            Self::Rdna2 => "rdna2",
            Self::Rdna3 => "rdna3",
            Self::Rdna4 => "rdna4",
            Self::Blackwell => "blackwell",
            Self::Battlemage => "battlemage",
        }
    }
}

pub(crate) fn chip_of(vendor: u32, device: u32) -> Option<Chip> {
    match vendor {
        AMD => match crate::pipeline::amd_arch(device) {
            AmdArch::Rdna1 => Some(Chip::Rdna1),
            AmdArch::Rdna2 => Some(Chip::Rdna2),
            AmdArch::Rdna3 => Some(Chip::Rdna3),
            AmdArch::Rdna4 => Some(Chip::Rdna4),
            AmdArch::Gcn | AmdArch::Unknown => None,
        },
        NVIDIA if (0x2900..=0x2FFF).contains(&device) => Some(Chip::Blackwell),
        INTEL if super::arc::BATTLEMAGE.contains(&device) => Some(Chip::Battlemage),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub(crate) lever: Lever,
    pub(crate) switch: &'static str,
    pub(crate) amd: Setting,
    pub(crate) intel: Setting,
    pub(crate) nvidia: Setting,
    pub(crate) other: Setting,
    pub(crate) chips: &'static [(Chip, Setting)],
}

impl Row {
    fn on(&self, maker: Maker) -> Setting {
        match maker {
            Maker::Amd => self.amd,
            Maker::Intel => self.intel,
            Maker::Nvidia => self.nvidia,
            Maker::Other => self.other,
        }
    }
}

const fn row(lever: Lever, switch: &'static str, columns: [Setting; 4]) -> Row {
    by_chip(lever, switch, columns, &[])
}

const fn by_chip(lever: Lever, switch: &'static str, columns: [Setting; 4], chips: &'static [(Chip, Setting)]) -> Row {
    Row {
        lever,
        switch,
        amd: columns[0],
        intel: columns[1],
        nvidia: columns[2],
        other: columns[3],
        chips,
    }
}

#[rustfmt::skip]
pub(crate) const TABLE: [Row; 61] = [
    row(Lever::AmdHeapFirst, "COROQ_AMD_HEAP_FIRST", [On, On, On, On]),
    row(Lever::AmdKillExit, "COROQ_AMD_KILL_EXIT", [On, On, On, On]),
    by_chip(Lever::AmdFadeMask, "COROQ_AMD_FADE_MASK", [Off, Off, Off, Off], &[(Chip::Rdna3, On)]),
    row(Lever::AmdUavCoherence, "COROQ_AMD_UAV_COHERENCE", [Off, Off, Off, Off]),
    row(Lever::AmdRoots, "COROQ_AMD_ROOTS", [On, On, On, On]),
    row(Lever::AmdCompilerGuard, "COROQ_AMD_COMPILER_GUARD", [On, On, On, On]),
    row(Lever::AmdSkipUnbuilt, "COROQ_AMD_SKIP_UNBUILT", [On, On, On, On]),
    row(Lever::AmdIntegrated, "COROQ_AMD_INTEGRATED", [On, Off, Off, Off]),
    row(Lever::Dred, "COROQ_D3D12_DRED", [Auto, Auto, Auto, Auto]),
    row(Lever::SendEarly, "COROQ_SEND_EARLY", [Off, Off, Off, Off]),
    row(Lever::IndirectGuard, "COROQ_INDIRECT_GUARD", [Off, Off, Off, Off]),
    row(Lever::HeapReleaseThread, "COROQ_HEAP_RELEASE_THREAD", [On, On, On, On]),
    row(Lever::EvacuationApart, "COROQ_EVACUATION_APART", [On, On, On, On]),
    row(Lever::BarrierBracketInto, "COROQ_BARRIER_BRACKET_INTO", [On, On, On, On]),
    row(Lever::TilesAfterCopies, "COROQ_TILES_AFTER_COPIES", [On, Off, Off, Off]),
    row(Lever::StagePublishOrder, "COROQ_STAGE_PUBLISH_ORDER", [On, On, On, On]),
    row(Lever::SubmitHelps, "COROQ_SUBMIT_HELPS", [On, On, On, On]),
    row(Lever::PrecompileDriverBgFree, "COROQ_PRECOMPILE_DRIVER_BG_FREE", [Off, On, On, On]),
    row(Lever::VendorLatency, "COROQ_VENDOR_LATENCY_DEFAULT", [Off, Off, Auto, Auto]),
    row(Lever::ArcDred, "COROQ_ARC_DRED", [Off, Off, Off, Off]),
    row(Lever::ArcExposureWait, "COROQ_ARC_EXPOSURE_WAIT", [Off, On, Off, Off]),
    row(Lever::ArcDispatchOverlap, "COROQ_ARC_DISPATCH_OVERLAP", [Off, On, Off, Off]),
    row(Lever::ArcTableAtomics, "COROQ_ARC_TABLE_ATOMICS", [Off, On, Off, Off]),
    row(Lever::ArcRawCounters, "COROQ_ARC_RAW_COUNTERS", [Off, On, Off, Off]),
    row(Lever::ArcRtUpdates, "COROQ_ARC_RT_UPDATES", [Off, On, Off, Off]),
    row(Lever::RtDropUnbuilt, "COROQ_RT_DROP_UNBUILT", [On, On, Off, Off]),
    row(Lever::BarrierMerge, "COROQ_BARRIER_MERGE", [On, On, On, On]),
    row(Lever::BarrierSkipReads, "COROQ_BARRIER_SKIP_READS", [On, On, On, On]),
    row(Lever::TransitionRuns, "COROQ_TRANSITION_RUNS", [On, On, On, On]),
    row(Lever::CoalesceListBarriers, "COROQ_COALESCE_LIST_BARRIERS", [On, On, On, On]),
    row(Lever::QueueLayerBarriers, "COROQ_QUEUE_LAYER_BARRIERS", [On, On, On, On]),
    row(Lever::CoalesceMixedBarriers, "COROQ_COALESCE_MIXED_BARRIERS", [On, On, On, On]),
    row(Lever::CoalesceRepeatBarriers, "COROQ_COALESCE_REPEAT_BARRIERS", [On, On, On, On]),
    by_chip(Lever::RtCompactPrebuilt, "COROQ_RT_COMPACT_PREBUILT", [Off, Off, On, Off], &[(Chip::Blackwell, Off)]),
    row(Lever::GiUltraWater, "COROQ_GI_ULTRA_WATER", [On, On, On, On]),
    row(Lever::RtParallelBlas, "COROQ_RT_PARALLEL_BLAS", [On, On, On, On]),
    row(Lever::FoldBarriers, "COROQ_FOLD_BARRIERS", [On, On, On, On]),
    row(Lever::IndirectMeshGuard, "COROQ_INDIRECT_MESH_GUARD", [Off, Off, Off, Off]),
    row(Lever::ArcPermBytes, "COROQ_ARC_PERM_BYTES", [Off, On, Off, Off]),
    row(Lever::ArcMedianBits, "COROQ_ARC_MEDIAN_BITS", [Off, On, Off, Off]),
    row(Lever::ArcTexelMax, "COROQ_ARC_TEXEL_MAX", [Off, Auto, Off, Off]),
    row(Lever::ArcWideForms, "COROQ_ARC_WIDE_FORMS", [Off, Off, Off, Off]),
    row(Lever::ArcLastWaits, "COROQ_ARC_LAST_WAITS", [Off, Auto, Off, Off]),
    row(Lever::ArcAnyWidth, "COROQ_ARC_ANY_WIDTH", [Off, Off, Off, Off]),
    row(Lever::ArcMaskedTargets, "COROQ_ARC_MASKED_TARGETS", [Off, On, Off, Off]),
    row(Lever::AliasShare, "COROQ_ALIAS_SHARE", [Auto, Off, Auto, Auto]),
    row(Lever::DriverBackgroundAlways, "COROQ_DRIVER_BACKGROUND_ALWAYS", [Off, On, Off, Off]),
    row(Lever::PrepPerExe, "COROQ_PREP_PER_EXE", [Off, Off, On, Off]),
    row(Lever::PrepRtBuilds, "COROQ_PREP_RT_BUILDS", [On, Off, Off, Off]),
    by_chip(Lever::RtOrderPositionCopies, "COROQ_RT_ORDER_POSITION_COPIES", [Off, Off, Off, Off], &[(Chip::Rdna2, On)]),
    by_chip(Lever::RtStagePostBuild, "COROQ_RT_STAGE_POST_BUILD", [Off, Off, Off, Off], &[(Chip::Rdna2, On)]),
    row(Lever::RtFullTlas, "COROQ_RT_FULL_TLAS", [On, Off, Off, Off]),
    row(Lever::RtBrokenPoints, "COROQ_RT_BROKEN_POINTS", [On, Off, Off, Off]),
    by_chip(Lever::MeshConservative, "COROQ_MESH_CONSERVATIVE", [On, On, On, On], &[(Chip::Rdna3, Off)]),
    by_chip(Lever::MeshOrder, "COROQ_MESH_ORDER", [Off, Off, Off, Off], &[(Chip::Rdna3, On)]),
    row(Lever::TickPace, "COROQ_TICK_PACE", [Auto, Auto, On, Auto]),
    by_chip(Lever::PresentQueueWake, "COROQ_PRESENT_QUEUE_WAKE", [Off, Off, On, Off], &[(Chip::Battlemage, On)]),
    row(Lever::WholePictureLooks, "COROQ_WHOLE_PICTURE_LOOKS", [Off, On, Off, Off]),
    row(Lever::TriangleLists, "COROQ_TRIANGLE_LISTS", [Off, Off, Auto, Off]),
    by_chip(Lever::EmulatedCountsWait, "COROQ_EMULATED_COUNTS_WAIT", [Off, Off, Off, Off], &[(Chip::Rdna1, On)]),
    row(Lever::MiddleImage, "COROQ_MIDDLE_IMAGE", [Auto, Auto, Auto, Off]),
];

impl Lever {
    fn row(self) -> &'static Row {
        TABLE
            .iter()
            .find(|r| r.lever == self)
            .expect("every lever has a row in the table")
    }

    pub(crate) fn switch(self) -> &'static str {
        self.row().switch
    }

    pub(crate) fn everywhere(self) -> Option<Setting> {
        let row = self.row();
        let alike = row.chips.is_empty() && [row.intel, row.nvidia, row.other].iter().all(|&setting| setting == row.amd);
        alike.then_some(row.amd)
    }

    fn words(self) -> &'static [&'static str] {
        match self {
            Lever::MiddleImage => &["auto", "true", "price", "moved"],
            Lever::TickPace => &["frames"],
            Lever::EmulatedCountsWait => &["all"],
            _ => &[],
        }
    }

    pub(crate) fn defaults(self) -> String {
        format!("{:?}", self.row())
    }

    pub(crate) fn defaults_on(self, maker: Maker) -> String {
        let row = self.row();
        let chips: Vec<_> = row.chips.iter().filter(|(chip, _)| chip.maker() == maker).collect();
        format!("{} {:?} {chips:?}", row.switch, row.on(maker))
    }
}

pub(crate) const TRIAL_SWITCH: &str = "COROQ_AMD_TRIAL";

pub(crate) const TRIAL_LEVERS: [Lever; 11] = [
    Lever::AmdHeapFirst,
    Lever::AmdKillExit,
    Lever::AmdUavCoherence,
    Lever::AmdRoots,
    Lever::AmdCompilerGuard,
    Lever::AmdSkipUnbuilt,
    Lever::HeapReleaseThread,
    Lever::EvacuationApart,
    Lever::BarrierBracketInto,
    Lever::StagePublishOrder,
    Lever::SubmitHelps,
];

const TRIAL_DIALECT: u16 = 0b000_0011_1111;
const TRIAL_MEMORY: u16 = 0b111_1100_0000;

pub(crate) fn trial_of(value: Option<&str>) -> Option<u16> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }
    let mut on = 0u16;
    for word in value.split([',', ';', ' ', '\t']).filter(|w| !w.is_empty()) {
        let word = word.to_ascii_uppercase();
        let word = coroq_base::names::variable_rest(&word).unwrap_or(&word);
        on |= match word {
            "43" | "NONE" | "0" => 0,
            "DIALECT" => TRIAL_DIALECT,
            "MEMORY" => TRIAL_MEMORY,
            "ALL" => TRIAL_DIALECT | TRIAL_MEMORY,
            _ => {
                let place = word
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=TRIAL_LEVERS.len()).contains(n));
                let by_name = || {
                    TRIAL_LEVERS
                        .iter()
                        .position(|l| l.switch().strip_prefix("COROQ_") == Some(word))
                };
                1 << (place.map(|n| n - 1).or_else(by_name)?)
            }
        };
    }
    Some(on)
}

fn trial() -> Option<u16> {
    static TRIAL: OnceLock<Option<u16>> = OnceLock::new();
    *TRIAL.get_or_init(|| trial_of(std::env::var(TRIAL_SWITCH).ok().as_deref()))
}

pub(crate) fn default_for(lever: Lever, vendor: u32) -> Setting {
    default_in(lever, card_of(vendor), trial())
}

pub(crate) fn default_on(lever: Lever, card: (u32, u32)) -> Setting {
    default_in(lever, card, trial())
}

pub(crate) fn default_in(lever: Lever, (vendor, device): (u32, u32), trial: Option<u16>) -> Setting {
    if Maker::of(vendor) == Maker::Amd
        && let Some(on) = trial
        && let Some(k) = TRIAL_LEVERS.iter().position(|&l| l == lever)
    {
        return if on & 1 << k != 0 { On } else { Off };
    }
    let row = lever.row();
    if let Some(chip) = chip_of(vendor, device)
        && let Some(&(_, setting)) = row.chips.iter().find(|(c, _)| *c == chip)
    {
        return setting;
    }
    row.on(Maker::of(vendor))
}

pub(crate) fn asked(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(false),
        "1" | "on" => Some(true),
        _ => None,
    }
}

pub(crate) fn state(lever: Lever, value: Option<&str>, vendor: u32) -> Option<bool> {
    state_in(lever, value, card_of(vendor), trial())
}

pub(crate) fn state_on(lever: Lever, value: Option<&str>, card: (u32, u32)) -> Option<bool> {
    state_in(lever, value, card, trial())
}

pub(crate) fn state_in(
    lever: Lever,
    value: Option<&str>,
    card: (u32, u32),
    trial: Option<u16>,
) -> Option<bool> {
    asked(value).or(match default_in(lever, card, trial) {
        On => Some(true),
        Off => Some(false),
        Auto => None,
    })
}

const NAVI_48: u32 = 0x7550;

pub(crate) mod pose;
pub(crate) use pose::{posed, posed_description};

pub(crate) fn mesh_conservative(card: (u32, u32)) -> bool {
    let value = std::env::var(Lever::MeshConservative.switch()).ok();
    state_on(Lever::MeshConservative, value.as_deref(), card) != Some(false)
}

pub(crate) fn rt_gathers(vendor: u32, device: u32) -> [bool; 2] {
    if vendor == INTEL {
        return [true, true];
    }
    if vendor != AMD {
        return [false, false];
    }
    match crate::pipeline::amd_arch(device) {
        AmdArch::Rdna2 | AmdArch::Rdna3 => [true, true],
        AmdArch::Rdna4 => [true, device == NAVI_48],
        AmdArch::Gcn | AmdArch::Rdna1 | AmdArch::Unknown => [false, false],
    }
}

pub(crate) fn rt_max_batch(vendor: u32, device: u32) -> u32 {
    if chip_of(vendor, device) == Some(Chip::Rdna2) { 4 } else { 0 }
}

static CARD: OnceLock<(u32, u32)> = OnceLock::new();

pub(crate) fn settle(real: (u32, u32)) {
    let card = posed(real.0, real.1);
    let settled = *CARD.get_or_init(|| card);
    if settled.0 != card.0 {
        tracing::warn!(
            target: "coroq_gpu::host",
            "vendor profile: the device is made on a card of vendor {:#06x}, the profile follows {:#06x}, \
             read before the device",
            card.0,
            settled.0
        );
    }
    static SAID: OnceLock<()> = OnceLock::new();
    SAID.get_or_init(|| {
        tracing::info!(target: "coroq_gpu::host", "{}", line(settled, |name| std::env::var(name).ok()));
        if let Some(pose) = pose::pose() {
            tracing::warn!(target: "coroq_gpu::host", "{}", pose::line(pose, real.0));
        }
    });
}

pub(crate) fn card() -> (u32, u32) {
    *CARD.get_or_init(|| {
        let (vendor, device) = super::adapter::device_card();
        posed(vendor, device)
    })
}

pub(crate) fn vendor() -> u32 {
    card().0
}

fn card_of(vendor: u32) -> (u32, u32) {
    match CARD.get() {
        Some(&(settled, device)) if settled == vendor => (vendor, device),
        _ => (vendor, 0),
    }
}

pub(crate) fn line(card: (u32, u32), value: impl Fn(&str) -> Option<String>) -> String {
    let vendor = card.0;
    let asked_trial = value(TRIAL_SWITCH).filter(|v| !v.trim().is_empty());
    let trial = trial_of(asked_trial.as_deref());
    let levers: Vec<String> = TABLE
        .iter()
        .map(|row| {
            let value = value(row.switch);
            let said = value.as_deref().map(str::trim);
            if let Some(word) = said.filter(|word| row.lever.words().iter().any(|known| known.eq_ignore_ascii_case(word))) {
                return format!("{}={word}*", row.switch);
            }
            let shown = match state_in(row.lever, value.as_deref(), card, trial) {
                Some(true) => "1",
                Some(false) => "0",
                None => "auto",
            };
            let set = if asked(value.as_deref()).is_some() {
                "*"
            } else {
                ""
            };
            format!("{}={shown}{set}", row.switch)
        })
        .collect();
    let trial = match (Maker::of(vendor), asked_trial, trial) {
        (Maker::Amd, Some(asked), Some(_)) => format!(" trial {TRIAL_SWITCH}={}", asked.trim()),
        (Maker::Amd, Some(asked), None) => {
            format!(
                " trial {TRIAL_SWITCH}={} not understood, no trial",
                asked.trim()
            )
        }
        _ => String::new(),
    };
    let simulated = value(pose::SWITCH)
        .filter(|v| pose::asked(Some(v.as_str())).is_some())
        .map(|v| format!(" SIMULATED ({}={})", pose::SWITCH, v.trim()))
        .unwrap_or_default();
    let chip = chip_of(vendor, card.1).map(|c| format!(" {}", c.name())).unwrap_or_default();
    format!(
        "vendor profile: {}{chip} [{vendor:#06x}:{:#06x}]{simulated}{trial} ({}; a switch set by hand, marked *, wins over \
         the profile)",
        Maker::of(vendor).name(),
        card.1,
        levers.join(" ")
    )
}

#[test]
fn tile_copy_order_defaults_to_amd_and_accepts_explicit_overrides() {
    for vendor in [AMD, NVIDIA, INTEL, 0] {
        let on = |value| state_in(Lever::TilesAfterCopies, value, (vendor, 0), None);
        assert_eq!(on(None), Some(vendor == AMD));
        assert_eq!(on(Some(" 0 ")), Some(false));
        assert_eq!(on(Some(" 1 ")), Some(true));
    }
}

#[test]
fn battlemage_is_a_chip_of_its_own() {
    assert_eq!(chip_of(INTEL, 0xe20b), Some(Chip::Battlemage));
    assert_eq!(chip_of(INTEL, 0xe20c), Some(Chip::Battlemage));
    assert_eq!(chip_of(INTEL, 0x56a0), None, "Alchemist keeps the Intel column");
    assert_eq!(chip_of(NVIDIA, 0xe20b), None);
    let shown = line((INTEL, 0xe20b), |_| None);
    assert!(shown.starts_with("vendor profile: intel battlemage [0x8086:0xe20b]"), "{shown}");
    let on = |card| state_in(Lever::PresentQueueWake, None, card, None);
    assert_eq!(on((INTEL, 0xe20b)), Some(true), "Battlemage: measured 3.5% shorter frames with XeSS 3x");
    assert_eq!(on((INTEL, 0x56a0)), Some(false), "Alchemist keeps the Intel column");
    assert_eq!(state_in(Lever::PresentQueueWake, Some("0"), (INTEL, 0xe20b), None), Some(false));
}

#[test]
fn chip_columns_win_over_the_maker_column() {
    let on = |lever, card| state_in(lever, None, card, None);
    assert_eq!(chip_of(AMD, 0x73bf), Some(Chip::Rdna2));
    assert_eq!(chip_of(AMD, 0x744c), Some(Chip::Rdna3));
    assert_eq!(chip_of(AMD, 0x7550), Some(Chip::Rdna4));
    assert_eq!(chip_of(NVIDIA, 0x2c02), Some(Chip::Blackwell));
    assert_eq!(chip_of(NVIDIA, 0x2b85), Some(Chip::Blackwell));
    assert_eq!(chip_of(NVIDIA, 0x2684), None);
    assert_eq!(chip_of(INTEL, 0x2c02), None);
    assert_eq!(on(Lever::RtCompactPrebuilt, (NVIDIA, 0x2684)), Some(true));
    assert_eq!(on(Lever::RtCompactPrebuilt, (NVIDIA, 0x2c02)), Some(false));
    assert_eq!(on(Lever::RtCompactPrebuilt, (NVIDIA, 0)), Some(true));
    assert_eq!(on(Lever::RtCompactPrebuilt, (AMD, 0x7550)), Some(false));
    assert_eq!(on(Lever::RtCompactPrebuilt, (AMD, 0x73ff)), Some(false));
    assert_eq!(on(Lever::RtCompactPrebuilt, (AMD, 0x7480)), Some(false));
    assert_eq!(state_in(Lever::RtCompactPrebuilt, Some(" 1 "), (NVIDIA, 0x2c02), None), Some(true));
    let shown = line((NVIDIA, 0x2c02), |_| None);
    assert!(shown.starts_with("vendor profile: nvidia blackwell [0x10de:0x2c02]"), "{shown}");
    assert!(shown.contains("COROQ_RT_COMPACT_PREBUILT=0 "), "{shown}");
}

#[test]
fn rdna2_orders_position_copies_caps_builds_and_stages_sizes() {
    let on = |lever, card| state_in(lever, None, card, None);
    for (card, rdna2) in [((AMD, 0x73bf), true), ((AMD, 0x744c), false), ((AMD, 0x7550), false), ((NVIDIA, 0x2684), false)] {
        assert_eq!(on(Lever::RtOrderPositionCopies, card), Some(rdna2));
        assert_eq!(on(Lever::RtStagePostBuild, card), Some(rdna2));
        assert_eq!(rt_max_batch(card.0, card.1), if rdna2 { 4 } else { 0 });
    }
    let shown = line((AMD, 0x73bf), |name| (name == "COROQ_RT_STAGE_POST_BUILD").then(|| "0".to_owned()));
    assert!(shown.contains("COROQ_RT_ORDER_POSITION_COPIES=1 "), "{shown}");
    assert!(shown.contains("COROQ_RT_STAGE_POST_BUILD=0* "), "{shown}");
}

#[test]
fn amd_rebuilds_top_levels_in_full() {
    let on = |lever, card| state_in(lever, None, card, None);
    assert_eq!(on(Lever::RtFullTlas, (AMD, 0x744c)), Some(true));
    assert_eq!(on(Lever::RtFullTlas, (AMD, 0x73bf)), Some(true));
    assert_eq!(on(Lever::RtFullTlas, (NVIDIA, 0x2684)), Some(false));
    assert_eq!(on(Lever::RtFullTlas, (INTEL, 0xe20b)), Some(false));
}

#[test]
fn rdna3_makes_mesh_pipelines_without_conservative_rasterization() {
    let on = |lever, card| state_in(lever, None, card, None);
    assert_eq!(on(Lever::MeshConservative, (AMD, 0x744c)), Some(false));
    assert_eq!(on(Lever::MeshConservative, (AMD, 0x73bf)), Some(true));
    assert_eq!(on(Lever::MeshConservative, (AMD, 0x7550)), Some(true));
    assert_eq!(on(Lever::MeshConservative, (NVIDIA, 0x2c02)), Some(true));
    assert_eq!(state_in(Lever::MeshConservative, Some("1"), (AMD, 0x744c), None), Some(true));
}

#[test]
fn an_integrated_radeon_takes_the_levers_of_its_generation() {
    let on = |lever, device| state_in(lever, None, (AMD, device), None);
    for device in [0x1114, 0x150e, 0x1586, 0x15bf, 0x15c8, 0x164f, 0x1900, 0x1901, 0x1902] {
        assert_eq!(chip_of(AMD, device), Some(Chip::Rdna3), "{device:#06x}");
        assert_eq!(on(Lever::MeshConservative, device), Some(false), "{device:#06x}");
        assert_eq!(rt_gathers(AMD, device), [true, true], "{device:#06x}");
    }
    for device in [0x13c0, 0x1435, 0x1506, 0x163f, 0x164d, 0x164e, 0x1681] {
        assert_eq!(chip_of(AMD, device), Some(Chip::Rdna2), "{device:#06x}");
        assert_eq!(on(Lever::RtStagePostBuild, device), Some(true), "{device:#06x}");
        assert_eq!(rt_max_batch(AMD, device), 4, "{device:#06x}");
    }
}

#[test]
fn the_image_in_the_middle_comes_by_itself_with_the_cards_of_three_makers_and_elsewhere_to_who_asks_for_it() {
    let geforces = [(NVIDIA, 0x1b80), (NVIDIA, 0x2484), (NVIDIA, 0x2c02)];
    let radeons = [(AMD, 0x73bf), (AMD, 0x744c), (AMD, 0x7550)];
    let arcs = [(INTEL, 0x56a0), (INTEL, 0xe20b)];
    let comes = [&geforces[..], &radeons, &arcs].concat().into_iter().map(|card| (card, Auto, "auto"));
    let by_hand = [(Some("auto"), "auto*"), (Some("price"), "price*"), (Some("1"), "1*"), (Some("0"), "0*")];
    for (card, makers, unsaid) in comes.chain([((0x1414, 0x8c), Off, "0")]) {
        assert_eq!(default_in(Lever::MiddleImage, card, None), makers, "{card:04x?}");
        for (said, shown) in [(None, unsaid)].into_iter().chain(by_hand) {
            let line = line(card, |switch| said.filter(|_| switch == "COROQ_MIDDLE_IMAGE").map(str::to_owned));
            assert!(line.contains(&format!("COROQ_MIDDLE_IMAGE={shown}; ")), "{line}");
        }
    }
}
