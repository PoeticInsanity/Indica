use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GetLastError, SetLastError, WAIT_ABANDONED, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::INFINITE;

#[cfg(test)]
mod tests;

pub(super) const ROOM_FROM: usize = 24;

#[derive(Debug)]
pub(super) struct Budget(Vec<u32>);

impl Budget {
    pub(super) fn of(value: &str, processors: impl FnOnce() -> usize) -> Budget {
        let usual = if processors() >= ROOM_FROM { 50 } else { 0 };
        let read = |one: &str| match one.trim() {
            "" | "auto" => usual,
            one => one.parse::<u64>().unwrap_or_default().min(200) as u32,
        };
        let mut in_turn: Vec<u32> = value.split('/').map(read).collect();
        if in_turn.len() == 1 && in_turn[0] != usual {
            in_turn.push(usual);
        }
        Budget(in_turn)
    }

    #[inline]
    pub(super) fn us(&self, turn: impl FnOnce() -> Option<u32>) -> u32 {
        match self.0.as_slice() {
            &[us] => us,
            in_turn => in_turn[turn().unwrap_or(0) as usize % in_turn.len()],
        }
    }

    pub(super) fn ever(&self, takes_turns: bool) -> bool {
        let met = if takes_turns { self.0.len() } else { 1 };
        self.0[..met].iter().any(|&us| us != 0)
    }
}

fn eligible(us: u32, ms: u32, alertable: bool) -> bool {
    us != 0 && ms != 0 && !alertable
}

fn poll(
    us: u32,
    mut elapsed: impl FnMut() -> Duration,
    mut check: impl FnMut() -> u32,
) -> Option<u32> {
    let deadline = Duration::from_micros(u64::from(us));
    let mut next = Duration::ZERO;
    loop {
        let now = elapsed();
        if now >= deadline {
            return None;
        }
        if now < next {
            std::hint::spin_loop();
            continue;
        }
        let status = check();
        if status != WAIT_TIMEOUT {
            return Some(status);
        }
        next = now + Duration::from_micros(1);
    }
}

fn remaining(ms: u32, elapsed: Duration) -> u32 {
    if ms == INFINITE {
        return INFINITE;
    }
    ms - elapsed.as_millis().min(u128::from(ms)) as u32
}

pub(super) fn wait(us: u32, ms: u32, alertable: bool, mut native: impl FnMut(u32) -> u32) -> u32 {
    if !eligible(us, ms, alertable) {
        return native(ms);
    }
    let start = Instant::now();
    let result = poll(us, || start.elapsed(), || native(0));
    let error = (result == Some(WAIT_FAILED)).then(|| unsafe { GetLastError() });
    coroq_gpu::diag::guest_waits::probe(
        matches!(result, Some(WAIT_OBJECT_0 | WAIT_ABANDONED)),
        start.elapsed(),
    );
    if let Some(error) = error {
        unsafe { SetLastError(error) };
    }
    result.unwrap_or_else(|| match remaining(ms, start.elapsed()) {
        0 => WAIT_TIMEOUT,
        left => native(left),
    })
}
