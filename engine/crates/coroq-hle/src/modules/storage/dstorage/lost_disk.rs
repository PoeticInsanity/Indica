// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_gpu::overlay::advisor;
use windows_sys::Win32::Foundation::{
    ERROR_BAD_NETPATH, ERROR_CRC, ERROR_DEV_NOT_EXIST, ERROR_DEVICE_HARDWARE_ERROR, ERROR_DEVICE_NOT_CONNECTED,
    ERROR_DEVICE_REMOVED, ERROR_DEVICE_UNREACHABLE, ERROR_DISK_OPERATION_FAILED, ERROR_FILE_INVALID, ERROR_GEN_FAILURE,
    ERROR_HOST_UNREACHABLE, ERROR_IO_DEVICE, ERROR_MEDIA_CHANGED, ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE,
    ERROR_NO_MEDIA_IN_DRIVE, ERROR_NO_SUCH_DEVICE, ERROR_NOT_READY, ERROR_SECTOR_NOT_FOUND, ERROR_SEM_TIMEOUT,
    ERROR_UNEXP_NET_ERR, ERROR_UNRECOGNIZED_MEDIA, ERROR_WRONG_DISK,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
};

use super::{File, HRESULT, open_to_read, read_exact_at};

pub(super) type Failed = (usize, HRESULT);

const WAIT: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(600);
const PAUSES_MS: [u64; 6] = [0, 20, 100, 250, 500, 1000];
const TRIES_AT_A_BAD_PLACE: usize = 3;
const NOT_THERE: HRESULT = (0x8007_0000 | ERROR_NOT_READY) as HRESULT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trouble {
    Away,
    BadPlace,
}

impl Trouble {
    fn of(hr: HRESULT) -> Option<Trouble> {
        let hr = hr as u32;
        match hr & 0xFFFF {
            _ if hr >> 16 != 0x8007 => None,
            ERROR_CRC | ERROR_SECTOR_NOT_FOUND | ERROR_DEVICE_HARDWARE_ERROR => Some(Trouble::BadPlace),
            ERROR_NOT_READY
            | ERROR_GEN_FAILURE
            | ERROR_WRONG_DISK
            | ERROR_DEV_NOT_EXIST
            | ERROR_UNEXP_NET_ERR
            | ERROR_NETNAME_DELETED
            | ERROR_SEM_TIMEOUT
            | ERROR_NO_SUCH_DEVICE
            | ERROR_FILE_INVALID
            | ERROR_MEDIA_CHANGED
            | ERROR_NO_MEDIA_IN_DRIVE
            | ERROR_IO_DEVICE
            | ERROR_DEVICE_NOT_CONNECTED
            | ERROR_DEVICE_REMOVED
            | ERROR_DEVICE_UNREACHABLE
            | ERROR_DISK_OPERATION_FAILED
            | ERROR_UNRECOGNIZED_MEDIA
            | ERROR_BAD_NETPATH
            | ERROR_NETWORK_UNREACHABLE
            | ERROR_HOST_UNREACHABLE => Some(Trouble::Away),
            _ => None,
        }
    }
}

fn wait_of(value: Option<&str>) -> Duration {
    value.and_then(|v| v.trim().parse().ok()).map_or(WAIT, |seconds| Duration::from_secs(seconds).min(LONGEST))
}

fn wait() -> Duration {
    static WAIT: OnceLock<Duration> = OnceLock::new();
    *WAIT.get_or_init(|| wait_of(std::env::var("COROQ_DISK_WAIT_S").ok().as_deref()))
}

struct Outage {
    since: Option<Instant>,
    reads: u64,
    given_up: bool,
}

static OUTAGE: Mutex<Outage> = Mutex::new(Outage::NONE);
static GIVEN_UP: AtomicBool = AtomicBool::new(false);

impl Outage {
    const NONE: Outage = Outage { since: None, reads: 0, given_up: false };

    fn begins(&mut self, hr: HRESULT, most: Duration) -> Duration {
        self.reads += 1;
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.reads = 1;
            tracing::warn!(
                hr = format_args!("{:#010x}", hr as u32),
                "dstorage: the disk that holds the game did not answer a read; what is read is asked for again for up to \
                 {} s (COROQ_DISK_WAIT_S; 0: the game is told at once)",
                most.as_secs()
            );
        }
        if self.given_up { Duration::ZERO } else { most }
    }

    fn ends(&mut self, trouble: Option<Trouble>) {
        let Some(since) = self.since else { return };
        let (ms, reads) = (since.elapsed().as_millis() as u64, self.reads);
        match trouble {
            None => tracing::warn!(ms, reads, "dstorage: the disk that holds the game answers again"),
            Some(trouble) if !self.given_up => tracing::error!(
                ms,
                reads,
                ?trouble,
                "dstorage: the disk that holds the game still does not answer; the game is told that its data cannot be \
                 read"
            ),
            _ => {}
        }
        self.given_up = trouble == Some(Trouble::Away);
        self.since = self.since.filter(|_| self.given_up);
    }
}

fn outage() -> MutexGuard<'static, Outage> {
    OUTAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ended(trouble: Option<Trouble>) {
    let mut outage = outage();
    outage.ends(trouble);
    GIVEN_UP.store(outage.given_up, Ordering::Relaxed);
    advisor::disk_away(outage.given_up);
}

pub(super) fn answered() {
    if GIVEN_UP.load(Ordering::Relaxed) {
        ended(None);
    }
}

fn again(
    out: &mut [u8],
    offset: u64,
    mut done: usize,
    most: Duration,
    mut attempt: impl FnMut(&mut [u8], u64) -> Result<(), Failed>,
    mut pause: impl FnMut(Duration),
    mut now: impl FnMut() -> Instant,
) -> Result<(), Failed> {
    let began = now();
    let mut tries = 0;
    loop {
        let left = most.saturating_sub(now().saturating_duration_since(began));
        pause(Duration::from_millis(PAUSES_MS[tries.min(PAUSES_MS.len() - 1)]).min(left));
        tries += 1;
        let Err((more, hr)) = attempt(&mut out[done..], offset + done as u64) else { return Ok(()) };
        done += more;
        let over = now().saturating_duration_since(began) >= most;
        match Trouble::of(hr) {
            Some(Trouble::Away) if !over => {}
            Some(Trouble::BadPlace) if !over && tries < TRIES_AT_A_BAD_PLACE => {}
            _ => return Err((done, hr)),
        }
    }
}

fn without_a_window<T>(open: impl FnOnce() -> T) -> T {
    let mut before = 0;
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX, &mut before) };
    let opened = open();
    unsafe { SetThreadErrorMode(before, std::ptr::null_mut()) };
    opened
}

#[derive(Default)]
pub(super) struct Back {
    path: Option<Box<[u16]>>,
    size: Option<u64>,
    found: AtomicBool,
    file: Mutex<Option<Arc<File>>>,
}

impl Back {
    pub(super) fn at(path: &[u16], size: Option<u64>) -> Back {
        Back { path: Some(path.into()), size, ..Back::default() }
    }

    fn kept(&self) -> MutexGuard<'_, Option<Arc<File>>> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn file(&self) -> Option<Arc<File>> {
        if self.found.load(Ordering::Acquire) { self.kept().clone() } else { None }
    }

    fn open(&self) -> Option<std::fs::File> {
        let path = self.path.as_ref()?;
        let file = without_a_window(|| open_to_read(path.as_ptr())).ok()?;
        self.size.is_none_or(|size| file.metadata().is_ok_and(|told| told.len() == size)).then_some(file)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn read_again(&self, out: &mut [u8], offset: u64, failed: Failed) -> Result<(), Failed> {
        let most = wait();
        if self.path.is_none() || Trouble::of(failed.1).is_none() || most.is_zero() {
            return Err(failed);
        }
        let most = outage().begins(failed.1, most);
        advisor::disk_away(true);
        let attempt = |rest: &mut [u8], at| {
            let file = self.open().ok_or((0, NOT_THERE))?;
            read_exact_at(&file, rest, at)?;
            *self.kept() = Some(Arc::new(File::new(file, None)));
            self.found.store(true, Ordering::Release);
            Ok(())
        };
        let read = again(out, offset, failed.0, most, attempt, std::thread::sleep, Instant::now);
        ended(read.err().and_then(|(_, hr)| Trouble::of(hr)));
        read
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::*;
    use super::*;
    use std::cell::{Cell, RefCell};
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    thread_local! {
        static REFUSED: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    }

    pub(in super::super) fn refusal() -> Option<std::io::Error> {
        let (left, code) = REFUSED.get();
        REFUSED.set((left.saturating_sub(1), code));
        (left > 0).then(|| std::io::Error::from_raw_os_error(code as i32))
    }

    const fn told(code: u32) -> HRESULT {
        (0x8007_0000 | code) as HRESULT
    }

    #[test]
    fn a_read_waits_for_the_disk_and_goes_on_from_where_it_was() {
        let path = std::env::temp_dir().join(format!("coroq-lost-disk-{}", std::process::id()));
        std::fs::write(&path, b"..the archives of the game..").unwrap();
        let wide: Vec<u16> = path.to_str().unwrap().encode_utf16().chain([0]).collect();
        let mut out = std::ptr::null_mut();
        assert_eq!(open_file(std::ptr::null(), wide.as_ptr(), std::ptr::null(), &mut out), S_OK);
        let file = out.cast::<Instance<File>>();
        let request = Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: 12,
            source: file.cast(),
            offset: 6,
            source_size: 12,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let back = &unsafe { &*file }.state.back;
        for code in [ERROR_DEVICE_NOT_CONNECTED, ERROR_SEM_TIMEOUT, ERROR_CRC] {
            REFUSED.set((3, code));
            let mut read = [0; 12];
            assert_eq!(read_from(&request, &mut read), Ok(()), "{code}");
            assert_eq!((&read, REFUSED.get().0), (b"archives of ", 0));
            assert!(back.file().is_some());
        }
        REFUSED.set((1, ERROR_ACCESS_DENIED));
        assert_eq!(read_from(&request, &mut [0; 12]), Err(told(ERROR_ACCESS_DENIED)));
        outage().begins(told(ERROR_IO_DEVICE), WAIT);
        ended(Some(Trouble::Away));
        assert_eq!(read_from(&request, &mut [0; 12]), Ok(()));
        assert!(!GIVEN_UP.load(Ordering::Relaxed), "the disk answers, and the next outage would not be waited for");
        release(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn every_answer_of_a_drive_that_went_away_is_waited_for() {
        use windows_sys::Win32::Foundation as win;
        let away = [
            win::STATUS_DEVICE_REMOVED,
            win::STATUS_NO_SUCH_DEVICE,
            win::STATUS_DEVICE_DOES_NOT_EXIST,
            win::STATUS_DEVICE_NOT_CONNECTED,
            win::STATUS_DEVICE_NOT_READY,
            win::STATUS_DEVICE_OFF_LINE,
            win::STATUS_DEVICE_POWER_FAILURE,
            win::STATUS_DEVICE_UNREACHABLE,
            win::STATUS_VOLUME_DISMOUNTED,
            win::STATUS_FILE_INVALID,
            win::STATUS_WRONG_VOLUME,
            win::STATUS_NO_MEDIA_IN_DEVICE,
            win::STATUS_UNRECOGNIZED_MEDIA,
            win::STATUS_VERIFY_REQUIRED,
            win::STATUS_IO_DEVICE_ERROR,
            win::STATUS_IO_TIMEOUT,
            win::STATUS_DISK_OPERATION_FAILED,
            win::STATUS_NETWORK_NAME_DELETED,
            win::STATUS_UNEXPECTED_NETWORK_ERROR,
            win::STATUS_CONNECTION_DISCONNECTED,
            win::STATUS_BAD_NETWORK_PATH,
            win::STATUS_NETWORK_UNREACHABLE,
            win::STATUS_HOST_UNREACHABLE,
        ];
        let bad = [win::STATUS_DEVICE_DATA_ERROR, win::STATUS_NONEXISTENT_SECTOR, win::STATUS_DEVICE_HARDWARE_ERROR];
        let ours =
            [win::STATUS_END_OF_FILE, win::STATUS_INVALID_HANDLE, win::STATUS_NO_MEMORY, win::STATUS_ACCESS_DENIED];
        let answers = [(&away[..], Some(Trouble::Away)), (&bad, Some(Trouble::BadPlace)), (&ours, None)];
        for (statuses, trouble) in answers {
            for &status in statuses {
                let code = unsafe { win::RtlNtStatusToDosError(status) };
                assert_eq!(Trouble::of(told(code)), trouble, "{status:#010x}: {code}");
            }
        }
    }

    #[test]
    fn a_disk_that_does_not_come_back_is_told_after_the_wait() {
        let start = Instant::now();
        let run = |codes: &[u32], most: u64| {
            let clock = Cell::new(start);
            let pauses = RefCell::new(Vec::new());
            let mut codes = codes.iter().copied();
            let mut tries = 0;
            let mut last = 0;
            let mut out = [0; 8];
            let read = again(
                &mut out,
                100,
                2,
                Duration::from_secs(most),
                |rest, at| {
                    tries += 1;
                    assert_eq!(at + rest.len() as u64, 108);
                    last = codes.next().unwrap_or(last);
                    if last == 0 { Ok(()) } else { Err((usize::from(tries == 1), told(last))) }
                },
                |pause| {
                    pauses.borrow_mut().push(pause);
                    clock.set(clock.get() + pause);
                },
                || clock.get(),
            );
            (read, tries, clock.get() - start)
        };
        let seconds = Duration::from_secs;
        assert_eq!(run(&[0], 30), (Ok(()), 1, Duration::ZERO));
        assert_eq!(run(&[ERROR_NOT_READY; 30], 30).0, Err((3, told(ERROR_NOT_READY))));
        assert_eq!(run(&[ERROR_NOT_READY; 30], 30).2, seconds(30));
        assert_eq!(run(&[ERROR_NOT_READY], 0), (Err((3, told(ERROR_NOT_READY))), 1, Duration::ZERO));
        assert_eq!(run(&[ERROR_CRC], 30).1, TRIES_AT_A_BAD_PLACE);
        assert_eq!(run(&[ERROR_NOT_READY, ERROR_ACCESS_DENIED], 30).1, 2);
        let back_after_a_while = [ERROR_NOT_READY, ERROR_NOT_READY, ERROR_NOT_READY, ERROR_NOT_READY, 0];
        assert_eq!(run(&back_after_a_while, 30), (Ok(()), 5, Duration::from_millis(870)));
    }

    #[test]
    fn once_the_wait_is_over_the_next_reads_do_not_wait_until_the_disk_answers() {
        let mut outage = Outage::NONE;
        let (hr, most) = (told(ERROR_IO_DEVICE), Duration::from_secs(30));
        assert_eq!([(); 2].map(|()| outage.begins(hr, most)), [most; 2]);
        outage.ends(Some(Trouble::Away));
        outage.ends(Some(Trouble::Away));
        assert_eq!(outage.begins(hr, most), Duration::ZERO);
        assert!(outage.since.is_some() && outage.reads == 3, "one outage, until the disk answers");
        outage.ends(None);
        assert_eq!(outage.begins(hr, most), most);
        outage.ends(Some(Trouble::BadPlace));
        assert!(outage.since.is_none() && !outage.given_up);
    }

    #[test]
    fn the_wait_is_thirty_seconds_unless_asked_otherwise() {
        let seconds = |value| wait_of(value).as_secs();
        assert_eq!([None, Some("5"), Some(" 0 "), Some("x"), Some("9999")].map(seconds), [30, 5, 0, 30, 600]);
    }
}
