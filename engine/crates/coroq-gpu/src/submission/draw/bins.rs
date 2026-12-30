// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::HostList;
use crate::memory::shadow::Found;
use crate::raytracing::rested::Place;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::buffer_copy;
use crate::submission::indirect::bins::{self, Asked, Bins, Follows, Gathers, SETS_SORTED};

use super::{Root, State};

const NUMBERS: usize = 2;

impl State {
    pub(super) fn bins_follow(&mut self, list: &HostList, program: &str) {
        if list.is_noted() {
            return;
        }
        match bins::follows(program) {
            None => {}
            Some(Follows::Sorts) => self.bins_sorted(),
            Some(Follows::Gathers(into)) => {
                let asked: Vec<_> = into.iter().filter_map(|into| self.bins_gathered(list, into)).collect();
                if !asked.is_empty() && bins::record(list, &asked) {
                    self.host_compute_lost();
                }
            }
        }
    }

    fn bins_seen(&self, at: Place) -> Option<(Found, u64, u64)> {
        let view = self.view_at(true, at)?;
        let (copy, address, bytes) = buffer_copy(&view)?;
        let bytes = bytes.min(copy.left(address));
        Some((copy, address, bytes))
    }

    fn bins_sorted(&self) {
        let Some(Root::Constants(numbers)) = self.roots_ref(true).get(NUMBERS) else { return };
        let &[programs, points, two, cases, ..] = numbers.as_slice() else { return };
        let sets = if two == 0 { 1 } else { SETS_SORTED.len() };
        for set in &SETS_SORTED[..sets] {
            let seen = |at| self.bins_seen(at).map(|(_, address, bytes)| (address, bytes));
            if let (Some(launches), Some(firsts), Some(lists)) = (seen(set.launches), seen(set.firsts), seen(set.lists)) {
                bins::sorted(Bins { launches, firsts, lists, programs, points, cases });
            }
        }
    }

    fn bins_gathered(&self, list: &HostList, into: &Gathers) -> Option<(Asked, [u64; 4])> {
        let (_, firsts, _) = self.bins_seen(into.firsts)?;
        let counts = self.view_at(true, into.counts).filter(|view| matches!(view, View::Unordered(..) | View::Placed(true, ..)))?;
        let (_, counts, bytes) = buffer_copy(&counts)?;
        let asked = bins::gathered(into.kind, firsts, (counts, bytes))?;
        let at = |(address, bytes): (u64, u64)| {
            let copy = crate::memory::shadow::found(address, bytes)?;
            list.hold_copy(&copy);
            Some(copy.gpu(address)).filter(|gpu| gpu.is_multiple_of(4))
        };
        let bins = &asked.bins;
        Some((asked, [at(bins.launches)?, at(bins.firsts)?, at(bins.lists)?, at((counts, bytes))?]))
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;

    use super::*;
    use crate::submission::descriptor;
    use crate::submission::draw::title_for_test::*;

    const SORTS: &str = "8dd8d739047fe557";
    const GATHERS: &str = "0b66319d2ec8ee68";
    const LAUNCHED: &str = "230256e20bfd61ab";
    const PROGRAMS: u32 = 8;
    const CASES: u32 = 64;
    const PROGRAM: usize = 3;

    fn stored(bytes: u64) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
        D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: (bytes / 4) as u32,
                    StructureByteStride: 0,
                    CounterOffsetInBytes: 0,
                    Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                },
            },
        }
    }

    fn read(bytes: u64) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
        D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: 0,
                    NumElements: (bytes / 4) as u32,
                    StructureByteStride: 0,
                    Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                },
            },
        }
    }

    const FLOW: &str = "COROQ_MIDDLE_IMAGE";

    #[test]
    fn sets_are_followed_only_when_asked_and_never_with_coroq_flow() {
        if !is_the_child() {
            let name = "sets_are_followed_only_when_asked_and_never_with_coroq_flow";
            in_a_process_with(module_path!(), name, false, &[(FLOW, "0")]);
            for (flow, asked) in [("0", "0"), ("0", "1"), ("0", "count"), ("1", "1"), ("auto", "1")] {
                in_a_process_with(module_path!(), name, false, &[(FLOW, flow), (bins::SWITCH, asked)]);
            }
            return;
        }
        let asked = std::env::var(bins::SWITCH).is_ok_and(|asked| asked != "0");
        let followed = asked && std::env::var(FLOW).is_ok_and(|flow| flow == "0");
        assert_eq!(bins::on(), followed);
        assert_eq!([SORTS, GATHERS].map(|program| bins::follows(program).is_some()), [followed; 2]);
        assert!(bins::follows(LAUNCHED).is_none());
    }

    #[test]
    fn a_set_the_title_sorts_and_gathers_is_cut_where_the_title_launches_from() {
        if !is_the_child() {
            let name = "a_set_the_title_sorts_and_gathers_is_cut_where_the_title_launches_from";
            for more in [&[(FLOW, "0"), (bins::SWITCH, "1")][..], &[(FLOW, "0")]] {
                in_a_process_with(module_path!(), name, true, more);
            }
            return;
        }
        on_warp();
        let nothing = std::ptr::null();
        let heap = view_heap(40, true);
        let table = |place: u32| descriptor::heap(heap).handle(place).expect("a place of the heap");
        let (sorts, gathers) = (table(0), table(20));
        let sizes = [32 * PROGRAMS, 4 * CASES, 2 * CASES * PROGRAMS, 4 * CASES].map(u64::from);
        let objects = sizes.map(|bytes| object(&buffer(bytes)));
        for (n, entry) in [(0, sorts + 4 * 32), (1, sorts + 7 * 32), (2, sorts + 8 * 32), (3, gathers + 6 * 32)] {
            descriptor::create_uav(nothing, objects[n], nothing, &words(&stored(sizes[n])), entry);
        }
        descriptor::create_srv(nothing, objects[1], &words(&read(sizes[1])), gathers + 4 * 32);
        let at = [sorts + 4 * 32, sorts + 7 * 32, sorts + 8 * 32, gathers + 6 * 32];
        let copies = at.map(|entry| buffer_copy(&descriptor::view(entry).expect("a view")).expect("a host copy"));
        let mut launches = [0_u32, 0, 1, 0, 0, 0, 0, 0].repeat(PROGRAMS as usize);
        launches[8 * PROGRAM..][..2].copy_from_slice(&[10, 3]);
        let mut lists = vec![0_u32; (CASES * PROGRAMS / 2) as usize];
        lists[PROGRAM * CASES as usize / 2..][..2].copy_from_slice(&[5 | 6 << 16, 7]);
        let (mut firsts, mut counts) = (vec![0_u32; CASES as usize], vec![0_u32; CASES as usize]);
        firsts[5..8].copy_from_slice(&[100, 420, 430]);
        counts[5..8].copy_from_slice(&[320, 10, 10]);
        let given = [launches, firsts, lists, counts];
        let host = crate::host::made().expect("a device");
        let whole: u64 = sizes.iter().sum();
        let shared = || host.shared_buffer(crate::memory::host_pools::Pool::Bind, whole).expect("a buffer");
        let ((there, data), (back, told)) = (shared(), shared());
        let sends = |list: &HostList| {
            list.close();
            let (sent, _) = host.execute_own(list);
            assert_ne!(sent, 0);
            while crate::host::finished() < sent {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            unsafe { host.device.GetDeviceRemovedReason() }.expect("the device takes what is asked");
        };
        let mut first = 0;
        let mut moves = Vec::new();
        for (n, words) in given.iter().enumerate() {
            unsafe { data.add(first as usize).cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len()) };
            let (copy, address, _) = &copies[n];
            moves.push((copy.buffer.clone(), copy.offset(*address), first, sizes[n]));
            first += sizes[n];
        }
        let (into, from) = (moves.clone(), there.clone());
        let list = host.new_list().expect("a list");
        list.list.call(move |list| {
            into.iter().for_each(|(buffer, at, first, bytes)| unsafe { list.CopyBufferRegion(buffer, *at, &from, *first, *bytes) });
        });
        sends(&list);
        let list = host.new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[heap]);
        let mut frame = || {
            state.set_table(true, 1, sorts);
            state.set_constants(true, NUMBERS as u32, &[PROGRAMS, 32, 0, CASES], 0);
            state.bins_follow(&list, SORTS);
            state.set_table(true, 1, gathers);
            state.bins_follow(&list, GATHERS);
        };
        frame();
        bins::launched(copies[0].1 + 32 * PROGRAM as u64, LAUNCHED);
        frame();
        sends(&list);
        let to = back.clone();
        let list = host.new_list().expect("a list");
        list.list.call(move |list| {
            moves.iter().for_each(|(buffer, at, first, bytes)| unsafe { list.CopyBufferRegion(&to, *first, buffer, *at, *bytes) });
        });
        sends(&list);
        let now = |n: usize| -> Vec<u32> {
            let first = sizes[..n].iter().sum::<u64>();
            unsafe { std::slice::from_raw_parts(told.add(first as usize).cast::<u32>(), given[n].len()) }.to_vec()
        };
        let after = [0, 1, 2, 3].map(now);
        assert_eq!(bins::on(), std::env::var_os(bins::SWITCH).is_some());
        if !bins::on() {
            assert_eq!(after, given, "nothing moves unless it is asked");
            return;
        }
        let [launches, firsts, lists, counts] = after;
        assert_eq!(launches[8 * PROGRAM..][..3], [1, 12, 1], "ten groups for one list and one for each of the two others");
        let listed = |row: usize| (lists[(PROGRAM * CASES as usize + row) / 2] >> (row % 2 * 16) & 0xffff) as usize;
        assert_eq!([0, 1, 2].map(listed), [5, 6, 7]);
        let mut pieces: Vec<_> = (3..12).map(|row| (firsts[listed(row)], counts[listed(row)])).collect();
        pieces.sort_unstable();
        assert_eq!(pieces, (1..10).map(|piece| (100 + 32 * piece, 32)).collect::<Vec<_>>());
        assert_eq!((firsts[5], counts[5]), (100, 320));
    }
}
