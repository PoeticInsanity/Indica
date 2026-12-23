// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(crate) const UAV_SHAPE: u8 = 0x40;

const CUBE_ARRAY: u8 = 9;

pub(crate) const TYPED_BUFFER: u8 = 10;
pub(crate) const RAW_BUFFER: u8 = 11;

const BUFFER_RESOURCE: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    from: usize,
    shift: u32,
    address: u64,
}

impl Place {
    pub(crate) const WRITTEN: Place = Place { from: 0, shift: 0, address: 0 };

    #[inline]
    pub(crate) fn copy(from: D3D12_CPU_DESCRIPTOR_HANDLE, shift: u32, address: u64) -> Self {
        Place { from: from.ptr, shift, address }
    }
}

#[derive(Default)]
pub(crate) struct Run {
    places: Vec<Place>,
    from: Vec<D3D12_CPU_DESCRIPTOR_HANDLE>,
    to: Vec<D3D12_CPU_DESCRIPTOR_HANDLE>,
    sizes: Vec<u32>,
}

impl Run {
    pub(crate) fn begin(&mut self, count: usize, rest: Place) {
        self.places.clear();
        self.places.resize(count, rest);
    }

    #[inline]
    pub(crate) fn set(&mut self, at: usize, place: Option<Place>) {
        self.places[at] = place.unwrap_or(Place::WRITTEN);
    }

    fn join(&mut self, cpu: impl Fn(u32) -> D3D12_CPU_DESCRIPTOR_HANDLE) {
        self.from.clear();
        self.to.clear();
        self.sizes.clear();
        let mut joined = false;
        for (at, place) in self.places.iter().enumerate() {
            if place.from == 0 {
                joined = false;
                continue;
            }
            self.from.push(D3D12_CPU_DESCRIPTOR_HANDLE { ptr: place.from });
            match self.sizes.last_mut() {
                Some(size) if joined => *size += 1,
                _ => {
                    self.to.push(cpu(at as u32));
                    self.sizes.push(1);
                }
            }
            joined = true;
        }
    }
}

impl HostHeap {
    pub(crate) fn copy_run(&self, first: u32, run: &mut Run) {
        let Some(host) = host() else { return };
        run.join(|at| self.cpu(first + at));
        if run.from.is_empty() {
            return;
        }
        unsafe {
            host.device.CopyDescriptors(
                run.to.len() as u32,
                run.to.as_ptr(),
                Some(run.sizes.as_ptr()),
                run.from.len() as u32,
                run.from.as_ptr(),
                None,
                D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            )
        };
        if !by_register::noted() {
            return;
        }
        for (index, place) in (first..).zip(&run.places).filter(|(_, place)| place.from != 0) {
            self.set_shift(index, place.shift);
            self.set_address(index, place.address);
        }
    }

    #[cfg(test)]
    pub(crate) fn in_the_ring_for_test(&self, index: u32) -> bool {
        (self.dynamic_base..self.dynamic_base + super::SINGLES).contains(&index)
    }

    #[cfg(test)]
    pub(crate) fn slot_for_test(&self, index: u32) -> (usize, u32, u64) {
        let at = index as usize;
        let shift = self.shifts.as_deref().map_or(0, |s| unsafe { s.table().card.add(at).read_volatile() });
        let address = self.addresses.as_deref().map_or(0, |a| unsafe { a.table().card.add(at).read_volatile() });
        (self.cpu(index).ptr, shift, address)
    }

    pub(crate) fn slot_shift(&self, index: u32) -> u8 {
        let held = self
            .shifts
            .as_deref()
            .and_then(|s| s.table().held.get(index as usize))
            .map_or(0, |h| h.load(std::sync::atomic::Ordering::Relaxed) & 0x7F);
        if held < 16 { held } else { 0 }
    }

    pub(crate) fn null_srv_of_shape(&self, index: u32, encoded_shape: u8) {
        if encoded_shape & 0x7F == RAW_BUFFER {
            self.null_raw_at(index);
            return;
        }
        null_srv(encoded_shape, self.cpu(index));
        self.set_shift(index, 0);
        self.set_address(index, 0);
        self.keep(index, None);
    }

    pub(crate) fn null_uav_of_shape(&self, index: u32, encoded_shape: u8) {
        if encoded_shape & 0x3F == RAW_BUFFER {
            self.null_raw_uav_at(index);
            return;
        }
        null_uav(encoded_shape, self.cpu(index));
        self.set_shift(index, 0);
        self.set_address(index, 0);
        self.keep(index, None);
    }
}

pub(crate) fn null_srv(encoded_shape: u8, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let shape = encoded_shape & 0x7F;
    let Some(host) = host() else { return };
    let uint = encoded_shape & 0x80 != 0;
    let format = match (shape == TYPED_BUFFER, uint) {
        (true, true) => DXGI_FORMAT_R32G32B32A32_UINT,
        (true, false) => DXGI_FORMAT_R32G32B32A32_FLOAT,
        (false, true) => DXGI_FORMAT_R8G8B8A8_UINT,
        (false, false) => DXGI_FORMAT_R8G8B8A8_UNORM,
    };
    let (dimension, anonymous) = match shape {
        1 => (
            D3D12_SRV_DIMENSION_TEXTURE1D,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture1D: D3D12_TEX1D_SRV { MipLevels: 1, ..Default::default() } },
        ),
        4 => (
            D3D12_SRV_DIMENSION_TEXTURE3D,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_SRV { MipLevels: 1, ..Default::default() } },
        ),
        5 => (
            D3D12_SRV_DIMENSION_TEXTURECUBE,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                TextureCube: D3D12_TEXCUBE_SRV { MipLevels: 1, ..Default::default() },
            },
        ),
        6 => (
            D3D12_SRV_DIMENSION_TEXTURE1DARRAY,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture1DArray: D3D12_TEX1D_ARRAY_SRV { MipLevels: 1, ArraySize: 1, ..Default::default() },
            },
        ),
        7 => (
            D3D12_SRV_DIMENSION_TEXTURE2DARRAY,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2DArray: D3D12_TEX2D_ARRAY_SRV { MipLevels: 1, ArraySize: 1, ..Default::default() },
            },
        ),
        CUBE_ARRAY => (
            D3D12_SRV_DIMENSION_TEXTURECUBEARRAY,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                TextureCubeArray: D3D12_TEXCUBE_ARRAY_SRV { MipLevels: 1, NumCubes: 1, ..Default::default() },
            },
        ),
        TYPED_BUFFER => (
            D3D12_SRV_DIMENSION_BUFFER,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: D3D12_BUFFER_SRV { NumElements: 1, ..Default::default() } },
        ),
        _ => (
            D3D12_SRV_DIMENSION_TEXTURE2D,
            D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        ),
    };
    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: format,
        ViewDimension: dimension,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: anonymous,
    };
    unsafe { host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&desc), at) };
    crate::diag::view_targets::record_descriptor_write(at, None, "null");
}

pub(crate) fn null_uav(encoded_shape: u8, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let base = encoded_shape & 0x3F;
    let Some(host) = host() else { return };
    let desc = if base == TYPED_BUFFER {
        D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: if encoded_shape & 0x80 != 0 {
                DXGI_FORMAT_R32G32B32A32_UINT
            } else {
                DXGI_FORMAT_R32G32B32A32_FLOAT
            },
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: 1, ..Default::default() },
            },
        }
    } else {
        empty_uav_desc(Some(shape_uav_dimension(base).0 as u32), None)
    };
    unsafe {
        host.device.CreateUnorderedAccessView(None::<&ID3D12Resource>, None::<&ID3D12Resource>, Some(&desc), at)
    };
    crate::diag::view_targets::record_descriptor_write(at, None, "null");
}

fn shape_uav_dimension(shape: u8) -> D3D12_UAV_DIMENSION {
    match shape & 0x3F {
        1 => D3D12_UAV_DIMENSION_TEXTURE1D,
        4 => D3D12_UAV_DIMENSION_TEXTURE3D,
        6 => D3D12_UAV_DIMENSION_TEXTURE1DARRAY,
        7 => D3D12_UAV_DIMENSION_TEXTURE2DARRAY,
        _ => D3D12_UAV_DIMENSION_TEXTURE2D,
    }
}

fn srv_dimension_shape(dimension: D3D12_SRV_DIMENSION) -> u8 {
    match dimension {
        D3D12_SRV_DIMENSION_TEXTURE1D => 1,
        D3D12_SRV_DIMENSION_TEXTURE2D => 2,
        D3D12_SRV_DIMENSION_TEXTURE3D => 4,
        D3D12_SRV_DIMENSION_TEXTURECUBE => 5,
        D3D12_SRV_DIMENSION_TEXTURE1DARRAY => 6,
        D3D12_SRV_DIMENSION_TEXTURE2DARRAY => 7,
        D3D12_SRV_DIMENSION_TEXTURECUBEARRAY => CUBE_ARRAY,
        D3D12_SRV_DIMENSION_BUFFER => TYPED_BUFFER,
        _ => 0,
    }
}

fn uav_dimension_shape(dimension: D3D12_UAV_DIMENSION) -> u8 {
    UAV_SHAPE
        | match dimension {
            D3D12_UAV_DIMENSION_TEXTURE1D => 1,
            D3D12_UAV_DIMENSION_TEXTURE2D => 2,
            D3D12_UAV_DIMENSION_TEXTURE3D => 4,
            D3D12_UAV_DIMENSION_TEXTURE1DARRAY => 6,
            D3D12_UAV_DIMENSION_TEXTURE2DARRAY => 7,
            D3D12_UAV_DIMENSION_BUFFER => TYPED_BUFFER,
            _ => return 0,
        }
}

fn buffer_srv_shape(desc: &D3D12_SHADER_RESOURCE_VIEW_DESC) -> u8 {
    let buffer = unsafe { desc.Anonymous.Buffer };
    let raw = desc.Format == DXGI_FORMAT_R32_TYPELESS && buffer.Flags.0 & D3D12_BUFFER_SRV_FLAG_RAW.0 != 0;
    if raw || (desc.Format == DXGI_FORMAT_UNKNOWN && buffer.StructureByteStride > 0) {
        RAW_BUFFER
    } else {
        TYPED_BUFFER
    }
}

fn buffer_uav_shape(desc: &D3D12_UNORDERED_ACCESS_VIEW_DESC) -> u8 {
    let buffer = unsafe { desc.Anonymous.Buffer };
    let raw = desc.Format == DXGI_FORMAT_R32_TYPELESS && buffer.Flags.0 & D3D12_BUFFER_UAV_FLAG_RAW.0 != 0;
    UAV_SHAPE
        | if raw || (desc.Format == DXGI_FORMAT_UNKNOWN && buffer.StructureByteStride > 0) {
            RAW_BUFFER
        } else {
            TYPED_BUFFER
        }
}

fn texture_shape(resource: crate::device::object::This, uav: bool) -> u8 {
    let Some(copy) = crate::textures::resource::host_copy_made(resource) else {
        return 0;
    };
    let desc = unsafe { copy.texture.GetDesc() };
    let array = desc.DepthOrArraySize > 1;
    let base = match desc.Dimension {
        D3D12_RESOURCE_DIMENSION_TEXTURE1D if array => 6,
        D3D12_RESOURCE_DIMENSION_TEXTURE1D => 1,
        D3D12_RESOURCE_DIMENSION_TEXTURE2D if desc.SampleDesc.Count > 1 => return 0,
        D3D12_RESOURCE_DIMENSION_TEXTURE2D if array => 7,
        D3D12_RESOURCE_DIMENSION_TEXTURE2D => 2,
        D3D12_RESOURCE_DIMENSION_TEXTURE3D => 4,
        _ => return 0,
    };
    if uav { UAV_SHAPE | base } else { base }
}

pub(crate) fn view_shape(view: &View) -> u8 {
    use crate::device::object::This;
    let is_buffer = |r: usize| crate::textures::resource::buffer_bytes(r as This).is_some();
    match view {
        View::Shader(0, None) => 2,
        View::Shader(r, desc) if *r != 0 && is_buffer(*r) => desc.as_ref().map_or(0, |d| buffer_srv_shape(&decode_srv(d))),
        View::Shader(_, Some(desc)) => match decode_srv(desc) {
            d if d.ViewDimension == D3D12_SRV_DIMENSION_BUFFER => buffer_srv_shape(&d),
            d => srv_dimension_shape(d.ViewDimension),
        },
        View::Shader(r, None) => texture_shape(*r as This, false),
        View::Unordered(r, _, desc) if *r != 0 && is_buffer(*r) => {
            desc.as_ref().map_or(0, |d| buffer_uav_shape(&decode_uav(d)))
        }
        View::Unordered(_, _, Some(desc)) => match decode_uav(desc) {
            d if d.ViewDimension == D3D12_UAV_DIMENSION_BUFFER => buffer_uav_shape(&d),
            d => uav_dimension_shape(d.ViewDimension),
        },
        View::Unordered(r, _, None) => texture_shape(*r as This, true),
        View::Placed(unordered, resource, desc) => {
            let Ok(words) = <&[u32; 10]>::try_from(&desc[..10]) else { return 0 };
            match (*unordered, resource[0] == BUFFER_RESOURCE) {
                (false, true) => buffer_srv_shape(&decode_srv(words)),
                (false, false) => srv_dimension_shape(decode_srv(words).ViewDimension),
                (true, true) => buffer_uav_shape(&decode_uav(words)),
                (true, false) => uav_dimension_shape(decode_uav(words).ViewDimension),
            }
        }
        View::Constant(..) | View::Sampler(_) | View::ConsoleSampler(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_array_views_have_their_own_shape() {
        for (dimension, shape) in [
            (D3D12_SRV_DIMENSION_TEXTURECUBE, 5),
            (D3D12_SRV_DIMENSION_TEXTURE2DARRAY, 7),
            (D3D12_SRV_DIMENSION_TEXTURECUBEARRAY, CUBE_ARRAY),
        ] {
            assert_eq!(srv_dimension_shape(dimension), shape);
        }
    }

    #[test]
    fn a_run_leaves_the_slots_its_list_wrote_and_joins_the_others() {
        let at = |ptr| D3D12_CPU_DESCRIPTOR_HANDLE { ptr };
        let mut run = Run::default();
        for (written, to, sizes) in [
            (&[][..], &[1000][..], &[6u32][..]),
            (&[0, 3], &[1032, 1128], &[2, 2]),
            (&[2, 4, 5], &[1000, 1096], &[2, 1]),
            (&[0, 1, 2, 3, 4, 5], &[], &[]),
        ] {
            run.begin(6, Place::copy(at(7), 0, 0));
            run.set(1, Some(Place::copy(at(11), 3, 5)));
            for &slot in written {
                run.set(slot, None);
            }
            run.join(|slot| at(1000 + 32 * slot as usize));
            let from: Vec<usize> =
                (0..6).filter(|slot| !written.contains(slot)).map(|slot| if slot == 1 { 11 } else { 7 }).collect();
            assert_eq!(run.from.iter().map(|h| h.ptr).collect::<Vec<_>>(), from);
            assert_eq!(run.to.iter().map(|h| h.ptr).collect::<Vec<_>>(), to);
            assert_eq!(run.sizes, sizes);
        }
    }
}
