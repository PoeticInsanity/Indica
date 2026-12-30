// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Acquire, Ordering::Release};

use super::*;
use crate::title_opt::test_image::{TitleImage, retail_image};

const ROOM: usize = 0x12a00;

#[repr(C, align(64))]
#[derive(Clone, PartialEq)]
struct Context([u8; ROOM + LINE]);

fn filled(seed: u64) -> Box<Context> {
    let mut context = Box::new(Context([0; ROOM + LINE]));
    let mut state = seed | 1;
    for byte in &mut context.0 {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        *byte = (state >> 56) as u8 | 1;
    }
    context
}

fn cleared(before: &Context, at: usize) -> Box<Context> {
    let mut after = Box::new(before.clone());
    let first = (at + FIRST) & !(LINE - 1);
    after.0[first..first + LINES * LINE].fill(0);
    for late in LATE {
        after.0[at + late..at + late + 32].fill(0);
    }
    after.0[at + NOTHING_SET..at + NOTHING_SET + 8].copy_from_slice(&NONE_YET.to_le_bytes());
    after
}

fn same_as(run: impl Fn(*mut u8) -> u64) {
    for (seed, at) in [(1, 0), (2, 0), (3, 32), (4, 32)] {
        let before = filled(seed);
        let mut after = before.clone();
        assert_eq!(run(after.0[at..].as_mut_ptr()), NONE_YET);
        assert!(*after == *cleared(&before, at), "seed {seed}, {at} bytes past a line");
    }
}

#[test]
fn the_stores_clear_what_the_title_clears_and_nothing_else() {
    same_as(|context| unsafe { by_stores(context, true) });
    if is_x86_feature_detected!("avx") {
        same_as(|context| unsafe { by_stores(context, false) });
    }
}

#[test]
fn only_the_word_stores_asks_for_them() {
    assert!(asked(Some("stores")) && asked(Some(" stores ")));
    for other in [None, Some(""), Some("0"), Some("1"), Some("title"), Some("rewrite")] {
        assert!(!asked(other), "{other:?}");
    }
}

#[test]
#[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE"]
fn the_context_clear_does_what_the_title_s_does_match_retail() {
    let (file, info) = retail_image();
    let title = TitleImage::retail(&file, &info, &[(CLEAR, CLEAR + CLEAR_LEN)]);
    let code: Clear = unsafe { std::mem::transmute(title.base() + CLEAR) };
    same_as(|context| unsafe { code(context) });

    place(title.base(), &info).expect("the title's code is there");
    assert_eq!(title.code(CLEAR, 1), [0xe9]);
    same_as(|context| unsafe { code(context) });
    let kept: Clear = unsafe { std::mem::transmute(TITLE.load(Relaxed)) };
    same_as(|context| unsafe { kept(context) });
}

mod bench {
    use std::arch::x86_64::{_mm_clflush, _mm_mfence, _mm512_setzero_si512, _mm512_store_si512, _rdtsc};
    use std::time::Instant;

    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};

    use super::*;

    const CONTEXTS: usize = 24;
    const ROUNDS: usize = 400;

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Last {
        Mine,
        Anothers,
        Nobodys,
    }

    #[target_feature(enable = "avx512f")]
    unsafe fn wide_stores(context: *mut u8) -> u64 {
        for line in 0..LINES {
            unsafe { _mm512_store_si512(context.add(FIRST + line * LINE).cast(), _mm512_setzero_si512()) };
        }
        unsafe { finish(context) }
    }

    unsafe fn finish(context: *mut u8) -> u64 {
        unsafe {
            for at in LATE {
                context.add(at).cast::<[u64; 4]>().write([0; 4]);
            }
            _mm_sfence();
            context.add(NOTHING_SET).cast::<u64>().write(NONE_YET);
        }
        NONE_YET
    }

    fn on_core(core: u32) {
        unsafe { SetThreadAffinityMask(GetCurrentThread(), 1 << (core * 2)) };
    }

    fn write_all(context: usize) {
        for line in 0..LINES {
            unsafe { ((context + FIRST + line * LINE) as *mut u64).write_volatile(line as u64) };
        }
    }

    fn read(context: usize, lines: usize) -> u64 {
        let step = 197;
        (0..lines)
            .map(|n| unsafe { ((context + FIRST + (n * step % LINES) * LINE) as *const u64).read_volatile() })
            .sum()
    }

    fn ticks(run: impl FnOnce()) -> u64 {
        let began = unsafe { _rdtsc() };
        run();
        unsafe {
            _mm_mfence();
            _rdtsc().wrapping_sub(began)
        }
    }

    struct Other {
        asked: AtomicU32,
        done: AtomicU32,
        what: AtomicUsize,
        context: AtomicUsize,
        took: AtomicU64,
    }

    impl Other {
        fn serve(&self, core: u32) {
            on_core(core);
            for turn in 1.. {
                while self.asked.load(Acquire) != turn {
                    std::hint::spin_loop();
                }
                let context = self.context.load(Relaxed);
                match self.what.load(Relaxed) {
                    0 => return,
                    1 => write_all(context),
                    more => self.took.store(ticks(|| _ = std::hint::black_box(read(context, more - 1))), Relaxed),
                }
                self.done.store(turn, Release);
            }
        }

        fn ask(&self, what: usize, context: usize) -> u64 {
            self.what.store(what, Relaxed);
            self.context.store(context, Relaxed);
            let turn = self.asked.load(Relaxed) + 1;
            self.asked.store(turn, Release);
            while what != 0 && self.done.load(Acquire) != turn {
                std::hint::spin_loop();
            }
            self.took.load(Relaxed)
        }
    }

    fn middle(mut values: Vec<u64>) -> u64 {
        values.sort_unstable();
        values[values.len() / 2]
    }

    #[test]
    #[ignore = "a bench, needs COROQ_NATIVE_JOBS_TEST_IMAGE"]
    fn context_clears_bench() {
        let (file, info) = retail_image();
        let title = TitleImage::retail(&file, &info, &[(CLEAR, CLEAR + CLEAR_LEN)]);
        let code: Clear = unsafe { std::mem::transmute(title.base() + CLEAR) };
        let mut ways: Vec<(&str, Box<dyn Fn(*mut u8) -> u64>)> = vec![
            ("the title's", Box::new(move |c| unsafe { code(c) })),
            ("32 bytes", Box::new(|c| unsafe { by_stores(c, false) })),
            ("a string", Box::new(|c| unsafe { by_stores(c, true) })),
        ];
        if is_x86_feature_detected!("avx512f") {
            ways.push(("64 bytes", Box::new(|c| unsafe { wide_stores(c) })));
        }
        let contexts: Vec<Box<Context>> = (0..CONTEXTS as u64).map(filled).collect();
        let at = |n: usize| contexts[n % CONTEXTS].0.as_ptr() as usize;
        let (since, first) = (Instant::now(), unsafe { _rdtsc() });
        while since.elapsed().as_millis() < 50 {}
        let per_us = unsafe { _rdtsc() }.wrapping_sub(first) as f64 / since.elapsed().as_micros() as f64;
        for core in [4, 12] {
            let other = Other {
                asked: AtomicU32::new(0),
                done: AtomicU32::new(0),
                what: AtomicUsize::new(0),
                context: AtomicUsize::new(0),
                took: AtomicU64::new(0),
            };
            std::thread::scope(|s| {
                s.spawn(|| other.serve(core));
                on_core(2);
                for last in [Last::Mine, Last::Anothers, Last::Nobodys] {
                    for (reader, lines) in [("me", 0), ("me", 32), ("me", 128), ("me", LINES), ("the other", 128)] {
                        let mut said = format!("other on core {core}, last {last:?}, {lines} lines read by {reader}:");
                        for (name, way) in &ways {
                            let (mut clears, mut reads) = (Vec::new(), Vec::new());
                            for round in 0..ROUNDS {
                                let context = at(round);
                                match last {
                                    Last::Mine => write_all(context),
                                    Last::Anothers => _ = other.ask(1, context),
                                    Last::Nobodys => {
                                        write_all(context);
                                        for line in 0..LINES {
                                            unsafe { _mm_clflush((context + FIRST + line * LINE) as *const u8) };
                                        }
                                        unsafe { _mm_mfence() };
                                    }
                                }
                                clears.push(ticks(|| _ = std::hint::black_box(way(context as *mut u8))));
                                reads.push(match reader {
                                    "me" => ticks(|| _ = std::hint::black_box(read(context, lines))),
                                    _ => other.ask(lines + 1, context),
                                });
                            }
                            let us = |v| middle(v) as f64 / per_us;
                            let (c, r) = (us(clears), us(reads));
                            said.push_str(&format!("  {name} {c:.2} + {r:.2} = {:.2} us;", c + r));
                        }
                        println!("{said}");
                    }
                }
                other.ask(0, 0);
            });
        }
        unsafe { SetThreadAffinityMask(GetCurrentThread(), usize::MAX) };
    }
}
