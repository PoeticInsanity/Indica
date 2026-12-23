// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::IntelProfile;

#[cfg(test)]
mod medians;
#[cfg(test)]
mod texels;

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
}

#[cfg(test)]
pub(super) fn default_profile(vendor: u32, amd: bool, typed_atomics64: bool) -> IntelProfile {
    select(vendor, amd, Texels::described(typed_atomics64), |_| None)
}

fn select(vendor: u32, amd: bool, texels: Texels, value: impl Fn(&str) -> Option<String>) -> IntelProfile {
    let state = |lever: Lever| vendor_profile::state(lever, value(lever.switch()).as_deref(), vendor);
    IntelProfile::of(&[
        (IntelProfile::TABLE_ATOMICS, !amd && state(Lever::ArcTableAtomics) == Some(true)),
        (IntelProfile::PERM_BYTES, !amd && state(Lever::ArcPermBytes) == Some(true)),
        (IntelProfile::MEDIAN_BITS, !amd && state(Lever::ArcMedianBits) == Some(true)),
        (IntelProfile::TEXEL_MAX, !amd && state(Lever::ArcTexelMax).unwrap_or(texels.rewritten())),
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
