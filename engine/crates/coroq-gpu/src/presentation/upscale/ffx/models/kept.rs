// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows::core::IUnknown;

const PROGRAM: usize = 0x8E68;
const OBJECTS: usize = 3;
const BINDINGS: usize = PROGRAM - OBJECTS * size_of::<usize>();
const MARK: usize = 20;

#[repr(C)]
pub(super) struct Blob {
    pub(super) data: *const u8,
    pub(super) size: u32,
}

#[repr(C)]
struct Description {
    flags: u32,
    samplers: *const [u32; 5],
    sampler_count: usize,
    constants: *const [u32; 2],
    constant_count: u32,
    name: [u16; 64],
    stage: u32,
    indirect: u32,
    format: u32,
    wave_32: u8,
}

#[repr(C)]
#[derive(Clone)]
struct Made {
    objects: [Option<IUnknown>; OBJECTS],
    bindings: [u8; BINDINGS],
}

unsafe impl Send for Made {}

const _: () = {
    assert!(size_of::<Made>() == PROGRAM);
    assert!(size_of::<Description>() == 0xB8);
    assert!(std::mem::offset_of!(Description, name) == 0x24);
};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    mark: Vec<u8>,
    size: u32,
    words: [u32; 5],
    samplers: Vec<[u32; 5]>,
    constants: Vec<[u32; 2]>,
}

impl Key {
    unsafe fn of(blob: *const Blob, description: *const c_void) -> Self {
        let (blob, of) = unsafe { (&*blob, &*description.cast::<Description>()) };
        Self {
            mark: unsafe { listed(blob.data, MARK.min(blob.size as usize)) },
            size: blob.size,
            words: [of.flags, of.stage, of.indirect, of.format, of.wave_32.into()],
            samplers: unsafe { listed(of.samplers, of.sampler_count) },
            constants: unsafe { listed(of.constants, of.constant_count as usize) },
        }
    }
}

unsafe fn listed<T: Copy>(from: *const T, count: usize) -> Vec<T> {
    if from.is_null() || count == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(from, count) }.to_vec() }
}

struct Kept(Mutex<BTreeMap<Key, Box<Made>>>);

static KEPT: Kept = Kept(Mutex::new(BTreeMap::new()));

impl Kept {
    fn all(&self) -> MutexGuard<'_, BTreeMap<Key, Box<Made>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    unsafe fn keep(&self, blob: *const Blob, description: *const c_void, made: *const c_void) {
        let made = Box::new(unsafe { &*made.cast::<Made>() }.clone());
        self.all().insert(unsafe { Key::of(blob, description) }, made);
    }

    unsafe fn give(&self, blob: *const Blob, description: *const c_void, to: *mut c_void) -> bool {
        let all = self.all();
        let Some(made) = all.get(&unsafe { Key::of(blob, description) }) else { return false };
        unsafe { to.cast::<Made>().write(Made::clone(made)) };
        true
    }
}

pub(super) unsafe fn keep(blob: *const Blob, description: *const c_void, made: *const c_void) {
    unsafe { KEPT.keep(blob, description, made) }
}

pub(super) unsafe fn give(blob: *const Blob, description: *const c_void, to: *mut c_void) -> bool {
    unsafe { KEPT.give(blob, description, to) }
}

pub(in crate::presentation::upscale) fn programs_kept() -> usize {
    KEPT.all().len()
}

#[cfg(test)]
pub(in crate::presentation::upscale) fn forget_programs() {
    KEPT.all().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCreateBlob;
    use windows::core::Interface;

    fn holders(object: &IUnknown) -> u32 {
        let vtable = object.vtable();
        unsafe {
            (vtable.AddRef)(object.as_raw());
            (vtable.Release)(object.as_raw())
        }
    }

    fn nothing() -> Box<Made> {
        Box::new(Made { objects: [None, None, None], bindings: [0; BINDINGS] })
    }

    #[test]
    fn a_kept_program_is_given_whole_and_each_of_its_owners_holds_it() {
        let kept = Kept(Mutex::new(BTreeMap::new()));
        let [root, pipeline]: [IUnknown; 2] = [64, 32].map(|size| unsafe { D3DCreateBlob(size) }.unwrap().cast().unwrap());
        let samplers = [[1, 2, 3, 4, 5]];
        let constants = [[104, 4], [26, 4]];
        let description = |flags: u32| Description {
            flags,
            samplers: samplers.as_ptr(),
            sampler_count: 1,
            constants: constants.as_ptr(),
            constant_count: 2,
            name: [7; 64],
            stage: 4,
            indirect: 0,
            format: 0,
            wave_32: 0,
        };
        let code = [[1u8; 40], [2u8; 40]];
        let blob = |at: usize, size: u32| Blob { data: code[at].as_ptr(), size };
        let mut made = nothing();
        made.objects = [Some(root.clone()), None, Some(pipeline.clone())];
        made.bindings[..4].copy_from_slice(&[9, 8, 7, 6]);
        let one = (blob(0, 40), description(0));
        let at = |(blob, description): &(Blob, Description)| (&raw const *blob, (&raw const *description).cast::<c_void>());
        let give = |of: &(Blob, Description)| {
            let mut to = nothing();
            let given = unsafe { kept.give(at(of).0, at(of).1, (&raw mut *to).cast()) };
            given.then_some(to)
        };
        assert!(give(&one).is_none(), "nothing is kept yet");
        unsafe { kept.keep(at(&one).0, at(&one).1, (&raw const *made).cast()) };
        drop(made);
        assert_eq!([&root, &pipeline].map(holders), [2; 2], "ours and the kept one's");
        let first = give(&one).expect("kept");
        let second = give(&(blob(0, 40), description(0))).expect("the same program, described again");
        assert_eq!((&first.bindings[..], &first.bindings[..5]), (&second.bindings[..], &[9, 8, 7, 6, 0][..]));
        assert_eq!(first.objects, [Some(root.clone()), None, Some(pipeline.clone())]);
        drop((first, second));
        assert_eq!([&root, &pipeline].map(holders), [2; 2], "each owner gave its own back");
        for other in [(blob(1, 40), description(0)), (blob(0, 32), description(0)), (blob(0, 40), description(1))] {
            assert!(give(&other).is_none(), "another program");
        }
        drop(kept);
        assert_eq!([&root, &pipeline].map(holders), [1; 2]);
    }
}
