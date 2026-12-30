// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::OnceCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BARRIER_LAYOUT_COPY_DEST, D3D12_HEAP_FLAG_CREATE_NOT_ZEROED, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT,
    D3D12_RESOURCE_DESC1, ID3D12GraphicsCommandList, ID3D12ProtectedResourceSession, ID3D12Resource,
};
use windows::core::Interface;

use super::layouts::Layouts;
use super::lock;
use crate::device::object::This;
use crate::diag::turns::Turns;
use crate::host::frame_time::Origin;
use crate::host::{Host, HostList, retire};
use crate::memory::host_pools::{self, Pool};
use crate::presentation::middle_image;
use crate::submission::barriers::{LAYOUT_COPY_DEST, LAYOUT_COPY_SOURCE, LAYOUT_UNDEFINED, TextureBarrier, WHOLE, record_on};
use crate::submission::keep_contents::onto;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource::{HostTexture, host_copy_made};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_HISTORIES";
const COPIED: [u32; 2] = [LAYOUT_COPY_SOURCE, LAYOUT_COPY_DEST];

pub(super) const WRITE_OVER_THEIR_LAST: [u64; 6] = [
    0x2c3592e9bbad543f,
    0x78f54f95839e3adf,
    0xa1e563ed5a217ebb,
    0xd2f4f8e0e2610d8c,
    0xdff23b06e1a65b77,
    0xe6d8226a6870f577,
];

type Ranges = Vec<([u32; 6], u32)>;

static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
static IMAGES: AtomicU64 = AtomicU64::new(0);
static PUT_BACK: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);
static AHEAD: AtomicU64 = AtomicU64::new(0);

struct Kept {
    of: Weak<HostTexture>,
    copy: OnceCell<Option<ID3D12Resource>>,
    lately: bool,
    ready: bool,
}

unsafe impl Send for Kept {}

impl Kept {
    fn is_of(&self, texture: &Arc<HostTexture>) -> bool {
        self.of.as_ptr() == Arc::as_ptr(texture)
    }

    fn side(&self) -> Option<Side<'_>> {
        Some(Side { texture: self.copy.get()?.as_ref()?, ranges: vec![(WHOLE, LAYOUT_COPY_DEST)] })
    }

    fn side_once_made(&self, host: &Host, texture: &HostTexture) -> Option<Side<'_>> {
        self.copy.get_or_init(|| made_like(host, texture, ("of what the title writes over from one image to the next", SWITCH)));
        self.side()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.copy.take().flatten().into_iter().for_each(retire);
    }
}

struct Side<'a> {
    texture: &'a ID3D12Resource,
    ranges: Ranges,
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    super::moves()
        && *ASKED.get_or_init(|| {
            let on = middle_image::brings(SWITCH);
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "the image in the middle: what the title writes over from one image to the next is put back for it as the \
                 title's image found it ({SWITCH})"
            );
            on
        })
}

fn writes_over_its_last(program: u64) -> bool {
    #[cfg(test)]
    if lock(&for_test::PROGRAMS).contains(&program) {
        return true;
    }
    WRITE_OVER_THEIR_LAST.contains(&program)
}

pub(super) fn note<F: IntoIterator<Item = usize>>(list: &HostList, program: u64, stores: impl FnOnce() -> F) {
    if writes_over_its_last(program) && asked() {
        stores().into_iter().filter_map(|texture| host_copy_made(texture as This)).for_each(|texture| list.note_history(texture));
    }
}

fn is_among(all: &[Arc<HostTexture>], texture: &Arc<HostTexture>) -> bool {
    all.iter().any(|one| Arc::ptr_eq(one, texture))
}

fn known(ranges: Ranges) -> Option<Ranges> {
    ranges.iter().all(|(_, layout)| *layout != LAYOUT_UNDEFINED).then_some(ranges)
}

fn turned(texture: *mut c_void, ranges: &[([u32; 6], u32)], copied: u32, there: bool) -> impl Iterator<Item = TextureBarrier> {
    ranges.iter().filter(move |(_, own)| *own != copied).map(move |&(range, own)| {
        let [from, to] = if there { [own, copied] } else { [copied, own] };
        onto(texture, range, from, to, 0)
    })
}

fn copied(list: &ID3D12GraphicsCommandList, copies: &[[Side<'_>; 2]]) {
    let sides = || copies.iter().flat_map(|sides| sides.iter().zip(COPIED));
    let all = |there: bool| -> Vec<TextureBarrier> {
        sides().flat_map(|(side, copied)| turned(side.texture.as_raw(), &side.ranges, copied, there)).collect()
    };
    record_on(list, &[], &all(true));
    for [from, to] in copies {
        unsafe { list.CopyResource(to.texture, from.texture) };
    }
    record_on(list, &[], &all(false));
}

pub(super) fn made_like(host: &Host, texture: &HostTexture, (what, switch): (&str, &str)) -> Option<ID3D12Resource> {
    let desc = unsafe { texture.texture.GetDesc() };
    let like = D3D12_RESOURCE_DESC1 {
        Dimension: desc.Dimension,
        Width: desc.Width,
        Height: desc.Height,
        DepthOrArraySize: desc.DepthOrArraySize,
        MipLevels: desc.MipLevels,
        Format: desc.Format,
        SampleDesc: desc.SampleDesc,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    let result = unsafe {
        host.device10()?.CreateCommittedResource3(
            &heap,
            D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
            &like,
            D3D12_BARRIER_LAYOUT_COPY_DEST,
            None,
            None::<&ID3D12ProtectedResourceSession>,
            None,
            &mut made,
        )
    };
    tracing::info!(
        target: "coroq_gpu::host",
        error = result.err().map(tracing::field::display),
        "the image in the middle: a copy {what}: {}x{}x{}, {} levels, format {} ({switch})",
        desc.Width,
        desc.Height,
        desc.DepthOrArraySize,
        desc.MipLevels,
        desc.Format.0
    );
    if let Some(made) = &made {
        host_pools::committed(Pool::Copies, &heap, made);
    }
    made
}

#[derive(Default)]
pub(super) struct Histories {
    on: bool,
    written: Vec<Arc<HostTexture>>,
    found: Vec<Arc<HostTexture>>,
}

impl Histories {
    pub(super) fn note(&mut self, written: &[Arc<HostTexture>]) {
        for texture in written {
            if !is_among(&self.written, texture) {
                self.written.push(texture.clone());
            }
        }
    }

    pub(super) fn found(&mut self, host: &Host, number: u64, layouts: &Layouts) {
        static TURNS: Turns = Turns::of(SWITCH);
        self.on = asked() && TURNS.on();
        if !self.on {
            return;
        }
        let kept = lock(&KEPT);
        let mut behind = Vec::new();
        for (kept, texture) in kept.iter().filter(|kept| kept.lately).filter_map(|kept| Some((kept, kept.of.upgrade()?))) {
            if kept.ready {
                self.found.push(texture);
            } else if let Some(ranges) = known(layouts.began(&texture))
                && let Some(copy) = kept.side_once_made(host, &texture)
            {
                behind.push((texture, (ranges, copy)));
            }
        }
        if behind.is_empty() {
            return;
        }
        let (written, copies): (Vec<_>, Vec<_>) = behind.into_iter().unzip();
        let from = written.iter().map(|texture| &texture.texture);
        let copies: Vec<_> = from.zip(copies).map(|(texture, (ranges, copy))| [Side { texture, ranges }, copy]).collect();
        let name = "layer: what the title writes over from one image to the next, before it does";
        if let Some(list) = host.recorded_beside(number, name, Vec::new(), |list| copied(list, &copies)) {
            unsafe { host.execute_lists_from(Origin::Small, GRAPHICS, &[Some(list)]) };
            AHEAD.fetch_add(1, Ordering::Relaxed);
            self.found.extend(written);
        }
    }

    pub(super) fn ends(&self) {
        let mut kept = lock(&KEPT);
        kept.retain(|kept| kept.of.strong_count() != 0);
        for kept in kept.iter_mut() {
            (kept.lately, kept.ready) = (self.written.iter().any(|texture| kept.is_of(texture)), false);
        }
        for texture in &self.written {
            if !kept.iter().any(|kept| kept.is_of(texture)) {
                kept.push(Kept { of: Arc::downgrade(texture), copy: OnceCell::new(), lately: true, ready: false });
            }
        }
    }

    pub(super) fn put_back(&self, list: &ID3D12GraphicsCommandList, layouts: &Layouts) {
        let kept = lock(&KEPT);
        let copies: Vec<_> = self
            .written
            .iter()
            .filter(|texture| is_among(&self.found, texture))
            .filter_map(|texture| {
                let from = kept.iter().find(|kept| kept.is_of(texture))?.side()?;
                Some([from, Side { texture: &texture.texture, ranges: known(layouts.began(texture))? }])
            })
            .collect();
        copied(list, &copies);
    }

    pub(super) fn keeps(&self, host: &Host, list: &ID3D12GraphicsCommandList) {
        if !self.on {
            return;
        }
        let mut kept = lock(&KEPT);
        let copies: Vec<_> = kept
            .iter_mut()
            .filter_map(|kept| {
                let texture = self.written.iter().find(|texture| kept.is_of(texture))?;
                let ranges = known(texture.layouts())?;
                kept.ready = kept.side_once_made(host, texture).is_some();
                let kept: &Kept = kept;
                Some([Side { texture: &texture.texture, ranges }, kept.side()?])
            })
            .collect();
        copied(list, &copies);
    }

    pub(super) fn drawn(&self, drawn: bool) {
        if !drawn {
            lock(&KEPT).iter_mut().for_each(|kept| kept.ready = false);
        } else if self.on {
            let put_back = self.written.iter().filter(|texture| is_among(&self.found, texture)).count();
            for (count, more) in [(&IMAGES, 1), (&PUT_BACK, put_back), (&LEFT, self.written.len() - put_back)] {
                count.fetch_add(more as u64, Ordering::Relaxed);
            }
        }
    }
}

impl Drop for Histories {
    fn drop(&mut self) {
        let held: Vec<_> = self.written.drain(..).chain(self.found.drain(..)).collect();
        if !held.is_empty() {
            retire(held);
        }
    }
}

pub(super) fn taken() -> String {
    if !asked() {
        return String::new();
    }
    let [images, put_back, left, ahead] = [&IMAGES, &PUT_BACK, &LEFT, &AHEAD].map(|count| count.swap(0, Ordering::Relaxed));
    format!(
        "{put_back} textures the title writes over from one image to the next back as its own image found them in \
         {images} images, {left} not, {ahead} lists sent ahead of an image to keep them ({SWITCH}); "
    )
}

#[cfg(test)]
pub(crate) mod for_test {
    use std::sync::Mutex;

    pub(super) static PROGRAMS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

    pub(crate) fn writes_over_its_last(program: &str) {
        super::lock(&PROGRAMS).push(super::super::still::hashed(program).expect("the hash of a program"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::barriers::{LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS};

    const LEVEL: [[u32; 6]; 3] = [[0, 0, 0, 0, 0, 0], [1, 0, 0, 0, 0, 0], [2, 0, 0, 0, 0, 0]];

    #[test]
    fn each_level_goes_there_and_back_from_the_layout_it_was_left_in() {
        let left = [(LEVEL[0], LAYOUT_COMMON), (LEVEL[1], LAYOUT_UNORDERED_ACCESS), (LEVEL[2], LAYOUT_COPY_DEST)];
        let moves = |there| {
            turned(std::ptr::null_mut(), &left, LAYOUT_COPY_DEST, there)
                .map(|barrier| (barrier.sub, barrier.layout, barrier.flags))
                .collect::<Vec<_>>()
        };
        let [common, stored] = [[LAYOUT_COMMON, LAYOUT_COPY_DEST], [LAYOUT_UNORDERED_ACCESS, LAYOUT_COPY_DEST]];
        let back = |[own, copied]: [u32; 2]| [copied, own];
        assert_eq!(moves(true), [(LEVEL[0], common, 0), (LEVEL[1], stored, 0)]);
        assert_eq!(moves(false), [(LEVEL[0], back(common), 0), (LEVEL[1], back(stored), 0)]);
    }

    #[test]
    fn a_texture_with_a_level_that_holds_nothing_is_not_copied() {
        let ranges = |last| vec![(LEVEL[0], LAYOUT_COMMON), (LEVEL[1], last)];
        assert_eq!(known(ranges(LAYOUT_COPY_SOURCE)), Some(ranges(LAYOUT_COPY_SOURCE)));
        assert_eq!(known(ranges(LAYOUT_UNDEFINED)), None);
    }

    #[test]
    fn what_writes_over_its_last_runs_in_both_images() {
        assert!(WRITE_OVER_THEIR_LAST.is_sorted_by(|a, b| a < b));
        let both = |&program: &u64| writes_over_its_last(program) && !super::super::still::is_left_out(program);
        assert!(WRITE_OVER_THEIR_LAST.iter().all(both));
    }
}
