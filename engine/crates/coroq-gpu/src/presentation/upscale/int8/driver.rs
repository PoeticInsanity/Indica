// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, CString, c_char, c_void};

const CREATE_CU_MODULE: u32 = 0xAD1A_677D;
const CREATE_CU_FUNCTION: u32 = 0xE243_6E22;
const LAUNCH_CU_KERNEL_CHAIN: u32 = 0x2497_3538;
pub(super) const NVAPI_ERROR: i32 = -1;

pub(super) type MakeModule = unsafe extern "C" fn(*mut c_void, *const c_void, u32, *mut *mut c_void) -> i32;
pub(super) type MakeFunction = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char, *mut *mut c_void) -> i32;
pub(super) type Launch = unsafe extern "C" fn(*mut c_void, *const Launched, u32) -> i32;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Launched {
    pub(super) function: usize,
    pub(super) grid: [u32; 3],
    pub(super) block: [u32; 3],
    pub(super) shared: u32,
    pub(super) given: *const u64,
    pub(super) size: u32,
}

const _: () = assert!(
    size_of::<Launched>() == 56 && std::mem::offset_of!(Launched, given) == 40 && std::mem::offset_of!(Launched, size) == 48
);

#[derive(Clone, Copy)]
pub(super) struct Driver {
    pub(super) make_module: MakeModule,
    pub(super) make_function: MakeFunction,
    pub(super) launch: Launch,
}

impl Driver {
    pub(super) fn found() -> Option<Driver> {
        type Query = unsafe extern "C" fn(u32) -> *mut c_void;
        let query = unsafe { crate::platform::proc_address("nvapi64.dll", c"nvapi_QueryInterface") }?;
        let query: Query = unsafe { std::mem::transmute::<*const c_void, Query>(query) };
        let function = |id: u32| Some(unsafe { query(id) }).filter(|found| !found.is_null());
        let [module, program, launch] =
            [CREATE_CU_MODULE, CREATE_CU_FUNCTION, LAUNCH_CU_KERNEL_CHAIN].map(function);
        unsafe {
            Some(Driver {
                make_module: std::mem::transmute::<*mut c_void, MakeModule>(module?),
                make_function: std::mem::transmute::<*mut c_void, MakeFunction>(program?),
                launch: std::mem::transmute::<*mut c_void, Launch>(launch?),
            })
        }
    }

    pub(super) fn function(&self, device: *mut c_void, module: &[u64], name: &CStr) -> Result<usize, String> {
        let size = u32::try_from(size_of_val(module)).map_err(|_| "a module too large".to_owned())?;
        let mut held = std::ptr::null_mut();
        let status = unsafe { (self.make_module)(device, module.as_ptr().cast(), size, &mut held) };
        if status != 0 || held.is_null() {
            return Err(format!("the driver did not take the module of {} (status {status})", name.to_string_lossy()));
        }
        let name: CString = name.to_owned();
        let mut function = std::ptr::null_mut();
        let status = unsafe { (self.make_function)(device, held, name.as_ptr(), &mut function) };
        if status != 0 || function.is_null() {
            return Err(format!("the driver did not find {} in its module (status {status})", name.to_string_lossy()));
        }
        Ok(function as usize)
    }
}
