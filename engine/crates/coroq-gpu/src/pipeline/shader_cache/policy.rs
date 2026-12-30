// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::super::{AmdArch, amd, amd_arch, intel, translator};
use crate::host::vendor_profile::{self, Lever};
use crate::submission::descriptor::host::{title_end, view_heap_size};
use coroq_shader::emit::{Vendor, key};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TranslatorPolicy {
    pub vendor_id: u32,
    pub device_id: u32,
    pub wave_lanes: (u32, u32),
    pub doubles: bool,
    pub typed_atomics64: bool,
    pub native_half: bool,
    pub zeros_ordered: bool,
    pub queries: bool,
}

impl TranslatorPolicy {
    pub(crate) fn publish(self) {
        let (min, max) = self.wave_lanes;
        translator::set_host_max_wave(max);
        amd::set_wave_lanes(min, max);
        translator::set_host_doubles(self.doubles);
        translator::set_host_vendor(Vendor::from_pci(self.vendor_id));
        amd::configure(self.vendor_id, self.device_id);
        intel::configure(self.vendor_id, self.typed_atomics64);
        translator::set_host_native_half(self.native_half);
        translator::set_host_zeros_ordered(self.zeros_ordered);
        translator::set_host_queries(self.queries);
    }
}

pub(crate) fn translation_supported(vendor: u32, device: u32, name: &str) -> bool {
    let named = |word: &str| {
        name.split_ascii_whitespace()
            .any(|token| token.split('(').next().is_some_and(|t| t.eq_ignore_ascii_case(word)))
    };
    match vendor {
        vendor_profile::NVIDIA => named("RTX") || named("GTX"),
        vendor_profile::AMD => {
            matches!(amd_arch(device), AmdArch::Rdna1 | AmdArch::Rdna2 | AmdArch::Rdna3 | AmdArch::Rdna4)
        }
        vendor_profile::INTEL => named("Arc"),
        _ => false,
    }
}

pub fn host_switches() -> Vec<&'static str> {
    let mut names = vec![
        translator::SWITCH,
        "COROQ_TERRAIN_EXECZ",
        "COROQ_GI_RESOLVE_LDS",
        "COROQ_WAVE64_EXACT",
        "COROQ_NATIVE_HALF",
        crate::host::ZERO_ORDER,
        vendor_profile::TRIAL_SWITCH,
    ];
    names.extend(
        [
            Lever::AmdHeapFirst,
            Lever::AmdKillExit,
            Lever::AmdFadeMask,
            Lever::AmdUavCoherence,
            Lever::AmdIntegrated,
            Lever::ArcTableAtomics,
            Lever::ArcPermBytes,
            Lever::ArcMedianBits,
            Lever::ArcTexelMax,
            Lever::ArcWideForms,
            Lever::ArcLastWaits,
            Lever::ArcAnyWidth,
            Lever::MeshConservative,
        ]
        .map(Lever::switch),
    );
    names
}

pub(crate) fn host_custom() -> bool {
    host_switches().iter().any(|name| std::env::var_os(name).is_some())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TranslationProfile {
    Nvidia,
    AmdRdna2,
    AmdRdna3,
    AmdRdna4,
    Intel,
    IntelXe2,
}

impl TranslationProfile {
    pub const ALL: [Self; 6] =
        [Self::Nvidia, Self::AmdRdna2, Self::AmdRdna3, Self::AmdRdna4, Self::Intel, Self::IntelXe2];

    pub fn name(self) -> &'static str {
        key::PROFILES[self as usize]
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    pub fn fixture(self) -> TranslatorPolicy {
        let (vendor_id, device_id, wave_lanes, doubles, native_half) = match self {
            Self::Nvidia => (vendor_profile::NVIDIA, 0x2484, (32, 32), true, false),
            Self::AmdRdna2 => (vendor_profile::AMD, 0x73df, (32, 64), true, true),
            Self::AmdRdna3 => (vendor_profile::AMD, 0x744c, (32, 64), true, true),
            Self::AmdRdna4 => (vendor_profile::AMD, 0x7550, (32, 64), true, true),
            Self::Intel => (vendor_profile::INTEL, 0x56a0, (8, 32), false, false),
            Self::IntelXe2 => (vendor_profile::INTEL, 0xe20b, (16, 32), true, false),
        };
        let typed_atomics64 = self != Self::Intel;
        let zeros_ordered = self == Self::Nvidia;
        TranslatorPolicy { vendor_id, device_id, wave_lanes, doubles, typed_atomics64, native_half, zeros_ordered, queries: true }
    }
}

static STAND_IN: OnceLock<TranslationProfile> = OnceLock::new();

pub fn stand_in_for(profile: TranslationProfile) -> Result<(), &'static str> {
    if STAND_IN.get().is_some() {
        return Err("a translation fixture is already active");
    }
    if !crate::host::without_device() {
        return Err("a host device was already requested");
    }
    STAND_IN.set(profile).map_err(|_| "a translation fixture is already active")?;
    crate::raytracing::structures::queries();
    profile.fixture().publish();
    stand_in_views();
    Ok(())
}

pub fn stand_in_views() {
    let views = view_heap_size();
    translator::set_view_heap_limit(views - 1);
    translator::set_view_title_limit(title_end(views));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::card_as::{Feature, SHEETS};

    #[test]
    fn supported_cards_follow_the_name_and_the_chip() {
        assert!(translation_supported(vendor_profile::NVIDIA, 0x2484, "NVIDIA GeForce RTX 3070"));
        assert!(translation_supported(vendor_profile::NVIDIA, 0x1b80, "NVIDIA GeForce GTX 1080"));
        assert!(!translation_supported(vendor_profile::NVIDIA, 0x1f97, "NVIDIA GeForce MX450"));
        assert!(translation_supported(vendor_profile::AMD, 0x73df, "AMD Radeon RX 6700 XT"));
        assert!(translation_supported(vendor_profile::AMD, 0x7550, "AMD Radeon RX 9070 XT"));
        assert!(translation_supported(vendor_profile::AMD, 0x731f, "AMD Radeon RX 5700 XT"));
        assert!(!translation_supported(vendor_profile::AMD, 0x67df, "Radeon RX 580 Series"));
        assert!(translation_supported(vendor_profile::INTEL, 0x56a0, "Intel(R) Arc(TM) A770 Graphics"));
        assert!(!translation_supported(vendor_profile::INTEL, 0x9a49, "Intel(R) Iris(R) Xe Graphics"));
        assert!(!translation_supported(0x1234, 0, "RTX"));
    }

    fn taken(card: TranslatorPolicy) -> (u32, u8, u8, u32, [bool; 2]) {
        let TranslatorPolicy { vendor_id, device_id, wave_lanes, doubles, typed_atomics64, .. } = card;
        let amd = amd::default_profile(vendor_id, device_id).key();
        let intel = intel::default_profile(vendor_id, amd != 0, typed_atomics64).key();
        (vendor_id, amd, intel, wave_lanes.1, [doubles, vendor_profile::mesh_conservative((vendor_id, device_id))])
    }

    #[test]
    fn every_supported_card_takes_the_programs_of_a_release_profile() {
        let mut met = [0; TranslationProfile::ALL.len()];
        for sheet in &SHEETS {
            let card = TranslatorPolicy {
                vendor_id: sheet.vendor,
                device_id: sheet.device,
                wave_lanes: (sheet.offer.waves[0], sheet.offer.waves[1]),
                doubles: sheet.offer.features.has(Feature::Doubles),
                typed_atomics64: sheet.offer.features.has(Feature::TypedAtomics),
                native_half: false,
                zeros_ordered: sheet.vendor == vendor_profile::NVIDIA,
                queries: true,
            };
            let own = TranslationProfile::ALL.into_iter().find(|p| taken(p.fixture()) == taken(card));
            assert_eq!(own.is_some(), translation_supported(card.vendor_id, card.device_id, sheet.name), "{}", sheet.word);
            if let Some(own) = own {
                met[own as usize] += 1;
            }
        }
        assert!(met.iter().all(|&cards| cards > 0), "a profile no card takes: {met:?}");
    }

    #[test]
    fn every_profile_has_its_table_name() {
        for profile in TranslationProfile::ALL {
            assert_eq!(TranslationProfile::parse(profile.name()), Some(profile));
        }
        assert_eq!(TranslationProfile::ALL.len(), key::PROFILES.len());
    }

    #[test]
    fn only_the_table_of_nvidia_expects_a_card_that_was_asked_how_it_orders_the_zeros() {
        for profile in TranslationProfile::ALL {
            assert_eq!(profile.fixture().zeros_ordered, profile == TranslationProfile::Nvidia, "{}", profile.name());
        }
        assert!(host_switches().contains(&"COROQ_NATIVE_ZERO_ORDER"));
    }

    #[test]
    fn only_the_table_of_rdna_3_has_the_wires_drawn_without_the_mode_the_title_asks_for() {
        for profile in TranslationProfile::ALL {
            let TranslatorPolicy { vendor_id, device_id, .. } = profile.fixture();
            let kept = vendor_profile::state_in(Lever::MeshConservative, None, (vendor_id, device_id), None);
            assert_eq!(kept, Some(profile != TranslationProfile::AmdRdna3), "{}", profile.name());
        }
        assert!(host_switches().contains(&"COROQ_MESH_CONSERVATIVE"));
    }
}
