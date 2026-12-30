// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::profile::TEST_VENDOR;
use super::super::{Vendor, was};
use super::{FORKS, KEEP, LEAST_SPARED, goes_on, least_spared, levels};

#[test]
fn trees_and_their_shadows_take_fewer_turns_on_a_geforce_and_elsewhere_when_asked_for() {
    let [keep, forks] = [KEEP, FORKS].map(|switch| std::env::var(switch).ok());
    for vendor in Vendor::ALL {
        let own = vendor == Vendor::Nvidia;
        for (said, on) in [(None, own), (Some(""), own), (Some("0"), false), (Some(" 0 "), false), (Some("1"), true)] {
            assert_eq!(goes_on(said, vendor), on, "{said:?} on {vendor:?}");
        }
        let before = TEST_VENDOR.replace(Some(vendor));
        let found = [(least_spared(), levels()), was::as_it_was(|| (least_spared(), levels()))];
        TEST_VENDOR.set(before);
        let now = (goes_on(keep.as_deref(), vendor).then_some(LEAST_SPARED), goes_on(forks.as_deref(), vendor));
        assert_eq!(found, [now, (None, false)], "{vendor:?}");
    }
}
