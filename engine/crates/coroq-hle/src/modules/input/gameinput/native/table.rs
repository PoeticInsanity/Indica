// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use coroq_game::hooks::NativeActions;

use super::super::driving::Memory;
use super::names::{self, ANCHORS};
use super::values::PRESSED_FLAGS_AT;
use crate::settings::bindings::Action;

const MAPPINGS: u32 = 16;
const SOURCES: u32 = 32;
pub(crate) const MOST: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Actions {
    pub base: u64,
    pub len: usize,
    pub index: Vec<Option<u16>>,
    pub ids: HashMap<u32, u16>,
}

impl Actions {
    pub(crate) fn of(&self, name: &str) -> Option<u16> {
        let id = *self.ids.get(&names::action_hash(name))?;
        self.index.get(usize::from(id)).copied().flatten()
    }

    pub(crate) fn at(&self, index: u16, l: &NativeActions) -> u64 {
        self.base + u64::from(index) * l.action_size as u64
    }
}

pub(crate) fn actions(m: &impl Memory, base: u64, l: &NativeActions) -> Option<Actions> {
    let controls = base + l.controls as u64;
    let array = m.object(controls + l.actions_at as u64)?;
    let scheme = m.u8(controls + l.scheme_at as u64)?;
    let mut ids = HashMap::with_capacity(l.ids);
    for id in 0..l.ids {
        let hash = m.u32(base + l.names as u64 + 4 * id as u64)?;
        ids.entry(hash).or_insert(id as u16);
    }
    let mut index = vec![None; l.ids];
    let mut len = 0usize;
    for (id, slot) in index.iter_mut().enumerate() {
        let at = controls + l.binding_at as u64 + 4 * id as u64;
        let (Some(i), Some(s)) = (m.u16(at), m.u8(at + 2)) else {
            continue;
        };
        if i == 0 || s == 0 || s != scheme || usize::from(i) >= MOST {
            continue;
        }
        *slot = Some(i);
        len = len.max(usize::from(i) + 1);
    }
    (len > 0).then_some(Actions {
        base: array,
        len,
        index,
        ids,
    })
}

fn mappings(m: &impl Memory, action: u64) -> Vec<u64> {
    let count = m.u32(action + 4).filter(|&c| c <= MAPPINGS).unwrap_or(0);
    let Some(list) = m.object(action + 8) else {
        return Vec::new();
    };
    (0..u64::from(count)).filter_map(|i| m.object(list + 8 * i)).collect()
}

fn plays(m: &impl Memory, mapping: u64, index: u16, l: &NativeActions) -> bool {
    m.u16(mapping + l.mapping_action_at) == Some(index) && m.u8(mapping + l.mapping_active_at) == Some(1)
}

pub(crate) fn live(m: &impl Memory, action: u64, index: u16, l: &NativeActions) -> bool {
    let state = action + l.state_at as u64;
    let enabled = m.u8(action + PRESSED_FLAGS_AT as u64).is_some_and(|bits| bits & 2 != 0)
        && m.u8(state + 0x45) == Some(1)
        && m.u8(state + 0x46).is_some_and(|bits| bits & 1 == 0);
    enabled && mappings(m, action).into_iter().any(|mapping| plays(m, mapping, index, l))
}

fn entries(m: &impl Memory, mapping: u64) -> Vec<(u32, u32, u8)> {
    let list = m.object(mapping + 0x10).and_then(|set| {
        let count = m.u32(set + 4).filter(|&n| n <= SOURCES)?;
        Some((m.object(set + 8)?, count))
    });
    let Some((list, count)) = list else {
        return Vec::new();
    };
    (0..u64::from(count))
        .map(|e| list + 12 * e)
        .filter_map(|at| Some((m.u32(at)?, m.u32(at + 4)?, m.u8(at + 8)?)))
        .collect()
}

pub(crate) fn sources(m: &impl Memory, action: u64, l: &NativeActions) -> Vec<(u32, Option<u32>)> {
    let mut out = Vec::new();
    for (first, second, _) in mappings(m, action).into_iter().flat_map(|mapping| entries(m, mapping)) {
        let pair = (first, (second != l.no_source).then_some(second));
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StickAxis {
    stick: usize,
    axis: usize,
    inverted: bool,
    whole: bool,
}

impl StickAxis {
    pub(crate) fn of_source((first, second, how): (u32, u32, u8), none: u32, first_axis: u32) -> Option<StickAxis> {
        let at = first.checked_sub(first_axis).filter(|&at| at < 4 && second == none)? as usize;
        Some(StickAxis { stick: at / 2, axis: at % 2, inverted: how & 1 != 0, whole: how & 2 != 0 })
    }

    pub(crate) fn of(self, sticks: [[f32; 2]; 2]) -> f32 {
        let pushed = sticks[self.stick][self.axis];
        let value = if self.inverted { -pushed } else { pushed };
        if self.whole { value } else { value.max(0.0) }
    }
}

pub(crate) fn stick_axes(m: &impl Memory, action: u64, index: u16, l: &NativeActions, first_axis: u32) -> Vec<StickAxis> {
    mappings(m, action)
        .into_iter()
        .filter(|mapping| plays(m, *mapping, index, l))
        .filter_map(|mapping| StickAxis::of_source(*entries(m, mapping).first()?, l.no_source, first_axis))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub index: u16,
    pub first: Action,
    pub second: Action,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Table {
    pub actions: Actions,
    pub buttons: Vec<(Action, Vec<u16>)>,
    pub chords: Vec<Chord>,
    pub sources: Vec<(Action, u32)>,
}

impl Table {
    pub(crate) fn told(&self, name: &str) -> String {
        let Some(index) = self.actions.of(name) else {
            return format!("{name}: no action of the title in this controller scheme");
        };
        let alone = self.buttons.iter().filter(|(_, list)| list.contains(&index)).map(|(button, _)| button.name().to_owned());
        let together = self.chords.iter().filter(|c| c.index == index).map(|c| format!("{} + {}", c.first.name(), c.second.name()));
        let on: Vec<String> = alone.chain(together).collect();
        if on.is_empty() { format!("{name}: on no button") } else { format!("{name}: {}", on.join(", ")) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    NoActions,
    Anchor(&'static str),
}

pub(crate) fn read(m: &impl Memory, base: u64, l: &NativeActions) -> Result<Table, Refused> {
    let actions = actions(m, base, l).ok_or(Refused::NoActions)?;
    let mut anchor_sources: Vec<(Action, &'static str, Vec<u32>)> = Vec::new();
    for (button, name) in ANCHORS {
        let index = actions.of(name).ok_or(Refused::Anchor(name))?;
        let alone: Vec<u32> = sources(m, actions.at(index, l), l)
            .into_iter()
            .filter(|(_, second)| second.is_none())
            .map(|(s, _)| s)
            .collect();
        anchor_sources.push((button, name, alone));
    }
    let mut buttons_source: Vec<(Action, u32)> = Vec::new();
    for (i, (button, name, list)) in anchor_sources.iter().enumerate() {
        let own: Vec<u32> = list
            .iter()
            .copied()
            .filter(|s| {
                !anchor_sources
                    .iter()
                    .enumerate()
                    .any(|(j, (_, _, other))| j != i && other.contains(s))
            })
            .collect();
        match own.as_slice() {
            [one] => buttons_source.push((*button, *one)),
            _ => return Err(Refused::Anchor(name)),
        }
    }
    let button_of = |source: u32| {
        buttons_source
            .iter()
            .find(|(_, s)| *s == source)
            .map(|(b, _)| *b)
    };
    let mut buttons: Vec<(Action, Vec<u16>)> =
        ANCHORS.iter().map(|(b, _)| (*b, Vec::new())).collect();
    let mut chords = Vec::new();
    let mut seen = vec![false; actions.len];
    for index in actions.index.iter().flatten().copied() {
        if std::mem::replace(&mut seen[usize::from(index)], true) {
            continue;
        }
        for (first, second) in sources(m, actions.at(index, l), l) {
            let Some(first) = button_of(first) else {
                continue;
            };
            match second {
                None => {
                    if let Some((_, list)) = buttons.iter_mut().find(|(b, _)| *b == first)
                        && !list.contains(&index)
                    {
                        list.push(index);
                    }
                }
                Some(second) => {
                    if let Some(second) = button_of(second) {
                        let chord = Chord {
                            index,
                            first,
                            second,
                        };
                        if !chords.contains(&chord) {
                            chords.push(chord);
                        }
                    }
                }
            }
        }
    }
    Ok(Table {
        actions,
        buttons,
        chords,
        sources: buttons_source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ram(Vec<u8>);

    const AT: u64 = 0x10_0000;

    impl Ram {
        fn put(&mut self, at: u64, bytes: &[u8]) {
            let from = (at - AT) as usize;
            self.0[from..from + bytes.len()].copy_from_slice(bytes);
        }
    }

    impl Memory for Ram {
        fn bytes<const N: usize>(&self, at: u64) -> Option<[u8; N]> {
            let from = usize::try_from(at.checked_sub(AT)?).ok()?;
            self.0.get(from..from.checked_add(N)?)?.try_into().ok()
        }
    }

    #[test]
    fn the_buttons_of_a_named_action_are_told() {
        let ids = ["RELOAD", "SPECIAL_ABILITY", "WALK"].iter().zip(0u16..).map(|(name, id)| (names::action_hash(name), id)).collect();
        let table = Table {
            actions: Actions { base: AT, len: 6, index: vec![Some(3), Some(4), Some(5)], ids },
            buttons: vec![(Action::A, vec![1]), (Action::B, vec![2, 3]), (Action::X, vec![3])],
            chords: vec![Chord { index: 4, first: Action::LeftStickClick, second: Action::RightStickClick }],
            ..Table::default()
        };
        let told = ["RELOAD", "SPECIAL_ABILITY", "WALK", "FLY"].map(|name| table.told(name));
        assert_eq!(
            told,
            ["RELOAD: B, X", "SPECIAL_ABILITY: LS + RS", "WALK: on no button", "FLY: no action of the title in this controller scheme"]
        );
    }

    #[test]
    fn an_action_is_live_while_enabled_with_an_active_mapping_of_its_own() {
        const INDEX: u16 = 3;
        let hash = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
        let l = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.native_actions).unwrap();
        let (list, first, second) = (AT + 0x200, AT + 0x300, AT + 0x400);
        let state = AT + l.state_at as u64;
        let made = |change: &dyn Fn(&mut Ram)| {
            let mut ram = Ram(vec![0; 0x500]);
            ram.put(AT + 4, &2u32.to_le_bytes());
            ram.put(AT + 8, &list.to_le_bytes());
            ram.put(list, &first.to_le_bytes());
            ram.put(list + 8, &second.to_le_bytes());
            ram.put(second + l.mapping_action_at, &INDEX.to_le_bytes());
            ram.put(second + l.mapping_active_at, &[1]);
            ram.put(state + 0x45, &[1]);
            ram.put(AT + PRESSED_FLAGS_AT as u64, &[2]);
            change(&mut ram);
            live(&ram, AT, INDEX, &l)
        };
        assert!(made(&|_| {}));
        assert!(!made(&|ram| ram.put(second + l.mapping_active_at, &[0])), "no active mapping");
        assert!(!made(&|ram| ram.put(second + l.mapping_action_at, &[4, 0])), "the mapping of another action");
        assert!(!made(&|ram| ram.put(state + 0x45, &[0])), "disabled");
        assert!(!made(&|ram| ram.put(state + 0x46, &[1])), "disabled for this update");
        assert!(!made(&|ram| ram.put(AT + PRESSED_FLAGS_AT as u64, &[1])), "its bit is not enabled");
        assert!(!made(&|ram| ram.put(AT + 4, &17u32.to_le_bytes())), "not a list of mappings");
        assert!(!made(&|ram| ram.put(AT + 8, &1u64.to_le_bytes())), "no list");
    }

    #[test]
    fn the_stick_axes_of_an_action_are_those_of_its_own_active_mappings() {
        const INDEX: u16 = 3;
        let hash = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
        let l = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.native_actions).unwrap();
        let values = |made: &[(u32, u32, u8, u16, u8)]| -> Vec<f32> {
            let mut ram = Ram(vec![0; 0x1000]);
            ram.put(AT + 4, &(made.len() as u32).to_le_bytes());
            ram.put(AT + 8, &(AT + 0x200).to_le_bytes());
            for (i, &(first, second, how, index, active)) in (0u64..).zip(made) {
                let [mapping, set, entry] = [0x300 + 0x80 * i, 0x800 + 0x10 * i, 0x900 + 0x10 * i].map(|at| AT + at);
                ram.put(AT + 0x200 + 8 * i, &mapping.to_le_bytes());
                ram.put(mapping + 0x10, &set.to_le_bytes());
                ram.put(mapping + l.mapping_action_at, &index.to_le_bytes());
                ram.put(mapping + l.mapping_active_at, &[active]);
                ram.put(set + 4, &1u32.to_le_bytes());
                ram.put(set + 8, &entry.to_le_bytes());
                ram.put(entry, &first.to_le_bytes());
                ram.put(entry + 4, &second.to_le_bytes());
                ram.put(entry + 8, &[how]);
            }
            let axes = stick_axes(&ram, AT, INDEX, &l, 0x3010);
            axes.into_iter().map(|axis| axis.of([[0.1, 0.2], [0.3, 0.4]])).collect()
        };
        let none = l.no_source;
        let own = |first: u32, how: u8| (first, none, how, INDEX, 1);
        assert_eq!(values(&[own(0x3010, 2), own(0x3011, 3), own(0x3012, 0), own(0x3013, 1)]), [0.1, -0.2, 0.3, 0.0]);
        let others = [own(0x300F, 2), own(0x3014, 2), (0x3010, 0x3002, 2, INDEX, 1), (0x3010, none, 2, 4, 1)];
        assert_eq!(values(&others), [0.0; 0], "a button, two controls together, another action");
        assert_eq!(values(&[(0x3010, none, 2, INDEX, 0)]), [0.0; 0], "not active");
    }
}
