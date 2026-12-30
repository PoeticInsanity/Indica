// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_GPU_DESCRIPTOR_HANDLE, ID3D12CommandSignature, ID3D12Resource};

use super::indirect::find_signature;
use super::{State, fixed_states};
use crate::device::object::This;
use crate::host::HostList;
use crate::submission::descriptor::{DynamicRun, heap};
use crate::submission::indirect::emulated::once::{self, Views};
use crate::submission::indirect::emulated::{DRAW, DRAW_STRIDE, draws_of};
use crate::submission::indirect::unwritten;

const TRIANGLES: i32 = 4;

pub(super) type Drawn = (&'static ID3D12CommandSignature, ID3D12Resource, u64);

impl State {
    pub(super) fn pose_triangles(&mut self, list: &HostList) {
        self.posed.lend_topology();
        if fixed_states::on() {
            self.posed.topology_to(list, TRIANGLES);
        } else {
            list.list.topology(TRIANGLES);
        }
    }

    pub(super) fn title_topology_back(&mut self, list: &HostList) {
        if self.posed.topology_lent() && self.topology_set {
            self.set_topology(list, self.topology);
        }
    }

    pub(super) fn groups_drawn(
        &mut self,
        list: &HostList,
        (program, corners): (&str, u32),
        spec: (u32, u32, u32),
        records: (&ID3D12Resource, u64),
    ) -> Option<Drawn> {
        let signature = find_signature(DRAW, DRAW_STRIDE)?;
        let watched = if unwritten::doubted() {
            unwritten::bounded();
            list.watched_place(program, crate::diag::card_time::guest_phase().unwrap_or("no phase"))?
        } else {
            0
        };
        let views = if once::on() && self.heaps[0] != 0 { Some(&mut *self as &mut dyn Views) } else { None };
        let (draws, at, computed) = draws_of(list, (corners, watched), spec, records, views)?;
        if computed {
            self.host_pipeline = 0;
            self.host_roots[1] = 0;
        }
        Some((signature, draws, at))
    }

    pub(super) fn draw_groups(&mut self, list: &HostList, corners: u32, groups: u32) {
        self.pose_triangles(list);
        list.list.draw(corners, groups, 0, 0);
    }
}

impl Views for State {
    fn heap(&self) -> usize {
        self.heaps[0]
    }

    fn places(&mut self, list: &HostList, many: u32) -> Option<(u32, D3D12_GPU_DESCRIPTOR_HANDLE)> {
        let host = heap(self.heaps[0] as This).host()?;
        if list.pass_state_left() {
            self.set_again(list);
        }
        if !self.heaps_set(list) {
            return None;
        }
        let first = host.dynamic(many)?;
        self.dynamic.push(DynamicRun::new(self.heaps[0], host, first, many));
        (first..first + many).for_each(|place| host.null_raw_at(place));
        Some((first, host.gpu_handle(first)))
    }

    fn shows(&mut self, place: u32, buffer: &ID3D12Resource, from: u64, bytes: u64) -> bool {
        let host = heap(self.heaps[0] as This).host();
        host.is_some_and(|host| self.raw_at_list(host, place, buffer, None, from, bytes).is_some())
    }
}

#[cfg(test)]
mod tests;
