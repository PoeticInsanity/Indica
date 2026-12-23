// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

const STEP_MB: i64 = 48;

const OFTEN: Duration = Duration::from_millis(100);

const SELDOM: Duration = Duration::from_millis(500);

const MOST_NAMES: usize = 8;

#[derive(Clone, Copy, Default)]
struct Look {
    at_s: f64,
    mb: i64,
    pipelines: [u64; 2],
    ngx_mb: u64,
}

fn look() -> Option<Look> {
    let mb = crate::memory::host_pools::unnamed_on_card()? / (1 << 20);
    let [draws, compute, _] = crate::pipeline::kept_pipelines();
    let ngx_mb = crate::presentation::upscale::ngx_memory::live()[1] >> 20;
    Some(Look { at_s: super::since_start_s(), mb, pipelines: [draws, compute], ngx_mb })
}

fn settled(said: i64, last: i64, now: i64) -> Option<i64> {
    let (low, high) = (last.min(now), last.max(now));
    if low >= said + STEP_MB {
        Some(low)
    } else if high <= said - STEP_MB {
        Some(high)
    } else {
        None
    }
}

#[derive(Default)]
struct Steps {
    said: Look,
    last: i64,
    during: Vec<String>,
}

impl Steps {
    fn next(&mut self, now: Look, under_way: Vec<String>) -> Option<String> {
        for what in under_way {
            if self.during.len() < MOST_NAMES && !self.during.contains(&what) {
                self.during.push(what);
            }
        }
        let last = std::mem::replace(&mut self.last, now.mb);
        let mb = settled(self.said.mb, last, now.mb)?;
        let was = std::mem::replace(&mut self.said, Look { mb, ..now });
        let during = std::mem::take(&mut self.during);
        Some(format!(
            "card memory in no pool (the runtime's, the driver's, DLSS's): {} -> {mb} MB between {:.1} and {:.1} s after the \
             start (said at each step of {STEP_MB} MB); pipelines kept for draws {} -> {}, compute {} -> {}; NGX's \
             resources {} -> {} MB; the layer was making {}",
            was.mb,
            was.at_s,
            now.at_s,
            was.pipelines[0],
            now.pipelines[0],
            was.pipelines[1],
            now.pipelines[1],
            was.ngx_mb,
            now.ngx_mb,
            if during.is_empty() { "nothing named".to_owned() } else { during.join("; ") },
        ))
    }
}

pub(super) fn start() {
    if !crate::memory::census::on() {
        return;
    }
    let made = std::thread::Builder::new().name("coroq-card-unnamed".into()).spawn(|| {
        let mut steps = Steps::default();
        loop {
            std::thread::sleep(if super::watching() { OFTEN } else { SELDOM });
            let Some(now) = look() else { continue };
            let making = super::own(&super::lock(&super::ACTIVE));
            if let Some(text) = steps.next(now, making) {
                tracing::info!("{text}");
            }
        }
    });
    if let Err(e) = made {
        tracing::warn!(error = %e, "card memory in no pool: no thread to watch it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(at_s: f64, mb: i64) -> Look {
        Look { at_s, mb, pipelines: [mb as u64, 0], ngx_mb: 0 }
    }

    #[test]
    fn a_step_is_said_once_two_looks_agree_on_it() {
        let mut steps = Steps::default();
        let made = || vec!["a feature (since 1.00 s)".to_owned()];
        assert_eq!(steps.next(at(1.0, 0), Vec::new()), None);
        assert_eq!(steps.next(at(1.1, 300), made()), None, "a heap the layer has not named yet");
        assert_eq!(steps.next(at(1.2, 20), Vec::new()), None);
        assert_eq!(steps.next(at(1.3, 90), made()), None);
        let said = steps.next(at(1.4, 70), Vec::new()).expect("a step");
        assert!(said.contains("0 -> 70 MB between 0.0 and 1.4 s"), "{said}");
        assert!(said.contains("draws 0 -> 70, compute 0 -> 0"), "{said}");
        assert!(said.ends_with("the layer was making a feature (since 1.00 s)"), "{said}");
        assert_eq!(steps.next(at(1.5, 23), Vec::new()), None);
        assert_eq!(steps.next(at(1.6, 20), Vec::new()), None, "47 MB less");
        let said = steps.next(at(1.7, 10), Vec::new()).expect("a step down");
        assert!(said.contains("70 -> 20 MB between 1.4 and 1.7 s") && said.ends_with("making nothing named"), "{said}");
    }
}
