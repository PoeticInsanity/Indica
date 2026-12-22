// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::gfx10::{Fields, NULL, Operand};
use coroq_shader::ir::Program;
use coroq_shader::native::{RootParam, RootType};
use coroq_shader::resource::{Resources, Role, Source, track};
use coroq_shader::{Container, FourCC, structure};

use crate::host::FastMap;

const WORDS_MOST: u32 = 4096;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Mask {
    words: Vec<u64>,
    pub(super) computed: bool,
}

impl Mask {
    pub(super) fn every() -> Mask {
        Mask { words: Vec::new(), computed: true }
    }

    #[cfg(test)]
    pub(super) fn of(words: &[u32], computed: bool) -> Mask {
        let mut mask = Mask { words: Vec::new(), computed };
        words.iter().for_each(|&k| mask.add(k, 1));
        mask
    }

    fn add(&mut self, first: u32, count: u32) {
        for k in first..first.saturating_add(count).min(WORDS_MOST) {
            let at = k as usize / 64;
            if self.words.len() <= at {
                self.words.resize(at + 1, 0);
            }
            self.words[at] |= 1 << (k % 64);
        }
    }

    pub(super) fn has(&self, k: usize) -> bool {
        self.words.get(k / 64).is_some_and(|w| w & 1 << (k % 64) != 0)
    }

    pub(super) fn meets(&self, words: &[u64]) -> bool {
        self.words.iter().zip(words).any(|(a, b)| a & b != 0)
    }

    pub(super) fn is_none(&self) -> bool {
        !self.computed && self.words.is_empty()
    }

    pub(super) fn merge(&mut self, other: &Option<Mask>) {
        let Some(other) = other else { return };
        if self.words.len() < other.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (a, b) in self.words.iter_mut().zip(&other.words) {
            *a |= b;
        }
        self.computed |= other.computed;
    }
}

#[derive(Default)]
pub(super) struct Reads {
    entries: FastMap<(u8, u32), Mask>,
    views: FastMap<u8, Mask>,
    whole: Vec<u8>,
    unknown: bool,
}

impl Reads {
    pub(super) fn of(container: &[u8]) -> Reads {
        let mut out = Reads::default();
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| out.read(container)));
        out.unknown = !matches!(read, Ok(Some(())));
        out
    }

    fn read(&mut self, container: &[u8]) -> Option<()> {
        let c = Container::parse(container).ok()?;
        for native in coroq_shader::native_programs(c.part(FourCC::DXIL)?.data).ok()? {
            let p = coroq_shader::spill::build(&native).ok()?;
            let st = structure::structure(&p).ok();
            let res = track(&p, &native.layout, native.stage, st.as_ref()).ok()?;
            self.add(&p, &native.layout, &res);
        }
        Some(())
    }

    fn add(&mut self, p: &Program, layout: &[RootParam], res: &Resources) {
        for d in res.descriptors.iter().filter(|d| d.role == Role::Resource) {
            let inst = &p.blocks[d.site.0].insts[d.site.1];
            let range = match &inst.fields {
                Fields::Smem { data: Some(Operand::Scalar { dwords, .. }), offset, soffset: Operand::Scalar { code: NULL, .. }, .. } => {
                    u32::try_from(*offset).ok().map(|at| (at / 4, u32::from(*dwords)))
                }
                Fields::Smem { .. } | Fields::Buffer { .. } => None,
                _ => continue,
            };
            for leaf in d.source.leaves() {
                match leaf {
                    Source::Loaded { load, first } => {
                        let Some((_, at)) = res.scalar.iter().find(|s| s.0 == *load) else { continue };
                        let Some(param) = layout.get(at.param).filter(|p| p.root == RootType::Table) else { continue };
                        if at.dynamic.is_some() {
                            self.whole.push(param.slot);
                        } else {
                            let entry = (at.offset / 4 + u32::from(*first)) / 8;
                            note(self.entries.entry((param.slot, entry)).or_default(), range);
                        }
                    }
                    Source::Built { address, .. } => {
                        if let Some(param) = layout.get(address.param).filter(|p| p.root == RootType::Descriptor) {
                            let range = range.map(|(at, n)| (at + address.offset / 4, n));
                            note(self.views.entry(param.slot).or_default(), range);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn entry(&self, slot: u8, entry: u32) -> Option<Mask> {
        self.known(self.entries.get(&(slot, entry)), self.whole.contains(&slot))
    }

    pub(super) fn view(&self, slot: u8) -> Option<Mask> {
        self.known(self.views.get(&slot), false)
    }

    fn known(&self, mask: Option<&Mask>, computed: bool) -> Option<Mask> {
        match mask.cloned() {
            Some(mask) => Some(Mask { computed: mask.computed || computed || self.unknown, ..mask }),
            None => (computed || self.unknown).then(Mask::every),
        }
    }
}

fn note(mask: &mut Mask, range: Option<(u32, u32)>) {
    match range {
        Some((at, n)) => mask.add(at, n),
        None => mask.computed = true,
    }
}

#[cfg(test)]
mod tests {
    use coroq_shader::native::HwStage;

    use super::*;

    const S_ENDPGM: u32 = 0xBF81_0000;

    fn reads(words: &[u32]) -> Reads {
        let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let p = coroq_shader::ir::build(&code, true, 64).unwrap();
        let table = RootParam { root: RootType::Table, table_offset_dwords: 0, sgprs: 1, base_register: 0, user_data: 9, slot: 9 };
        let res = track(&p, std::slice::from_ref(&table), HwStage::Ps, None).unwrap();
        let mut out = Reads::default();
        out.add(&p, &[table], &res);
        out
    }

    fn words(mask: &Mask) -> Vec<usize> {
        (0..256).filter(|&k| mask.has(k)).collect()
    }

    #[test]
    fn a_program_names_the_constants_it_reads_one_by_one() {
        let table = [0xBE82_0309, 0xBE83_0380];
        let view = |entry: u32| [0xF408_0001, 0xFA00_0000 | entry * 32];
        let load = |dwords_log: u32, at: u32| [0xF420_0100 | dwords_log << 18, 0xFA00_0000 | at];
        let mut code = table.to_vec();
        code.extend(view(3));
        code.extend(load(0, 0x44));
        code.extend(load(2, 0x110));
        code.push(S_ENDPGM);
        let out = reads(&code);
        let mask = out.entry(9, 3).unwrap();
        assert_eq!(words(&mask), [0x11, 0x44, 0x45, 0x46, 0x47]);
        assert!(!mask.computed);
        assert_eq!((out.entry(9, 4), out.view(9)), (None, None));
    }

    #[test]
    fn a_program_that_does_not_decode_is_taken_to_read_all() {
        let out = Reads::of(&[1, 2, 3]);
        assert_eq!((out.entry(1, 2), out.view(3)), (Some(Mask::every()), Some(Mask::every())));
    }

    #[test]
    fn two_stages_read_what_either_reads() {
        let mut a = Mask::default();
        a.add(3, 2);
        let mut b = Mask::default();
        b.add(130, 1);
        a.merge(&None);
        a.merge(&Some(b));
        assert_eq!(words(&a), [3, 4, 130]);
        assert!(a.meets(&[1 << 4]) && !a.meets(&[1 << 9]) && !a.computed);
        a.merge(&Some(Mask::every()));
        assert!(a.computed && a.has(4) && !a.is_none() && Mask::default().is_none());
    }
}
