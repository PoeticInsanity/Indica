// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::CStr;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterA, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryA,
};

const WINDOW: Duration = Duration::from_secs(60);
const FREE: f64 = 99.5;

const COUNTERS: [&CStr; 4] = [
    c"\\Processor Information(_Total)\\% Processor Performance",
    c"\\Processor Information(_Total)\\Processor Frequency",
    c"\\Processor Information(_Total)\\% Performance Limit",
    c"\\Processor Information(_Total)\\% Processor Time",
];

pub(crate) struct Speed {
    query: PDH_HQUERY,
    counters: [PDH_HCOUNTER; COUNTERS.len()],
    since: Instant,
}

impl Drop for Speed {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Speed {
    pub(crate) fn watch() -> Option<Self> {
        if std::env::var("COROQ_PROCESSOR_SPEED_LOG").is_ok_and(|v| v.trim() == "0") {
            return None;
        }
        let mut query = null_mut();
        if unsafe { PdhOpenQueryA(null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut speed = Self { query, counters: [null_mut(); COUNTERS.len()], since: Instant::now() };
        for (path, counter) in COUNTERS.iter().zip(&mut speed.counters) {
            if unsafe { PdhAddEnglishCounterA(query, path.as_ptr().cast(), 0, counter) } != 0 {
                return None;
            }
        }
        (unsafe { PdhCollectQueryData(query) } == 0).then_some(speed)
    }

    pub(crate) fn pass(&mut self) {
        let window = self.since.elapsed();
        if window < WINDOW {
            return;
        }
        self.since = Instant::now();
        if let Some(read) = self.read() {
            tracing::info!("{}", line(window, read));
        }
    }

    fn read(&self) -> Option<[f64; COUNTERS.len()]> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let mut values = [0.0; COUNTERS.len()];
        for (value, &counter) in values.iter_mut().zip(&self.counters) {
            let mut read = PDH_FMT_COUNTERVALUE::default();
            if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut read) } != 0 {
                return None;
            }
            *value = unsafe { read.Anonymous.doubleValue };
        }
        Some(values)
    }
}

fn line(window: Duration, [speed, rated, limit, busy]: [f64; COUNTERS.len()]) -> String {
    let held = if limit < FREE {
        format!(
            "; this PC holds it to {limit:.0} % of that speed: heat, the power supply, the battery or a power mode"
        )
    } else {
        String::new()
    };
    format!(
        "power: over the last {:.0} s the processor ran at {:.0} MHz on average, {speed:.0} % of its rated speed, and \
         was {busy:.0} % busy{held} (COROQ_PROCESSOR_SPEED_LOG=0: no line)",
        window.as_secs_f64(),
        rated * speed / 100.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_the_speed_and_whether_the_pc_holds_it_back() {
        let free = line(Duration::from_secs(60), [122.4, 4300.0, 100.0, 38.3]);
        assert!(
            free.starts_with("power: over the last 60 s the processor ran at 5263 MHz on average, 122 % of its rated speed, and was 38 % busy ("),
            "{free}"
        );
        let held = line(Duration::from_secs(61), [61.0, 2600.0, 61.0, 80.0]);
        assert!(held.contains("1586 MHz") && held.contains("holds it to 61 %"), "{held}");
    }

    #[test]
    fn windows_gives_the_speed_of_this_pc() {
        let Some(speed) = Speed::watch() else { return };
        std::thread::sleep(Duration::from_millis(100));
        let read = speed.read().expect("a second reading");
        let [speed, rated, limit, busy] = read;
        assert!(speed > 0.0 && rated > 100.0 && (0.0..=100.0).contains(&limit) && (0.0..=100.0).contains(&busy), "{read:?}");
    }
}
