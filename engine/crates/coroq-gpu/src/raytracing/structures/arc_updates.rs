// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::top_visibility::Pending;
use super::trace_preference::{ALLOW_UPDATE, PERFORM_UPDATE, PREFER_FAST_BUILD, PREFER_FAST_TRACE};
use crate::host::vendor_profile::{self, Lever};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Rules {
    fast_builds: bool,
    sent_sources: bool,
}

fn rules_for(value: Option<&str>, card: (u32, u32)) -> Rules {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("fast") => Rules { fast_builds: true, sent_sources: false },
        Some("sent") => Rules { fast_builds: false, sent_sources: true },
        _ => {
            let on = vendor_profile::state_on(Lever::ArcRtUpdates, value, card) == Some(true);
            Rules { fast_builds: on, sent_sources: on }
        }
    }
}

fn rules() -> Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    *RULES.get_or_init(|| {
        let switch = Lever::ArcRtUpdates.switch();
        let rules = rules_for(std::env::var(switch).ok().as_deref(), vendor_profile::card());
        tracing::info!(
            fast_builds = rules.fast_builds,
            sent_sources = rules.sent_sources,
            "host ray tracing: a bottom level the title updates is {}, and an update {} ({switch}: both on Intel cards, \
             0 neither, fast or sent one of the two, 1 both on any card)",
            if rules.fast_builds { "built for build speed" } else { "built as the title asks" },
            if rules.sent_sources {
                "starts from a structure of its own list or of a list already sent to the card, else it is a full build"
            } else {
                "starts from the latest structure recorded, on any list"
            }
        );
        rules
    })
}

pub(super) fn host_flags(top: bool, flags: u32) -> u32 {
    flags_by(rules(), top, flags)
}

fn flags_by(rules: Rules, top: bool, flags: u32) -> u32 {
    let updated = flags & (ALLOW_UPDATE | PERFORM_UPDATE) != 0;
    if rules.fast_builds && !top && updated && flags & PREFER_FAST_TRACE != 0 {
        (flags & !PREFER_FAST_TRACE) | PREFER_FAST_BUILD
    } else {
        flags
    }
}

pub(super) fn sent_sources() -> bool {
    rules().sent_sources
}

pub(super) fn starts_from(source: Option<&Pending>, list: Option<u64>) -> bool {
    source.zip(list).is_none_or(|(source, list)| source.seen_by(list))
}

static REBUILT: AtomicU64 = AtomicU64::new(0);

pub(super) fn rebuilt() {
    let n = REBUILT.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 || (n >= 256 && n.is_power_of_two()) {
        tracing::info!(
            "host ray tracing: {n} updates made full builds so far, their structure recorded on a list not sent yet \
             (COROQ_ARC_RT_UPDATES)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::trace_preference::{ALLOW_COMPACTION, MINIMIZE_MEMORY};
    use super::*;
    use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};

    const BOTH: Rules = Rules { fast_builds: true, sent_sources: true };
    const NEITHER: Rules = Rules { fast_builds: false, sent_sources: false };

    #[test]
    fn both_rules_are_intel_s_unless_a_switch_says_otherwise() {
        for card in [(INTEL, 0xe20b), (INTEL, 0x56a0), (AMD, 0x73bf), (AMD, 0x7550), (NVIDIA, 0x2c02), (0x1414, 0x8c)] {
            let usual = if card.0 == INTEL { BOTH } else { NEITHER };
            assert_eq!(rules_for(None, card), usual, "{card:x?}");
            assert_eq!(rules_for(Some("0"), card), NEITHER, "{card:x?}");
            assert_eq!(rules_for(Some(" 1 "), card), BOTH, "{card:x?}");
            assert_eq!(rules_for(Some("Fast"), card), Rules { fast_builds: true, sent_sources: false });
            assert_eq!(rules_for(Some("sent"), card), Rules { fast_builds: false, sent_sources: true });
        }
    }

    #[test]
    fn an_updated_bottom_level_is_built_and_updated_with_the_same_speed_flag() {
        let title = ALLOW_UPDATE | ALLOW_COMPACTION | PREFER_FAST_TRACE;
        let built = flags_by(BOTH, false, title);
        assert_eq!(built, ALLOW_UPDATE | ALLOW_COMPACTION | PREFER_FAST_BUILD);
        assert_eq!(flags_by(BOTH, false, title | PERFORM_UPDATE), built | PERFORM_UPDATE);
        assert_eq!(flags_by(BOTH, false, title | MINIMIZE_MEMORY), built | MINIMIZE_MEMORY);
        assert_eq!(flags_by(BOTH, false, built), built);
        for kept in [0, ALLOW_COMPACTION, PREFER_FAST_TRACE, PREFER_FAST_TRACE | ALLOW_COMPACTION, ALLOW_UPDATE] {
            assert_eq!(flags_by(BOTH, false, kept), kept, "{kept:#x}");
        }
        for flags in 0..0x40 {
            assert_eq!(flags_by(BOTH, true, flags), flags, "a top level");
            assert_eq!(flags_by(NEITHER, false, flags), flags, "the rule off");
        }
    }

    #[test]
    fn an_update_starts_from_its_own_list_or_from_one_sent_to_the_card() {
        let source = Pending::on_list(10);
        assert!(starts_from(Some(&source), Some(10)));
        assert!(!starts_from(Some(&source), Some(11)));
        assert!(!starts_from(Some(&source.clone()), Some(11)));
        assert!(starts_from(Some(&source), None), "the rule off");
        assert!(starts_from(None, Some(11)), "a structure of before the rule");
        source.clone().sent();
        assert!(starts_from(Some(&source), Some(11)), "every structure of the call is sent with its list");
    }
}
