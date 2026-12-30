// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use coroq_hle::modules::graphics::d3d12x::offline::facts;
use coroq_shader::emit::key::unhex;

use super::version::vendor_of;

const RENEWED: &str = include_str!("renewed.txt");

pub(super) struct List(BTreeMap<u64, BTreeSet<String>>);

impl List {
    pub fn read(at: Option<&Path>) -> Result<List> {
        match at {
            Some(at) => List::parse(&std::fs::read_to_string(at).with_context(|| format!("reading {}", at.display()))?),
            None => List::parse(RENEWED),
        }
    }

    fn parse(text: &str) -> Result<List> {
        let mut list = BTreeMap::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let mut words = line.split_whitespace();
            let program = words.next().and_then(|word| unhex::<8>(word).ok()).with_context(|| format!("{line} names no program"))?;
            let profiles: BTreeSet<String> = words.map(str::to_owned).collect();
            for profile in &profiles {
                vendor_of(profile).with_context(|| format!("{line}: {profile}"))?;
            }
            if list.insert(u64::from_be_bytes(program), profiles).is_some() {
                bail!("{line} is there twice");
            }
        }
        Ok(List(list))
    }

    fn listed(&self, profile: &str) -> impl Iterator<Item = u64> {
        self.0.iter().filter(move |(_, only)| only.is_empty() || only.contains(profile)).map(|(&program, _)| program)
    }

    pub fn of(&self, profile: &str) -> Result<BTreeSet<u64>> {
        let ours = facts::by_hand(vendor_of(profile)?).into_iter().map(|ours| Ok(u64::from_str_radix(ours.program, 16)?));
        self.listed(profile).map(Ok).chain(ours).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::keep::wanted;
    use super::*;

    const NVIDIA: u32 = 0x10de;
    const AMD: u32 = 0x1002;
    const INTEL: u32 = 0x8086;

    #[test]
    fn the_list_names_each_program_once_for_all_cards_or_for_some() {
        let own = List::read(None).unwrap();
        let [nvidia, amd, xe2] = ["nvidia", "amd-rdna3", "intel-xe2"].map(|profile| own.listed(profile).collect::<Vec<_>>());
        assert!(nvidia == amd && nvidia.len() < xe2.len());
        let list = List::parse("1111111111111111\n\n2222222222222222 intel intel-xe2\n").unwrap();
        assert_eq!(list.listed("nvidia").collect::<Vec<_>>(), [0x1111_1111_1111_1111]);
        assert_eq!(list.listed("intel").collect::<Vec<_>>(), [0x1111_1111_1111_1111, 0x2222_2222_2222_2222]);
        for bad in ["1111\n", "1111111111111111 arc\n", "1111111111111111\n1111111111111111 intel\n"] {
            assert!(List::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_programs_of_our_own_are_made_again_on_the_cards_that_run_them() {
        let list = List::parse("1111111111111111\n2dc364df5d3278b8\n").unwrap();
        for (profile, vendor) in [("nvidia", NVIDIA), ("amd-rdna3", AMD), ("intel-xe2", INTEL)] {
            let mut expected: BTreeSet<String> = facts::by_hand(vendor).iter().map(|ours| ours.program.to_owned()).collect();
            assert_eq!(expected.contains("34fb51b8a0312e82"), vendor != INTEL, "{profile}");
            expected.extend(["1111111111111111".to_owned(), "2dc364df5d3278b8".to_owned()]);
            let again: Vec<String> = list.of(profile).unwrap().iter().map(|program| format!("{program:016x}")).collect();
            assert_eq!(again, Vec::from_iter(expected), "{profile}");
            assert_eq!(wanted(&[], &list, profile).unwrap(), BTreeSet::from_iter(again), "{profile}: their names are asked for");
        }
        assert!(list.of("arc").is_err());
    }
}
