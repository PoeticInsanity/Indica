use super::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering, SYSDEP_WAIT_TIMEOUT_MS};
use std::sync::atomic::Ordering::{Relaxed, SeqCst};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static RECORDS: [Record; 256] = [const { Record::new() }; 256];
static WAIT_ERRORS: AtomicU64 = AtomicU64::new(0);
static SIGNAL_ERRORS: AtomicU64 = AtomicU64::new(0);

#[repr(align(64))]
struct Record {
    key: AtomicUsize,
    handle: AtomicUsize,
    ticket: AtomicU64,
    generation: AtomicU64,
}

impl Record {
    const fn new() -> Self {
        Self {
            key: AtomicUsize::new(0),
            handle: AtomicUsize::new(0),
            ticket: AtomicU64::new(0),
            generation: AtomicU64::new(0),
        }
    }

    fn handle(&self) -> HANDLE {
        self.handle.load(Relaxed) as HANDLE
    }

    fn next_nonzero(&self) -> u64 {
        let t = self.generation.load(Relaxed).wrapping_add(1).max(1);
        self.generation.store(t, Relaxed);
        t
    }
}

fn requested(raw: Option<&str>, known: bool, futex: bool, linked: bool) -> bool {
    let value = raw.unwrap_or_default().trim();
    let reason = if value.eq_ignore_ascii_case("0")
        || value.eq_ignore_ascii_case("off")
        || value.eq_ignore_ascii_case("false")
        || value.eq_ignore_ascii_case("no")
        || value.eq_ignore_ascii_case("address")
        || value.eq_ignore_ascii_case("futex")
        || value.eq_ignore_ascii_case("default")
    {
        return false;
    } else if value.is_empty()
        || value.eq_ignore_ascii_case("event")
        || value.eq_ignore_ascii_case("1")
        || value.eq_ignore_ascii_case("on")
        || value.eq_ignore_ascii_case("true")
        || value.eq_ignore_ascii_case("yes")
    {
        if !known {
            "unverified image"
        } else if !futex {
            "job futex disabled"
        } else if !linked {
            "linked recheck disabled"
        } else {
            return true;
        }
    } else {
        "unknown mode"
    };
    tracing::warn!(
        value = if value.is_empty() { "event (default)" } else { value },
        reason,
        "COROQ_SYSDEP_WAIT_MODE: falling back to address waits"
    );
    false
}

fn prepare(
    records: &[Record],
    mut create: impl FnMut() -> HANDLE,
    close: impl Fn(HANDLE),
) -> bool {
    for (i, record) in records.iter().enumerate() {
        let handle = create();
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            for prior in &records[..i] {
                close(prior.handle.swap(0, Relaxed) as HANDLE);
            }
            tracing::warn!(%error, "CreateEventW failed, using address waits");
            return false;
        }
        record.handle.store(handle as usize, Relaxed);
    }
    true
}

fn create_event() -> HANDLE {
    unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) }
}

pub(super) fn init(known: bool) {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        if requested(
            std::env::var("COROQ_SYSDEP_WAIT_MODE").ok().as_deref(),
            known,
            super::job_futex_enabled(),
            super::policy::linked_recheck_enabled(),
        ) && prepare(&RECORDS, create_event, |handle| unsafe {
            CloseHandle(handle);
        }) {
            ACTIVE.store(true, Ordering::Release);
            tracing::info!("SysDependency event waits enabled");
        }
    });
}

pub(super) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

fn lookup(records: &[Record], slot: usize, insert: bool) -> Option<&Record> {
    if slot == 0 {
        return None;
    }
    let mask = records.len() - 1;
    let start = (slot >> 6) & mask;
    for i in 0..records.len() {
        let r = &records[(start + i) & mask];
        match r.key.load(SeqCst) {
            0 if !insert => return None,
            0 => match r.key.compare_exchange(0, slot, SeqCst, Relaxed) {
                Ok(_) => return Some(r),
                Err(key) if key == slot => return Some(r),
                _ => {}
            },
            key if key == slot => return Some(r),
            _ => {}
        }
    }
    None
}

fn signal(r: &Record, a: &AtomicU32, set: impl FnOnce(HANDLE) -> i32) -> bool {
    let t = r.ticket.load(SeqCst);
    if t != 0 && a.load(SeqCst) == 1 && r.ticket.compare_exchange(t, 0, SeqCst, Relaxed).is_ok()
    {
        if set(r.handle()) == 0 {
            let errors = SIGNAL_ERRORS.fetch_add(1, Relaxed) + 1;
            tracing::error!(errors, "SysDependency SetEvent failed");
            return false;
        }
        return true;
    }
    false
}

pub(super) fn notify_claim(slot: usize, a: &AtomicU32) -> bool {
    coroq_hle::diag::frame_chain::wakes(slot as u64);
    if active()
        && let Some(r) = lookup(&RECORDS, slot, false)
    {
        return signal(r, a, |handle| unsafe { SetEvent(handle) });
    }
    unsafe { super::WakeByAddressSingle(a.as_ptr().cast()) };
    true
}

pub(super) unsafe fn park_if_registered(slot: usize, a: &AtomicU32) -> bool {
    if !active() {
        return false;
    }
    let Some(r) = lookup(&RECORDS, slot, true) else {
        return false;
    };
    unsafe { event_park(slot, a, r, |handle, ms| WaitForSingleObject(handle, ms)) };
    true
}

unsafe fn event_park(
    slot: usize,
    a: &AtomicU32,
    r: &Record,
    mut wait: impl FnMut(HANDLE, u32) -> u32,
) {
    let end = Instant::now() + Duration::from_millis(SYSDEP_WAIT_TIMEOUT_MS.into());
    loop {
        r.ticket.store(r.next_nonzero(), SeqCst);
        if a.load(SeqCst) != 0 {
            r.ticket.store(0, SeqCst);
            return;
        }
        if unsafe { super::policy::linked_job_waiting(slot) } {
            a.store(1, SeqCst);
            r.ticket.store(0, SeqCst);
            super::policy::note_linked_recheck_hit();
            return;
        }
        if a.load(SeqCst) != 0 {
            r.ticket.store(0, SeqCst);
            return;
        }
        let left = end
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000) as u32;
        let rc = if left == 0 {
            WAIT_TIMEOUT
        } else {
            wait(r.handle(), left)
        };
        r.ticket.store(0, SeqCst);
        if a.load(SeqCst) != 0 {
            return;
        }
        if rc == WAIT_OBJECT_0 {
            continue;
        }
        if rc != WAIT_TIMEOUT {
            let errors = WAIT_ERRORS.fetch_add(1, Relaxed) + 1;
            tracing::error!(errors, rc, "SysDependency event wait failed");
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::policy::sysdep_fake::Worker;

    #[test]
    fn event_requires_verified_futex_and_linked_recheck() {
        for raw in [
            Some("0"),
            Some("off"),
            Some("OFF"),
            Some("false"),
            Some("no"),
            Some("address"),
            Some("ADDRESS"),
            Some("futex"),
            Some(" futex "),
            Some("default"),
            Some("DEFAULT"),
            Some("unknown"),
        ] {
            assert!(!requested(raw, true, true, true), "{raw:?}");
        }
        for raw in [None, Some(""), Some("  "), Some("event"), Some(" EVENT "), Some("1"), Some("on")] {
            for flags in 0..8 {
                assert_eq!(
                    requested(raw, flags & 1 != 0, flags & 2 != 0, flags & 4 != 0),
                    flags == 7,
                    "{raw:?} flags={flags}"
                );
            }
        }
    }

    #[test]
    fn collision_wrap_reuse_and_capacity() {
        let table = [const { Record::new() }; 2];
        assert!(lookup(&table, 0, true).is_none());
        assert!(lookup(&table, 64, false).is_none());
        for (slot, index) in [(64, 1), (192, 0), (64, 1)] {
            assert!(std::ptr::eq(
                lookup(&table, slot, true).unwrap(),
                &table[index]
            ));
            assert!(std::ptr::eq(
                lookup(&table, slot, false).unwrap(),
                &table[index]
            ));
        }
        assert!(lookup(&table, 320, true).is_none());
        assert!(lookup(&table, 320, false).is_none());
        table[1].generation.store(u64::MAX, Relaxed);
        assert_eq!(table[1].next_nonzero(), 1);
    }

    #[test]
    fn failed_creation_only_closes_unpublished_handles() {
        let table = [const { Record::new() }; 4];
        let mut n = 0;
        let closed = std::cell::RefCell::new(vec![]);
        assert!(!prepare(
            &table,
            || {
                n += 1;
                if n == 3 {
                    std::ptr::null_mut()
                } else {
                    n as HANDLE
                }
            },
            |h| closed.borrow_mut().push(h as usize)
        ));
        assert_eq!(*closed.borrow(), [1, 2]);
        assert!(table.iter().all(|r| r.handle().is_null()));
    }

    #[test]
    fn stale_token_rearms_and_timeout_preserves_concurrent_claim() {
        let worker = Worker::of(None);
        let r = Record::new();
        let a = AtomicU32::new(0);
        let mut first = 0;
        let mut calls = 0;
        unsafe {
            event_park(worker.at(), &a, &r, |_, ms| {
                calls += 1;
                assert!((1..=50).contains(&ms));
                let t = r.ticket.load(SeqCst);
                assert_ne!(t, 0);
                if calls == 1 {
                    first = t;
                    return WAIT_OBJECT_0;
                }
                assert_ne!(first, t);
                a.compare_exchange(0, 1, SeqCst, Relaxed).unwrap();
                WAIT_TIMEOUT
            });
        }
        assert_eq!(calls, 2);
        assert_eq!(a.load(SeqCst), 1);
        assert_eq!(r.ticket.load(SeqCst), 0);
        unsafe { event_park(worker.at(), &a, &r, |_, _| unreachable!()) };
        assert!(!signal(&r, &a, |_| unreachable!()));
    }

    #[test]
    fn failed_calls_disarm_without_fabricating_claims() {
        let r = Record::new();
        let a = AtomicU32::new(0);
        let worker = Worker::of(None);
        let before = WAIT_ERRORS.load(Relaxed);
        unsafe { event_park(worker.at(), &a, &r, |_, _| u32::MAX) };
        assert!(WAIT_ERRORS.load(Relaxed) > before);
        assert_eq!(a.load(SeqCst), 0);
        assert_eq!(r.ticket.load(SeqCst), 0);
        r.ticket.store(42, SeqCst);
        a.compare_exchange(0, 1, SeqCst, Relaxed).unwrap();
        let before = SIGNAL_ERRORS.load(Relaxed);
        assert!(!signal(&r, &a, |_| 0));
        assert!(SIGNAL_ERRORS.load(Relaxed) > before);
        assert_eq!(r.ticket.load(SeqCst), 0);
        assert_eq!(a.load(SeqCst), 1);
    }

    #[test]
    fn real_auto_reset_token_and_single_deadline() {
        let r = Record::new();
        let a = AtomicU32::new(0);
        let worker = Worker::of(None);
        let handle = create_event();
        assert!(!handle.is_null());
        r.handle.store(handle as usize, Relaxed);
        let mut waits = Vec::new();
        let start = Instant::now();
        unsafe {
            assert_ne!(SetEvent(handle), 0);
            event_park(worker.at(), &a, &r, |h, ms| {
                waits.push(ms);
                WaitForSingleObject(h, ms)
            });
            let lasted = start.elapsed();
            let late = lasted > Duration::from_millis(SYSDEP_WAIT_TIMEOUT_MS.into());
            assert!(waits.len() == 2 || (late && waits.len() == 1), "{waits:?}");
            assert!(waits[0] <= SYSDEP_WAIT_TIMEOUT_MS && waits.is_sorted_by(|a, b| a >= b), "{waits:?}");
            assert!(lasted >= Duration::from_millis(35));
            assert_eq!(a.load(SeqCst), 0);
            std::thread::scope(|scope| {
                let (tx, rx) = std::sync::mpsc::channel();
                let (r, a) = (&r, &a);
                scope.spawn(move || {
                    rx.recv_timeout(Duration::from_secs(30)).unwrap();
                    a.compare_exchange(0, 1, SeqCst, Relaxed).unwrap();
                    assert!(signal(r, a, |h| SetEvent(h)));
                    assert!(!signal(r, a, |_| unreachable!()));
                });
                event_park(worker.at(), a, r, |h, ms| {
                    assert!(ms <= SYSDEP_WAIT_TIMEOUT_MS);
                    tx.send(()).unwrap();
                    let rc = WaitForSingleObject(h, 30_000);
                    assert_eq!(rc, WAIT_OBJECT_0);
                    rc
                });
            });
            assert_eq!(a.load(SeqCst), 1);
            assert_eq!(WaitForSingleObject(handle, 0), WAIT_TIMEOUT);
            CloseHandle(handle);
        }
    }

    #[test]
    fn startup_wait_mode_uses_environment_and_real_pair() {
        init(true);
        let event = requested(
            std::env::var("COROQ_SYSDEP_WAIT_MODE").ok().as_deref(),
            true,
            super::super::job_futex_enabled(),
            super::super::policy::linked_recheck_enabled(),
        );
        assert_eq!(active(), event);
        if event {
            assert!(RECORDS.iter().all(|r| !r.handle().is_null()));
        }
        let worker = Worker::of(None);
        let slot = worker.at();
        super::super::sysdep_worker_wait(slot);
        assert_eq!(worker.awake(), 0);
        assert_eq!(lookup(&RECORDS, slot, false).is_some(), event);
        if event {
            let r = lookup(&RECORDS, slot, false).unwrap();
            let a = unsafe { &*((slot + 0x10) as *const AtomicU32) };
            std::thread::scope(|scope| {
                let sender = scope.spawn(|| {
                    let end = Instant::now() + Duration::from_secs(30);
                    while r.ticket.load(SeqCst) == 0 {
                        assert!(Instant::now() < end);
                        std::thread::yield_now();
                    }
                    a.compare_exchange(0, 1, SeqCst, Relaxed).unwrap();
                    notify_claim(slot, a);
                });
                while worker.awake() == 0 && !sender.is_finished() {
                    super::super::sysdep_worker_wait(slot);
                }
                sender.join().unwrap();
            });
            assert_eq!(worker.awake(), 1);
            assert_eq!(r.ticket.load(SeqCst), 0);
        }
    }

    #[test]
    fn startup_wait_mode_defaults_to_event_and_honors_opt_out() {
        const CHILD: &str = "COROQ_TEST_SYSDEP_WAIT_MODE_CHILD";
        if let Ok(expect) = std::env::var(CHILD) {
            init(true);
            assert_eq!(active(), expect == "1", "COROQ_SYSDEP_WAIT_MODE={:?}", std::env::var("COROQ_SYSDEP_WAIT_MODE").ok());
            return;
        }
        let cases: &[(Option<&str>, &str)] = &[
            (None, "1"),
            (Some("event"), "1"),
            (Some("futex"), "0"),
            (Some("default"), "0"),
            (Some("address"), "0"),
            (Some("0"), "0"),
            (Some("off"), "0"),
        ];
        for &(mode, expect) in cases {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", std::thread::current().name().unwrap()])
                .env(CHILD, expect)
                .env_remove("COROQ_SYSDEP_WAIT_MODE")
                .env_remove("COROQ_JOB_FUTEX")
                .env_remove("COROQ_SYSDEP_LINKED_RECHECK");
            if let Some(mode) = mode {
                cmd.env("COROQ_SYSDEP_WAIT_MODE", mode);
            }
            let out = cmd.output().unwrap();
            assert!(
                out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
                "mode={mode:?} out={out:?}"
            );
        }
    }

    #[test]
    fn fallback_handles_large_pools_and_minimum_ask() {
        for event in [true, false] {
            let words = [const { AtomicU32::new(0) }; 65];
            words[0].store(1, SeqCst);
            let mut calls = vec![];
            for ask in [i32::MIN, 3] {
                super::super::fallback_wake(65, ask, event, |i| &words[i], |i| calls.push(i));
            }
            assert_eq!(calls, [1, 2]);
        }
    }
}
