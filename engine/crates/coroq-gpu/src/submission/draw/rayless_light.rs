// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::device::object::This;
use crate::host::HostList;
use crate::memory::shadow;
use crate::raytracing::absent::{InPlace, lamps, light, records, scene};
use crate::submission::descriptor::{self, View};
use crate::textures::resource::HostTexture;

use super::{Root, State};

const TABLE_SLOT: usize = 1;
const IMAGE_ENTRIES: [u32; 2] = [22, 23];
const MARKS: (usize, u64) = (TABLE_SLOT, 8);
const REFLECTED: [(u32, &[u32]); 2] = [(8, &[20, 21]), (4, &[19, 25, 24])];

const READ_BY_THE_RAYS: [((usize, u64), u64); 5] = [((0, 7), 4), ((1, 12), 12), ((1, 9), 84), ((0, 23), 8), ((0, 28), 1804)];
const LIGHT_OF_THE_RAYS: ((usize, u64), u64) = ((1, 14), 4);

const RECORDS_ENTRY: u64 = 3;
const PLACES_SLOT: usize = 2;
const EXPOSURE: ((usize, u64), u64) = ((0, 17), 16);

const R32_UINT: u32 = 42;
const R16_FLOAT: u32 = 54;
const TEXTURE2D: u32 = 4;

impl State {
    pub(super) fn rayless_light(&mut self, list: &HostList, stands: InPlace) {
        let mut images: Vec<ID3D12Resource> = Vec::with_capacity(IMAGE_ENTRIES.len());
        for entry in IMAGE_ENTRIES {
            match self.resolve_image(entry) {
                Ok(image) => {
                    if !images.contains(&image) {
                        images.push(image);
                    }
                }
                Err(why) => {
                    light::left(why);
                    return;
                }
            }
        }
        let mut recorded = light::record(list, &images, stands.word, stands.part);
        if stands.reflected_too {
            match self.view_read(MARKS) {
                Some(marks) => {
                    for (bit, entries) in REFLECTED {
                        let images = self.reflected_images(entries, &images);
                        recorded |= !images.is_empty() && light::record_marked(list, &images, &marks, bit, stands.word);
                    }
                }
                None => light::left("the marks of what reflects are not there"),
            }
        }
        if recorded {
            self.after_foreign(list);
        }
    }

    fn reflected_images(&self, entries: &[u32], light: &[ID3D12Resource]) -> Vec<(ID3D12Resource, DXGI_FORMAT)> {
        let mut images: Vec<(ID3D12Resource, DXGI_FORMAT)> = Vec::with_capacity(entries.len());
        for (image, format) in entries.iter().filter_map(|&entry| self.reflected_image(entry)) {
            if !light.contains(&image) && images.iter().all(|(known, _)| *known != image) {
                images.push((image, format));
            }
        }
        images
    }

    fn reflected_image(&self, entry: u32) -> Option<(ID3D12Resource, DXGI_FORMAT)> {
        if let Ok(image) = self.resolve_image(entry) {
            return Some((image, DXGI_FORMAT(R32_UINT as i32)));
        }
        let (object, words) = self.resolve_view(entry).ok()?;
        let words = words.filter(|w| w[1..4] == [TEXTURE2D, 0, 0])?;
        let copy = crate::textures::resource::host_copy_made(object as This)?;
        Some((copy.texture.clone(), DXGI_FORMAT(crate::textures::resource::pc_format(words[0]) as i32)))
    }

    pub(super) fn lamps_stay_lit(&mut self, list: &HostList, hash: &str) {
        if !lamps::left_without_rays(hash) {
            return;
        }
        match self.mask_of_the_lamps() {
            Ok(Some(mask)) if lamps::light(list, &mask) => self.after_foreign(list),
            Ok(_) => {}
            Err(why) => lamps::left(why),
        }
    }

    fn mask_of_the_lamps(&self) -> Result<Option<Arc<HostTexture>>, &'static str> {
        let (object, words) = self.resolve_view(lamps::MASK_ENTRY)?;
        if words.is_some_and(|w| crate::textures::resource::pc_format(w[0]) != R16_FLOAT || w[1..4] != [TEXTURE2D, 0, 0]) {
            return Err("the view of the mask is not R16_FLOAT, 2D, first mip and plane");
        }
        Ok(crate::textures::resource::host_copy_made(object as This))
    }

    pub(super) fn rays_follow_the_scene(&mut self, list: &HostList, hash: &str) {
        if !scene::follows(hash) {
            return;
        }
        let Some(now) = scene::now() else {
            return;
        };
        match self.probes_seen(list) {
            Ok(places) => {
                if scene::record(list, places, now) {
                    self.host_compute_lost();
                }
            }
            Err(why) => scene::left(why),
        }
    }

    fn probes_seen(&self, list: &HostList) -> Result<scene::Places, &'static str> {
        let mut read = [(0, 0); READ_BY_THE_RAYS.len()];
        for (found, (at, least)) in read.iter_mut().zip(READ_BY_THE_RAYS) {
            *found = self.buffer_seen(list, at, least, false)?;
        }
        let (at, least) = LIGHT_OF_THE_RAYS;
        let lights = self.buffer_seen(list, at, least, true)?;
        let probes = scene::probes(read[0].1, lights.1, read[1].1);
        Ok(scene::Places { read: read.map(|(at, _)| at), lights: lights.0, probes })
    }

    fn buffer_seen(&self, list: &HostList, at: (usize, u64), least: u64, stored: bool) -> Result<(u64, u64), &'static str> {
        let view = self.view_read(at).ok_or("no view where the program of the lost rays has one")?;
        if stored != matches!(view, View::Unordered(..) | View::Placed(true, ..)) {
            return Err("a view of the lost rays is not of the kind known");
        }
        let found = match view {
            View::Constant(address, bytes) => shadow::found(address, bytes.into()).map(|copy| (copy, address, bytes.into())),
            view => descriptor::host::buffer_copy(&view),
        };
        let (copy, address, bytes) = found.ok_or("what the program of the lost rays reads has no host copy")?;
        let bytes = bytes.min(copy.left(address));
        let takes = !stored || copy.host_shape().1.0 & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 != 0;
        if bytes < least || !takes || !copy.gpu(address).is_multiple_of(4) {
            return Err("what the program of the lost rays reads is not where it can be read");
        }
        list.hold_copy(&copy);
        Ok((copy.gpu(address), bytes))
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
                let exposure = least.of_the_open_air().then(|| self.exposure_kept(list)).and_then(|kept| {
                    kept.inspect_err(|why| records::exposure_unknown(why)).ok()
                });
                if records::raise(list, at, places, least, exposure) {
                    self.host_compute_lost();
                }
            }
            Err(why) => records::left(why),
        }
    }

    fn exposure_kept(&self, list: &HostList) -> Result<u64, &'static str> {
        let (at, bytes) = EXPOSURE;
        match self.buffer_seen(list, at, bytes, false) {
            Ok((address, seen)) if seen == bytes => Ok(address),
            Ok(_) => Err("another buffer stands where the title's exposure is known to be"),
            Err(_) => Err("the title's exposure is not where it is known to be"),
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

    fn resolve_view(&self, entry: u32) -> Result<(usize, Option<[u32; 10]>), &'static str> {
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
        Ok((object, words))
    }

    fn resolve_image(&self, entry: u32) -> Result<ID3D12Resource, &'static str> {
        let (object, words) = self.resolve_view(entry)?;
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
mod lamps_tests;

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G8X24_TYPELESS,
        DXGI_FORMAT_UNKNOWN, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT,
    };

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
    fn what_the_rays_would_have_lit_is_found_among_the_images_of_the_resolve() {
        if !is_the_child() {
            let name = "what_the_rays_would_have_lit_is_found_among_the_images_of_the_resolve";
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        on_warp();
        let nothing = std::ptr::null();
        let heap = view_heap(40, true);
        let table = descriptor::heap(heap).handle(3).expect("a place of the heap");
        let image = |format: DXGI_FORMAT| {
            object(&D3D12_RESOURCE_DESC {
                Format: format,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..texture(PLANE, 64, 1, 1)
            })
        };
        let [light, gloss, coat] = [(); 3].map(|()| image(DXGI_FORMAT_R32_UINT));
        let kept = image(DXGI_FORMAT_R16G16B16A16_FLOAT);
        let marks = object(&D3D12_RESOURCE_DESC {
            Format: DXGI_FORMAT_R32G8X24_TYPELESS,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            ..texture(PLANE, 64, 1, 1)
        });
        let host = crate::host::made().expect("a device");
        let list = host.new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[heap]);
        state.set_table(true, TABLE_SLOT as u32, table);
        assert!(state.resolve_image(IMAGE_ENTRIES[0]).is_err(), "no view yet");
        let reflected = |state: &State, light: &[ID3D12Resource]| REFLECTED.map(|(_, entries)| state.reflected_images(entries, light));
        assert_eq!(reflected(&state, &[]), [vec![], vec![]], "no view yet");
        let bound = [(20_u64, gloss), (21, gloss), (19, coat), (25, coat), (22, light), (23, light), (24, kept)];
        for (entry, object) in bound {
            let format = if object == kept { DXGI_FORMAT_R16G16B16A16_FLOAT } else { DXGI_FORMAT_R32_UINT };
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: format, ..texture_uav() };
            descriptor::create_uav(nothing, object, nothing, &words(&view), table + entry * 32);
        }
        assert!(state.resolve_image(IMAGE_ENTRIES[0]).is_err(), "the title has not used it");
        let texture_of = |of| crate::textures::resource::host_copy(of as This).expect("a host copy").texture.clone();
        let [light, gloss, coat, kept] = [light, gloss, coat, kept].map(texture_of);
        let lit = state.resolve_image(IMAGE_ENTRIES[0]).expect("the light");
        assert!(lit == light && state.resolve_image(IMAGE_ENTRIES[1]).as_ref() == Ok(&lit));
        let found = reflected(&state, &[lit]);
        assert_eq!(found[0], [(gloss, DXGI_FORMAT_R32_UINT)], "once, though it is seen twice");
        assert_eq!(found[1], [(coat, DXGI_FORMAT_R32_UINT), (kept, DXGI_FORMAT_R16G16B16A16_FLOAT)]);
        let stands = |reflected_too| InPlace { word: 0x8040_2010, part: 1.0, reflected_too };
        state.rayless_light(&list, stands(false));
        state.rayless_light(&list, stands(true));
        assert!(state.view_read(MARKS).is_none(), "no marks yet: what is reflected stays as it is");
        let seen = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_X32_TYPELESS_G8X24_UINT,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: 1, ResourceMinLODClamp: 0.0 },
            },
        };
        descriptor::create_srv(nothing, marks, &words(&seen), table + MARKS.1 * 32);
        let read = state.view_read(MARKS).expect("the marks");
        for ((bit, _), images) in REFLECTED.into_iter().zip(&found) {
            assert!(light::record_marked(&list, images, &read, bit, 0x8040_2010), "mark {bit}");
        }
        state.rayless_light(&list, stands(true));
        list.close();
        let (sent, _) = host.execute_own(&list);
        assert_ne!(sent, 0);
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the device takes every pass");
    }

    #[test]
    fn the_rays_that_find_nothing_are_found_where_the_program_stored_them() {
        if !is_the_child() {
            let name = "the_rays_that_find_nothing_are_found_where_the_program_stored_them";
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        on_warp();
        let nothing = std::ptr::null();
        let heap = view_heap(80, true);
        let tables = [0, 40].map(|at| descriptor::heap(heap).handle(at).expect("a place of the heap"));
        let at = |(slot, entry): (usize, u64)| tables[slot] + entry * 32;
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[heap]);
        for (slot, table) in tables.into_iter().enumerate() {
            state.set_table(true, slot as u32, table);
        }
        assert!(state.probes_seen(&list).is_err(), "no view yet");
        let seen = |stride: u32, places: u32| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: if stride == 4 { DXGI_FORMAT_R32_UINT } else { DXGI_FORMAT_UNKNOWN },
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: 0,
                    NumElements: places,
                    StructureByteStride: if stride == 4 { 0 } else { stride },
                    Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                },
            },
        };
        const PROBES: u32 = 48;
        let strides = [(4, 128 * PROBES), (12, PROBES), (288, 1), (16, 1), (2044, 1)];
        for (((place, _), (stride, places)), more) in READ_BY_THE_RAYS.into_iter().zip(strides).zip(1..) {
            let of = object(&buffer(u64::from(stride * places) + 256 * more));
            descriptor::create_srv(nothing, of, &words(&seen(stride, places)), at(place));
        }
        assert!(state.probes_seen(&list).is_err(), "no light yet");
        let stored = |places: u32| D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: places,
                    StructureByteStride: 0,
                    CounterOffsetInBytes: 0,
                    Flags: D3D12_BUFFER_UAV_FLAG_NONE,
                },
            },
        };
        let lights = object(&buffer(u64::from(4 * 128 * PROBES)));
        for (rays, probes) in [(128 * PROBES, PROBES), (128 * 7 + 5, 7)] {
            descriptor::create_uav(nothing, lights, nothing, &words(&stored(rays)), at(LIGHT_OF_THE_RAYS.0));
            let places = state.probes_seen(&list).expect("every view is there");
            assert_eq!(places.probes, probes);
            assert!(places.read.iter().chain([&places.lights]).all(|at| *at != 0 && at.is_multiple_of(4)));
            assert!(scene::record(&list, places, scene::now_for_test(0.0, 1.0)), "{probes} probes");
        }
        list.close();
        let host = crate::host::made().expect("a device");
        let (sent, _) = host.execute_own(&list);
        assert_ne!(sent, 0);
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the device takes the pass");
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
            assert!(records::raise(&list, at, places, records::Least::for_test(1.0, 0.0), None), "words {of_words}");
        }
        state.set_constants(true, PLACES_SLOT as u32, &[3], 0);
        assert_eq!(state.records_stored(&list).expect("the records").1, 3);
        assert!(!records::raise(&list, 0, 0, records::Least::for_test(1.0, 0.0), None), "nothing to raise");
    }

    #[test]
    fn the_titles_exposure_is_taken_only_where_it_is_known_to_be() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_titles_exposure_is_taken_only_where_it_is_known_to_be", true);
        }
        on_warp();
        let nothing = std::ptr::null();
        let heap = view_heap(40, true);
        let tables = [0, 24].map(|at| descriptor::heap(heap).handle(at).expect("a place of the heap"));
        let exposure = tables[EXPOSURE.0.0] + EXPOSURE.0.1 * 32;
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let mut state = State::default();
        state.set_heaps(&[heap]);
        assert!(state.exposure_kept(&list).is_err(), "no table");
        for (slot, table) in tables.into_iter().enumerate() {
            state.set_table(true, slot as u32, table);
        }
        assert!(state.exposure_kept(&list).is_err(), "no view");
        let kept = object(&buffer(256));
        let seen = |stride: u32, places: u32| D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_UNKNOWN,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: 0,
                    NumElements: places,
                    StructureByteStride: stride,
                    Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                },
            },
        };
        for (stride, places, known) in [(16, 2, false), (12, 1, false), (28, 1, false), (16, 1, true)] {
            descriptor::create_srv(nothing, kept, &words(&seen(stride, places)), exposure);
            assert_eq!(state.exposure_kept(&list).is_ok(), known, "{places} of {stride} bytes");
        }
        let at = state.exposure_kept(&list).expect("the exposure");
        let records = object(&buffer(4096));
        descriptor::create_uav(nothing, records, nothing, &words(&records_view(false, 0, 10)), tables[TABLE_SLOT] + RECORDS_ENTRY * 32);
        state.set_constants(true, PLACES_SLOT as u32, &[3], 0);
        let (stored, places) = state.records_stored(&list).expect("the records");
        assert!(records::raise(&list, stored, places, records::Least::for_test(1.0, 2.0), Some(at)));
        list.close();
        let host = crate::host::made().expect("a device");
        assert_eq!(records::ratio_heard(), None, "nothing is heard before the card has run");
        let (sent, _) = host.execute_own(&list);
        assert_ne!(sent, 0);
        let since = std::time::Instant::now();
        while records::ratio_heard().is_none() {
            assert!(since.elapsed().as_secs() < 20, "the card never says what it read");
            unsafe { host.device.GetDeviceRemovedReason() }.expect("the device takes the pass");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(records::ratio_heard(), Some(0.0), "zeros are no exposure, and the card says so");
    }
}
