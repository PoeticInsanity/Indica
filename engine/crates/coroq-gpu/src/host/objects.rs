// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::submit::{FINISHED, STARTED};

pub(super) mod release;
pub(super) mod uploads;
pub(super) mod waits;

static DEFERRED_DROPS: Mutex<super::retirement::RetirementQueue<DeferredDrop>> =
    Mutex::new(super::retirement::RetirementQueue::new());

struct DeferredDrop(Box<dyn std::any::Any>, u64, &'static str);
unsafe impl Send for DeferredDrop {}

impl DeferredDrop {
    fn new<T: 'static>(object: T) -> Self {
        Self(Box::new(object), now_ms(), std::any::type_name::<T>())
    }

    fn objects(&self) -> usize {
        self.0.downcast_ref::<Vec<ID3D12Resource>>().map_or(1, Vec::len)
    }
}

fn objects_of(done: &[(u64, DeferredDrop)]) -> usize {
    done.iter().map(|(_, one)| one.objects()).sum()
}

pub(crate) fn references(object: &impl Interface) -> u32 {
    type RefCountFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
    let raw = object.as_raw();
    unsafe {
        let methods = *raw.cast::<*const [RefCountFn; 3]>();
        ((*methods)[1])(raw);
        ((*methods)[2])(raw)
    }
}

fn is_noting_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_NOTE_BUFFERS").is_some_and(|v| v == "1"))
}

pub(crate) fn note_buffer(what: &'static str, buffer: &ID3D12Resource, size: u64) {
    if size < (1 << 20) || !is_noting_on() {
        return;
    }
    let at = unsafe { buffer.GetGPUVirtualAddress() };
    tracing::debug!(target: "coroq_gpu::host", what, size, at = format_args!("{at:#x}"), "noted host objects: a buffer made");
    Gone::attach(buffer, what, format!("size={size} at={at:#x}"));
}

pub(crate) fn desc_of(resource: &ID3D12Resource) -> D3D12_RESOURCE_DESC {
    let desc = unsafe { resource.GetDesc() };
    if desc.Layout == D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE {
        D3D12_RESOURCE_DESC { Alignment: 0, Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN, ..desc }
    } else {
        desc
    }
}

pub(crate) fn note_texture(what: &'static str, texture: &ID3D12Resource) {
    if !is_noting_on() {
        return;
    }
    let Some(host) = host() else { return };
    let desc = desc_of(texture);
    let size = unsafe { host.device.GetResourceAllocationInfo(0, &[desc]).SizeInBytes };
    if size < (1 << 20) {
        return;
    }
    let shape = format!(
        "size={size} {}x{}x{} levels={} format={} flags={:#x}",
        desc.Width, desc.Height, desc.DepthOrArraySize, desc.MipLevels, desc.Format.0, desc.Flags.0
    );
    tracing::debug!(target: "coroq_gpu::host", what, "noted host objects: a texture made, {shape}");
    Gone::attach(texture, what, shape);
}

#[repr(C)]
struct Gone {
    methods: &'static GoneVtbl,
    refs: AtomicU32,
    what: &'static str,
    shape: String,
    #[cfg(feature = "diagnostics")]
    object: usize,
}

#[repr(C)]
struct GoneVtbl {
    query: unsafe extern "system" fn(*mut std::ffi::c_void, *const windows::core::GUID, *mut *mut std::ffi::c_void) -> windows::core::HRESULT,
    add_ref: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
    release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
}

const GONE_GUID: windows::core::GUID = windows::core::GUID::from_u128(0x5d1c_7a3e_9b42_4f0e_8c61_2a7d_e3b9_0f14);

static GONE_VTBL: GoneVtbl = GoneVtbl { query: Gone::query, add_ref: Gone::add_ref, release: Gone::release };

impl Gone {
    fn attach(object: &ID3D12Resource, what: &'static str, shape: String) {
        Gone::attach_keyed(object, &GONE_GUID, what, shape);
    }

    fn attach_keyed(object: &ID3D12Resource, key: &windows::core::GUID, what: &'static str, shape: String) {
        let gone = Box::into_raw(Box::new(Gone {
            methods: &GONE_VTBL,
            refs: AtomicU32::new(1),
            what,
            shape,
            #[cfg(feature = "diagnostics")]
            object: object.as_raw() as usize,
        }));
        let unknown = unsafe { windows::core::IUnknown::from_raw(gone.cast()) };
        if let Err(e) = unsafe { object.SetPrivateDataInterface(key, &unknown) } {
            tracing::warn!(target: "coroq_gpu::host", error = %e, what, "noted host objects: one takes no private data; its end is not said");
        }
    }

    unsafe extern "system" fn query(
        this: *mut std::ffi::c_void,
        iid: *const windows::core::GUID,
        out: *mut *mut std::ffi::c_void,
    ) -> windows::core::HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        unsafe {
            if !iid.is_null() && *iid == windows::core::IUnknown::IID {
                Gone::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut std::ffi::c_void) -> u32 {
        unsafe { &*this.cast::<Gone>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut std::ffi::c_void) -> u32 {
        let left = unsafe { &*this.cast::<Gone>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = unsafe { Box::from_raw(this.cast::<Gone>()) };
            #[cfg(feature = "diagnostics")]
            if gone.what == crate::diag::view_targets::GONE_TAG {
                crate::diag::view_targets::mark_object_gone(gone.object, &gone.shape);
                return left;
            }
            tracing::debug!(target: "coroq_gpu::host", what = gone.what, "noted host objects: one gone, {}", gone.shape);
            #[cfg(feature = "diagnostics")]
            if gone.what == NULLED_TEXTURE_TAG {
                let mut let_go = NULLED_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(map) = let_go.as_mut() {
                    map.remove(&gone.object);
                    NULLED_TEXTURE_COUNT.store(map.len(), Ordering::Relaxed);
                }
            }
        }
        left
    }
}

#[cfg(feature = "diagnostics")]
const VIEW_TARGET_GUID: windows::core::GUID = windows::core::GUID::from_u128(0x5d1c_7a3e_9b42_4f0e_8c61_2a7d_e3b9_0f16);

#[cfg(feature = "diagnostics")]
pub(crate) fn watch_shown(object: &ID3D12Resource, shape: String) {
    Gone::attach_keyed(object, &VIEW_TARGET_GUID, crate::diag::view_targets::GONE_TAG, shape);
}

#[cfg(feature = "diagnostics")]
static NULLED_TEXTURES: Mutex<Option<FastMap<usize, String>>> = Mutex::new(None);
#[cfg(feature = "diagnostics")]
static NULLED_TEXTURE_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(feature = "diagnostics")]
const NULLED_TEXTURE_TAG: &str = "a texture let go at a held slot's null";
#[cfg(feature = "diagnostics")]
const NULLED_TEXTURE_GUID: windows::core::GUID = windows::core::GUID::from_u128(0x5d1c_7a3e_9b42_4f0e_8c61_2a7d_e3b9_0f15);

#[cfg(feature = "diagnostics")]
pub(crate) fn let_go_at_null(texture: &ID3D12Resource, slot: u32, handle: u64, showed: &str, others: impl FnOnce() -> (usize, Vec<u32>)) {
    const HEAP_WALKS_PER_FRAME: u64 = 8;
    const NULLED_LINES_MAX: u64 = 4000;
    static HEAP_WALKS: Mutex<(u64, u64)> = Mutex::new((u64::MAX, 0));
    static SAID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let raw = texture.as_raw() as usize;
    let frame = crate::submission::frame::current();
    let beside = references(texture).saturating_sub(2);
    let d = unsafe { texture.GetDesc() };
    let shape = format!(
        "{}x{}x{} levels={} format={} flags={:#x}",
        d.Width, d.Height, d.DepthOrArraySize, d.MipLevels, d.Format.0, d.Flags.0
    );
    let slots = if beside == 0 {
        "none looked for".to_string()
    } else {
        let look = {
            let mut looks = HEAP_WALKS.lock().unwrap_or_else(|e| e.into_inner());
            if looks.0 != frame {
                *looks = (frame, 0);
            }
            looks.1 += 1;
            looks.1 <= HEAP_WALKS_PER_FRAME
        };
        if look {
            let (n, first) = others();
            format!("{n} {first:?}")
        } else {
            "not looked for (the frame's walks are spent)".to_string()
        }
    };
    let said = format!(
        "slot {slot} at {handle:#x}, frame {frame}, {shape}, object {raw:#x}; it showed {showed}; references beside the slot's {beside} (other slots of the heap, lists, staged views, the texture's owner); other slots that keep it: {slots}"
    );
    let first = {
        let mut let_go = NULLED_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
        let map = let_go.get_or_insert_with(Default::default);
        let first = map.insert(raw, said.clone()).is_none();
        NULLED_TEXTURE_COUNT.store(map.len(), Ordering::Relaxed);
        first
    };
    if SAID.fetch_add(1, Ordering::Relaxed) < NULLED_LINES_MAX {
        tracing::trace!(target: "coroq_gpu::host", "freed view slots: a held slot's null lets go of a host texture{}: {said}", if first { "" } else { " (let go by another such null before)" });
    }
    if first {
        name(texture, || format!("let go at null: slot {slot} frame {frame} {shape}"));
        Gone::attach_keyed(texture, &NULLED_TEXTURE_GUID, NULLED_TEXTURE_TAG, said);
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn shown_after_let_go(texture: &ID3D12Resource, slot: u32, by: &str) {
    if NULLED_TEXTURE_COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    static SAID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let let_go = NULLED_TEXTURES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(said) = let_go.as_ref().and_then(|map| map.get(&(texture.as_raw() as usize)))
        && SAID.fetch_add(1, Ordering::Relaxed) < 400
    {
        tracing::debug!(
            target: "coroq_gpu::host",
            "freed view slots: slot {slot} is made ({by}) of a host texture a held slot's null let go of (frame {}): {said}",
            crate::submission::frame::current()
        );
    }
}

fn let_go_of_a_lost_card<T>(object: T) {
    DROP_COUNTS[0].fetch_add(1, Ordering::Relaxed);
    if super::fence_state::declared() { std::mem::forget(object) } else { drop(object) }
}

pub(crate) fn retire<T: 'static>(object: T) {
    if super::fence_state::lost() {
        return let_go_of_a_lost_card(object);
    }
    let object = match super::list_fence::take(object) {
        Ok(()) => {
            DROP_COUNTS[2].fetch_add(1, Ordering::Relaxed);
            return;
        }
        Err(object) => object,
    };
    retire_sent(object);
}

pub(crate) fn retire_sent<T: 'static>(object: T) {
    if super::fence_state::lost() {
        return let_go_of_a_lost_card(object);
    }
    let started = STARTED.load(Ordering::Acquire);
    if may_go(started, FINISHED.load(Ordering::Acquire)) {
        DROP_COUNTS[0].fetch_add(1, Ordering::Relaxed);
        drop(object);
        return;
    }
    DROP_COUNTS[1].fetch_add(1, Ordering::Relaxed);
    DEFERRED_DROPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(started, DeferredDrop::new(object));
}

pub(crate) fn lists_open_now() -> std::sync::Weak<()> {
    let open = std::sync::Arc::new(());
    let until_done = std::sync::Arc::downgrade(&open);
    retire(open);
    until_done
}

struct Later<T: 'static>(Option<T>);

impl<T: 'static> Drop for Later<T> {
    fn drop(&mut self) {
        if let Some(object) = self.0.take() {
            retire(object);
        }
    }
}

fn off_this_thread<T: 'static>(object: T) {
    let one = vec![(0, DeferredDrop::new(object))];
    drop(if drops_apart() { handed_over(one) } else { Err(one) });
}

pub(crate) fn let_go_apart<T: 'static>(object: T) {
    if super::fence_state::lost() { let_go_of_a_lost_card(object) } else { off_this_thread(object) }
}

pub(crate) fn retire_apart<T: 'static>(object: T) {
    off_this_thread(Later(Some(object)));
}

pub(crate) fn retire_aside<T: 'static>(object: T) {
    if frees_aside() { retire_apart(object) } else { retire(object) }
}

fn frees_aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = apart_asked(std::env::var("COROQ_FREES_ASIDE").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "objects the title lets go with its targets: DLSS's own textures and the buffers the processor reads are freed on \
             {} (COROQ_FREES_ASIDE)",
            if on { "the thread of the drops" } else { "the title's thread" }
        );
        on
    })
}

pub(super) fn queue_behind(this: u64, kept: Vec<super::list_fence::Kept>) {
    if kept.is_empty() {
        return;
    }
    let now = now_ms();
    waits::note(waits::At::OpenLists, now, kept.iter().map(super::list_fence::Kept::since));
    let mut retired = DEFERRED_DROPS.lock().unwrap_or_else(|e| e.into_inner());
    for object in kept {
        let (object, named) = object.into_inner();
        retired.push(this, DeferredDrop(object, now, named));
    }
}

pub(crate) fn may_go(started: u64, finished: u64) -> bool {
    started <= finished
}

pub(crate) fn retired_waiting() -> usize {
    DEFERRED_DROPS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

pub(super) fn bury(finished: u64) {
    uploads::back(finished);
    let mut done: Vec<(u64, DeferredDrop)> = Vec::new();
    {
        let mut retired = DEFERRED_DROPS.lock().unwrap_or_else(|e| e.into_inner());
        if retired.is_empty() {
            return;
        }
        retired.select_ready(finished, &mut done);
    }
    super::submit_check::dropping(finished, done.len(), || done.iter().map(|(at, _)| *at).max());
    if done.is_empty() {
        return;
    }
    waits::note(waits::At::Card, now_ms(), done.iter().map(|(_, object)| object.1));
    let done = match apart(done, finished != u64::MAX) {
        Ok(()) => return,
        Err(done) => done,
    };
    let_go(done, crate::diag::hitch::Activity::DropsInPlace);
}

const APART_FROM: usize = 256;

fn drops_apart() -> bool {
    if cfg!(test) {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = apart_asked(std::env::var("COROQ_DROPS_APART").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            from = APART_FROM,
            "objects let go after their submissions: a batch of {APART_FROM} or more is let go on a thread of its own, so \
             the thread that lands the card's work or submits never frees it (COROQ_DROPS_APART=0: where they land)"
        );
        on
    })
}

fn apart_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

const SLOW_BATCH_US: u64 = 2_000;

const SLOW_OBJECT_US: u64 = 20;

const SLOW_FOR_MS: u64 = 10_000;

static SLOW_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn slow_apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = apart_asked(std::env::var("COROQ_SLOW_DROPS_APART").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            slow_batch_us = SLOW_BATCH_US,
            slow_object_us = SLOW_OBJECT_US,
            "objects let go after their submissions: once the system is slow to free them, {} for {} s \
             (COROQ_SLOW_DROPS_APART=0: only the batches of {APART_FROM} or more)",
            if on { "the small batches go to that thread too" } else { "the small batches stay where they land" },
            SLOW_FOR_MS / 1_000
        );
        on
    })
}

fn slow(us: u64, objects: u64) -> bool {
    us >= SLOW_BATCH_US && us >= objects * SLOW_OBJECT_US
}

fn apart_from(now: u64, slow_until: u64) -> usize {
    if now < slow_until { 1 } else { APART_FROM }
}

fn let_go(done: Vec<(u64, DeferredDrop)>, kind: crate::diag::hitch::Activity) {
    let n = objects_of(&done) as u64;
    let started = std::time::Instant::now();
    let longest = one_by_one(done, started);
    let us = started.elapsed().as_micros() as u64;
    crate::diag::hitch::long_calls::one_object(longest.named, longest.bytes, longest.us, n);
    waits::took(kind == crate::diag::hitch::Activity::DropsApart, n, us);
    if slow(us, n) && slow_apart() {
        SLOW_UNTIL.fetch_max(now_ms() + SLOW_FOR_MS, Ordering::Relaxed);
    }
    crate::diag::hitch::note_timed(kind, us, n);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Longest {
    us: u64,
    named: &'static str,
    bytes: u64,
}

struct Timed {
    from: std::time::Instant,
    longest: Longest,
}

impl Timed {
    fn drop<T>(&mut self, object: T, named: &'static str, bytes: u64) {
        drop(object);
        let to = std::time::Instant::now();
        let us = (to - self.from).as_micros() as u64;
        if us > self.longest.us {
            self.longest = Longest { us, named, bytes };
        }
        self.from = to;
    }
}

fn one_by_one(done: Vec<(u64, DeferredDrop)>, started: std::time::Instant) -> Longest {
    let mut timed = Timed { from: started, longest: Longest::default() };
    for (_, DeferredDrop(object, _, named)) in done {
        match object.downcast::<Vec<ID3D12Resource>>() {
            Ok(group) => {
                for one in *group {
                    let bytes = super::list_fence::held_bytes(&one);
                    timed.drop(one, std::any::type_name::<ID3D12Resource>(), bytes);
                }
            }
            Err(object) => {
                let bytes = bytes_let_go(&*object);
                timed.drop(object, named, bytes);
            }
        }
    }
    timed.longest
}

fn bytes_let_go(object: &dyn std::any::Any) -> u64 {
    match object.downcast_ref::<std::sync::Arc<crate::memory::shadow::Shadow>>() {
        Some(copy) => copy.copy_width(),
        None => super::list_fence::held_bytes(object),
    }
}

static APART: Mutex<Vec<(u64, Vec<(u64, DeferredDrop)>)>> = Mutex::new(Vec::new());
static APART_READY: std::sync::Condvar = std::sync::Condvar::new();

fn apart(done: Vec<(u64, DeferredDrop)>, may: bool) -> Result<(), Vec<(u64, DeferredDrop)>> {
    if !may || objects_of(&done) < apart_from(now_ms(), SLOW_UNTIL.load(Ordering::Relaxed)) || !drops_apart() {
        return Err(done);
    }
    handed_over(done)
}

fn handed_over(done: Vec<(u64, DeferredDrop)>) -> Result<(), Vec<(u64, DeferredDrop)>> {
    static THREAD: OnceLock<bool> = OnceLock::new();
    let running = *THREAD.get_or_init(|| {
        std::thread::Builder::new()
            .name("coroq-drops".into())
            .spawn(drop_apart)
            .map_err(|e| tracing::warn!(target: "coroq_gpu::host", error = %e, "objects let go: no thread of their own, let go where they land"))
            .is_ok()
    });
    if !running {
        return Err(done);
    }
    APART.lock().unwrap_or_else(|e| e.into_inner()).push((now_ms(), done));
    APART_READY.notify_one();
    Ok(())
}

fn drop_apart() {
    loop {
        let batches = {
            let mut waiting = APART.lock().unwrap_or_else(|e| e.into_inner());
            while waiting.is_empty() {
                waiting = APART_READY.wait(waiting).unwrap_or_else(|e| e.into_inner());
            }
            std::mem::take(&mut *waiting)
        };
        for (since, batch) in batches {
            let objects = objects_of(&batch) as u64;
            let_go(batch, crate::diag::hitch::Activity::DropsApart);
            waits::note_batch(waits::At::OwnThread, now_ms(), since, objects);
        }
    }
}

#[cfg(test)]
#[test]
fn drops_go_apart_unless_zero() {
    assert!(apart_asked(None));
    assert!(apart_asked(Some("1")));
    assert!(!apart_asked(Some("0")));
}

#[cfg(test)]
#[test]
fn small_batches_go_apart_only_while_the_system_is_slow() {
    assert_eq!([slow(68_700, 279), slow(2_000, 100), slow(2_000, 1)], [true; 3]);
    assert_eq!([slow(1_999, 1), slow(5_000, 10_000), slow(0, 0)], [false; 3], "many cheap ones are not slow");
    assert_eq!([apart_from(5, 0), apart_from(5, 5), apart_from(4, 5)], [APART_FROM, APART_FROM, 1]);
}

#[cfg(test)]
#[test]
fn the_object_that_takes_the_longest_is_named() {
    struct Slow;
    impl Drop for Slow {
        fn drop(&mut self) {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
    let batch = || vec![(0, DeferredDrop::new(7u64)), (0, DeferredDrop::new(Slow)), (0, DeferredDrop::new([1u8; 64]))];
    let mut seen = Vec::new();
    let named = (0..20).any(|_| {
        let longest = one_by_one(batch(), std::time::Instant::now());
        let good = longest.named.ends_with("::Slow") && longest.us >= 29_000 && longest.bytes == 0;
        seen.push(longest);
        good
    });
    assert!(named, "{seen:?}");
    assert_eq!(one_by_one(Vec::new(), std::time::Instant::now()), Longest::default());
}

#[cfg(test)]
#[test]
fn a_group_of_textures_counts_for_as_many_objects() {
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    if !is_the_child() {
        return in_a_process_with(module_path!(), "a_group_of_textures_counts_for_as_many_objects", true, &[]);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let one = |size: u64| host.uav_buffer(crate::memory::host_pools::Pool::Textures, size).expect("a buffer");
    let (small, large) = (one(64 << 10), one(16 << 20));
    let group = vec![small.clone(), large.clone(), large.clone()];
    let done = vec![(3, DeferredDrop::new(group)), (4, DeferredDrop::new(one(64 << 10))), (5, DeferredDrop::new(7u64))];
    assert_eq!(objects_of(&done), 5);
    assert_eq!(objects_of(&[]), 0);
    assert_eq!([references(&small), references(&large)], [2, 3]);
    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let longest = one_by_one(done, long_ago);
    assert!(longest.us >= 1_000_000 && longest.named.ends_with("::ID3D12Resource"), "{longest:?}");
    assert_eq!([references(&small), references(&large)], [1, 1], "each of the group is let go once");
}

#[cfg(test)]
#[test]
fn what_is_handed_over_is_dropped_on_the_thread_of_the_drops() {
    struct Tells(std::sync::mpsc::Sender<Option<String>>);
    impl Drop for Tells {
        fn drop(&mut self) {
            let _ = self.0.send(std::thread::current().name().map(str::to_owned));
        }
    }
    let (tell, told) = std::sync::mpsc::channel();
    let one = || (0, DeferredDrop::new(Tells(tell.clone())));
    assert!(handed_over(vec![one(), one()]).is_ok());
    for _ in 0..2 {
        let thread = told.recv_timeout(std::time::Duration::from_secs(60)).expect("it is dropped");
        assert_eq!(thread.as_deref(), Some("coroq-drops"));
    }
}

pub(super) static DROP_COUNTS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

#[cfg(feature = "diagnostics")]
pub(crate) fn heap_kind(resource: &ID3D12Resource) -> String {
    let mut heap = D3D12_HEAP_PROPERTIES::default();
    if unsafe { resource.GetHeapProperties(Some(&mut heap), None) }.is_err() {
        return "heap unknown (reserved?)".into();
    }
    match heap.Type.0 {
        1 => "default".into(),
        2 => "upload (PC memory)".into(),
        3 => "readback (PC memory)".into(),
        5 => "gpu-upload (card memory)".into(),
        4 => format!(
            "custom {} cpu-page {}",
            match heap.MemoryPoolPreference.0 {
                1 => "L0 (PC memory)",
                2 => "L1 (card memory)",
                _ => "pool unknown",
            },
            match heap.CPUPageProperty.0 {
                1 => "not-available",
                2 => "write-combine",
                3 => "write-back",
                _ => "unknown",
            }
        ),
        t => format!("type {t}"),
    }
}

fn is_aftermath_on() -> bool {
    #[cfg(feature = "aftermath")]
    return crate::diag::aftermath::wants_dumps();
    #[cfg(not(feature = "aftermath"))]
    false
}

pub(crate) fn names_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        dred_on() || page_faults_on() || is_aftermath_on() || std::env::var_os("COROQ_NAME_OBJECTS").is_some()
    })
}

pub(crate) fn name(object: &impl Interface, text: impl FnOnce() -> String) {
    if names_on()
        && let Ok(object) = object.cast::<ID3D12Object>()
    {
        let _ = unsafe { object.SetName(&windows::core::HSTRING::from(text())) };
    }
}
