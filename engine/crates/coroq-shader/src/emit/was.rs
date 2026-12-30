// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

use super::bitcode::opt::{
    with_every_wait, with_every_zero_test, without_early_asks, without_ranges_by_bits, without_reductions,
};
use super::held_while;
use super::lower::relief;

pub type Digest = [u8; 32];

#[derive(Debug, Default)]
pub struct Before {
    pub digests: Vec<(Digest, Digest)>,
    pub amd: Option<u8>,
    pub rules: HashMap<u64, Digest>,
}

static BEFORE: OnceLock<Before> = OnceLock::new();

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
}

pub fn settle(before: Before) -> bool {
    BEFORE.set(before).is_ok()
}

pub fn held() -> bool {
    HELD.get()
}

pub fn before<T>(f: impl FnOnce() -> T) -> T {
    held_while(&HELD, f)
}

pub fn as_it_was<T>(f: impl FnOnce() -> T) -> T {
    let later = || without_ranges_by_bits(|| relief::without(f));
    before(|| without_early_asks(|| without_reductions(|| with_every_zero_test(|| with_every_wait(later)))))
}

pub fn digest(now: &Digest) -> Digest {
    if held() { then(BEFORE.get(), now) } else { *now }
}

pub fn digest_if_counted(now: &Digest) -> Option<Digest> {
    if held() { counted_then(BEFORE.get(), now) } else { Some(*now) }
}

pub fn amd(now: u8) -> u8 {
    if held() { BEFORE.get().and_then(|before| before.amd).unwrap_or(now) } else { now }
}

pub fn rules(program: impl FnOnce() -> u64, now: Digest) -> Digest {
    if held() { rules_then(BEFORE.get(), program, now) } else { now }
}

fn rules_then(before: Option<&Before>, program: impl FnOnce() -> u64, now: Digest) -> Digest {
    let rules = before.map(|before| &before.rules).filter(|rules| !rules.is_empty());
    rules.and_then(|rules| rules.get(&program()).copied()).unwrap_or(now)
}

fn then(before: Option<&Before>, now: &Digest) -> Digest {
    counted_then(before, now).unwrap_or(*now)
}

fn counted_then(before: Option<&Before>, now: &Digest) -> Option<Digest> {
    before?.digests.iter().find(|(digest, _)| digest == now).map(|&(_, then)| then)
}

#[cfg(test)]
mod tests {
    use super::super::bitcode::opt::own_lights::own_lights_on;
    use super::super::bitcode::opt::{by_bits, fewer_waits_on, reductions, with_needed_waits};
    use super::super::{
        IntelProfile, Vendor, profile, scalars_alike, takes_wide_forms, whole_zero_rule, with_intel_profile, with_whole_rule_kept,
    };
    use super::*;

    #[test]
    fn a_digest_is_the_one_before_only_within_the_scope() {
        let before = Before { digests: vec![([1; 32], [2; 32])], ..Before::default() };
        assert_eq!(then(Some(&before), &[1; 32]), [2; 32]);
        assert_eq!(then(Some(&before), &[3; 32]), [3; 32], "a digest that did not move");
        assert_eq!(then(None, &[1; 32]), [1; 32]);
        assert_eq!(counted_then(Some(&before), &[1; 32]), Some([2; 32]));
        assert_eq!(counted_then(Some(&before), &[3; 32]), None, "a digest the version before did not count");
        assert_eq!(digest(&[1; 32]), [1; 32]);
        assert_eq!(digest_if_counted(&[1; 32]), Some([1; 32]));
        assert!(!held());
        super::before(|| {
            assert!(held());
            assert_eq!(digest_if_counted(&[1; 32]), None);
        });
        assert!(!held());
    }

    #[test]
    fn the_rules_before_are_those_of_the_program_that_had_them() {
        let before = Before { rules: HashMap::from([(7, [2; 32])]), ..Before::default() };
        assert_eq!(rules_then(Some(&before), || 7, [1; 32]), [2; 32]);
        assert_eq!(rules_then(Some(&before), || 8, [1; 32]), [1; 32], "another program under the same rules now");
        assert_eq!(rules_then(Some(&Before::default()), || unreachable!(), [1; 32]), [1; 32], "nothing to look for");
        assert_eq!(rules_then(None, || unreachable!(), [1; 32]), [1; 32]);
        assert_eq!(rules(|| 7, [1; 32]), [1; 32]);
    }

    #[test]
    fn the_scope_ends_with_a_translation_that_panics() {
        let passes = || (fewer_waits_on(), own_lights_on(), by_bits());
        let now = || (held(), reductions(), scalars_alike(), whole_zero_rule(), passes());
        with_needed_waits(|| {
            let outside = now();
            assert!(fewer_waits_on());
            let made = std::panic::catch_unwind(|| as_it_was(|| -> u8 { panic!("a translation that stops") }));
            assert!(made.is_err());
            assert_eq!(now(), outside);
            as_it_was(|| assert_eq!(now(), (true, 0, false, false, (false, false, false))));
            assert_eq!(now(), outside);
        });
        assert!(!fewer_waits_on(), "every wait stays until the switch asks for less");
    }

    #[test]
    fn the_whole_rule_for_zeros_can_be_kept_alone() {
        let rules = || (held(), whole_zero_rule());
        assert_eq!(rules(), (false, true));
        assert_eq!(as_it_was(rules), (true, false));
        assert_eq!(with_whole_rule_kept(|| as_it_was(rules)), (true, true));
        assert_eq!(rules(), (false, true));
    }

    #[test]
    fn a_newer_intel_card_keeps_the_forms_it_had_before() {
        let vendor = profile::TEST_VENDOR.replace(Some(Vendor::Intel));
        with_intel_profile(IntelProfile::of(&[(IntelProfile::WIDE_FORMS, true)]), || {
            assert!(takes_wide_forms());
            as_it_was(|| assert!(!takes_wide_forms()));
        });
        profile::TEST_VENDOR.set(vendor);
    }
}
