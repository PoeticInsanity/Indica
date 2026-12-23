// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::textures::events::HANDLE_KIND;
use crate::textures::events::recorded::{Known, made, name, paired, unpaired};

pub(crate) const ROW: usize = 20;

const LOADED: u64 = 1 << 32;
const TOLD: u64 = 1 << 33;
const FIELD: u64 = 1 << 34;
const CPU_READ: u64 = 1 << 35;
const SHOWN: u64 = 1 << 36;
const IN_PLACE: u64 = 1 << 37;

pub(super) fn viewed(slot: u64, resource: &[u32; 14], desc: &[u32; 16]) {
    if crate::tape::taking() {
        let bytes: Vec<u8> = resource.iter().chain(desc).flat_map(|w| w.to_le_bytes()).collect();
        let words = [slot, crate::submission::descriptor::record_words(slot)];
        crate::tape::note(crate::tape::Hook::HandleView, &words, &[(0, &bytes)]);
    }
}

pub(crate) fn viewed_again(slot: u64, bytes: *const u8) {
    unsafe { view(bytes.cast(), bytes.add(size_of::<[u32; 14]>()).cast(), slot) };
}

pub(crate) fn rows() -> (Vec<u64>, Vec<Arc<Hosted>>) {
    with_mips_read(|m| {
        let (mut words, mut textures) = (Vec::with_capacity(m.slots.len() * ROW), Vec::new());
        for (index, slot) in m.slots.iter().enumerate() {
            let Some(r) = &slot.record else { continue };
            let flag = |is: bool, bit: u64| if is { bit } else { 0 };
            let loaded = r.loaded.as_deref();
            let flags = flag(loaded.is_some(), LOADED)
                | flag(loaded.is_some_and(|l| l.told), TOLD)
                | flag(loaded.is_some_and(|l| l.field), FIELD)
                | flag(r.range.cpu_read, CPU_READ)
                | flag(r.shown.is_some(), SHOWN)
                | flag(r.range.kind == Kind::InPlace, IN_PLACE);
            let first = r.shown.as_ref().map_or(r.range.first, |s| s.0);
            let hosted = r.shown.as_ref().map_or(0, |s| name(&s.2));
            words.extend([
                handle_of(index as u32, slot.generation),
                hosted,
                u64::from(first) | flags,
                r.range.size,
                r.range.texinfo as u64,
                loaded.map_or(0, |l| u64::from(l.objects)),
            ]);
            words.extend(paired(&r.key));
            words.extend(paired(&r.range.desc));
            textures.extend(r.shown.as_ref().map(|s| s.2.clone()));
        }
        (words, textures)
    })
}

pub(crate) fn textures(words: &[u64], known: &mut Known) -> usize {
    let mut lost = 0;
    for row in words.as_chunks::<ROW>().0 {
        let [handle, named, of, ..] = *row;
        if of & SHOWN == 0 || known.contains_key(&named) {
            continue;
        }
        match made(&unpaired(&row[6..13]), of as u32, handle, of & LOADED != 0, HANDLE_KIND) {
            Some(hosted) => drop(known.insert(named, hosted)),
            None => lost += 1,
        }
    }
    lost
}

pub(crate) fn left(words: &[u64]) -> usize {
    let standing: std::collections::BTreeSet<u64> = words.as_chunks::<ROW>().0.iter().map(|row| row[0]).collect();
    with_mips(|m| {
        let mut gone = 0;
        for (index, slot) in m.slots.iter_mut().enumerate() {
            if slot.record.is_some() && !standing.contains(&handle_of(index as u32, slot.generation)) {
                slot.record = None;
                m.free.push_back(index as u32);
                gone += 1;
            }
        }
        gone
    })
}

pub(crate) fn stand(words: &[u64], known: &Known) -> [usize; 3] {
    let mut stood = [0; 3];
    with_mips(|m| {
        for row in words.as_chunks::<ROW>().0 {
            let [handle, named, of, size, texinfo, ..] = *row;
            let Some((index, generation)) = parts(handle) else { continue };
            while m.slots.len() <= index as usize {
                m.slots.push(Slot { generation: 1, record: None });
            }
            stood[0] += 1;
            let (key, desc, first) = (unpaired(&row[6..13]), unpaired(&row[13..20]), of as u32);
            let hosted = if of & SHOWN != 0 { known.get(&named).cloned() } else { None };
            let slot = &m.slots[index as usize];
            let same = slot.generation == generation
                && slot.record.as_ref().is_some_and(|r| {
                    let shown = r.shown.as_ref().map(|s| (s.0, name(&s.2)));
                    r.key == key && shown == hosted.as_ref().map(|hosted| (first, name(hosted)))
                });
            if same {
                continue;
            }
            stood[1] += 1;
            let objects = slot.record.as_ref().filter(|_| slot.generation == generation);
            let objects = objects.and_then(|r| r.loaded.as_deref()).map_or(0, |l| l.objects);
            let shape = if of & SHOWN != 0 { crate::textures::events::handle_shape(&key, first) } else { None };
            let shown = shape.zip(hosted).map(|(shape, hosted)| (first, shape, hosted));
            stood[2] += usize::from(of & SHOWN != 0 && shown.is_none());
            let loading = Loading {
                field: of & FIELD != 0,
                told: of & TOLD != 0,
                objects,
                row_prefix: None,
                unsent: None,
                sent: true,
            };
            let range = Range {
                kind: if of & IN_PLACE != 0 { Kind::InPlace } else { Kind::Whole },
                texinfo: texinfo as usize,
                class: 0,
                desc,
                first,
                size,
                cpu_read: of & CPU_READ != 0,
                shifted: false,
                content: None,
            };
            let record = Record {
                range,
                key,
                shown,
                shown_name: None,
                shown_whole: false,
                target: first,
                changes: VecDeque::new(),
                next_change: 0,
                cpu_slices: BTreeMap::new(),
                cpu_image: None,
                loaded: (of & LOADED != 0).then(|| Box::new(loading)),
            };
            m.slots[index as usize] = Slot { generation, record: Some(record) };
        }
        m.free = (0..m.slots.len() as u32).filter(|&i| m.slots[i as usize].record.is_none()).collect();
    });
    stood
}
