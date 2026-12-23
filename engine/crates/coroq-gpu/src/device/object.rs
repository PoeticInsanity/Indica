// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use crate::submission::list::Place;

pub type HRESULT = i32;
pub const S_OK: HRESULT = 0;
pub(crate) const S_FALSE: HRESULT = 1;
pub(crate) const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
pub(crate) const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
pub(crate) const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
pub(crate) const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
pub(crate) const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
pub(crate) const NOT_FOUND: HRESULT = 0x887A_0002_u32 as i32;
pub(crate) const MORE_DATA: HRESULT = 0x887A_0003_u32 as i32;

pub type Iid = [u8; 16];

pub const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Iid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

pub fn format_guid(g: &Iid) -> String {
    let a = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let b = u16::from_le_bytes([g[4], g[5]]);
    let c = u16::from_le_bytes([g[6], g[7]]);
    let d: String = g[8..].iter().map(|x| format!("{x:02x}")).collect();
    format!("{a:08x}-{b:04x}-{c:04x}-{}-{}", &d[..4], &d[4..])
}

#[repr(C)]
pub struct Object {
    functions: *const *const (),
    bits: u32,
    refs: AtomicU32,
}
unsafe impl Sync for Object {}

impl Object {
    pub(crate) const fn new<const N: usize>(table: &'static Table<N>) -> Self {
        Object {
            functions: table.0.as_ptr(),
            bits: 0,
            refs: AtomicU32::new(0),
        }
    }

    pub(crate) fn table(&self) -> *const *const () {
        self.functions
    }
}

pub(crate) type This = *const Object;

#[repr(transparent)]
pub(crate) struct Table<const N: usize>(pub [*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}

pub(crate) extern "system" fn add_ref(this: This) -> u32 {
    unsafe { &*this }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

pub(crate) extern "system" fn release(this: This) -> u32 {
    let refs = &unsafe { &*this }.refs;
    let _ = refs.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    refs.load(Ordering::Relaxed)
}

pub(crate) fn answer(kind: usize, iid: *const Iid, found: Option<This>, out: *mut This) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let hr = match found {
        Some(object) => {
            add_ref(object);
            unsafe { out.write(object) };
            return S_OK;
        }
        None => E_NOINTERFACE,
    };
    let iid = unsafe { iid.as_ref() }.map(format_guid).unwrap_or_default();
    tracing::warn!(object = KINDS[kind], %iid, "interface: not known, none is given");
    unsafe { out.write(std::ptr::null()) };
    hr
}

pub(crate) fn is(iid: *const Iid, known: &[Iid]) -> bool {
    unsafe { iid.as_ref() }.is_some_and(|i| known.contains(i))
}

pub(crate) fn hand_out<T>(
    kind: usize,
    object: Box<T>,
    iid: *const Iid,
    known: &[Iid],
    out: *mut This,
) -> HRESULT {
    if !is(iid, known) {
        return answer(kind, iid, None, out);
    }
    if out.is_null() {
        return S_FALSE;
    }
    answer(kind, iid, Some(Box::into_raw(object).cast()), out)
}

pub(crate) fn release_boxed<T>(this: This) -> u32 {
    release_boxed_leaving::<T>(this, |_| Place::None)
}

pub(crate) fn release_boxed_leaving<T>(this: This, leave: impl FnOnce(&T) -> Place) -> u32 {
    one_less(this, || {
        if !crate::submission::list::puts_off_an_end(this, end::<T>, || leave(unsafe { &*this.cast::<T>() })) {
            unsafe { end::<T>(this) };
        }
    })
}

pub(crate) fn release_boxed_held<T, G>(this: This, hold: impl FnOnce() -> G) -> u32 {
    one_less(this, || {
        let held = hold();
        unsafe { end::<T>(this) };
        drop(held);
    })
}

fn one_less(this: This, last: impl FnOnce()) -> u32 {
    let refs = &unsafe { &*this }.refs;
    match refs.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)) {
        Ok(1) => {
            last();
            0
        }
        Ok(n) => n - 1,
        Err(_) => 0,
    }
}

unsafe fn end<T>(this: This) {
    crate::tape::note(crate::tape::Hook::ObjectGone, &[this as u64], &[]);
    forget_private_data(this as usize);
    drop(unsafe { Box::from_raw(this.cast_mut().cast::<T>()) });
}

type PrivateData = BTreeMap<(usize, Iid), Vec<u8>>;

static PRIVATE_DATA: Mutex<PrivateData> = Mutex::new(BTreeMap::new());

static PRIVATE_DATA_HELD: AtomicUsize = AtomicUsize::new(0);

fn lock_private_data() -> std::sync::MutexGuard<'static, PrivateData> {
    PRIVATE_DATA.lock().unwrap_or_else(|e| e.into_inner())
}

fn no_private_data() -> bool {
    PRIVATE_DATA_HELD.load(Ordering::Acquire) == 0
}

fn forget_private_data(object: usize) {
    if !no_private_data() {
        forget_private_data_in(&mut lock_private_data(), &PRIVATE_DATA_HELD, object);
    }
}

fn forget_private_data_in(data: &mut PrivateData, held: &AtomicUsize, object: usize) {
    let ids = (object, [0; 16])..=(object, [u8::MAX; 16]);
    while let Some(key) = data.range(ids.clone()).next().map(|(&key, _)| key) {
        data.remove(&key);
    }
    held.store(data.len(), Ordering::Release);
}

extern "system" fn get_private_data(
    this: This,
    id: *const Iid,
    size: *mut u32,
    data: *mut u8,
) -> HRESULT {
    let (Some(id), Some(size)) = (unsafe { (id.as_ref(), size.as_mut()) }) else {
        return E_INVALIDARG;
    };
    if no_private_data() {
        *size = 0;
        return NOT_FOUND;
    }
    let map = lock_private_data();
    let Some(value) = map.get(&(this as usize, *id)) else {
        *size = 0;
        return NOT_FOUND;
    };
    let len = value.len() as u32;
    let room = std::mem::replace(size, len);
    if data.is_null() {
        return S_OK;
    }
    if room < len {
        return MORE_DATA;
    }
    unsafe { data.copy_from_nonoverlapping(value.as_ptr(), value.len()) };
    S_OK
}

extern "system" fn set_private_data(
    this: This,
    id: *const Iid,
    size: u32,
    data: *const u8,
) -> HRESULT {
    let Some(&id) = (unsafe { id.as_ref() }) else {
        return E_INVALIDARG;
    };
    let mut map = lock_private_data();
    if data.is_null() {
        map.remove(&(this as usize, id));
    } else {
        let value = unsafe { std::slice::from_raw_parts(data, size as usize) };
        map.insert((this as usize, id), value.to_vec());
    }
    PRIVATE_DATA_HELD.store(map.len(), Ordering::Release);
    S_OK
}

pub(crate) const fn d3d12_object<const N: usize>(mut f: [*const (); N]) -> [*const (); N] {
    f[3] = get_private_data as *const ();
    f[4] = set_private_data as *const ();
    f[6] = set_name as *const ();
    f
}

static NAMED: std::sync::Mutex<Option<std::collections::HashMap<usize, String>>> = std::sync::Mutex::new(None);

pub(crate) fn title_name(this: This) -> Option<String> {
    NAMED.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.remove(&(this as usize))
}

pub(crate) extern "system" fn set_name(this: This, name: *const u16) -> HRESULT {
    let name = if name.is_null() {
        String::new()
    } else {
        let len = (0..).take_while(|&i| unsafe { *name.add(i) } != 0).count();
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) })
    };
    tracing::trace!(object = ?this, %name, "object: named");
    if crate::host::names_on() && !name.is_empty() {
        static COUNTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !COUNTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::debug!(%name, "object names: the title names its objects, the first");
        }
        let mut named = NAMED.lock().unwrap_or_else(|e| e.into_inner());
        named.get_or_insert_default().insert(this as usize, name);
    }
    S_OK
}

pub(crate) extern "system" fn parent_device(_: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let device = crate::device::title_device::device();
    answer(
        DEVICE,
        iid,
        crate::device::title_device::is_device_interface(iid).then_some(device),
        out,
    )
}

pub(crate) const DEVICE: usize = 0;
pub(crate) const DXGI_DEVICE: usize = 1;
pub(crate) const ADAPTER: usize = 2;
pub(crate) const FACTORY: usize = 3;
pub(crate) const OUTPUT: usize = 4;
pub(crate) const HEAP: usize = 5;
pub(crate) const RESOURCE: usize = 6;
pub(crate) const FENCE: usize = 7;
pub(crate) const QUEUE: usize = 8;
pub(crate) const ALLOCATOR: usize = 9;
pub(crate) const LIST: usize = 10;
pub(crate) const DESCRIPTOR_HEAP: usize = 11;
pub(crate) const ROOT_SIGNATURE: usize = 12;
pub(crate) const QUERY_HEAP: usize = 13;
pub(crate) const COMMAND_SIGNATURE: usize = 14;
pub(crate) const PIPELINE: usize = 15;
const KINDS: [&str; 16] = [
    "device",
    "DXGI device",
    "adapter",
    "factory",
    "output",
    "heap",
    "resource",
    "fence",
    "command queue",
    "command allocator",
    "command list",
    "descriptor heap",
    "root signature",
    "query heap",
    "command signature",
    "pipeline state",
];

const STUB_SLOT_COUNT: usize = 160;

static STUB_LOGGED: [[AtomicBool; STUB_SLOT_COUNT]; KINDS.len()] =
    [const { [const { AtomicBool::new(false) }; STUB_SLOT_COUNT] }; KINDS.len()];

extern "system" fn missing<const KIND: usize, const SLOT: usize>() -> HRESULT {
    if KIND == DEVICE && SLOT == 37 {
        crate::host::ahead::observe(crate::host::ahead::Observe::Removal);
    }
    if !STUB_LOGGED[KIND][SLOT].swap(true, Ordering::Relaxed) {
        tracing::warn!(
            object = KINDS[KIND],
            slot = format_args!("{:#x}", SLOT * 8),
            caller = caller(),
            "method: not implemented"
        );
    }
    E_NOTIMPL
}

#[inline(never)]
fn caller() -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleHandleExW,
    };
    let mut frame = std::ptr::null_mut();
    if unsafe { RtlCaptureStackBackTrace(2, 1, &mut frame, std::ptr::null_mut()) } == 1 {
        let mut module = std::ptr::null_mut();
        let found = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                frame as *const u16,
                &mut module,
            )
        };
        if found != 0 {
            return format!("+{:#x}", frame as usize - module as usize);
        }
        return format!("{frame:?}");
    }
    String::new()
}

pub(crate) extern "system" fn ignore() -> HRESULT {
    S_OK
}

macro_rules! missing {
    ($kind:ident; $($slot:literal)*) => { [$(missing::<$kind, $slot> as *const ()),*] };
}

pub(crate) const fn missing_table<const KIND: usize, const N: usize>() -> [*const (); N] {
    let all = missing!(KIND;
        0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31
        32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60
        61 62 63 64 65 66 67 68 69 70 71 72 73 74 75 76 77 78 79 80 81 82 83 84 85 86 87 88 89
        90 91 92 93 94 95 96 97 98 99 100 101 102 103 104 105 106 107 108 109 110 111 112 113
        114 115 116 117 118 119 120 121 122 123 124 125 126 127 128 129 130 131 132 133 134 135
        136 137 138 139 140 141 142 143 144 145 146 147 148 149 150 151 152 153 154 155 156 157
        158 159
    );
    assert!(N <= all.len());
    let mut table = [std::ptr::null(); N];
    let mut i = 0;
    while i < N {
        table[i] = all[i];
        i += 1;
    }
    table[1] = add_ref as *const ();
    table[2] = release as *const ();
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Boxed {
        header: Object,
    }

    static TABLE: Table<3> =
        Table([std::ptr::null(), add_ref as *const (), release_boxed::<Boxed> as *const ()]);

    fn boxed() -> This {
        let object: This = Box::into_raw(Box::new(Boxed { header: Object::new(&TABLE) })).cast();
        add_ref(object);
        object
    }

    #[test]
    fn a_released_object_takes_only_its_own_range_out_of_the_table() {
        let (first, middle, last) = ([0; 16], [0x5a; 16], [u8::MAX; 16]);
        let mut data = PrivateData::from([
            ((0x1000, first), vec![1]),
            ((0x1000, middle), vec![2, 3]),
            ((0x1000, last), vec![4]),
            ((0x0fff, last), vec![8]),
            ((0x2000, first), vec![9]),
        ]);
        let held = AtomicUsize::new(data.len());
        forget_private_data_in(&mut data, &held, 0x1500);
        assert_eq!((data.len(), held.load(Ordering::Acquire)), (5, 5));
        forget_private_data_in(&mut data, &held, 0x1000);
        assert_eq!(data.keys().copied().collect::<Vec<_>>(), [(0x0fff, last), (0x2000, first)]);
        assert_eq!(held.load(Ordering::Acquire), 2);
        forget_private_data_in(&mut data, &held, 0x0fff);
        forget_private_data_in(&mut data, &held, 0x2000);
        assert_eq!((data.len(), held.load(Ordering::Acquire)), (0, 0));
    }

    #[test]
    fn private_data_is_read_back_until_its_object_is_released() {
        let one = guid(0x1111_2222, 0x3333, 0x4444, [1, 2, 3, 4, 5, 6, 7, 8]);
        let two = guid(0x5555_6666, 0x7777, 0x8888, [8, 7, 6, 5, 4, 3, 2, 1]);
        let (a, b) = (boxed(), boxed());
        let set = |object, id: &Iid, bytes: &[u8]| set_private_data(object, id, bytes.len() as u32, bytes.as_ptr());
        assert_eq!(set(a, &one, &[10, 20, 30]), S_OK);
        assert_eq!(set(a, &two, &[40, 50]), S_OK);
        assert_eq!(set(b, &one, &[60, 70]), S_OK);

        let mut size = 0;
        assert_eq!(get_private_data(a, &one, &mut size, std::ptr::null_mut()), S_OK);
        assert_eq!(size, 3);
        let mut bytes = [0; 3];
        size = 2;
        assert_eq!(get_private_data(a, &one, &mut size, bytes.as_mut_ptr()), MORE_DATA);
        assert_eq!((size, bytes), (3, [0; 3]));
        assert_eq!(get_private_data(a, &one, &mut size, bytes.as_mut_ptr()), S_OK);
        assert_eq!(bytes, [10, 20, 30]);

        let released = a as usize;
        assert_eq!(release_boxed::<Boxed>(a), 0);
        assert!(!lock_private_data().contains_key(&(released, one)));
        assert!(!lock_private_data().contains_key(&(released, two)));
        size = 2;
        assert_eq!(get_private_data(b, &one, &mut size, bytes.as_mut_ptr()), S_OK);
        assert_eq!(bytes[..2], [60, 70]);

        assert_eq!(set_private_data(b, &one, 0, std::ptr::null()), S_OK);
        {
            let data = lock_private_data();
            assert_eq!(PRIVATE_DATA_HELD.load(Ordering::Acquire), data.len());
        }
        size = 16;
        assert_eq!(get_private_data(b, &one, &mut size, std::ptr::null_mut()), NOT_FOUND);
        assert_eq!(size, 0);
        assert_eq!(release_boxed::<Boxed>(b), 0);
    }
}
