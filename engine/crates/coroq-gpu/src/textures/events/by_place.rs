// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::textures::mips::{HANDLE, handle_index, is_handle};

#[cfg(test)]
mod tests;

const A_BLOCK: usize = 1 << 10;

type Seat<V> = Option<(u64, V)>;

fn switch_on(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "on" | "true"))
}

pub(crate) fn slots_by_place() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_SLOTS_BY_PLACE").ok().as_deref());
        tracing::info!(
            on,
            "texture registry: a view slot's texture is found {} (COROQ_SLOTS_BY_PLACE: off by default, 1 on)",
            if on {
                "by its place, checked against the description the engine holds, and what a run of slots showed is let \
                 go in groups"
            } else {
                "in ordered maps, checked against the description Direct3D gives, and what each slot showed is let go \
                 alone"
            }
        );
        on
    })
}

pub(super) struct ByPlace<V> {
    by_place: bool,
    handles: Vec<Option<Box<[Seat<V>]>>>,
    seated: usize,
    others: BTreeMap<u64, V>,
    strays: usize,
}

impl<V> Default for ByPlace<V> {
    fn default() -> Self {
        Self::new(false)
    }
}

impl<V> ByPlace<V> {
    pub(super) fn new(by_place: bool) -> Self {
        Self { by_place, handles: Vec::new(), seated: 0, others: BTreeMap::new(), strays: 0 }
    }

    fn seat_of(&self, place: u64) -> Option<(usize, usize)> {
        if !self.by_place {
            return None;
        }
        handle_index(place).map(|index| (index / A_BLOCK, index % A_BLOCK))
    }

    fn seat(&self, place: u64) -> Option<&(u64, V)> {
        let (block, at) = self.seat_of(place)?;
        self.handles.get(block)?.as_ref()?[at].as_ref().filter(|(whose, _)| *whose == place)
    }

    fn seat_mut(&mut self, place: u64) -> Option<&mut Seat<V>> {
        let (block, at) = self.seat_of(place)?;
        Some(&mut self.handles.get_mut(block)?.as_mut()?[at])
            .filter(|seat| seat.as_ref().is_some_and(|(whose, _)| *whose == place))
    }

    fn among_the_others(&self, place: u64) -> bool {
        self.strays != 0 || !is_handle(place)
    }

    pub(super) fn ask_for(&self, place: u64) {
        let Some((block, at)) = self.seat_of(place) else { return };
        if let Some(Some(block)) = self.handles.get(block) {
            crate::submission::draw::prefetch_all(&block[at]);
        }
    }

    pub(super) fn len(&self) -> usize {
        self.seated + self.others.len()
    }

    pub(super) fn get(&self, place: &u64) -> Option<&V> {
        match self.seat(*place) {
            Some((_, value)) => Some(value),
            None if self.among_the_others(*place) => self.others.get(place),
            None => None,
        }
    }

    pub(super) fn contains_key(&self, place: &u64) -> bool {
        self.get(place).is_some()
    }

    pub(super) fn get_mut(&mut self, place: &u64) -> Option<&mut V> {
        if self.seat(*place).is_some() {
            return self.seat_mut(*place)?.as_mut().map(|(_, value)| value);
        }
        if self.among_the_others(*place) { self.others.get_mut(place) } else { None }
    }

    pub(super) fn insert(&mut self, place: u64, value: V) -> Option<V> {
        if let Some(known) = self.get_mut(&place) {
            return Some(std::mem::replace(known, value));
        }
        if let Some((block, at)) = self.seat_of(place) {
            if block >= self.handles.len() {
                self.handles.resize_with(block + 1, || None);
            }
            let seat = &mut self.handles[block].get_or_insert_with(|| (0..A_BLOCK).map(|_| None).collect())[at];
            if seat.is_none() {
                *seat = Some((place, value));
                self.seated += 1;
                return None;
            }
        }
        self.strays += usize::from(is_handle(place));
        self.others.insert(place, value)
    }

    pub(super) fn remove(&mut self, place: &u64) -> Option<V> {
        if let Some(seat) = self.seat_mut(*place) {
            let (_, value) = seat.take()?;
            self.seated -= 1;
            return Some(value);
        }
        if !self.among_the_others(*place) {
            return None;
        }
        let value = self.others.remove(place)?;
        self.strays -= usize::from(is_handle(*place));
        Some(value)
    }

    pub(super) fn change(&mut self, place: u64, with: impl FnOnce(&mut V))
    where
        V: Default,
    {
        if let Some(value) = self.get_mut(&place) {
            return with(value);
        }
        let mut value = V::default();
        with(&mut value);
        self.insert(place, value);
    }

    pub(super) fn in_memory(&self) -> &BTreeMap<u64, V> {
        &self.others
    }

    pub(super) fn all(&self) -> impl Iterator<Item = (u64, &V)> {
        let seated = self
            .handles
            .iter()
            .flatten()
            .flat_map(|block| block.iter().flatten())
            .map(|(place, value)| (*place, value));
        seated.chain(self.others.iter().map(|(place, value)| (*place, value)))
    }

    pub(super) fn within(&self, start: u64, end: u64) -> Vec<u64> {
        if !self.by_place || end <= HANDLE {
            return self.others.range(start..end).map(|(place, _)| *place).collect();
        }
        if end - start == 1 {
            return self.get(&start).map(|_| start).into_iter().collect();
        }
        let mut found: Vec<u64> =
            self.all().map(|(place, _)| place).filter(|place| (start..end).contains(place)).collect();
        found.sort_unstable();
        found
    }
}
