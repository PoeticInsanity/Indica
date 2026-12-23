// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::D3D12_CPU_DESCRIPTOR_HANDLE;

use super::*;

const NOW: Asked = Asked { textures: 3, objects: 5 };
const SCOPE: Scope = Scope { list: (1, 2, 3), refresh: 4, changes: [5, 6, 7] };
const TEXTURE: usize = 0x40;

fn view(slot: u32) -> Shown {
    let from = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: 0x1000 + slot as usize * 32 };
    Shown { place: Place::copy(from, 0, 0), slot, bias: 0 }
}

struct Seen {
    records: Vec<[u32; 8]>,
    by_place: ByPlace,
}

impl Seen {
    fn new(scope: Scope) -> Self {
        let records = (0..8).map(|k| [k + 1; 8]).collect();
        let mut seen = Seen { records, by_place: ByPlace::default() };
        seen.next(scope);
        seen
    }

    fn next(&mut self, scope: Scope) {
        self.by_place.prepared = 0;
        self.by_place.begin(scope);
        let (at, within) = (self.records.as_ptr() as u64, self.records.len() as u32);
        self.by_place.prepare(1, None, || (at, within));
    }

    fn learn(&mut self, entry: u32, steady: Readiness) {
        self.by_place.learn((1, entry, 2), self.records[entry as usize], view(100 + entry), steady, NOW);
    }

    fn slot(&mut self, spec: Spec, now: Asked, ready: bool) -> Option<u32> {
        self.by_place
            .shown(spec, now, |texture| {
                assert_eq!(texture, TEXTURE);
                ready
            })
            .map(|shown| shown.slot)
    }
}

#[test]
fn a_view_is_known_at_its_place_for_as_long_as_its_record_and_the_list_stand() {
    let mut seen = Seen::new(SCOPE);
    assert_eq!(seen.slot((1, 2, 2), NOW, true), None);
    (0..4).for_each(|entry| seen.learn(entry, Readiness::Read));
    assert_eq!(seen.slot((1, 2, 2), NOW, true), Some(102));
    assert_eq!(seen.slot((1, 2, 0x82), NOW, true), Some(102), "the kind of number a null view would read as");
    for other in [(0, 2, 2), (1, 5, 2), (1, 2, 7), (3, 2, 2), (9, 2, 2), (1, ENTRIES + 2, 2)] {
        assert_eq!(seen.slot(other, NOW, true), None, "{other:?}");
    }
    seen.records[3] = [77; 8];
    seen.next(SCOPE);
    assert_eq!(seen.slot((1, 2, 2), NOW, true), Some(102), "the same record in a table filled again");
    assert_eq!(seen.slot((1, 3, 2), NOW, true), None, "another record");
    for scope in [
        Scope { list: (9, 2, 3), ..SCOPE },
        Scope { list: (1, 9, 3), ..SCOPE },
        Scope { list: (1, 2, 9), ..SCOPE },
        Scope { refresh: 9, ..SCOPE },
        Scope { changes: [9, 6, 7], ..SCOPE },
        Scope { changes: [5, 9, 7], ..SCOPE },
        Scope { changes: [5, 6, 9], ..SCOPE },
    ] {
        let mut seen = Seen::new(SCOPE);
        seen.learn(2, Readiness::Read);
        seen.next(scope);
        assert_eq!(seen.slot((1, 2, 2), NOW, true), None);
        seen.next(SCOPE);
        assert_eq!(seen.slot((1, 2, 2), NOW, true), None, "nothing comes back with an earlier scope");
    }
}

#[test]
fn a_table_the_bind_did_not_name_says_nothing() {
    let mut seen = Seen::new(SCOPE);
    seen.learn(2, Readiness::Read);
    seen.by_place.prepared = 0;
    assert_eq!(seen.slot((1, 2, 2), NOW, true), None);
    seen.next(SCOPE);
    assert_eq!(seen.slot((1, 2, 2), NOW, true), Some(102));
    seen.by_place.side = 1;
    assert_eq!(seen.slot((1, 2, 2), NOW, true), None, "the same slot of the other kind of root");
    seen.by_place.clear();
    seen.next(SCOPE);
    assert_eq!(seen.slot((1, 2, 2), NOW, true), None, "a list state used again");
}

#[test]
fn a_known_view_is_asked_again_when_what_it_shows_may_have_been_written() {
    let mut seen = Seen::new(SCOPE);
    seen.learn(0, Readiness::Texture(TEXTURE));
    seen.learn(1, Readiness::Object);
    seen.learn(2, Readiness::Held { writes: false });
    let written = Asked { textures: 4, ..NOW };
    assert_eq!(seen.slot((1, 0, 2), NOW, false), Some(100), "nothing was written");
    assert_eq!(seen.slot((1, 0, 2), written, false), None);
    assert_eq!(seen.slot((1, 0, 2), written, true), Some(100));
    assert_eq!(seen.slot((1, 0, 2), written, false), Some(100), "already caught up");
    assert_eq!(seen.slot((1, 0, 2), NOW, false), None);
    let opened = Asked { objects: 6, ..NOW };
    assert_eq!(seen.slot((1, 1, 2), opened, false), None);
    assert_eq!(seen.slot((1, 1, 2), Asked { textures: 9, ..NOW }, false), Some(101));
    assert_eq!(seen.slot((1, 2, 2), Asked { textures: 9, objects: 9 }, false), Some(102));
}

#[test]
fn a_bundle_is_found_by_every_one_of_its_views() {
    let mut bundles = Bundles::default();
    bundles.clear();
    let slots: Vec<Vec<u32>> =
        (0..60u32).map(|k| (0..1 + k % 40).map(|at| 1_000 + k * 7 + at * at).collect()).collect();
    let find = |bundles: &Bundles, slots: &[u32]| bundles.find(Bundles::key(slots), slots);
    for (k, slots) in slots.iter().enumerate() {
        assert_eq!(find(&bundles, slots), None);
        bundles.keep(Bundles::key(slots), slots, 5_000 + 64 * k as u32);
        assert_eq!(find(&bundles, slots), Some(5_000 + 64 * k as u32));
        for at in 0..slots.len() {
            let mut other = slots.clone();
            other[at] += 1;
            assert_ne!(Bundles::key(&other), Bundles::key(slots));
            assert_eq!(find(&bundles, &other), None);
            assert_eq!(bundles.find(Bundles::key(slots), &other), None, "the views are compared, not their key alone");
        }
        assert_eq!(bundles.find(Bundles::key(slots), &slots[1..]), None);
    }
    let kept = slots.iter().filter(|slots| find(&bundles, slots).is_some()).count();
    assert!(kept > 40, "{kept} of {} stay", slots.len());
    bundles.clear();
    assert!(slots.iter().all(|slots| find(&bundles, slots).is_none()));
}
