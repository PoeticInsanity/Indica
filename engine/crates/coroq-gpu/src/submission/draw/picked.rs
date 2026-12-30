// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::hash_map::Entry as Place;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use coroq_shader::ir::Program;
use coroq_shader::native::RootParam;
use coroq_shader::resource::{BvhNodes, Resources, Role, Site, Source, track};
use coroq_shader::{Container, FourCC, RootType, structure};

use super::reach::{Unread, takes_writes};
use super::{Root, State};
use crate::host::FastMap;
use crate::pipeline::Shader;
use crate::pipeline::host::{Stage, TablePlan};
use crate::submission::descriptor::View;

type Entry = (u8, u32, bool);
type Named = Result<Arc<[Entry]>, Unread>;
type Study = Box<dyn FnOnce() -> Named + Send>;

impl State {
    pub(super) fn picked_views(
        &self,
        stage: &Stage,
        compute: bool,
        mut each: impl FnMut(u64, &View) -> Result<(), Unread>,
    ) -> Result<bool, Unread> {
        let mut more = false;
        for &(slot, entry, written) in named(&stage.shader)?.iter() {
            let told = stage.plan.tables.iter().any(|plan| plan.slot == slot && names(plan, entry));
            if told && !written {
                continue;
            }
            let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(slot)) else {
                return Err(Unread::NoTable);
            };
            let place = table + u64::from(entry) * 32;
            let view = crate::submission::descriptor::view(place).ok_or(Unread::NoView)?;
            if written && !takes_writes(&view) {
                return Err(Unread::WrittenAsRead);
            }
            if !told {
                each(place, &view)?;
                more = true;
            }
        }
        Ok(more)
    }
}

fn names(plan: &TablePlan, entry: u32) -> bool {
    let has = |bits: &[u64]| bits.get(entry as usize / 64).is_some_and(|word| word & 1 << (entry % 64) != 0);
    has(&plan.named_bits) || has(&plan.slot_bits)
}

fn named(shader: &Arc<Shader>) -> Named {
    let program = crate::host::middle::hashed(&shader.hash).ok_or(Unread::FromTheHeap)?;
    named_by(program, || {
        let shader = shader.clone();
        Box::new(move || entries(shader.title_container()))
    })
}

fn named_by(program: u64, study: impl FnOnce() -> Study) -> Named {
    thread_local! {
        static SEEN: RefCell<FastMap<u64, Named>> = RefCell::default();
    }
    SEEN.with_borrow_mut(|seen| {
        if let Some(named) = seen.get(&program) {
            return named.clone();
        }
        let there = known().get(&program).cloned();
        let named = there.unwrap_or_else(|| ask(program, study()));
        if named != Err(Unread::NotStudied) {
            seen.insert(program, named.clone());
        }
        named
    })
}

fn known() -> MutexGuard<'static, FastMap<u64, Named>> {
    static KNOWN: OnceLock<Mutex<FastMap<u64, Named>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(super) fn studied_for_test(program: u64, views: &[Entry]) {
    known().insert(program, Ok(views.into()));
}

fn ask(program: u64, study: Study) -> Named {
    static ASKED: OnceLock<Option<Sender<(u64, Study)>>> = OnceLock::new();
    match known().entry(program) {
        Place::Occupied(there) => return there.get().clone(),
        Place::Vacant(free) => free.insert(Err(Unread::NotStudied)),
    };
    let asked = ASKED.get_or_init(|| {
        let (asked, wanted) = channel::<(u64, Study)>();
        let studies = move || {
            for (program, study) in wanted {
                let named = study();
                known().insert(program, named);
            }
        };
        std::thread::Builder::new().name("what programs read".into()).spawn(studies).ok().map(|_| asked)
    });
    if let Some(asked) = asked {
        let _ = asked.send((program, study));
    }
    Err(Unread::NotStudied)
}

fn entries(container: &[u8]) -> Named {
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut out = Vec::new();
        let container = Container::parse(container).ok()?;
        for native in coroq_shader::native_programs(container.part(FourCC::DXIL)?.data).ok()? {
            let program = coroq_shader::spill::build(&native).ok()?;
            let lanes = structure::structure(&program).ok();
            let found = track(&program, &native.layout, native.stage, lanes.as_ref()).ok()?;
            if let Err(why) = add(&program, &native.layout, &found, &mut out) {
                return Some(Err(why));
            }
        }
        Some(Ok(out))
    }));
    let mut out: Vec<Entry> = read.ok().flatten().ok_or(Unread::FromTheHeap)??;
    out.sort_unstable_by_key(|&(slot, entry, written)| (slot, entry, !written));
    out.dedup_by_key(|&mut (slot, entry, _)| (slot, entry));
    Ok(out.into())
}

fn writes(program: &Program, (block, at): Site) -> bool {
    let name = program.blocks[block].insts[at].name();
    name.contains("store") || name.contains("atomic")
}

fn add(program: &Program, layout: &[RootParam], found: &Resources, out: &mut Vec<Entry>) -> Result<(), Unread> {
    if layout.iter().any(|parameter| matches!(parameter.root, RootType::ResourceHeap | RootType::Other(_))) {
        return Err(Unread::FromTheHeap);
    }
    if found.bvh.iter().any(|(_, nodes)| matches!(nodes, BvhNodes::Memory { .. })) {
        return Err(Unread::Structures);
    }
    for descriptor in found.descriptors.iter().filter(|descriptor| descriptor.role == Role::Resource) {
        let alone = matches!(descriptor.source, Source::Loaded { .. });
        let written = writes(program, descriptor.site);
        for leaf in descriptor.source.leaves() {
            match leaf {
                Source::Loaded { load, first } => {
                    let (_, at) = found.scalar.iter().find(|(site, _)| site == load).ok_or(Unread::AnyEntry)?;
                    let table = layout.get(at.param).filter(|root| root.root == RootType::Table).ok_or(Unread::ByAddress)?;
                    let byte = at.offset.wrapping_add(u32::from(*first) * 4);
                    if at.dynamic.is_none() {
                        out.push((table.slot, byte / 32, written));
                    } else if !alone
                        || !found.root_indexed_views.iter().any(|view| view.table_slot == table.slot && view.byte_offset == byte)
                    {
                        return Err(Unread::AnyEntry);
                    }
                }
                Source::Built { address, .. } => {
                    let root = layout.get(address.param).filter(|root| root.root == RootType::Descriptor);
                    if root.is_none() || address.dynamic.is_some() {
                        return Err(Unread::ByAddress);
                    }
                }
                Source::Constant(words) => {
                    if words.first().is_some_and(|low| *low != 0) || words.get(1).is_some_and(|high| high & 0xffff != 0) {
                        return Err(Unread::ByAddress);
                    }
                }
                _ => return Err(Unread::FromTheHeap),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use coroq_shader::native::HwStage;

    use super::*;

    const S_ENDPGM: u32 = 0xBF81_0000;

    fn read(words: &[u32], roots: &[RootType]) -> Result<Vec<Entry>, Unread> {
        let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let program = coroq_shader::ir::build(&code, true, 64).unwrap();
        let parameter = |(k, &root): (usize, &RootType)| RootParam {
            root,
            table_offset_dwords: 0,
            sgprs: 1,
            base_register: 0,
            user_data: 9 + k as u8,
            slot: 9 + k as u8,
        };
        let layout: Vec<_> = roots.iter().enumerate().map(parameter).collect();
        let found = track(&program, &layout, HwStage::Ps, None).unwrap();
        let mut out = Vec::new();
        add(&program, &layout, &found, &mut out).map(|()| out)
    }

    fn table() -> Vec<u32> {
        vec![0xBE82_0309, 0xBE83_0380]
    }

    fn view(entry: u32) -> [u32; 2] {
        [0xF408_0101, 0xFA00_0000 | entry * 32]
    }

    fn constant() -> [u32; 2] {
        [0xF420_0302, 0xFA00_0044]
    }

    #[test]
    fn constants_taken_further_down_a_table_are_named() {
        let mut code = table();
        for entry in [3, 41] {
            code.extend(view(entry));
            code.extend(constant());
        }
        code.push(S_ENDPGM);
        assert_eq!(read(&code, &[RootType::Table]), Ok(vec![(9, 3, false), (9, 41, false)]));
    }

    #[test]
    fn a_view_a_program_writes_through_is_told_from_one_it_reads() {
        const STORE_A_DWORD: [u32; 2] = [0xE070_0000, 0x8001_0000];
        let mut code = table();
        code.extend(view(3));
        code.extend(constant());
        code.extend(view(41));
        code.extend(STORE_A_DWORD);
        code.push(S_ENDPGM);
        assert_eq!(read(&code, &[RootType::Table]), Ok(vec![(9, 3, false), (9, 41, true)]));
    }

    #[test]
    fn a_program_that_takes_views_from_the_heap_or_does_not_decode_stays_unknown() {
        let mut code = table();
        code.extend(view(3));
        code.extend(constant());
        code.push(S_ENDPGM);
        assert_eq!(read(&code, &[RootType::Table, RootType::ResourceHeap]), Err(Unread::FromTheHeap));
        assert_eq!(entries(&[1, 2, 3]), Err(Unread::FromTheHeap));
    }

    #[test]
    fn a_program_is_unknown_until_it_has_been_studied_once() {
        const PROGRAM: u64 = 0x51ed;
        let study = || -> Study { Box::new(|| Ok(vec![(9, 3, false)].into())) };
        assert_eq!(named_by(PROGRAM, study), Err(Unread::NotStudied));
        let since = std::time::Instant::now();
        while named_by(PROGRAM, study).is_err() {
            assert!(since.elapsed().as_secs() < 30, "never studied");
            std::thread::yield_now();
        }
        assert_eq!(named_by(PROGRAM, || panic!("asked for again")).as_deref(), Ok(&[(9, 3, false)][..]));
        assert_eq!(ask(PROGRAM, Box::new(|| panic!("studied again"))).as_deref(), Ok(&[(9, 3, false)][..]));
    }

    #[test]
    fn a_view_taken_at_a_place_worked_out_stays_unknown() {
        let mut code = table();
        code.extend([0xF408_0101, 20 << 25]);
        code.extend(constant());
        code.push(S_ENDPGM);
        assert_eq!(read(&code, &[RootType::Table]), Err(Unread::AnyEntry));
    }
}
