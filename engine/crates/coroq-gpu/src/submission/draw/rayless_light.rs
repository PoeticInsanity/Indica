// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ID3D12Resource};

use crate::device::object::This;
use crate::host::HostList;
use crate::raytracing::absent::records;
use crate::submission::descriptor::{self, View};

use super::{Root, State};

const TABLE_SLOT: usize = 1;
const IMAGE_ENTRIES: [u32; 2] = [22, 23];

const RECORDS_ENTRY: u64 = 3;
const PLACES_SLOT: usize = 2;

const R32_UINT: u32 = 42;
const TEXTURE2D: u32 = 4;

impl State {
    pub(super) fn rayless_light(&mut self, list: &HostList, word: u32) {
        let mut images: Vec<ID3D12Resource> = Vec::with_capacity(IMAGE_ENTRIES.len());
        for entry in IMAGE_ENTRIES {
            match self.resolve_image(entry) {
                Ok(image) => {
                    if !images.contains(&image) {
                        images.push(image);
                    }
                }
                Err(why) => {
                    crate::raytracing::absent::light::left(why);
                    return;
                }
            }
        }
        if crate::raytracing::absent::light::record(list, &images, word, crate::raytracing::absent::uniform_part()) {
            self.after_foreign(list);
        }
    }

    pub(super) fn light_records(&mut self, list: &HostList, hash: &str) {
        if !records::follows(hash) {
            return;
        }
        let Some(least) = records::least() else {
            return;
        };
        match self.records_stored(list) {
            Ok((at, places)) => {
                if records::raise(list, at, places, least) {
                    self.host_compute_lost();
                }
            }
            Err(why) => records::left(why),
        }
    }

    fn records_stored(&self, list: &HostList) -> Result<(u64, u32), &'static str> {
        let roots = self.roots_ref(true);
        let (Some(&Root::Table(table)), Some(Root::Constants(constants))) =
            (roots.get(TABLE_SLOT), roots.get(PLACES_SLOT))
        else {
            return Err("other root parameters than the ones known");
        };
        let view = table
            .checked_add(RECORDS_ENTRY * 32)
            .and_then(descriptor::view)
            .ok_or("no view of the records")?;
        if !matches!(view, View::Unordered(..) | View::Placed(true, ..)) {
            return Err("the records' view is not an unordered one");
        }
        let (copy, address, bytes) = descriptor::host::buffer_copy(&view).ok_or("the records have no host copy")?;
        if !copy.gpu(address).is_multiple_of(4)
            || copy.host_shape().1.0 & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 == 0
        {
            return Err("the records' host copy takes no unordered access there");
        }
        list.hold_copy(&copy);
        let filled = constants.first().copied().unwrap_or_default();
        Ok((copy.gpu(address), records::places(filled, bytes.min(copy.left(address)))))
    }

    fn resolve_image(&self, entry: u32) -> Result<ID3D12Resource, &'static str> {
        let Some(&Root::Table(table)) = self.roots_ref(true).get(TABLE_SLOT) else {
            return Err("no view table at the resolve's root parameter 1");
        };
        let at = table
            .checked_add(u64::from(entry) * 32)
            .ok_or("a table past the address space")?;
        let Some(View::Unordered(object, _, words)) = crate::submission::descriptor::view(at)
        else {
            return Err("the resolve's image entry is not an unordered view of a texture object");
        };
        if let Some(w) = words
            && (crate::textures::resource::pc_format(w[0]) != R32_UINT
                || w[1] != TEXTURE2D
                || w[2] != 0
                || w[3] != 0)
        {
            return Err("the resolve's image view is not R32_UINT, 2D, first mip and plane");
        }
        crate::textures::resource::host_copy_made(object as This)
            .map(|copy| copy.texture.clone())
            .ok_or("the resolve's image has no host texture")
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_UNKNOWN};

    use super::*;
    use crate::submission::draw::title_for_test::*;

    fn records_view(format_of_words: bool, first: u32, places: u32) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
        let (format, words, stride, flags) = if format_of_words {
            (DXGI_FORMAT_R32_TYPELESS, 14, 0, D3D12_BUFFER_UAV_FLAG_RAW)
        } else {
            (DXGI_FORMAT_UNKNOWN, 1, 56, D3D12_BUFFER_UAV_FLAG_NONE)
        };
        D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    FirstElement: u64::from(first * words),
                    NumElements: places * words,
                    StructureByteStride: stride,
                    CounterOffsetInBytes: 0,
                    Flags: flags,
                },
            },
        }
    }

    #[test]
    fn the_records_are_found_where_the_program_stored_them() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_records_are_found_where_the_program_stored_them", true);
        }
        on_warp();
        let nothing = std::ptr::null();
        let heap = view_heap(8, true);
        let table = descriptor::heap(heap).handle(2).expect("a place of the heap");
        let entry = table + RECORDS_ENTRY * 32;
        let buffer = object(&buffer(4096));
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[heap]);
        assert!(state.records_stored(&list).is_err(), "no root parameter");
        state.set_table(true, TABLE_SLOT as u32, table);
        state.set_constants(true, PLACES_SLOT as u32, &[12, 0, 0], 0);
        assert!(state.records_stored(&list).is_err(), "no view");
        for of_words in [false, true] {
            descriptor::create_uav(nothing, buffer, nothing, &words(&records_view(of_words, 2, 10)), entry);
            let view = descriptor::view(entry).expect("a view");
            let (copy, start, _) = descriptor::host::buffer_copy(&view).expect("a host copy");
            let whole = descriptor::host::buffer_extent(&view).expect("the whole buffer").0;
            assert_eq!(start - whole, 2 * 56, "words {of_words}");
            let (at, places) = state.records_stored(&list).expect("the records");
            assert_eq!((at, places), (copy.gpu(start), 10), "words {of_words}");
            assert!(records::raise(&list, at, places, [1.0; 3]), "words {of_words}");
        }
        state.set_constants(true, PLACES_SLOT as u32, &[3], 0);
        assert_eq!(state.records_stored(&list).expect("the records").1, 3);
        assert!(!records::raise(&list, 0, 0, [1.0; 3]), "nothing to raise");
    }
}
