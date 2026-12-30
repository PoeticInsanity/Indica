// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use std::ffi::c_void;

type Hook = unsafe extern "C" fn(*mut c_void, u64, u32, *mut c_void);

#[repr(C)]
pub struct VexFilter {
    base: u64,
    size: u64,
    image: *const u8,
    hook: Hook,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn coroq_vex_filter(engine: *mut c_void, address: u64, length: u32, filter: *const VexFilter) {
    let filter = unsafe { &*filter };
    let offset = address.wrapping_sub(filter.base);
    if offset >= filter.size || matches!(unsafe { filter.image.add(offset as usize).read() }, 0xc4 | 0xc5) {
        unsafe { (filter.hook)(engine, address, length, std::ptr::null_mut()) };
    }
}
