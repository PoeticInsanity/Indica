use std::sync::{LazyLock, OnceLock};
use std::time::{Duration, Instant};

const DEFAULT_MARGIN_US: u64 = 1500;
const MAX_MARGIN_US: u64 = 4000;
const TIMER_MARGIN: Duration = Duration::from_micros(600);
const TIMER_GUARD_MS: u32 = 50;

static MARGINS: LazyLock<(Duration, Duration)> = LazyLock::new(|| {
    let value = std::env::var("COROQ_FRAME_SPIN_MARGIN").ok();
    let spin = margin(value.as_deref());
    if let Some(value) = &value {
        tracing::info!(
            "frame pacing: COROQ_FRAME_SPIN_MARGIN={value:?}, the end of a tick wait spun for \
             {} us",
            spin.as_micros()
        );
    }
    (spin, timer_margin(value.as_deref()))
});

fn margin(value: Option<&str>) -> Duration {
    let micros = value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_MARGIN_US, |us| us.min(MAX_MARGIN_US));
    Duration::from_micros(micros)
}

fn timer_margin(value: Option<&str>) -> Duration {
    match value.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(_) => margin(value),
        None => TIMER_MARGIN,
    }
}

fn waitable_timer_on(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| ["0", "off", "false", "no"].iter().any(|off| v.eq_ignore_ascii_case(off)))
}

fn waitable_timer() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = waitable_timer_on(std::env::var("COROQ_FRAME_WAITABLE_TIMER").ok().as_deref());
        let (spin, timed) = *MARGINS;
        let tail = if on { timed } else { spin };
        tracing::info!(
            on,
            spin_us = tail.as_micros() as u64,
            "frame pacing: {} (COROQ_FRAME_WAITABLE_TIMER=0 sleeps the usual way)",
            if on {
                "a frame event's wait sleeps on a high resolution timer each waiting thread keeps for itself, then \
                 spins its last stretch; a timer that fails or outlasts its guard hands the rest of the wait to the \
                 usual sleep"
            } else {
                "a frame event's wait sleeps the usual way, then spins its last stretch"
            }
        );
        on
    })
}

pub(super) fn wait_until(deadline: Instant) -> (Duration, Duration) {
    let spin = crate::diag::frame_file::spin_starts();
    let (margin, timed) = *MARGINS;
    let waited = if waitable_timer() {
        wait_with_timer(deadline, margin, Instant::now, std::thread::sleep, Some((timed, waitable::sleep_until)))
    } else {
        wait_until_with(deadline, margin, Instant::now, std::thread::sleep)
    };
    crate::diag::frame_file::spin_ended(spin);
    waited
}

fn wait_until_with(
    deadline: Instant,
    margin: Duration,
    now: impl FnMut() -> Instant,
    sleep: impl FnOnce(Duration),
) -> (Duration, Duration) {
    wait_with_timer(deadline, margin, now, sleep, None::<(Duration, fn(Instant) -> bool)>)
}

fn wait_with_timer(
    deadline: Instant,
    margin: Duration,
    mut now: impl FnMut() -> Instant,
    sleep: impl FnOnce(Duration),
    timer: Option<(Duration, impl FnOnce(Instant) -> bool)>,
) -> (Duration, Duration) {
    let began = now();
    let left = deadline.saturating_duration_since(began);
    if left.is_zero() {
        return (Duration::ZERO, began.saturating_duration_since(deadline));
    }
    let slack = match timer {
        None => Some(left),
        Some((tail, _)) if left <= tail => None,
        Some((tail, wait)) => {
            if wait(deadline - tail) {
                None
            } else {
                Some(deadline.saturating_duration_since(now()))
            }
        }
    };
    if let Some(slack) = slack {
        if margin.is_zero() {
            if !slack.is_zero() {
                sleep(slack);
            }
            let end = now();
            return (end.saturating_duration_since(began), end.saturating_duration_since(deadline));
        }
        let coarse = coarse_wait(slack, margin);
        if !coarse.is_zero() {
            sleep(coarse);
        }
    }
    let mut end = now();
    while end < deadline {
        std::hint::spin_loop();
        end = now();
    }
    (end.saturating_duration_since(began), end.saturating_duration_since(deadline))
}

fn coarse_wait(left: Duration, margin: Duration) -> Duration {
    left.saturating_sub(margin)
}

fn timer_request(coarse: Duration) -> Option<(i64, u32)> {
    let ticks = i64::try_from(coarse.as_nanos().div_ceil(100)).ok()?;
    let timeout = u32::try_from(coarse.as_millis()).ok()?.checked_add(TIMER_GUARD_MS)?;
    (ticks != 0 && timeout != u32::MAX).then_some((-ticks, timeout))
}

mod waitable {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::Once;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SYNCHRONIZATION_SYNCHRONIZE, SetWaitableTimer,
        TIMER_MODIFY_STATE, WaitForSingleObject,
    };

    thread_local! {
        static TIMER: Option<OwnedHandle> = open();
    }

    fn open() -> Option<OwnedHandle> {
        let raw = unsafe {
            CreateWaitableTimerExW(
                std::ptr::null(),
                std::ptr::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
            )
        };
        (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    pub(super) fn sleep_until(wake: Instant) -> bool {
        let result = TIMER
            .try_with(|timer| {
                let Some(timer) = timer else { return WAIT_FAILED };
                let coarse = wake.saturating_duration_since(Instant::now());
                if coarse.is_zero() {
                    return WAIT_OBJECT_0;
                }
                let Some((due, timeout)) = super::timer_request(coarse) else { return WAIT_FAILED };
                let handle = timer.as_raw_handle();
                unsafe {
                    if SetWaitableTimer(handle, &due, 0, None, std::ptr::null(), 0) == 0 {
                        return WAIT_FAILED;
                    }
                    WaitForSingleObject(handle, timeout)
                }
            })
            .unwrap_or(WAIT_FAILED);
        if result == WAIT_TIMEOUT {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    "frame pacing: a frame event's high resolution timer outlasted its guard of {} ms; the rest of \
                     the wait went to the usual sleep",
                    super::TIMER_GUARD_MS
                );
            });
        } else if result != WAIT_OBJECT_0 {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    "frame pacing: a frame event's high resolution timer could not be made or armed; the usual sleep \
                     waits instead"
                );
            });
        }
        result == WAIT_OBJECT_0
    }

    #[test]
    fn timers_are_reused_but_never_shared_between_threads() {
        fn id() -> Option<usize> {
            TIMER.with(|t| t.as_ref().map(|h| h.as_raw_handle() as usize))
        }
        let first = id();
        assert_eq!(first, id());
        let other = std::thread::spawn(id).join().unwrap();
        if let (Some(first), Some(other)) = (first, other) {
            assert_ne!(first, other);
        }
    }

    #[test]
    fn a_short_wait_on_the_timer_is_taken_by_the_timer() {
        if TIMER.with(Option::is_none) {
            return;
        }
        assert!(sleep_until(Instant::now() + std::time::Duration::from_millis(2)));
        assert!(sleep_until(Instant::now()));
    }
}

#[test]
fn capped_ticks_reserve_the_final_windows_timer_interval() {
    let default = margin(None);
    for hz in [30, 40, 60] {
        let period = Duration::from_secs(1) / hz;
        assert_eq!(
            period - coarse_wait(period, default),
            Duration::from_micros(1500)
        );
        assert_eq!(coarse_wait(period, Duration::ZERO), period);
    }
    assert_eq!(
        coarse_wait(Duration::from_micros(200), default),
        Duration::ZERO
    );
}

#[test]
fn the_spin_margin_is_read_in_microseconds_and_capped() {
    let us = Duration::from_micros;
    assert_eq!(margin(None), us(1500), "unset: the default");
    assert_eq!(
        margin(Some("0")),
        Duration::ZERO,
        "zero: the whole wait slept"
    );
    assert_eq!(margin(Some(" 0 ")), Duration::ZERO);
    assert_eq!(margin(Some("1")), us(1));
    assert_eq!(margin(Some("750")), us(750));
    assert_eq!(margin(Some(" 2500\n")), us(2500));
    assert_eq!(margin(Some("4000")), us(4000));
    assert_eq!(margin(Some("4001")), us(4000), "capped");
    assert_eq!(margin(Some("18446744073709551615")), us(4000));
    for unread in ["", "on", "-5", "1.5", "1500us", "99999999999999999999"] {
        assert_eq!(margin(Some(unread)), us(1500), "{unread:?}: the default");
    }
}

#[test]
fn the_timer_spins_600_us_unless_the_spin_margin_is_given() {
    let us = Duration::from_micros;
    assert_eq!(timer_margin(None), us(600));
    for unread in ["", "on", "-5", "1.5", "1500us"] {
        assert_eq!(timer_margin(Some(unread)), us(600), "{unread:?}");
    }
    assert_eq!(timer_margin(Some("0")), Duration::ZERO);
    assert_eq!(timer_margin(Some(" 300 ")), us(300));
    assert_eq!(timer_margin(Some("1500")), us(1500));
    assert_eq!(timer_margin(Some("9000")), us(4000));
}

#[test]
fn the_waitable_timer_is_on_unless_turned_off() {
    for on in [None, Some(""), Some("1"), Some("on"), Some("yes"), Some("typo")] {
        assert!(waitable_timer_on(on), "{on:?}");
    }
    for off in ["0", " 0 ", "off", "OFF", "false", "No"] {
        assert!(!waitable_timer_on(Some(off)), "{off:?}");
    }
}

#[test]
fn timer_requests_are_relative_and_bounded() {
    assert_eq!(timer_request(Duration::ZERO), None);
    for (ns, ticks) in [(1, -1), (99, -1), (100, -1), (101, -2), (999_999, -10_000)] {
        assert_eq!(timer_request(Duration::from_nanos(ns)), Some((ticks, 50)));
    }
    assert_eq!(timer_request(Duration::from_micros(7_733)), Some((-77_330, 57)));
    assert_eq!(timer_request(Duration::from_millis(u64::from(u32::MAX) - 50)), None);
    assert_eq!(timer_request(Duration::MAX), None);
}

#[test]
fn deadlines_survive_preemption_and_coarse_overshoot() {
    let epoch = Instant::now();
    let us = Duration::from_micros;
    for (delay, blocked, late) in [(0, 8000, 0), (2000, 6000, 0), (6900, 1100, 0), (10000, 0, 2000)] {
        let now = std::cell::Cell::new(epoch + us(delay));
        let (actual, after) = wait_until_with(epoch + us(8000), us(1500), || {
            let t = now.get();
            now.set(t + us(1));
            t
        }, |d| now.set(now.get() + d));
        assert_eq!(actual, us(blocked), "delay {delay}");
        assert_eq!(after, us(late), "delay {delay}");
    }
    let time = std::cell::Cell::new(epoch);
    assert_eq!(
        wait_until_with(epoch + us(8000), us(1500), || time.get(), |d| time.set(epoch + d + us(2000))),
        (us(8500), us(500))
    );
    let time = std::cell::Cell::new(epoch);
    assert_eq!(
        wait_until_with(epoch + us(8000), Duration::ZERO, || time.get(), |d| time.set(time.get() + d)),
        (us(8000), Duration::ZERO)
    );
}

#[test]
fn a_waitable_timer_keeps_the_deadline_and_measures_its_overshoot() {
    let epoch = Instant::now();
    let us = Duration::from_micros;
    let deadline = epoch + us(8_333);
    for (jitter, late) in [(0, 0), (300, 0), (600, 0), (850, 250)] {
        let time = std::cell::Cell::new(epoch);
        let now = || {
            let t = time.get();
            time.set(t + us(1));
            t
        };
        let precise = |wake: Instant| -> bool {
            assert_eq!(wake, deadline - TIMER_MARGIN);
            time.set(wake + us(jitter));
            true
        };
        let actual = wait_with_timer(deadline, us(1500), now, |_| unreachable!(), Some((TIMER_MARGIN, precise)));
        assert_eq!(actual, (us(8_333 + late), us(late)));
    }
}

#[test]
fn a_failed_timer_only_sleeps_for_the_slack_left() {
    let epoch = Instant::now();
    let us = Duration::from_micros;
    let deadline = epoch + us(8_000);
    for (spent, fallback) in [(0, 6_500), (2_000, 4_500), (6_500, 0), (7_900, 0), (8_700, 0)] {
        let time = std::cell::Cell::new(epoch);
        let now = || {
            let t = time.get();
            if t < deadline {
                time.set(t + us(1));
            }
            t
        };
        let failed = |_: Instant| -> bool {
            time.set(epoch + us(spent));
            false
        };
        let mut slept = None;
        let sleep = |d: Duration| {
            slept = Some(d);
            time.set(time.get() + d);
        };
        let actual = wait_with_timer(deadline, us(1500), now, sleep, Some((TIMER_MARGIN, failed)));
        assert_eq!(slept, (fallback != 0).then_some(us(fallback)));
        assert_eq!(actual, (us(spent.max(8_000)), us(spent.saturating_sub(8_000))));
    }
    let time = std::cell::Cell::new(epoch);
    let actual = wait_with_timer(
        deadline,
        Duration::ZERO,
        || time.get(),
        |d| time.set(time.get() + d),
        Some((Duration::ZERO, |_: Instant| -> bool {
            time.set(epoch + us(3_000));
            false
        })),
    );
    assert_eq!(actual, (us(8_000), Duration::ZERO));
}

#[test]
fn short_or_expired_waits_never_arm_the_timer() {
    let epoch = Instant::now();
    let us = Duration::from_micros;
    for offset in [0, 1, 600, 900] {
        let mut t = epoch + us(offset);
        let now = || {
            let instant = t;
            t += us(1);
            instant
        };
        let actual = wait_with_timer(epoch + TIMER_MARGIN, us(1500), now, |_| unreachable!(), Some((TIMER_MARGIN, |_: Instant| -> bool { unreachable!() })));
        assert_eq!(actual, (TIMER_MARGIN.saturating_sub(us(offset)), us(offset).saturating_sub(TIMER_MARGIN)));
    }
}
