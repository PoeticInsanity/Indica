// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::thread::{Builder, JoinHandle};

pub(super) struct Apart<K, T>(Option<(K, JoinHandle<T>)>);

impl<K, T> Default for Apart<K, T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<K: Copy + PartialEq, T: Send + 'static> Apart<K, T> {
    pub(super) fn take(
        &mut self,
        thread: &str,
        wanted: K,
        make: impl FnOnce() -> T + Copy + Send + 'static,
        unfit: impl FnOnce(T),
    ) -> Option<T> {
        if self.0.as_ref().is_some_and(|(_, maker)| !maker.is_finished()) {
            return None;
        }
        if let Some((made_for, maker)) = self.0.take() {
            match maker.join() {
                Ok(made) if made_for == wanted => return Some(made),
                Ok(made) => unfit(made),
                Err(_) if made_for == wanted => return Some(make()),
                Err(_) => {}
            }
        }
        match Builder::new().name(thread.to_owned()).spawn(make) {
            Ok(maker) => {
                self.0 = Some((wanted, maker));
                None
            }
            Err(_) => Some(make()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    use super::Apart;

    static GATE: AtomicU32 = AtomicU32::new(0);
    static MADE: AtomicU32 = AtomicU32::new(0);

    fn behind_the_gate(size: u32) -> u32 {
        MADE.fetch_add(1, SeqCst);
        while GATE.load(SeqCst) < size {
            std::thread::sleep(Duration::from_millis(1));
        }
        size
    }

    #[test]
    fn pictures_go_on_while_what_they_need_is_made_and_one_size_is_made_at_a_time() {
        let mut apart = Apart::default();
        let mut left = Vec::new();
        let mut asks = |size: u32| apart.take("coroq-test-apart", size, move || behind_the_gate(size), |old| left.push(old));
        let ends = |asks: &mut dyn FnMut(u32) -> Option<u32>, size| {
            let began = Instant::now();
            loop {
                assert!(began.elapsed() < Duration::from_secs(60));
                match asks(size) {
                    Some(made) => return made,
                    None => std::thread::sleep(Duration::from_millis(1)),
                }
            }
        };
        assert_eq!(asks(1), None);
        assert_eq!(asks(1), None, "still being made");
        assert_eq!(asks(2), None, "another size waits for the first to end");
        while MADE.load(SeqCst) == 0 {
            std::thread::yield_now();
        }
        assert_eq!(MADE.load(SeqCst), 1);
        GATE.store(2, SeqCst);
        assert_eq!(ends(&mut asks, 2), 2);
        assert_eq!(MADE.load(SeqCst), 2);
        assert_eq!(asks(2), None, "taken once: the next one is made anew");
        assert_eq!(ends(&mut asks, 2), 2);
        assert_eq!(left, [1], "the one no picture wants any more is given back");
    }
}
