use std::sync::LazyLock;
use std::time::{Duration, Instant};

const DEFAULT_MARGIN_US: u64 = 1500;
const MAX_MARGIN_US: u64 = 4000;

static MARGIN: LazyLock<Duration> = LazyLock::new(|| {
    let value = std::env::var("COROQ_FRAME_SPIN_MARGIN").ok();
    let spin = margin(value.as_deref());
    if let Some(value) = value {
        tracing::info!(
            "frame pacing: COROQ_FRAME_SPIN_MARGIN={value:?}, the end of a tick wait spun for \
             {} us",
            spin.as_micros()
        );
    }
    spin
});

fn margin(value: Option<&str>) -> Duration {
    let micros = value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_MARGIN_US, |us| us.min(MAX_MARGIN_US));
    Duration::from_micros(micros)
}

pub(super) fn wait_until(deadline: Instant) -> (Duration, Duration) {
    let spin = crate::diag::frame_file::spin_starts();
    let waited = wait_until_with(deadline, *MARGIN, Instant::now, std::thread::sleep);
    crate::diag::frame_file::spin_ended(spin);
    waited
}

fn wait_until_with(
    deadline: Instant,
    margin: Duration,
    mut now: impl FnMut() -> Instant,
    sleep: impl FnOnce(Duration),
) -> (Duration, Duration) {
    let began = now();
    let left = deadline.saturating_duration_since(began);
    if left.is_zero() {
        return (Duration::ZERO, began.saturating_duration_since(deadline));
    }
    if margin.is_zero() {
        sleep(left);
        let end = now();
        return (end.saturating_duration_since(began), end.saturating_duration_since(deadline));
    }
    let coarse = coarse_wait(left, margin);
    if !coarse.is_zero() {
        sleep(coarse);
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
