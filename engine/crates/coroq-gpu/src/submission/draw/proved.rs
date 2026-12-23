// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::device::object::This;
use crate::submission::split_proof::{self, Fixed, Recorder, Wanted, mix, table_names};

use super::{Root, State};

thread_local! {
    static NAMES: std::cell::RefCell<Vec<(u8, Vec<(u32, u32)>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn bits(words: impl IntoIterator<Item = f32>) -> u64 {
    words.into_iter().fold(0x33, |h, w| mix(h, u64::from(w.to_bits())))
}

fn never_missing(blend: Option<[f32; 4]>, stencil: Option<u32>, depth_bounds: Option<[f32; 2]>) -> [(Fixed, u64); 3] {
    [
        (Fixed::Blend, bits(blend.unwrap_or([1.0; 4]))),
        (Fixed::Stencil, 1 << 32 | u64::from(stencil.unwrap_or(0))),
        (Fixed::DepthBounds, bits(depth_bounds.unwrap_or([0.0, 1.0]))),
    ]
}

impl State {
    pub(in crate::submission) fn prove(&self, kind: u8, call: u32, arguments: [u32; 4], out: &mut Recorder) {
        let compute = match kind {
            split_proof::DRAW | split_proof::DRAW_INDEXED | split_proof::DRAW_MESH => false,
            split_proof::DISPATCH => true,
            _ => arguments[3] != 0,
        };
        let Some(p) = crate::pipeline::host_pipeline(self.pipeline as This) else { return };
        let program = out.program(self.pipeline, &p);
        NAMES.with_borrow_mut(|names| {
            names.truncate(0);
            for wanted in &program.wanted {
                self.prove_read(compute, wanted, names, out);
            }
        });
        if !compute {
            self.prove_fixed(out);
            for &slot in &program.vertices {
                let v = self.vertex.get(slot as usize).copied().unwrap_or_default();
                let value = if v.address == 0 { 0 } else { mix(v.address, u64::from(v.size) << 32 | u64::from(v.stride)) };
                out.fixed(Fixed::Vertices(slot), value, 0);
            }
        }
        if kind == split_proof::DRAW_INDEXED {
            let i = self.index;
            let value = if i.address == 0 { 0 } else { mix(i.address, u64::from(i.size) << 32 | u64::from(i.format)) };
            out.fixed(Fixed::Indices, value, 0);
        }
        out.fixed(Fixed::Arguments, arguments.iter().fold(1, |h, &a| mix(h, u64::from(a))) | 1, 0);
        out.command(kind, call, program.id);
    }

    fn named<'n>(&self, compute: bool, slot: u8, table: u64, names: &'n mut Vec<(u8, Vec<(u32, u32)>)>) -> &'n [(u32, u32)] {
        let at = names.iter().position(|n| n.0 == slot).unwrap_or_else(|| {
            let mut named = Vec::new();
            if let Some(set) = self.table_slots[usize::from(compute)].get(usize::from(slot)).filter(|s| s.table == table) {
                table_names(set.described, &mut named);
            }
            names.push((slot, named));
            names.len() - 1
        });
        &names[at].1
    }

    fn prove_read(&self, compute: bool, wanted: &Wanted, names: &mut Vec<(u8, Vec<(u32, u32)>)>, out: &mut Recorder) {
        let roots = self.roots_ref(compute);
        let table_of = |slot: u8| match roots.get(usize::from(slot)) {
            Some(&Root::Table(table)) => table,
            _ => 0,
        };
        let word_of = |slot: u8, dword: u32| match roots.get(usize::from(slot)) {
            Some(Root::Constants(c)) => c.get(dword as usize).copied(),
            _ => None,
        };
        match *wanted {
            Wanted::Entry { slot, entry, end } => {
                let table = table_of(slot);
                out.entry(self.named(compute, slot, table, names), slot, table, entry, end);
            }
            Wanted::Picked { slot, offset, by, dword, shift } => {
                let picked = word_of(by, dword).unwrap_or(0).checked_shl(u32::from(shift)).unwrap_or(0);
                out.entry(&[], slot, table_of(slot), offset.wrapping_add(picked) / 32, 0);
            }
            Wanted::View { slot, constants } => {
                let (address, size) = match roots.get(usize::from(slot)) {
                    Some(&Root::View(address, size)) => (address, size),
                    _ => (0, 0),
                };
                out.root_view(slot, address, size, constants);
            }
            Wanted::Word { slot, dword } => out.word(slot, dword, word_of(slot, dword)),
        }
    }

    fn prove_fixed(&self, out: &mut Recorder) {
        for n in 0..8 {
            let target = self.targets.get(n).copied().unwrap_or(0);
            let view = self.target_views.get(n).map_or(0, |v| v.word());
            out.fixed(Fixed::Target(n as u32), if target == 0 { 0 } else { mix(target as u64, view) }, target);
        }
        let depth = if self.depth == 0 { 0 } else { mix(self.depth as u64, self.depth_view.as_ref().map_or(0, |v| v.word())) };
        out.fixed(Fixed::Depth, depth, self.depth);
        out.fixed(Fixed::Topology, u64::from(self.topology), 0);
        let viewports = self.viewports.iter().flat_map(|v| [v.TopLeftX, v.TopLeftY, v.Width, v.Height, v.MinDepth, v.MaxDepth]);
        out.fixed(Fixed::Viewports, if self.viewports.is_empty() { 0 } else { bits(viewports) }, 0);
        let scissors = self.scissors.iter().flat_map(|s| [s.left, s.top, s.right, s.bottom]);
        let scissors = scissors.fold(0x35, |h, side| mix(h, side as u64));
        out.fixed(Fixed::Scissors, if self.scissors.is_empty() { 0 } else { scissors }, 0);
        for (what, value) in never_missing(self.blend, self.stencil, self.depth_bounds) {
            out.fixed(what, value, 0);
        }
        out.fixed(Fixed::ShadingRate, u64::from(self.shading_rate) + 1, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_nobody_set_is_the_one_a_list_begins_with() {
        let unset = never_missing(None, None, None);
        assert_eq!(unset, never_missing(Some([1.0; 4]), Some(0), Some([0.0, 1.0])));
        assert!(unset.iter().all(|(_, value)| *value != 0), "a value of 0 is told as missing");
        for (k, set) in [never_missing(Some([0.0; 4]), Some(7), None), never_missing(None, Some(7), Some([0.0, 0.5]))].iter().enumerate() {
            let same: Vec<bool> = unset.iter().zip(set).map(|(a, b)| a == b).collect();
            assert_eq!(same, [k == 1, false, k == 0]);
        }
    }
}
