// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::audio_endpoint::{
    ACTIVE, CLSID_ENUMERATOR, Guid, Host, IID_AUDIO_CLIENT, IID_ENUMERATOR, IID_RENDER_STREAM, IID_SPATIAL_CLIENT, IID_UNKNOWN, RENDER, VT_BLOB,
    guid,
};
use crate::modules::system::xgameruntime::{HRESULT, S_OK};

const IID_COLLECTION: Guid =
    guid(0x0BD7_A1BE, 0x7A1A, 0x44DB, [0x83, 0x97, 0xCC, 0x53, 0x92, 0x38, 0x7B, 0x5E]);
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
const MOST: u32 = 64;

pub(super) type Out = *mut *mut c_void;

pub(super) struct Owned(*mut Host);

impl Owned {
    pub(super) fn of(object: *mut c_void) -> Option<Owned> {
        (!object.is_null()).then(|| Owned(object.cast()))
    }

    pub(super) fn pointer(&self) -> *mut Host {
        self.0
    }

    pub(super) fn into_raw(self) -> *mut c_void {
        std::mem::ManuallyDrop::new(self).0.cast()
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        Host::release(self.0);
    }
}

pub(super) unsafe fn wide_text(text: *const u16) -> String {
    let len = (0..).take_while(|&i| unsafe { text.add(i).read() } != 0).count();
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) })
}

fn activate(device: *mut Host, iid: &Guid) -> Result<Owned, HRESULT> {
    let mut object: *mut c_void = std::ptr::null_mut();
    let f: extern "system" fn(*mut Host, *const Guid, u32, *mut c_void, Out) -> HRESULT = unsafe { Host::method(device, 3) };
    let hr = f(device, iid, 1, std::ptr::null_mut(), &mut object);
    if hr < 0 { Err(hr) } else { Owned::of(object).ok_or(E_POINTER) }
}

#[repr(C)]
struct Key {
    format: Guid,
    id: u32,
}

const FRIENDLY_NAME: Key =
    Key { format: guid(0xA45C_254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]), id: 14 };
const FORM_FACTOR: Key =
    Key { format: guid(0x1DA5_D803, 0xD492, 0x4EDD, [0x8C, 0x23, 0xE0, 0xC0, 0xFF, 0xEE, 0x7F, 0x0E]), id: 0 };

fn property<T>(device: *mut Host, key: &Key, read: impl FnOnce(u16, u64) -> Option<T>) -> Option<T> {
    let clear = crate::host::function("combase.dll", "PropVariantClear")?;
    let clear: extern "system" fn(*mut u64) -> HRESULT = unsafe { std::mem::transmute(clear) };
    let mut store: *mut c_void = std::ptr::null_mut();
    let open: extern "system" fn(*mut Host, u32, Out) -> HRESULT = unsafe { Host::method(device, 4) };
    if open(device, 0, &mut store) < 0 {
        return None;
    }
    let store = Owned::of(store)?;
    let mut value = [0u64; 3];
    let get: extern "system" fn(*mut Host, *const Key, *mut u64) -> HRESULT = unsafe { Host::method(store.0, 5) };
    if get(store.0, key, value.as_mut_ptr()) < 0 {
        return None;
    }
    let read = read(value[0] as u16, value[1]);
    clear(value.as_mut_ptr());
    read
}

pub(super) fn friendly_name(device: *mut Host) -> Option<String> {
    const VT_LPWSTR: u16 = 31;
    property(device, &FRIENDLY_NAME, |kind, value| {
        let text = value as *const u16;
        (kind == VT_LPWSTR && !text.is_null()).then(|| unsafe { wide_text(text) })
    })
}

pub(super) fn form_factor(device: *mut Host) -> Option<u32> {
    const VT_UI4: u16 = 19;
    property(device, &FORM_FACTOR, |kind, value| (kind == VT_UI4).then_some(value as u32))
}

fn listed(list: *mut Host) -> Result<u32, HRESULT> {
    let mut count = 0u32;
    let f: extern "system" fn(*mut Host, *mut u32) -> HRESULT = unsafe { Host::method(list, 3) };
    let hr = f(list, &mut count);
    if hr < 0 { Err(hr) } else { Ok(count) }
}

pub(super) type Refused = (&'static str, HRESULT);

struct Spatial {
    client: Owned,
    formats: Owned,
    count: u32,
}

impl Spatial {
    fn of(device: *mut Host) -> Result<Spatial, Refused> {
        let client = activate(device, &IID_SPATIAL_CLIENT).map_err(|hr| ("it has no spatial sound", hr))?;
        let mut formats: *mut c_void = std::ptr::null_mut();
        let f: extern "system" fn(*mut Host, Out) -> HRESULT = unsafe { Host::method(client.0, 6) };
        let hr = f(client.0, &mut formats);
        if hr < 0 {
            return Err(("it does not list its formats", hr));
        }
        let formats = Owned::of(formats).ok_or(("it does not list its formats", E_POINTER))?;
        let count = listed(formats.0).map_err(|hr| ("it does not count its formats", hr))?;
        Ok(Spatial { client, formats, count })
    }
}

pub(super) fn spatial_formats(device: *mut Host) -> Result<u32, Refused> {
    Spatial::of(device).map(|spatial| spatial.count)
}

const GAME_EFFECTS: u32 = 6;

#[repr(C)]
struct StreamParams {
    format: *const u8,
    objects: u32,
    dynamic_least: u32,
    dynamic_most: u32,
    category: u32,
    event: *mut c_void,
    notify: *mut c_void,
}

const _: () = assert!(size_of::<StreamParams>() == 40);

pub(super) fn opens_stream(device: *mut Host, objects: u32) -> Result<(), Refused> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::CreateEventW;
    let spatial = Spatial::of(device)?;
    if spatial.count == 0 {
        return Err(("it offers no format", 0));
    }
    let mut format: *const u8 = std::ptr::null();
    let first: extern "system" fn(*mut Host, u32, *mut *const u8) -> HRESULT = unsafe { Host::method(spatial.formats.0, 4) };
    let hr = first(spatial.formats.0, 0, &mut format);
    if hr < 0 || format.is_null() {
        return Err(("it does not hand out its format", hr));
    }
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if event.is_null() {
        return Err(("no event to give it", 0));
    }
    let params = StreamParams {
        format,
        objects,
        dynamic_least: 0,
        dynamic_most: 0,
        category: GAME_EFFECTS,
        event,
        notify: std::ptr::null_mut(),
    };
    let blob = [u64::from(VT_BLOB), size_of::<StreamParams>() as u64, (&raw const params) as u64];
    let mut stream: *mut c_void = std::ptr::null_mut();
    let open: extern "system" fn(*mut Host, *const u64, *const Guid, Out) -> HRESULT = unsafe { Host::method(spatial.client.0, 10) };
    let hr = open(spatial.client.0, blob.as_ptr(), &IID_RENDER_STREAM, &mut stream);
    drop(Owned::of(stream));
    unsafe { CloseHandle(event) };
    if hr == S_OK { Ok(()) } else { Err(("its stream does not open", hr)) }
}

pub(super) struct Mix {
    pub(super) tag: u16,
    pub(super) channels: u16,
    pub(super) extra: u16,
    pub(super) mask: u32,
}

pub(super) fn mix(device: *mut Host) -> Option<Mix> {
    let client = activate(device, &IID_AUDIO_CLIENT).ok()?;
    let mut format: *mut u8 = std::ptr::null_mut();
    let f: extern "system" fn(*mut Host, *mut *mut u8) -> HRESULT = unsafe { Host::method(client.0, 8) };
    if f(client.0, &mut format) < 0 || format.is_null() {
        return None;
    }
    let mix = unsafe {
        let u16_at = |at: usize| format.add(at).cast::<u16>().read_unaligned();
        let extra = u16_at(16);
        let mask = if extra >= 22 { format.add(20).cast::<u32>().read_unaligned() } else { 0 };
        Mix { tag: u16_at(0), channels: u16_at(2), extra, mask }
    };
    super::audio_endpoint::co_task_mem_free(format.cast());
    Some(mix)
}

type Create = extern "system" fn(*const Guid, *mut c_void, u32, *const Guid, Out) -> HRESULT;

pub(super) fn windows_create() -> Option<Create> {
    static HOST: OnceLock<Option<usize>> = OnceLock::new();
    let create = (*HOST.get_or_init(|| {
        crate::host::function("combase.dll", "CoCreateInstance")
            .or_else(|| crate::host::function("ole32.dll", "CoCreateInstance"))
    }))?;
    Some(unsafe { std::mem::transmute::<usize, Create>(create) })
}

pub(super) struct Com(extern "system" fn());

impl Com {
    pub(super) fn enter() -> Option<Com> {
        let enter = crate::host::function("combase.dll", "CoInitializeEx")?;
        let leave = crate::host::function("combase.dll", "CoUninitialize")?;
        let enter: extern "system" fn(*const c_void, u32) -> HRESULT = unsafe { std::mem::transmute(enter) };
        (enter(std::ptr::null(), 0) >= 0).then(|| Com(unsafe { std::mem::transmute::<usize, extern "system" fn()>(leave) }))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        (self.0)();
    }
}

pub(super) fn enumerator() -> Option<Owned> {
    let mut enumerator: *mut c_void = std::ptr::null_mut();
    let made = windows_create()?(&CLSID_ENUMERATOR, std::ptr::null_mut(), 0x17, &IID_ENUMERATOR, &mut enumerator);
    Owned::of(enumerator).filter(|_| made >= 0)
}

fn list_active() -> Option<Owned> {
    let enumerator = enumerator()?;
    let mut outputs: *mut c_void = std::ptr::null_mut();
    let f: extern "system" fn(*mut Host, u32, u32, Out) -> HRESULT = unsafe { Host::method(enumerator.0, 3) };
    let hr = f(enumerator.0, RENDER, ACTIVE, &mut outputs);
    Owned::of(outputs).filter(|_| hr >= 0)
}

pub(super) fn active() -> Vec<Owned> {
    let Some(outputs) = list_active() else { return Vec::new() };
    let item: extern "system" fn(*mut Host, u32, Out) -> HRESULT = unsafe { Host::method(outputs.0, 4) };
    (0..listed(outputs.0).unwrap_or(0).min(MOST))
        .filter_map(|at| {
            let mut device: *mut c_void = std::ptr::null_mut();
            let hr = item(outputs.0, at, &mut device);
            Owned::of(device).filter(|_| hr >= 0)
        })
        .collect()
}

pub(super) fn is_empty(list: *mut Host) -> bool {
    listed(list) == Ok(0)
}

#[repr(C)]
struct Single {
    vtable: &'static SingleMethods,
    output: Owned,
    refs: AtomicU32,
}

#[repr(C)]
struct SingleMethods {
    query_interface: extern "system" fn(*mut Single, *const Guid, Out) -> HRESULT,
    add_ref: extern "system" fn(*mut Single) -> u32,
    release: extern "system" fn(*mut Single) -> u32,
    count: extern "system" fn(*mut Single, *mut u32) -> HRESULT,
    item: extern "system" fn(*mut Single, u32, Out) -> HRESULT,
}

static SINGLE_METHODS: SingleMethods = SingleMethods {
    query_interface: single_query,
    add_ref: single_add_ref,
    release: single_release,
    count: single_count,
    item: single_item,
};

pub(super) fn list_of(output: Owned) -> Owned {
    Owned(Box::into_raw(Box::new(Single { vtable: &SINGLE_METHODS, output, refs: AtomicU32::new(1) })).cast())
}

extern "system" fn single_query(this: *mut Single, iid: *const Guid, out: Out) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    let iid = unsafe { *iid };
    let found = iid == IID_UNKNOWN || iid == IID_COLLECTION;
    unsafe { out.write(if found { this.cast() } else { std::ptr::null_mut() }) };
    if !found {
        return E_NOINTERFACE;
    }
    single_add_ref(this);
    S_OK
}

extern "system" fn single_add_ref(this: *mut Single) -> u32 {
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "system" fn single_release(this: *mut Single) -> u32 {
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "system" fn single_count(_: *mut Single, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    unsafe { out.write(1) };
    S_OK
}

extern "system" fn single_item(this: *mut Single, at: u32, out: Out) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    if at != 0 {
        unsafe { out.write(std::ptr::null_mut()) };
        return E_INVALIDARG;
    }
    let output = unsafe { (*this).output.0 };
    Host::add_ref(output);
    unsafe { out.write(output.cast()) };
    S_OK
}

#[cfg(test)]
mod tests {
    use super::super::audio_endpoint::{STEREO, behind, device, device_id, is_silent};
    use super::super::silent;
    use super::*;
    use crate::modules::system::xgameruntime::Methods;

    fn silent_output() -> Owned {
        Owned::of(silent::device(6)).unwrap()
    }

    #[test]
    fn what_windows_does_not_give_is_not_given_back() {
        assert!(Owned::of(std::ptr::null_mut()).is_none());
    }

    #[test]
    fn an_output_is_read_for_what_it_is() {
        let output = silent_output();
        assert_eq!(mix(output.pointer()).unwrap().channels, 6);
        assert_eq!(spatial_formats(output.pointer()), Ok(1));
        assert!(device_id(output.pointer()).is_some_and(|id| is_silent(&id)));
        assert_eq!(form_factor(output.pointer()), None);
    }

    #[test]
    fn the_same_output_can_say_it_has_two_channels() {
        let output = silent_output();
        let proxy = device(output.pointer(), None);
        assert_eq!(mix(proxy.pointer()).unwrap().channels, 6);
        assert!(std::ptr::eq(behind(proxy.pointer()), output.pointer()));
        assert!(std::ptr::eq(behind(output.pointer()), output.pointer()));
        let stereo = device(behind(proxy.pointer()), Some(STEREO));
        let said = mix(stereo.pointer()).unwrap();
        assert_eq!((said.channels, said.mask), STEREO);
        assert_eq!(spatial_formats(stereo.pointer()), Ok(1));
    }

    const IN_USE: HRESULT = 0x8889_000A_u32 as i32;

    #[repr(C)]
    struct Fake(*const *const ());

    unsafe impl Sync for Fake {}

    extern "system" fn uncounted(_: *mut Host) -> u32 {
        1
    }

    extern "system" fn no_client(_: *mut Host, _: *const Guid, _: u32, _: *mut c_void, _: Out) -> HRESULT {
        IN_USE
    }

    extern "system" fn a_client(_: *mut Host, iid: *const Guid, _: u32, _: *mut c_void, out: Out) -> HRESULT {
        assert_eq!(unsafe { *iid }, IID_SPATIAL_CLIENT);
        unsafe { out.write((&raw const CLIENT).cast_mut().cast()) };
        S_OK
    }

    extern "system" fn formats(_: *mut Host, out: Out) -> HRESULT {
        let output = silent_output();
        let client = activate(output.pointer(), &IID_SPATIAL_CLIENT).unwrap();
        let formats: extern "system" fn(*mut Host, Out) -> HRESULT = unsafe { Host::method(client.pointer(), 6) };
        formats(client.pointer(), out)
    }

    extern "system" fn in_use(_: *mut Host, blob: *const u64, iid: *const Guid, _: Out) -> HRESULT {
        let (kind, bytes, params) = unsafe { (*blob, *blob.add(1), &*(*blob.add(2) as *const StreamParams)) };
        assert_eq!((kind, bytes), (65, 40));
        assert_eq!(unsafe { *iid }, IID_RENDER_STREAM);
        assert!(!params.format.is_null() && !params.event.is_null() && params.notify.is_null());
        assert_eq!((params.dynamic_least, params.dynamic_most, params.category), (0, 0, 6));
        if params.objects == 0x6 { S_OK } else { IN_USE }
    }

    static CLIENT_METHODS: Methods<11> = Methods([
        uncounted as *const (),
        uncounted as *const (),
        uncounted as *const (),
        uncounted as *const (),
        uncounted as *const (),
        uncounted as *const (),
        formats as *const (),
        uncounted as *const (),
        uncounted as *const (),
        uncounted as *const (),
        in_use as *const (),
    ]);
    static CLIENT: Fake = Fake((&raw const CLIENT_METHODS.0).cast());
    static WITHOUT_CLIENT: Methods<4> =
        Methods([uncounted as *const (), uncounted as *const (), uncounted as *const (), no_client as *const ()]);
    static WITH_CLIENT: Methods<4> =
        Methods([uncounted as *const (), uncounted as *const (), uncounted as *const (), a_client as *const ()]);

    #[test]
    fn an_output_is_asked_for_the_stream_that_the_title_asks_for() {
        let device = |methods: &'static Methods<4>| Fake(methods.0.as_ptr());
        let opens = |fake: &Fake, objects| opens_stream((&raw const *fake).cast_mut().cast(), objects);
        assert_eq!(opens_stream(silent_output().pointer(), 0x7E), Ok(()));
        assert_eq!(opens(&device(&WITHOUT_CLIENT), 0x7E), Err(("it has no spatial sound", IN_USE)));
        assert_eq!(opens(&device(&WITH_CLIENT), 0x7E), Err(("its stream does not open", IN_USE)));
        assert_eq!(opens(&device(&WITH_CLIENT), 0x6), Ok(()));
    }

    #[test]
    fn a_list_with_one_output_hands_it_out_and_nothing_else() {
        let output = silent_output();
        let pointer = output.pointer();
        let list = list_of(output);
        assert_eq!(listed(list.pointer()), Ok(1));
        assert!(!is_empty(list.pointer()));
        let item: extern "system" fn(*mut Host, u32, Out) -> HRESULT = unsafe { Host::method(list.pointer(), 4) };
        let mut found = std::ptr::null_mut();
        assert_eq!(item(list.pointer(), 0, &mut found), S_OK);
        let found = Owned::of(found).unwrap();
        assert!(std::ptr::eq(found.pointer(), pointer));
        let mut none = std::ptr::null_mut();
        assert_eq!(item(list.pointer(), 1, &mut none), E_INVALIDARG);
        assert!(none.is_null());
        let query: extern "system" fn(*mut Host, *const Guid, Out) -> HRESULT = unsafe { Host::method(list.pointer(), 0) };
        assert_eq!(query(list.pointer(), &IID_ENUMERATOR, &mut none), E_NOINTERFACE);
        assert_eq!(query(list.pointer(), &IID_COLLECTION, &mut none), S_OK);
        drop(Owned::of(none));
        drop(list);
        assert_eq!(mix(found.pointer()).unwrap().channels, 6);
    }
}
