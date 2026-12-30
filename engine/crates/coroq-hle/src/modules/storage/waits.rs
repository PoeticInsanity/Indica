// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use coroq_base::disk_stands::{self, Place};
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

const SWITCH: &str = "COROQ_TITLE_FILE_WAITS_MS";
const LONG_MS: u64 = 250;
const SAID_OF_EACH: u32 = 16;
const NAME_KEPT: usize = 96;

static SAID: Said = Said::none();

struct Said {
    lines: [AtomicU32; 4],
    longest_ms: AtomicU64,
    all_ms: AtomicU64,
}

impl Said {
    const fn none() -> Self {
        Self { lines: [const { AtomicU32::new(0) }; 4], longest_ms: AtomicU64::new(0), all_ms: AtomicU64::new(0) }
    }

    fn one(&self, kind: usize, ms: u64) -> Option<(u32, u64)> {
        let all_ms = self.all_ms.fetch_add(ms, Relaxed) + ms;
        let longer = self.longest_ms.fetch_max(ms, Relaxed) < ms;
        let nth = self.lines[kind].fetch_add(1, Relaxed) + 1;
        (longer || nth <= SAID_OF_EACH).then_some((nth, all_ms))
    }
}

enum What {
    Path([u16; NAME_KEPT], usize),
    Read(u32),
    Call(&'static str),
    Wanted(&'static str),
}

impl What {
    fn kind(&self) -> usize {
        match self {
            Self::Path(..) => 0,
            Self::Read(_) => 1,
            Self::Call(_) => 2,
            Self::Wanted(_) => 3,
        }
    }

    fn told(&self) -> String {
        match self {
            Self::Path(name, len) => String::from_utf16_lossy(&name[..*len]),
            Self::Read(len) => format!("a read of {len} bytes"),
            Self::Call(name) | Self::Wanted(name) => (*name).to_owned(),
        }
    }
}

pub(crate) struct Asked(Option<(Instant, What)>);

fn long_by(value: Option<&str>) -> Option<Duration> {
    let ms = value.and_then(|v| v.trim().parse().ok()).unwrap_or(LONG_MS);
    (ms != 0).then(|| Duration::from_millis(ms))
}

fn long() -> Option<Duration> {
    static LONG: OnceLock<Option<Duration>> = OnceLock::new();
    *LONG.get_or_init(|| long_by(std::env::var(SWITCH).ok().as_deref()))
}

impl Asked {
    pub(crate) const fn nothing() -> Self {
        Self(None)
    }

    fn begins(what: impl FnOnce() -> What) -> Self {
        Self(long().map(|_| (Instant::now(), what())))
    }

    fn on_disk(what: impl FnOnce() -> What) -> Self {
        let asked = Self::begins(what);
        disk_stands::here(Place::Files);
        asked
    }

    pub(crate) fn file(path: &[u16]) -> Self {
        Self::on_disk(|| {
            let end = &path[path.len().saturating_sub(NAME_KEPT)..];
            let mut name = [0; NAME_KEPT];
            name[..end.len()].copy_from_slice(end);
            What::Path(name, end.len())
        })
    }

    pub(crate) fn read(len: u32) -> Self {
        Self::on_disk(|| What::Read(len))
    }

    pub(crate) fn call(name: &'static str) -> Self {
        Self::begins(|| What::Call(name))
    }

    pub(crate) fn wanted(name: &'static str) -> Self {
        Self::begins(|| What::Wanted(name))
    }

    fn over(&self, long: Duration) -> Option<(u64, &What)> {
        let (since, what) = self.0.as_ref()?;
        Some((since.elapsed(), what)).filter(|(took, _)| *took >= long).map(|(took, what)| (took.as_millis() as u64, what))
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let Some((ms, what)) = long().and_then(|long| self.over(long)) else { return };
        let error = unsafe { GetLastError() };
        if let Some((nth, all_ms)) = SAID.one(what.kind(), ms) {
            tracing::info!(
                ms,
                what = %what.told(),
                thread = unsafe { GetCurrentThreadId() },
                nth,
                all_ms,
                "title files: a call of the title that may wait for the disk stood, and its thread with it: the disk, or what \
                 looks at files before they open, as an antivirus does ({SWITCH}: from how many ms, 0 for none)"
            );
        }
        unsafe { SetLastError(error) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_that_stands_is_told_and_the_title_reads_its_own_error() {
        let ms = |v| long_by(v).map(|d| d.as_millis());
        assert_eq!([None, Some("x"), Some(" 40 "), Some("0")].map(ms), [Some(250), Some(250), Some(40), None]);
        let path: Vec<u16> = std::iter::repeat_n(u16::from(b'a'), 200).chain("/saves/slot".encode_utf16()).collect();
        let mut asked = Asked::file(&path);
        assert!(asked.over(Duration::from_secs(60)).is_none());
        let (since, what) = asked.0.as_mut().unwrap();
        assert!(what.told().ends_with("aaa/saves/slot") && what.told().len() == NAME_KEPT);
        *since = since.checked_sub(Duration::from_secs(3)).unwrap();
        assert!(asked.over(Duration::from_secs(1)).is_some_and(|(ms, _)| (3000..60_000).contains(&ms)));
        let before = SAID.lines[0].load(Relaxed);
        unsafe { SetLastError(1234) };
        drop(asked);
        assert_eq!(unsafe { GetLastError() }, 1234);
        assert!(SAID.lines[0].load(Relaxed) > before);
        drop(Asked::nothing());
        assert_eq!([What::Read(7), What::Call("a save"), What::Wanted("a wait")].map(|w| (w.kind(), w.told())),
            [(1, "a read of 7 bytes".to_owned()), (2, "a save".to_owned()), (3, "a wait".to_owned())]);
    }

    #[test]
    fn a_few_lines_of_each_kind_then_only_a_longer_one() {
        let said = Said::none();
        for n in 1..=SAID_OF_EACH {
            assert_eq!(said.one(1, 300), Some((n, 300 * u64::from(n))));
        }
        assert_eq!(said.one(1, 300), None);
        assert_eq!(said.one(2, 260).map(|(nth, _)| nth), Some(1), "another kind has its own lines");
        assert_eq!(said.one(1, 25_000).map(|(nth, _)| nth), Some(SAID_OF_EACH + 2), "a longer one is always told");
        assert_eq!(said.one(1, 24_000), None);
    }
}
