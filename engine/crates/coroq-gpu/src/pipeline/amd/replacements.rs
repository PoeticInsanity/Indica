// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::REPLACE_EXCLUDED;
use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};
use crate::pipeline::shader_replace::{AMD_EXCLUDE_SWITCH, excluded_on};

#[test]
fn a_radeon_leaves_the_programs_of_its_list_to_the_title_and_other_cards_do_not_read_it() {
    let left_out = |list: Option<&str>, card| {
        excluded_on(|name| list.filter(|_| name == AMD_EXCLUDE_SWITCH).map(str::to_owned), card)
    };
    for radeon in [(AMD, 0x73BF), (AMD, 0x744C), (AMD, 0x7550), (AMD, 0x13C0)] {
        assert_eq!(left_out(None, radeon), ["191ecaed66eea3b1", "2561af9577c47289", "a1bf269d5b19f025"]);
        assert!(left_out(Some(""), radeon).is_empty());
        assert_eq!(left_out(Some("A1BF269D5B19F025"), radeon), ["a1bf269d5b19f025"]);
    }
    for card in [(NVIDIA, 0x2C02), (NVIDIA, 0x2504), (INTEL, 0xE20B), (INTEL, 0x56A0)] {
        let own = left_out(None, card);
        for list in ["", "2561af9577c47289"] {
            assert_eq!(left_out(Some(list), card), own);
        }
        assert!(REPLACE_EXCLUDED.iter().any(|program| !own.iter().any(|left| left == program)));
    }
}
