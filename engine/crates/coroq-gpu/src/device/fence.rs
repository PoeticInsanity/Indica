// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::device::object::{self, FENCE, HRESULT, Iid, Object, S_OK, Table, This, guid};
use crate::textures::resource::PAGEABLE_IIDS;

pub mod title_wait;

pub(crate) const FENCE_INTERFACES: [Iid; 4] = [
    guid(
        0x0a753dcf,
        0xc4d8,
        0x4b91,
        [0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
struct Fence {
    object: Object,
    value: AtomicU64,
    flags: u32,
    waiters: Mutex<Vec<(u64, usize)>>,
    changed: Condvar,
    address_wait: Option<title_wait::Access>,
    asked: AtomicU64,
    submitted: AtomicU64,
}

fn fence<'a>(this: This) -> &'a Fence {
    unsafe { &*this.cast::<Fence>() }
}

unsafe fn is_own(this: This) -> bool {
    unsafe { this.cast::<*const *const ()>().read() == FUNCTIONS.0.as_ptr() }
}

pub(crate) extern "system" fn create(
    _: This,
    initial: u64,
    flags: u32,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    tracing::debug!(initial, flags, "fence: made");
    let fence = Box::new(Fence {
        object: Object::new(&FUNCTIONS),
        value: AtomicU64::new(initial),
        flags,
        waiters: Mutex::new(Vec::new()),
        changed: Condvar::new(),
        address_wait: title_wait::enabled().then(title_wait::Access::default),
        asked: AtomicU64::new(0),
        submitted: AtomicU64::new(0),
    });
    object::hand_out(FENCE, fence, iid, &FENCE_INTERFACES, out)
}

fn set_event(event: usize) {
    crate::diag::frame_chain::wakes(event as u64);
    unsafe { windows_sys::Win32::System::Threading::SetEvent(event as *mut c_void) };
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    object::answer(
        FENCE,
        iid,
        object::is(iid, &FENCE_INTERFACES).then_some(this),
        out,
    )
}
extern "system" fn release(this: This) -> u32 {
    object::release_boxed_held::<Fence, ()>(this, || ())
}
extern "system" fn completed(this: This) -> u64 {
    crate::host::ahead::observe(crate::host::ahead::Observe::Fence);
    let _zone = coroq_telemetry::zone_fine!("fence: completed value");
    fence(this).value.load(Ordering::Acquire)
}
pub(crate) fn value(this: This) -> u64 {
    fence(this).value.load(Ordering::Acquire)
}

pub(crate) fn asked(this: This, value: u64) {
    fence(this).asked.fetch_max(value, Ordering::AcqRel);
}

pub(crate) fn submitted(this: This, value: u64) {
    fence(this).submitted.fetch_max(value, Ordering::AcqRel);
}

pub(crate) fn submitted_value(this: This) -> u64 {
    if this.is_null() || !unsafe { is_own(this) } {
        return 0;
    }
    fence(this).submitted.load(Ordering::Acquire)
}

const NULL_EVENT_SPIN: std::time::Duration = std::time::Duration::from_micros(20);

const NULL_EVENT_SLICE: std::time::Duration = std::time::Duration::from_millis(2);

pub(crate) fn spin_until(mut ready: impl FnMut() -> bool, budget: std::time::Duration) -> bool {
    let start = std::time::Instant::now();
    loop {
        if ready() {
            return true;
        }
        if start.elapsed() >= budget {
            return false;
        }
        for _ in 0..32 {
            std::hint::spin_loop();
        }
    }
}

impl Fence {
    fn reached(&self, value: u64) -> bool {
        self.value.load(Ordering::Acquire) >= value
    }

    fn signal_coming(&self, value: u64) -> bool {
        covered_waits() && self.asked.load(Ordering::Acquire) >= value
    }

    fn wait_null_event_with(&self, value: u64, settle: impl FnOnce()) -> HRESULT {
        if spin_until(|| self.reached(value), NULL_EVENT_SPIN) {
            return S_OK;
        }
        let _timed = crate::diag::hitch::timed(crate::diag::hitch::Activity::FenceWaits);
        let chained = crate::diag::frame_chain::mark();
        let mut settle = Some(settle);
        let mut settle_unless_coming = || {
            if !self.signal_coming(value)
                && let Some(settle) = settle.take()
            {
                settle();
            }
        };
        settle_unless_coming();
        let mut waiters = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let (guard, slept) = self
                .changed
                .wait_timeout_while(waiters, NULL_EVENT_SLICE, |_| !self.reached(value))
                .unwrap_or_else(|e| e.into_inner());
            waiters = guard;
            if !slept.timed_out() {
                break;
            }
            if !self.signal_coming(value) {
                drop(waiters);
                settle_unless_coming();
                waiters = self.waiters.lock().unwrap_or_else(|e| e.into_inner());
            }
        }
        drop(waiters);
        crate::diag::frame_chain::waited(chained, self as *const Self as u64);
        S_OK
    }
}
extern "system" fn set_event_on_completion(this: This, value: u64, event: *mut c_void) -> HRESULT {
    crate::host::ahead::observe(crate::host::ahead::Observe::Event);
    let _zone = coroq_telemetry::zone!("fence: SetEventOnCompletion");
    let fence = fence(this);
    if fence.value.load(Ordering::Acquire) >= value {
        if !event.is_null() {
            set_event(event as usize);
        }
        return S_OK;
    }
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    if fence.value.load(Ordering::Acquire) >= value {
        if !event.is_null() {
            set_event(event as usize);
        }
        return S_OK;
    }
    if event.is_null() {
        drop(waiters);
        let late = crate::host::late();
        return fence.wait_null_event_with(value, || {
            if late {
                crate::host::settle_for_fence();
            }
        });
    }
    waiters.push((value, event as usize));
    #[cfg(feature = "diagnostics")]
    crate::diag::copy_counts::record_fence_request(event as usize);
    S_OK
}
pub(crate) fn set(this: This, value: u64) {
    let fence = fence(this);
    let mut waiters = fence.waiters.lock().unwrap_or_else(|e| e.into_inner());
    crate::diag::frame_chain::wakes(fence as *const _ as u64);
    let before = fence.value.swap(value, Ordering::AcqRel);
    if value < before {
        fence.asked.fetch_min(value, Ordering::AcqRel);
        fence.submitted.fetch_min(value, Ordering::AcqRel);
    }
    if let Some(access) = &fence.address_wait {
        access.moved();
    }
    crate::diag::frame_waits::retire_fence_signals(this as usize, value);
    fence.changed.notify_all();
    waiters.retain(|&(wanted, event)| {
        let reached = wanted <= value;
        if reached {
            set_event(event);
            #[cfg(feature = "diagnostics")]
            crate::diag::copy_counts::record_fence_signal(event);
        }
        !reached
    });
}
pub(crate) struct Kept {
    at: usize,
    counted: bool,
}

impl Kept {
    pub(crate) fn new(fence: This) -> Self {
        Self::with(fence, held_refs())
    }

    pub(crate) fn with(fence: This, counted: bool) -> Self {
        if counted {
            object::add_ref(fence);
        }
        Kept { at: fence as usize, counted }
    }

    pub(crate) fn this(&self) -> This {
        self.at as This
    }

    pub(crate) fn at(&self) -> usize {
        self.at
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        if self.counted {
            release(self.this());
        }
    }
}

fn covered_waits() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FENCE_COVERED_WAIT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "fences: a CPU wait for a value a title queue signal will set waits for that signal alone, not for every \
             submission in flight (COROQ_FENCE_COVERED_WAIT=0: every flight settled first, as before)"
        );
        on
    })
}

fn held_refs() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_HELD_FENCE_REFS").ok().is_none_or(|v| v.trim() != "0"))
}

pub(crate) extern "system" fn signal(this: This, value: u64) -> HRESULT {
    crate::host::ahead::observe(crate::host::ahead::Observe::CpuSignal);
    set(this, value);
    crate::submission::queue::release_held(None, crate::submission::queue::Releaser::Fence);
    S_OK
}

extern "system" fn creation_flags(this: This) -> u32 {
    fence(this).flags
}
extern "system" fn gpu_address(this: This) -> u64 {
    let fence = fence(this);
    if let Some(access) = &fence.address_wait
        && !title_wait::take_poll_read(this.cast())
    {
        access.expose();
    }
    fence.value.as_ptr() as u64
}

static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<FENCE, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const ();
    f[8] = completed as *const ();
    f[9] = set_event_on_completion as *const ();
    f[10] = signal as *const ();
    f[11] = creation_flags as *const ();
    f[12] = gpu_address as *const ();
    Table(f)
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    struct TestFence(This);

    unsafe impl Send for TestFence {}
    unsafe impl Sync for TestFence {}

    impl TestFence {
        fn new(initial: u64) -> Self {
            let mut out: This = std::ptr::null();
            assert_eq!(create(std::ptr::null(), initial, 0, &FENCE_INTERFACES[0], &mut out), S_OK);
            Self(out)
        }
    }

    impl Drop for TestFence {
        fn drop(&mut self) {
            release(self.0);
        }
    }

    #[test]
    fn null_event_covered_by_a_queue_signal_waits_for_it_without_settling() {
        let f = Arc::new(TestFence::new(0));
        asked(f.0, 5);
        let f_s = Arc::clone(&f);
        let signaller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            set(f_s.0, 5);
        });
        let hr = fence(f.0).wait_null_event_with(5, || panic!("settled every flight for a value a queue signal covers"));
        assert_eq!(hr, S_OK);
        assert_eq!(value(f.0), 5);
        signaller.join().unwrap();
    }

    #[test]
    fn null_event_settles_when_no_queue_signal_covers_the_value() {
        let f = TestFence::new(0);
        asked(f.0, 4);
        let settled = AtomicUsize::new(0);
        let ptr = f.0;
        let hr = fence(ptr).wait_null_event_with(6, || {
            settled.fetch_add(1, Ordering::Relaxed);
            set(ptr, 6);
        });
        assert_eq!(hr, S_OK);
        assert_eq!(settled.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_lowered_value_drops_the_covering_signal_and_the_wait_settles_again() {
        let f = Arc::new(TestFence::new(5));
        asked(f.0, 9);
        assert!(fence(f.0).signal_coming(8));
        let settled = Arc::new(AtomicUsize::new(0));
        let (f_w, settled_w) = (Arc::clone(&f), Arc::clone(&settled));
        let waiter = std::thread::spawn(move || {
            let ptr = f_w.0;
            fence(ptr).wait_null_event_with(8, || {
                settled_w.fetch_add(1, Ordering::Relaxed);
                set(ptr, 8);
            })
        });
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(settled.load(Ordering::Relaxed), 0);
        set(f.0, 2);
        assert!(!fence(f.0).signal_coming(8));
        assert_eq!(waiter.join().unwrap(), S_OK);
        assert_eq!(settled.load(Ordering::Relaxed), 1);
        assert_eq!(value(f.0), 8);
    }

    #[test]
    fn a_submitted_signal_counts_until_the_value_is_lowered_under_it() {
        let f = TestFence::new(0);
        assert_eq!(submitted_value(f.0), 0);
        assert_eq!(submitted_value(std::ptr::null()), 0);
        submitted(f.0, 4);
        submitted(f.0, 2);
        assert_eq!(submitted_value(f.0), 4);
        set(f.0, 3);
        assert_eq!(submitted_value(f.0), 4);
        set(f.0, 1);
        assert_eq!(submitted_value(f.0), 1);
        assert_eq!(value(f.0), 1);
    }

    #[test]
    fn spin_until_ends_at_the_value_or_the_budget() {
        let f = TestFence::new(0);
        let began = Instant::now();
        assert!(!spin_until(|| fence(f.0).reached(2), NULL_EVENT_SPIN));
        let took = began.elapsed();
        assert!(took >= NULL_EVENT_SPIN && took < Duration::from_millis(250), "{took:?}");
        set(f.0, 2);
        assert!(spin_until(|| fence(f.0).reached(2), NULL_EVENT_SPIN));
    }
}
