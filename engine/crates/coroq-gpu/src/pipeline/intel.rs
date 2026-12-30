// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::IntelProfile;

#[cfg(test)]
mod medians;
#[cfg(test)]
mod replacements;
#[cfg(test)]
mod texels;

pub(super) const REPLACE_EXCLUDE_SWITCH: &str = "COROQ_INTEL_REPLACE_EXCLUDE";

pub(super) const REPLACE_EXCLUDED: [&str; 1] = ["191ecaed66eea3b1"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Texels {
    pub(crate) typed_atomics64: bool,
    pub(crate) ordered_views: bool,
    pub(crate) typed_reads: bool,
}

impl Texels {
    fn described(typed_atomics64: bool) -> Self {
        Self { typed_atomics64, ordered_views: true, typed_reads: true }
    }

    fn rewritten(self) -> bool {
        !self.typed_atomics64 && self.ordered_views && self.typed_reads
    }
}

pub(crate) fn configure(vendor: u32, typed_atomics64: bool) {
    configure_as(vendor, Texels::described(typed_atomics64));
}

pub(crate) fn configure_as(vendor: u32, texels: Texels) {
    let amd = coroq_shader::emit::amd_profile().key() != 0;
    let profile = select(vendor, amd, texels, |switch| std::env::var(switch).ok());
    coroq_shader::emit::set_intel_profile(profile);
    tracing::info!(
        target: "coroq_gpu::host",
        table_atomics = profile.table_atomics(),
        vendor = format_args!("{vendor:#06x}"),
        amd_dialect = amd,
        "Arc table atomics: buffer atomics through views of 32-bit integers typed, translations of their own \
         (COROQ_ARC_TABLE_ATOMICS: auto on Intel cards, 0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        perm_bytes = profile.perm_bytes(),
        "Arc byte permutes: constant byte permutes taken a byte at a time, which the Intel compiler cannot turn \
         into its faulty byte swap (COROQ_ARC_PERM_BYTES: auto on Intel cards, 0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        median_bits = profile.median_bits(),
        "Arc medians: the median of three numbers picks its answer for a value that is not a number as bits, which the \
         Intel compiler cannot fold away (COROQ_ARC_MEDIAN_BITS: auto on Intel cards, 0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        texel_max = profile.texel_max(),
        typed_atomics64 = texels.typed_atomics64,
        ordered_views = texels.ordered_views,
        reads_r32g32_uint = texels.typed_reads,
        "Arc texel maxima: the larger of a 64-bit value and a texel is kept with a read, a comparison and a write, in \
         order in a pixel program and looked at again in a compute program (COROQ_ARC_TEXEL_MAX: auto on Intel cards \
         without 64-bit atomics on textures that have ordered views and read R32G32_UINT through a view for writes; \
         0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        wide_forms = profile.wide_forms(),
        wide_light = profile.wide_light(),
        "Arc wide forms: fourteen heavy compute shaders branch for a whole wave at once, as on other cards, and are not \
         made of two lanes in one (COROQ_ARC_WIDE_FORMS: off until a card has timed them; 1 takes them on cards with \
         64-bit atomics on textures, those of the B series and the Arc 140V among Intel's, and for the bounced light \
         alone on the A series)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        last_waits = profile.last_waits(),
        "Arc last waits: a wave with nothing left to do still answers the waits of its group before it ends \
         (COROQ_ARC_LAST_WAITS: auto on Intel cards without 64-bit atomics on textures, those before the second \
         generation of Xe; 0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        any_width = profile.any_width(),
        "Arc waves of any width: in the gathers of the fog's light the card picks how many lanes run together, instead \
         of 32 (COROQ_ARC_ANY_WIDTH: off until a card has timed it; 1 on, for the cards of the A series, which have few \
         registers for each lane at 32)"
    );
}

#[cfg(test)]
pub(super) fn default_profile(vendor: u32, amd: bool, typed_atomics64: bool) -> IntelProfile {
    select(vendor, amd, Texels::described(typed_atomics64), |_| None)
}

fn select(vendor: u32, amd: bool, texels: Texels, value: impl Fn(&str) -> Option<String>) -> IntelProfile {
    let state = |lever: Lever| vendor_profile::state(lever, value(lever.switch()).as_deref(), vendor);
    let wide = !amd && state(Lever::ArcWideForms) == Some(true);
    IntelProfile::of(&[
        (IntelProfile::TABLE_ATOMICS, !amd && state(Lever::ArcTableAtomics) == Some(true)),
        (IntelProfile::PERM_BYTES, !amd && state(Lever::ArcPermBytes) == Some(true)),
        (IntelProfile::MEDIAN_BITS, !amd && state(Lever::ArcMedianBits) == Some(true)),
        (IntelProfile::TEXEL_MAX, !amd && state(Lever::ArcTexelMax).unwrap_or(texels.rewritten())),
        (IntelProfile::WIDE_FORMS, wide && texels.typed_atomics64),
        (IntelProfile::WIDE_LIGHT, wide && !texels.typed_atomics64),
        (IntelProfile::LAST_WAITS, !amd && state(Lever::ArcLastWaits).unwrap_or(!texels.typed_atomics64)),
        (IntelProfile::ANY_WIDTH, !amd && state(Lever::ArcAnyWidth) == Some(true)),
    ])
}

pub(crate) fn table_atomics() -> bool {
    coroq_shader::emit::intel_profile().table_atomics()
}

#[test]
fn each_form_is_on_for_intel_cards_and_follows_its_switch() {
    let forms = |vendor, amd, value: Option<(&str, &str)>| {
        let texels = Texels::described(true);
        let profile = select(vendor, amd, texels, |name| value.filter(|(switch, _)| *switch == name).map(|(_, v)| v.to_owned()));
        [profile.table_atomics(), profile.perm_bytes(), profile.median_bits()]
    };
    assert_eq!(forms(vendor_profile::INTEL, false, None), [true; 3]);
    assert_eq!(forms(vendor_profile::NVIDIA, false, None), [false; 3]);
    assert_eq!(forms(vendor_profile::AMD, true, None), [false; 3]);
    for (n, lever) in [Lever::ArcTableAtomics, Lever::ArcPermBytes, Lever::ArcMedianBits].into_iter().enumerate() {
        let off = forms(vendor_profile::INTEL, false, Some((lever.switch(), "0")));
        assert_eq!(off, [n != 0, n != 1, n != 2]);
        let on = forms(vendor_profile::NVIDIA, false, Some((lever.switch(), "1")));
        assert_eq!(on, [n == 0, n == 1, n == 2]);
        assert_eq!(forms(vendor_profile::AMD, true, Some((lever.switch(), "1"))), [false; 3], "never with AMD's forms");
    }
}

#[test]
fn texel_maxima_are_rewritten_where_the_card_has_no_such_atomics() {
    let on = |vendor, texels, value: Option<&str>| {
        select(vendor, false, texels, |name| value.filter(|_| name == Lever::ArcTexelMax.switch()).map(str::to_owned))
            .texel_max()
    };
    let [without, with] = [false, true].map(Texels::described);
    assert!(on(vendor_profile::INTEL, without, None), "an Arc of the A series");
    assert!(!on(vendor_profile::INTEL, with, None), "an Arc of the B series, or Intel's own emulation asked for");
    assert!(!on(vendor_profile::NVIDIA, without, None));
    assert!(!on(vendor_profile::INTEL, without, Some("0")));
    assert!(on(vendor_profile::NVIDIA, with, Some("1")));
    for lacks in [Texels { ordered_views: false, ..without }, Texels { typed_reads: false, ..without }] {
        assert!(!on(vendor_profile::INTEL, lacks, None), "{lacks:?}: refused as before");
        assert!(on(vendor_profile::INTEL, lacks, Some("1")), "{lacks:?}");
    }
}

#[test]
fn asked_for_the_newer_cards_take_the_forms_of_a_whole_wave_and_the_older_ones_the_bounced_light() {
    let on = |vendor, typed_atomics64, value: Option<&str>| {
        let profile = select(vendor, vendor == vendor_profile::AMD, Texels::described(typed_atomics64), |name| {
            value.filter(|_| name == Lever::ArcWideForms.switch()).map(str::to_owned)
        });
        [profile.wide_forms(), profile.wide_light()]
    };
    assert_eq!(on(vendor_profile::INTEL, true, Some("1")), [true, false], "an Arc of the B series");
    assert_eq!(on(vendor_profile::INTEL, false, Some("1")), [false, true], "an Arc of the A series");
    for typed_atomics64 in [false, true] {
        for vendor in [vendor_profile::INTEL, vendor_profile::NVIDIA, vendor_profile::AMD] {
            assert_eq!(on(vendor, typed_atomics64, None), [false, false], "{vendor:#x}: no card has timed them");
            assert_eq!(on(vendor, typed_atomics64, Some("0")), [false, false]);
        }
        assert_eq!(on(vendor_profile::AMD, typed_atomics64, Some("1")), [false, false], "never with AMD's forms");
    }
}

#[test]
fn the_forms_of_the_older_cards_follow_their_switches() {
    let forms: [(Lever, bool, fn(IntelProfile) -> bool); 2] =
        [(Lever::ArcLastWaits, true, IntelProfile::last_waits), (Lever::ArcAnyWidth, false, IntelProfile::any_width)];
    for (lever, unasked, form) in forms {
        let on = |vendor, typed_atomics64, value: Option<&str>| {
            let named = |name: &str| value.filter(|_| name == lever.switch()).map(str::to_owned);
            form(select(vendor, vendor == vendor_profile::AMD, Texels::described(typed_atomics64), named))
        };
        assert_eq!(on(vendor_profile::INTEL, false, None), unasked, "an Arc of the A series, {}", lever.switch());
        assert!(!on(vendor_profile::INTEL, true, None), "an Arc of the B series");
        for typed_atomics64 in [false, true] {
            assert!(!on(vendor_profile::INTEL, typed_atomics64, Some("0")));
            assert!(on(vendor_profile::INTEL, typed_atomics64, Some("1")));
            assert!(!on(vendor_profile::NVIDIA, typed_atomics64, None));
            assert!(!on(vendor_profile::AMD, typed_atomics64, None));
        }
    }
}
