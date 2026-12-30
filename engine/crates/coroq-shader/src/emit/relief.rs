// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::super::shader::USER_RELIEF_STEPS;
use super::super::{fired, held_while};
use super::{Inst, Lower, RootType, UserData, V};

pub const NUMBERS: usize = 3;

pub const TITLE_STEPS: [[f32; NUMBERS]; 3] = [[8.0, -7.0, 15.0], [8.0, -7.0, 16.0], [15.0, -14.0, 27.0]];

pub fn title_step(dword: u32) -> Option<f32> {
    TITLE_STEPS.as_flattened().get(dword as usize).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emit) struct Relief {
    pub(in crate::emit) search: u32,
    pub(in crate::emit) sites: [usize; NUMBERS],
}

impl Relief {
    fn dword(self, literal_of: usize) -> Option<u32> {
        let number = self.sites.iter().position(|&site| site == literal_of)?;
        Some(self.search * NUMBERS as u32 + number as u32)
    }

    fn most(self) -> usize {
        self.sites[NUMBERS - 1]
    }
}

thread_local! {
    static WRITTEN: Cell<bool> = const { Cell::new(false) };
}

pub fn without<T>(f: impl FnOnce() -> T) -> T {
    held_while(&WRITTEN, f)
}

pub(in crate::emit) fn written() -> bool {
    WRITTEN.get()
}

impl Lower<'_> {
    pub(super) fn relief_word(&mut self, inst: &Inst, literal: u32) -> Option<V> {
        let dword = self.relief?.dword(inst.machine.offset)?;
        if title_step(dword).map(f32::to_bits) != Some(literal) {
            return None;
        }
        fired("RELIEF");
        let root = RootType::Other(USER_RELIEF_STEPS);
        let given = self.user_reads.values().any(|word| word.root == root && word.dword == dword);
        if !given && let Some(index) = self.unread_word() {
            self.user_reads.insert(index, UserData { index, slot: 0, root, dword });
        }
        Some(self.host_word(root, 0, dword))
    }

    pub(super) fn caps_relief(&self, inst: &Inst) -> bool {
        self.relief.is_some_and(|relief| relief.most() == inst.machine.offset)
    }

    fn unread_word(&self) -> Option<u32> {
        let first = self.user_first();
        let unread = |root| matches!(root, RootType::Descriptor | RootType::ResourceHeap | RootType::SamplerHeap);
        let params = self.x.native.layout.iter().filter(|param| unread(param.root));
        params
            .flat_map(|param| (0..param.sgprs).map(|n| u32::from(param.user_data) + n))
            .filter_map(|word| word.checked_sub(first))
            .filter(|index| !self.user_reads.contains_key(index))
            .min()
    }
}
