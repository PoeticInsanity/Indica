// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use super::super::held;

const CREATE_CU_MODULE: u32 = 0xAD1A_677D;
#[cfg(test)]
const CREATE_CU_FUNCTION: u32 = 0xE243_6E22;
const NVAPI_ERROR: i32 = -1;

pub(super) type MakeModule = unsafe extern "C" fn(*mut c_void, *const c_void, u32, *mut *mut c_void) -> i32;

#[derive(Debug)]
pub(super) struct Rebuilt {
    pub(super) address: usize,
    pub(super) size: u32,
    pub(super) module: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Counts {
    pub(super) calls: u32,
    which: u32,
    pub(super) refused: u32,
    pub(super) last_error: i32,
    pub(super) unknown: u32,
    pub(super) first_unknown: [usize; 2],
}

impl Counts {
    const NONE: Counts = Counts { calls: 0, which: 0, refused: 0, last_error: 0, unknown: 0, first_unknown: [0; 2] };

    pub(super) fn taken(&self) -> u32 {
        self.which.count_ones()
    }

    pub(super) fn still_out(&self, needed: u32) -> u32 {
        (needed & !self.which).count_ones()
    }

    fn unknown(&mut self, address: usize, size: u32) {
        if self.unknown == 0 {
            self.first_unknown = [address, size as usize];
        }
        self.unknown += 1;
    }

    fn answered(&mut self, nth: usize, status: i32) {
        if status == 0 {
            self.which |= 1 << nth;
        } else {
            self.refused += 1;
            self.last_error = status;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Function {
    Ours,
    Missing,
    Drivers,
    Anothers,
}

static DRIVER: OnceLock<MakeModule> = OnceLock::new();
static REBUILT: OnceLock<Vec<Rebuilt>> = OnceLock::new();
static COUNTS: Mutex<Counts> = Mutex::new(Counts::NONE);

fn from_the_driver(function: u32) -> Option<*mut c_void> {
    type Query = unsafe extern "C" fn(u32) -> *mut c_void;
    let query = unsafe { crate::platform::proc_address("nvapi64.dll", c"nvapi_QueryInterface") }?;
    let query: Query = unsafe { std::mem::transmute::<*const c_void, Query>(query) };
    let found = unsafe { query(function) };
    (!found.is_null()).then_some(found)
}

pub(super) fn drivers() -> Option<MakeModule> {
    from_the_driver(CREATE_CU_MODULE).map(|found| unsafe { std::mem::transmute::<*mut c_void, MakeModule>(found) })
}

pub(super) fn before(driver: MakeModule) -> usize {
    let _ = DRIVER.set(driver);
    ours()
}

fn ours() -> usize {
    make as MakeModule as usize
}

pub(super) fn whose(address: usize) -> Function {
    match address {
        0 => Function::Missing,
        _ if address == ours() => Function::Ours,
        _ if DRIVER.get().is_some_and(|&driver| driver as usize == address) => Function::Drivers,
        _ => Function::Anothers,
    }
}

pub(super) fn serve(rebuilt: Vec<Rebuilt>) {
    let _ = REBUILT.set(rebuilt);
}

pub(super) fn counts() -> Counts {
    *held(&COUNTS)
}

#[cfg(test)]
pub(super) fn served() -> &'static [Rebuilt] {
    REBUILT.get().map_or(&[], Vec::as_slice)
}

#[cfg(test)]
pub(super) fn programs_of(device: *mut c_void, address: usize, size: u32, names: &[std::ffi::CString]) -> usize {
    type MakeFunction = unsafe extern "C" fn(*mut c_void, *mut c_void, *const std::ffi::c_char, *mut *mut c_void) -> i32;
    let found = from_the_driver(CREATE_CU_FUNCTION).expect("a driver that runs the model");
    let function: MakeFunction = unsafe { std::mem::transmute::<*mut c_void, MakeFunction>(found) };
    let mut module = std::ptr::null_mut();
    assert_eq!(unsafe { make(device, address as _, size, &mut module) }, 0);
    let there = |name: &&std::ffi::CString| {
        let mut program = std::ptr::null_mut();
        unsafe { function(device, module, name.as_ptr(), &mut program) == 0 && !program.is_null() }
    };
    names.iter().filter(there).count()
}

fn known(rebuilt: &[Rebuilt], address: usize, size: u32) -> Option<(usize, &Rebuilt)> {
    rebuilt.iter().enumerate().find(|(_, one)| one.address == address && one.size == size)
}

unsafe extern "C" fn make(device: *mut c_void, code: *const c_void, size: u32, module: *mut *mut c_void) -> i32 {
    held(&COUNTS).calls += 1;
    let Some(driver) = DRIVER.get() else { return NVAPI_ERROR };
    let Some((nth, ours)) = REBUILT.get().and_then(|rebuilt| known(rebuilt, code as usize, size)) else {
        if !code.is_null() {
            held(&COUNTS).unknown(code as usize, size);
        }
        return unsafe { driver(device, code, size, module) };
    };
    let bytes = std::mem::size_of_val(&ours.module[..]) as u32;
    let status = unsafe { driver(device, ours.module.as_ptr().cast(), bytes, module) };
    held(&COUNTS).answered(nth, status);
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn driver(_: *mut c_void, code: *const c_void, size: u32, _: *mut *mut c_void) -> i32 {
        SEEN.lock().unwrap().push((code as usize, size));
        if size == 24 { -5 } else { 0 }
    }

    #[test]
    fn only_the_known_modules_are_swapped_and_every_call_is_counted() {
        let entry = before(driver);
        assert_eq!(
            [entry, 0, driver as MakeModule as usize, 0x7FF0].map(whose),
            [Function::Ours, Function::Missing, Function::Drivers, Function::Anothers]
        );
        let entry: MakeModule = unsafe { std::mem::transmute::<usize, MakeModule>(entry) };
        let call = |address: usize, size: u32| unsafe { entry(std::ptr::null_mut(), address as _, size, std::ptr::null_mut()) };
        assert_eq!(call(0, 0), 0, "a call made before the kernels are ready goes to the driver");
        assert_eq!(counts(), Counts { calls: 1, ..Counts::NONE }, "it only asks whether the driver has the function");
        let rebuilt = vec![
            Rebuilt { address: 0x1000, size: 0x50, module: vec![1, 2] },
            Rebuilt { address: 0x2000, size: 0x60, module: vec![1, 2, 3] },
            Rebuilt { address: 0x4000, size: 0x70, module: vec![1] },
        ];
        let ours = [0, 1, 2].map(|i: usize| rebuilt[i].module.as_ptr() as usize);
        serve(rebuilt);
        assert_eq!([call(0x1000, 0x50), call(0x4000, 0x70), call(0x1000, 0x50)], [0; 3]);
        assert_eq!((counts().taken(), counts().calls), (2, 4), "one that is asked for again is one module");
        assert_eq!([0b101, 0b110, 0b010].map(|needed| counts().still_out(needed)), [0, 1, 1]);
        assert_eq!([call(0x1000, 0x58), call(0x3000, 0x50)], [0; 2]);
        assert_eq!(call(0x2000, 0x60), -5);
        assert_eq!(
            *SEEN.lock().unwrap(),
            [(0, 0), (ours[0], 16), (ours[2], 8), (ours[0], 16), (0x1000, 0x58), (0x3000, 0x50), (ours[1], 24)]
        );
        let all = Counts { calls: 7, which: 0b101, refused: 1, last_error: -5, unknown: 2, first_unknown: [0x1000, 0x58] };
        assert_eq!(counts(), all);
    }
}
