// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_VERTEX_BUFFER_VIEW, ID3D12CommandSignature, ID3D12Resource};

use super::indirect::{Execution, find_signature};
use super::{State, fixed_states};
use crate::host::HostList;
use crate::pipeline::host::emulated::{Draws, MOST_GROUPS, NUMBERS_BYTES, NUMBERS_SLOT};
use crate::submission::indirect::emulated::{DRAW, DRAW_STRIDE, draws_of};

const TRIANGLES: i32 = 4;

pub(super) enum Records {
    OneGroupEach(&'static ID3D12Resource),
    Made(ID3D12Resource, u64),
}

pub(super) struct GroupsDrawn {
    signature: &'static ID3D12CommandSignature,
    records: Records,
}

impl GroupsDrawn {
    pub(super) fn execute(
        &self,
        list: &HostList,
        (title, at): (&ID3D12Resource, u64),
        count: Option<(&ID3D12Resource, u64)>,
        max: u32,
    ) {
        let (records, count, run) = match &self.records {
            Records::OneGroupEach(records) => (*records, Some(title), Execution::whole(0, at, MOST_GROUPS)),
            Records::Made(records, from) => {
                (records, count.map(|c| c.0), Execution::whole(*from, count.map_or(0, |c| c.1), max))
            }
        };
        list.list.execute_indirect(false, self.signature, records, count, run);
    }
}

impl State {
    pub(super) fn pose_groups(&mut self, list: &HostList, draws: Draws) {
        let kept = fixed_states::on();
        self.posed.lend_topology();
        if kept {
            self.posed.topology_to(list, TRIANGLES);
        } else {
            list.list.topology(TRIANGLES);
        }
        if !kept || self.posed.numbers_go(list) {
            let numbers =
                D3D12_VERTEX_BUFFER_VIEW { BufferLocation: draws.numbers, SizeInBytes: NUMBERS_BYTES, StrideInBytes: 4 };
            list.list.vertex_buffers(NUMBERS_SLOT, &[numbers]);
        }
    }

    pub(super) fn groups_drawn(
        &mut self,
        list: &HostList,
        draws: Draws,
        spec: (u32, u32, u32),
        records: (&ID3D12Resource, u64),
        single: bool,
    ) -> Option<GroupsDrawn> {
        let signature = find_signature(DRAW, DRAW_STRIDE)?;
        let records = if single {
            Records::OneGroupEach(draws.records)
        } else {
            let (made, at) = draws_of(list, draws.corners, spec, records)?;
            self.host_pipeline = 0;
            self.host_roots[1] = 0;
            Records::Made(made, at)
        };
        Some(GroupsDrawn { signature, records })
    }

    pub(super) fn draw_groups(&mut self, list: &HostList, draws: Draws, groups: u32) {
        self.pose_groups(list, draws);
        list.list.draw(draws.corners, groups, 0, 0);
    }

    pub(super) fn title_topology_back(&mut self, list: &HostList) {
        if self.posed.topology_lent() && self.topology_set {
            self.set_topology(list, self.topology);
        }
    }
}

#[cfg(test)]
mod tests;
