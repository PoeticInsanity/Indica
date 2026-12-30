// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, Interface};

use super::placed_guard;

const KEY: GUID = GUID::from_u128(0x71d2_0c5e_94ab_4f36_8c1d_5be0_37f9_a264);
const AT_ONCE: usize = 128;

type Priority = D3D12_RESIDENCY_PRIORITY;

pub(super) fn note(objects: &[Option<ID3D12Pageable>], priorities: &[Priority]) {
    for (object, priority) in objects.iter().zip(priorities) {
        if let Some(object) = object {
            let _ = unsafe { object.SetPrivateData(&KEY, size_of::<i32>() as u32, Some((&raw const priority.0).cast())) };
        }
    }
}

pub(super) fn last(object: &ID3D12Pageable) -> Option<Priority> {
    let (mut size, mut priority) = (size_of::<i32>() as u32, 0i32);
    unsafe { object.GetPrivateData(&KEY, &mut size, Some((&raw mut priority).cast())) }.ok()?;
    Some(D3D12_RESIDENCY_PRIORITY(priority))
}

fn below(priority: Priority) -> Option<Priority> {
    use crate::memory::card_budget::Level;
    let own = priority.0 as u32;
    let lower = match own {
        _ if own > Level::Normal.priority() => Level::Normal,
        _ if own == Level::Normal.priority() => Level::Low,
        _ if priority == super::shown() => Level::Lower,
        _ => return None,
    };
    Some(D3D12_RESIDENCY_PRIORITY(lower.priority() as i32))
}

#[derive(Default)]
pub(crate) struct Living(Vec<(ID3D12Pageable, u64, Option<Priority>)>);

impl Living {
    pub(crate) fn add(&mut self, object: &impl Interface, bytes: u64) {
        self.add_unless_told(object, bytes, None);
    }

    pub(crate) fn add_unless_told(&mut self, object: &impl Interface, bytes: u64, made_at: Option<Priority>) {
        if let Ok(pageable) = object.cast() {
            self.0.push((pageable, bytes, made_at));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Again {
    pub(crate) above: u64,
    pub(crate) normal: u64,
    pub(crate) bytes: u64,
    pub(crate) changed: u64,
    pub(crate) refused: u64,
}

pub(crate) fn tell_again(living: Living) -> Again {
    let Some(device) = super::device1() else { return Again::default() };
    let mut again = Again::default();
    let [mut above, mut normal] = [const { Vec::new() }; 2];
    for (object, bytes, made_at) in living.0 {
        let Some(priority) = last(&object).or(made_at) else { continue };
        match below(priority) {
            Some(D3D12_RESIDENCY_PRIORITY_NORMAL) => above.push((Some(object), priority)),
            Some(_) => normal.push((Some(object), priority)),
            None => continue,
        }
        again.bytes += bytes;
    }
    (again.above, again.normal) = (above.len() as u64, normal.len() as u64);
    let set = |objects: &[Option<ID3D12Pageable>], priorities: &[Priority]| {
        placed_guard::again(device, objects, priorities).refused()
    };
    let word = |object: &Option<ID3D12Pageable>| object.as_ref().and_then(last);
    for list in [above, normal] {
        let [changed, refused] = in_two_steps(&list, set, word);
        again.changed += changed;
        again.refused += refused;
    }
    again
}

fn in_two_steps<T: Clone>(
    list: &[(T, Priority)],
    refused_by: impl Fn(&[T], &[Priority]) -> bool,
    word: impl Fn(&T) -> Option<Priority>,
) -> [u64; 2] {
    let [mut changed, mut refused] = [0; 2];
    for part in list.chunks(AT_ONCE) {
        let objects: Vec<T> = part.iter().map(|(object, _)| object.clone()).collect();
        let lower: Vec<_> = part.iter().map(|&(_, own)| below(own).unwrap_or(own)).collect();
        let own: Vec<_> = part.iter().map(|&(_, own)| own).collect();
        refused_by(&objects, &lower);
        if refused_by(&objects, &own) {
            refused += part.iter().filter(|(object, own)| refused_by(std::slice::from_ref(object), &[*own])).count() as u64;
        }
        for (object, own) in part {
            if let Some(now) = word(object).filter(|now| now != own) {
                refused_by(std::slice::from_ref(object), &[now]);
                changed += 1;
            }
        }
    }
    [changed, refused]
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;
    use crate::memory::card_budget::{Kind, level_of};

    const HIGH: Priority = D3D12_RESIDENCY_PRIORITY_HIGH;
    const NORMAL: Priority = D3D12_RESIDENCY_PRIORITY_NORMAL;
    const LOW: Priority = D3D12_RESIDENCY_PRIORITY_LOW;

    fn middle() -> Priority {
        D3D12_RESIDENCY_PRIORITY(crate::memory::card_budget::Level::Middle.priority() as i32)
    }

    #[test]
    fn a_priority_is_lowered_by_one_step_and_a_cold_block_is_left_alone() {
        assert_eq!(below(HIGH), Some(NORMAL));
        assert_eq!(below(D3D12_RESIDENCY_PRIORITY_MAXIMUM), Some(NORMAL));
        assert_eq!(below(middle()), Some(NORMAL));
        assert_eq!(below(NORMAL), Some(LOW));
        let [shown, kept] = [Kind::StreamedLive, Kind::StreamedCold].map(|kind| level_of(kind, true).priority() as i32);
        let lower = below(D3D12_RESIDENCY_PRIORITY(shown)).expect("the textures shown come back too").0;
        assert!(lower < shown && lower >= kept, "a texture shown never goes under those kept aside");
        assert_eq!(below(D3D12_RESIDENCY_PRIORITY(kept)), None);
        assert_eq!(below(D3D12_RESIDENCY_PRIORITY_MINIMUM), None);
    }

    #[test]
    fn each_block_is_told_a_lower_priority_then_its_own() {
        let list: Vec<(usize, Priority)> = (0..300).map(|n| (n, [HIGH, middle(), NORMAL][n % 3])).collect();
        let heard = RefCell::new(HashMap::<usize, Vec<Priority>>::new());
        let most = RefCell::new(0);
        let set = |objects: &[usize], priorities: &[Priority]| {
            assert_eq!(objects.len(), priorities.len());
            most.replace_with(|most| objects.len().max(*most));
            for (&object, &priority) in objects.iter().zip(priorities) {
                heard.borrow_mut().entry(object).or_default().push(priority);
            }
            false
        };
        assert_eq!(in_two_steps(&list, set, |&n| Some(list[n].1)), [0, 0]);
        assert_eq!(most.into_inner(), AT_ONCE);
        let heard = heard.into_inner();
        for (n, own) in &list {
            assert_eq!(heard[n], [below(*own).unwrap(), *own], "block {n}");
        }
    }

    #[test]
    fn a_priority_given_meanwhile_stays_the_last_one() {
        let list = [(0usize, HIGH), (1, NORMAL), (2, NORMAL)];
        let now = RefCell::new([HIGH, NORMAL, NORMAL]);
        let set = |objects: &[usize], priorities: &[Priority]| {
            for (&object, &priority) in objects.iter().zip(priorities) {
                now.borrow_mut()[object] = priority;
            }
            false
        };
        assert_eq!(in_two_steps(&list, set, |&n| Some([HIGH, LOW, NORMAL][n])), [1, 0]);
        assert_eq!(now.into_inner(), [HIGH, LOW, NORMAL]);
    }

    #[test]
    fn a_block_the_system_refuses_does_not_keep_the_others_down() {
        let list = [(0usize, HIGH), (1, HIGH), (2, HIGH)];
        let now = RefCell::new([NORMAL; 3]);
        let set = |objects: &[usize], priorities: &[Priority]| {
            if objects.contains(&1) {
                return true;
            }
            for (&object, &priority) in objects.iter().zip(priorities) {
                now.borrow_mut()[object] = priority;
            }
            false
        };
        assert_eq!(in_two_steps(&list, set, |_| Some(HIGH)), [0, 1]);
        assert_eq!(now.into_inner(), [HIGH, NORMAL, HIGH]);
    }

    #[test]
    fn a_heap_keeps_the_last_priority_it_was_given() {

        let device = crate::host::software_device();
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: 1 << 16,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            ..Default::default()
        };
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a heap");
        let heap = heap.expect("a heap");
        let pageable = || heap.cast::<ID3D12Pageable>().expect("pageable");
        assert_eq!(last(&pageable()), None);
        for priority in [HIGH, middle(), LOW] {
            note(&[None, Some(pageable())], &[NORMAL, priority]);
            assert_eq!(last(&pageable()), Some(priority));
        }
        let mut living = Living::default();
        living.add(&heap, desc.SizeInBytes);
        assert_eq!(living.0.len(), 1);
        assert_eq!(last(&living.0[0].0), Some(LOW));
    }
}
