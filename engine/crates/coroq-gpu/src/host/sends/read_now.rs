// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) struct ReadNow<T> {
    sent: u64,
    pending: Option<(T, T)>,
}

impl<T> Default for ReadNow<T> {
    fn default() -> Self {
        Self { sent: 0, pending: None }
    }
}

impl<T> ReadNow<T> {
    pub(super) fn in_flight(&self) -> bool {
        self.pending.is_some()
    }

    fn take_completed(&mut self, done: u64) -> Option<T> {
        if done == u64::MAX || done < self.sent {
            return None;
        }
        self.pending.take().map(|(_, buffer)| buffer)
    }

    pub(super) fn run<C, E>(
        &mut self,
        completed: impl Fn() -> u64,
        record: impl FnOnce() -> Result<(C, T, T), E>,
        execute_and_wait: impl FnOnce(C, u64) -> Result<(), E>,
    ) -> Result<Option<T>, E> {
        if self.pending.is_some() && self.take_completed(completed()).is_none() {
            return Ok(None);
        }
        let (cmd, texture, buffer) = record()?;
        self.sent += 1;
        self.pending = Some((texture, buffer));
        execute_and_wait(cmd, self.sent)?;
        Ok(self.take_completed(completed()))
    }
}

#[cfg(test)]
mod tests {
    use super::ReadNow;
    use std::sync::Arc;

    #[test]
    fn both_resources_stay_and_the_list_is_not_reset_until_the_copy_finishes() {
        let mut read = ReadNow::default();
        let source = Arc::new("source");
        let dest = Arc::new("destination");
        let record = || Ok(((), source.clone(), dest.clone()));
        assert_eq!(read.run(|| 0, record, |(), sent| Err(sent)), Err(1));
        assert!(read.in_flight());
        for done in [0, u64::MAX, 0] {
            assert_eq!(Arc::strong_count(&source), 2);
            assert_eq!(Arc::strong_count(&dest), 2);
            let blocked = read.run(
                || done,
                || -> Result<((), _, _), u64> { panic!("reset before the copy finished") },
                |(), _| panic!("a read sent over one still in flight"),
            );
            assert_eq!(blocked, Ok(None));
        }
        let woken = read.run(|| 1, record, |(), sent| {
            assert_eq!(sent, 2);
            Ok(())
        });
        assert_eq!(woken, Ok(None));
        assert_eq!(Arc::strong_count(&source), 2);
        assert_eq!(Arc::strong_count(&dest), 2);
        let done = std::cell::Cell::new(2);
        let buffer = read
            .run(|| done.get(), record, |(), sent| {
                assert_eq!(sent, 3);
                done.set(sent);
                Ok(())
            })
            .unwrap()
            .unwrap();
        assert!(Arc::ptr_eq(&buffer, &dest));
        assert!(!read.in_flight());
        drop(buffer);
        assert_eq!(Arc::strong_count(&source), 1);
        assert_eq!(Arc::strong_count(&dest), 1);
    }

    #[test]
    fn a_failed_recording_leaves_the_slot_free() {
        let mut read = ReadNow::default();
        assert_eq!(read.run(|| 0, || Err("close"), |(), _| panic!("sent")), Err("close"));
        assert!(!read.in_flight());
        let next = read.run(|| 1, || Ok::<_, &str>(((), 1, 2)), |(), sent| {
            assert_eq!(sent, 1);
            Ok(())
        });
        assert_eq!(next, Ok(Some(2)));
    }
}
