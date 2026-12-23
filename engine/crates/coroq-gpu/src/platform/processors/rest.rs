// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

const PAUSES: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    Mwaitx,
    Umwait,
    Pause,
}

pub fn rest() -> Rest {
    static REST: OnceLock<Rest> = OnceLock::new();
    *REST.get_or_init(ask)
}

fn ask() -> Rest {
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
    pub fn while_it_is(self, word: &AtomicU32, seen: u32, ticks: u32) {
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
                        ticks = in(reg) ticks,
                        in("eax") 0,
                        in("ecx") 2,
                        options(nostack),
                    );
                }
            },
            Rest::Umwait => unsafe {
                std::arch::asm!(".byte 0xf3, 0x0f, 0xae, 0xf0", in("rax") at, options(nostack, preserves_flags));
                if word.load(Ordering::Acquire) == seen {
                    let until = std::arch::x86_64::_rdtsc() + u64::from(ticks);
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
