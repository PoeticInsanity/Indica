// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::IntelProfile;

#[cfg(test)]
mod medians;

pub(crate) fn configure(vendor: u32) {
    let amd = coroq_shader::emit::amd_profile().key() != 0;
    let profile = select(vendor, amd, |switch| std::env::var(switch).ok());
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
}

fn select(vendor: u32, amd: bool, value: impl Fn(&str) -> Option<String>) -> IntelProfile {
    let on = |lever: Lever| !amd && vendor_profile::state(lever, value(lever.switch()).as_deref(), vendor) == Some(true);
    IntelProfile::select(on(Lever::ArcTableAtomics), on(Lever::ArcPermBytes), on(Lever::ArcMedianBits))
}

pub(crate) fn table_atomics() -> bool {
    coroq_shader::emit::intel_profile().table_atomics()
}

#[test]
fn each_form_is_on_for_intel_cards_and_follows_its_switch() {
    let forms = |vendor, amd, value: Option<(&str, &str)>| {
        let profile = select(vendor, amd, |name| value.filter(|(switch, _)| *switch == name).map(|(_, v)| v.to_owned()));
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
