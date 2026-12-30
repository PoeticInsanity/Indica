// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::time::Instant;

use super::ROUND;
use crate::host::frame_time::Mean;

struct Readings {
    time: Option<(Instant, Mean)>,
    sensor: Option<(Instant, u32)>,
}

static READINGS: Mutex<Readings> = Mutex::new(Readings {
    time: None,
    sensor: None,
});

pub(in crate::overlay) fn card(mean: Option<Mean>) {
    if super::gpu_first() && (super::enabled() || super::measuring_run()) {
        READINGS.lock().unwrap_or_else(|e| e.into_inner()).time = mean.map(|v| (Instant::now(), v));
    }
}

pub(in crate::overlay) fn sensor(percent: Option<u32>) {
    if super::gpu_first() && (super::enabled() || super::measuring_run()) {
        READINGS.lock().unwrap_or_else(|e| e.into_inner()).sensor =
            percent.map(|v| (Instant::now(), v));
    }
}

pub(super) fn share(now: Instant, step_ms: f32, extra_ms: f32) -> Option<f32> {
    READINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .share(now, step_ms, extra_ms)
}

impl Readings {
    fn share(&self, now: Instant, step_ms: f32, extra_ms: f32) -> Option<f32> {
        let fresh = |at| now.saturating_duration_since(at) < 2 * ROUND;
        if let Some((at, card)) = self.time
            && fresh(at)
            && card.times.busy.is_finite()
            && card.times.busy > 0.0
        {
            return Some(match card.unsent {
                Some(ms) => (1.0 - ms / step_ms).clamp(0.0, 1.0),
                None => (card.times.busy + extra_ms) / step_ms,
            });
        }
        self.sensor
            .filter(|&(at, percent)| fresh(at) && percent <= 100)
            .map(|(_, percent)| percent as f32 / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::frame_time::Times;

    #[test]
    fn the_card_holds_the_frame_unless_it_waits_for_work() {
        let now = Instant::now();
        let share = |busy: f32, unsent: Option<f32>, extra_ms: f32, step_ms: f32| {
            let card = Mean { times: Times { busy, ..Times::default() }, unsent };
            Readings { time: Some((now, card)), sensor: Some((now, 50)) }.share(now, step_ms, extra_ms).unwrap()
        };
        assert!(share(16.4, Some(0.1), 0.0, 23.8) > 0.99);
        assert!((share(16.4, None, 0.0, 23.8) - 0.689).abs() < 0.001);
        assert!((share(9.0, Some(10.0), 0.0, 20.0) - 0.5).abs() < 0.001);
        assert!((share(12.0, None, 11.0, 25.0) - 0.92).abs() < 0.001);
        assert_eq!(Readings { time: None, sensor: Some((now, 50)) }.share(now, 20.0, 0.0), Some(0.5));
    }
}
