// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU8, AtomicU64};

use windows::Win32::Graphics::Direct3D12::*;

use super::{Channels, View, channels, null_uav_buffer_raw, unordered_format};

const BUFFER: u8 = 1;
const STRUCTURE: u32 = D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE.0 as u32;
const DIMENSION: u8 = 0xf;
const WRITTEN: u8 = 1 << 4;
const CONSTANT: u8 = 1 << 5;
const FLOATS: u8 = 1 << 6;
const TYPED: u8 = 1 << 7;
const R32_FLOAT: u32 = 41;
const R32_UINT: u32 = 42;
const LINES_MOST: u64 = 64;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_NULL_SLOT_AS_SHOWN").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "descriptor slots: one emptied after the title ended its view is made a null {} (COROQ_NULL_SLOT_AS_SHOWN)",
            if on { "of the kind it showed: a buffer's stays a buffer" } else { "texture, whatever it showed" }
        );
        on
    })
}

pub(super) fn is_a_structure_s(desc: &[u32; 10]) -> bool {
    desc[1] == STRUCTURE && on() && crate::raytracing::structures::device_tier().is_some_and(|tier| tier > 0)
}

pub(super) fn null_structure_view(host: &crate::host::Host, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
    let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
        ViewDimension: D3D12_SRV_DIMENSION_RAYTRACING_ACCELERATION_STRUCTURE,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        ..Default::default()
    };
    unsafe { host.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&desc), at) };
    crate::diag::view_targets::record_descriptor_write(at, None, "null");
}

fn is_buffer(object: usize) -> bool {
    crate::textures::resource::buffer_bytes(object as crate::device::object::This).is_some()
}

fn kind_of(view: &View) -> u8 {
    let dimension = |buffer: bool, of_the_view: u32| {
        if buffer { BUFFER } else { u8::try_from(of_the_view).unwrap_or(0) & DIMENSION }
    };
    let (dimension, writes) = match view {
        View::Constant(..) => return CONSTANT,
        View::Sampler(_) | View::ConsoleSampler(_) => return 0,
        View::Shader(object, desc) => (dimension(is_buffer(*object), desc.map_or(0, |d| d[1])), false),
        View::Unordered(object, _, desc) => (dimension(is_buffer(*object), desc.map_or(0, |d| d[1])), true),
        View::Placed(writes, resource, desc) => (dimension(resource[0] == u32::from(BUFFER), desc[1]), *writes),
    };
    if !writes {
        return dimension;
    }
    let floats = unordered_format(view).and_then(channels) == Some(Channels::Float);
    let typed = dimension != BUFFER || !null_uav_buffer_raw(view);
    let mark = |yes: bool, bit: u8| if yes { bit } else { 0 };
    WRITTEN | dimension | mark(typed, TYPED) | mark(typed && floats, FLOATS)
}

fn like(kind: u8) -> Option<View> {
    if kind == 0 {
        return None;
    }
    if kind & CONSTANT != 0 {
        return Some(View::Constant(0, 0));
    }
    let mut words = [0; 10];
    words[1] = u32::from(kind & DIMENSION);
    if kind & WRITTEN == 0 {
        return Some(View::Shader(0, Some(words)));
    }
    if kind & TYPED != 0 {
        words[0] = if kind & FLOATS != 0 { R32_FLOAT } else { R32_UINT };
    }
    Some(View::Unordered(0, 0, Some(words)))
}

pub(super) struct ShownKinds(Box<[AtomicU8]>);

impl ShownKinds {
    pub(super) fn new(slots: u32) -> Self {
        Self::with(if on() { slots } else { 0 })
    }

    fn with(slots: u32) -> Self {
        ShownKinds((0..slots).map(|_| AtomicU8::new(0)).collect())
    }

    pub(super) fn shows(&self, slot: u32, view: &View) {
        if let Some(kind) = self.0.get(slot as usize) {
            kind.store(kind_of(view), Relaxed);
        }
    }

    pub(super) fn like(&self, slot: u32) -> Option<View> {
        like(self.0.get(slot as usize)?.load(Relaxed))
    }
}

static ENDED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[cfg(test)]
thread_local! {
    static EMPTIED_AS: std::cell::RefCell<Option<View>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn emptied_as_for_test() -> Option<View> {
    EMPTIED_AS.take()
}

pub(super) fn ended(like: Option<&View>) {
    #[cfg(test)]
    EMPTIED_AS.set(like.cloned());
    ENDED[usize::from(!like.is_some_and(is_a_buffer_s))].fetch_add(1, Relaxed);
}

fn is_a_buffer_s(view: &View) -> bool {
    matches!(view, View::Shader(_, Some(words)) | View::Unordered(_, _, Some(words)) if words[1] == u32::from(BUFFER))
}

pub(super) fn say_ended() {
    static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let buffers = ENDED[0].load(Relaxed);
    if SAID[0].swap(buffers, Relaxed) == buffers || SAID[1].fetch_add(1, Relaxed) >= LINES_MOST {
        return;
    }
    tracing::info!(
        target: "coroq_gpu::host",
        buffers,
        others = ENDED[1].load(Relaxed),
        frame = crate::submission::frame::current(),
        "descriptor slots: emptied after the title had ended the view they showed, since the start (the first {LINES_MOST} \
         times a buffer's was)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: u32 = 1;

    fn view(writes: bool, words: [(usize, u32); 3]) -> View {
        let mut desc = [0; 10];
        for (at, word) in words {
            desc[at] = word;
        }
        if writes { View::Unordered(0, 0, Some(desc)) } else { View::Shader(0, Some(desc)) }
    }

    fn placed(writes: bool, dimension: u32, [format, stride, flags]: [u32; 3]) -> View {
        let (mut resource, mut desc) = ([0; 14], [0; 16]);
        (resource[0], desc[1]) = (dimension, 1);
        (desc[0], desc[5], desc[8]) = (format, stride, flags);
        View::Placed(writes, resource, desc)
    }

    #[test]
    fn a_kind_gives_back_a_view_of_the_same_kind() {
        for dimension in 0..=11 {
            for writes in [false, true] {
                let kind = kind_of(&view(writes, [(1, dimension), (0, R32_FLOAT), (0, R32_FLOAT)]));
                let Some(like) = like(kind) else {
                    assert!(dimension == 0 && !writes);
                    continue;
                };
                assert_eq!(kind_of(&like), kind, "{like:?}");
                assert_eq!(is_a_buffer_s(&like), dimension == 1);
                assert_eq!(matches!(like, View::Unordered(..)), writes);
            }
        }
        assert_eq!(like(kind_of(&View::Constant(1 << 20, 256))), Some(View::Constant(0, 0)));
        assert_eq!(like(kind_of(&View::Sampler([1; 13]))), None);
    }

    #[test]
    fn a_buffer_written_by_format_is_told_from_one_written_by_byte() {
        let format = |view: &View| match like(kind_of(view)) {
            Some(View::Unordered(0, 0, Some(words))) => (words[1], words[0]),
            other => panic!("{other:?}"),
        };
        assert_eq!(format(&placed(true, 1, [R32_FLOAT, 0, 0])), (1, R32_FLOAT));
        assert_eq!(format(&placed(true, 1, [R32_UINT, 0, 0])), (1, R32_UINT));
        assert_eq!(format(&placed(true, 1, [39, 0, RAW])), (1, 0));
        assert_eq!(format(&placed(true, 1, [0, 16, 0])), (1, 0));
        assert_eq!(kind_of(&placed(false, 1, [0, 16, 0])), BUFFER);
    }

    #[test]
    fn a_slot_keeps_the_last_kind_it_showed() {
        let shown = ShownKinds::with(2);
        assert_eq!(shown.like(1), None);
        shown.shows(1, &View::Constant(1, 1));
        shown.shows(1, &placed(false, 1, [0, 16, 0]));
        assert!(shown.like(1).as_ref().is_some_and(is_a_buffer_s) && shown.like(0).is_none());
        shown.shows(2, &View::Constant(1, 1));
        assert_eq!(shown.like(2), None);
        let off = ShownKinds::with(0);
        off.shows(0, &View::Constant(1, 1));
        assert_eq!(off.like(0), None);
    }
}
