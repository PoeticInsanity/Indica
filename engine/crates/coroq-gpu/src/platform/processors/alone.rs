// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessorNumberEx, INFINITE, SetThreadAffinityMask, SetThreadPriority,
    THREAD_PRIORITY_TIME_CRITICAL, WaitOnAddress, WakeByAddressSingle,
};

pub const LONGEST: Duration = Duration::from_millis(25);
const REST_TICKS: u32 = 400_000;
const PAUSES: u32 = 32;
const NONE: u8 = u8::MAX;

#[repr(align(128))]
struct Turn(AtomicU32);

static TURN: Turn = Turn(AtomicU32::new(0));
static KEPT: AtomicU64 = AtomicU64::new(0);
static KEPT_US: AtomicU64 = AtomicU64::new(0);
static LET_GO: AtomicU64 = AtomicU64::new(0);
static LEFT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    Mwaitx,
    Umwait,
    Pause,
}

struct Keeper {
    thread: HANDLE,
    beside: [u8; 64],
}

unsafe impl Send for Keeper {}
unsafe impl Sync for Keeper {}

pub struct Alone {
    at: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub times: u64,
    pub us: u64,
    pub let_go: u64,
    pub left: u64,
}

pub fn kept() -> Kept {
    Kept {
        times: KEPT.load(Ordering::Relaxed),
        us: KEPT_US.load(Ordering::Relaxed),
        let_go: LET_GO.load(Ordering::Relaxed),
        left: LEFT.load(Ordering::Relaxed),
    }
}

pub fn hold() -> Option<Alone> {
    let keeper = keeper()?;
    let at = here()?;
    let beside = keeper.beside[at as usize];
    if beside == NONE || !taken() {
        return None;
    }
    let alone = Alone { at };
    if place(keeper.thread, 1 << beside) == 0 {
        return None;
    }
    unsafe { WakeByAddressSingle(TURN.0.as_ptr().cast()) };
    Some(alone)
}

impl Drop for Alone {
    fn drop(&mut self) {
        TURN.0.fetch_add(1, Ordering::Release);
        LEFT.fetch_add(u64::from(here() != Some(self.at)), Ordering::Relaxed);
    }
}

fn taken() -> bool {
    let turn = TURN.0.load(Ordering::Relaxed);
    turn & 1 == 0 && TURN.0.compare_exchange(turn, turn.wrapping_add(1), Ordering::AcqRel, Ordering::Relaxed).is_ok()
}

fn here() -> Option<u32> {
    let mut number = unsafe { std::mem::zeroed() };
    unsafe { GetCurrentProcessorNumberEx(&mut number) };
    (number.Group == 0 && number.Number < 64).then_some(u32::from(number.Number))
}

fn place(thread: HANDLE, mask: usize) -> usize {
    unsafe { SetThreadAffinityMask(thread, mask) }
}

fn beside_of(cores: &[(u8, u64)]) -> [u8; 64] {
    let mut beside = [NONE; 64];
    for &(_, mask) in cores.iter().filter(|(_, mask)| mask.count_ones() == 2) {
        let (low, high) = (mask.trailing_zeros(), 63 - mask.leading_zeros());
        beside[low as usize] = high as u8;
        beside[high as usize] = low as u8;
    }
    beside
}

fn rest() -> Rest {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    let extended = __cpuid(0x8000_0000).eax;
    if extended >= 0x8000_0001 && __cpuid(0x8000_0001).ecx & 1 << 29 != 0 {
        Rest::Mwaitx
    } else if __cpuid(0).eax >= 7 && __cpuid_count(7, 0).ecx & 1 << 5 != 0 {
        Rest::Umwait
    } else {
        Rest::Pause
    }
}

impl Rest {
    fn while_it_is(self, word: &AtomicU32, seen: u32) {
        let at = word.as_ptr();
        match self {
            Rest::Mwaitx => unsafe {
                std::arch::asm!(".byte 0x0f, 0x01, 0xfa", in("rax") at, in("ecx") 0, in("edx") 0, options(nostack, preserves_flags));
                if word.load(Ordering::Acquire) == seen {
                    std::arch::asm!(
                        "mov {kept}, rbx",
                        "mov ebx, {ticks:e}",
                        ".byte 0x0f, 0x01, 0xfb",
                        "mov rbx, {kept}",
                        kept = out(reg) _,
                        ticks = in(reg) REST_TICKS,
                        in("eax") 0,
                        in("ecx") 2,
                        options(nostack),
                    );
                }
            },
            Rest::Umwait => unsafe {
                std::arch::asm!(".byte 0xf3, 0x0f, 0xae, 0xf0", in("rax") at, options(nostack, preserves_flags));
                if word.load(Ordering::Acquire) == seen {
                    let until = std::arch::x86_64::_rdtsc() + u64::from(REST_TICKS);
                    std::arch::asm!(
                        ".byte 0xf2, 0x0f, 0xae, 0xf1",
                        in("ecx") 0,
                        in("eax") until as u32,
                        in("edx") (until >> 32) as u32,
                        options(nostack),
                    );
                }
            },
            Rest::Pause => (0..PAUSES).for_each(|_| std::hint::spin_loop()),
        }
    }
}

fn keeper() -> Option<&'static Keeper> {
    static KEEPER: OnceLock<Option<Keeper>> = OnceLock::new();
    KEEPER.get_or_init(start).as_ref()
}

#[cold]
fn start() -> Option<Keeper> {
    use std::os::windows::io::IntoRawHandle;
    let beside = beside_of(&crate::platform::thread_policy::machine_cores()?);
    let cores = beside.iter().filter(|&&at| at != NONE).count() / 2;
    let rest = rest();
    tracing::info!(
        cores,
        ?rest,
        "processors: a phase can have a core for itself: a thread of the engine rests on the core's other processor \
         meanwhile, so that no other work runs there"
    );
    if cores == 0 {
        return None;
    }
    let thread = std::thread::Builder::new()
        .name("coroq-core-kept".into())
        .stack_size(64 << 10)
        .spawn(move || keep(rest))
        .ok()?
        .into_raw_handle()
        .cast();
    unsafe { SetThreadPriority(thread, THREAD_PRIORITY_TIME_CRITICAL) };
    Some(Keeper { thread, beside })
}

fn keep(rest: Rest) {
    loop {
        let seen = TURN.0.load(Ordering::Acquire);
        if seen & 1 != 0 {
            let began = Instant::now();
            while TURN.0.load(Ordering::Acquire) == seen && began.elapsed() < LONGEST {
                rest.while_it_is(&TURN.0, seen);
            }
            KEPT.fetch_add(1, Ordering::Relaxed);
            KEPT_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            LET_GO.fetch_add(u64::from(TURN.0.load(Ordering::Acquire) == seen), Ordering::Relaxed);
        }
        unsafe { WaitOnAddress(TURN.0.as_ptr().cast(), (&raw const seen).cast(), 4, INFINITE) };
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::GetCurrentThread;

    use super::*;

    #[test]
    fn each_processor_of_a_core_of_two_stands_beside_the_other() {
        let beside = beside_of(&[(1, 0b11), (1, 0b1100), (0, 0b1_0000), (1, 1 << 7 | 1 << 40)]);
        assert_eq!(beside[..6], [1, 0, 3, 2, NONE, NONE]);
        assert_eq!((beside[7], beside[40]), (40, 7));
        assert_eq!(beside.iter().filter(|&&at| at != NONE).count(), 6);
    }

    #[test]
    fn a_core_is_kept_for_one_thread_at_a_time_and_given_back() {
        if keeper().is_none() {
            return;
        }
        let until = Instant::now() + Duration::from_secs(5);
        while kept().us < 1_000 && Instant::now() < until {
            let alone = hold();
            assert!(alone.is_some(), "a core given back can be kept again");
            assert!(hold().is_none(), "one core at a time");
            std::thread::sleep(Duration::from_millis(3));
            drop(alone);
            std::thread::sleep(Duration::from_millis(1));
        }
        let kept = kept();
        assert!(kept.times > 0 && kept.us >= 1_000 && kept.let_go == 0, "{kept:?}");
    }

    fn work(table: &mut [u64], steps: u64) -> u64 {
        let mask = table.len() as u64 - 1;
        (0..steps).fold(steps, |at, step| {
            let read = table[(at & mask) as usize];
            let next = read ^ at.rotate_left(17).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            if next & 7 == 0 {
                table[(next >> 8 & mask) as usize] = step;
            }
            if read & 3 == 1 { next.wrapping_add(table[(next >> 20 & mask) as usize]) } else { next }
        })
    }

    #[test]
    #[ignore = "measures the processor of this PC for some seconds, run alone with --ignored --nocapture"]
    fn what_a_core_of_its_own_gives_a_thread() {
        let cores = crate::platform::thread_policy::machine_cores().unwrap();
        let core = cores.iter().rev().map(|&(_, mask)| mask).find(|mask| mask.count_ones() == 2).unwrap();
        let sit = |mask: u64| unsafe {
            SetThreadAffinityMask(GetCurrentThread(), mask as usize);
            SetThreadPriority(GetCurrentThread(), 2);
        };
        let (low, high) = (core & core.wrapping_neg(), core & core.wrapping_sub(1));
        for kib in [32usize, 512, 4 << 10, 32 << 10] {
            let filled = || (0..kib as u64 * 128).map(|n| n.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ n >> 3).collect::<Vec<_>>();
            let (busy, done) = (AtomicU32::new(0), AtomicU32::new(0));
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    sit(high);
                    let mut table = filled();
                    while done.load(Ordering::Relaxed) == 0 {
                        if busy.load(Ordering::Relaxed) == 0 {
                            std::thread::sleep(Duration::from_millis(1));
                        } else {
                            std::hint::black_box(work(&mut table, 2_000));
                        }
                    }
                });
                sit(low);
                let mut table = filled();
                let mut took = [const { Vec::new() }; 3];
                for _ in 0..40 {
                    for (way, took) in took.iter_mut().enumerate() {
                        busy.store(u32::from(way > 0), Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(3));
                        let core = (way == 2).then(hold);
                        let began = Instant::now();
                        std::hint::black_box(work(&mut table, 1_000_000));
                        took.push(began.elapsed().as_micros());
                        assert!(core.is_none_or(|core| core.is_some()));
                    }
                }
                done.store(1, Ordering::Relaxed);
                let median = took.map(|mut took| {
                    took.sort_unstable();
                    took[took.len() / 2]
                });
                println!("{kib:6} KiB: {} us with the core's other processor free, {} busy, {} kept", median[0], median[1], median[2]);
            });
        }
        println!("{:?}, {:?}", rest(), kept());
    }
}
