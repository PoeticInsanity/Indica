// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::REPLACE_EXCLUDE_SWITCH;
use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
use crate::pipeline::shader_replace::{AMD_EXCLUDED, NVIDIA_EXCLUDED, excluded_on};

#[test]
fn an_arc_leaves_the_shadows_of_the_sun_to_the_titles_program_and_its_list_is_nothing_to_other_cards() {
    let left_out = |list: Option<&str>, card| {
        excluded_on(|name| list.filter(|_| name == REPLACE_EXCLUDE_SWITCH).map(str::to_owned), card)
    };
    for arc in [(INTEL, 0x56A0), (INTEL, 0x64A0), (INTEL, 0xE20B)] {
        assert_eq!(left_out(None, arc), ["191ecaed66eea3b1"]);
        assert!(left_out(Some(""), arc).is_empty());
        assert_eq!(left_out(Some("2561AF9577C47289"), arc), ["2561af9577c47289"]);
    }
    for (card, own) in [
        ((AMD, 0x7550), &AMD_EXCLUDED[..]),
        ((NVIDIA, 0x2C02), &NVIDIA_EXCLUDED[..]),
        ((NVIDIA, 0x2504), &[]),
    ] {
        for list in [None, Some(""), Some("2561af9577c47289")] {
            assert_eq!(left_out(list, card), own);
        }
    }
}
