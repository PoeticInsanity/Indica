// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;
use std::time::{Duration, Instant};

use super::super::{cores_of, efficient_of, fast_of, on_this_pc, ranked_cpu_sets, usable};
use super::*;
use crate::platform::thread_policy::{HybridTopology, hybrid_topology};

const CHILD: &str = "COROQ_TEST_CPU_CHILD";
const NAMED: [&str; 9] = ["4c8t", "8c8t", "6c12t", "8c16t", "4p4e12t", "6p4e16t", "4p8e16t", "8p8e16t", "6p8e2l22t"];
const L3S: [(u64, u64); 2] = [(96 << 20, 0x0000_FFFF), (32 << 20, 0xFFFF_0000)];

fn sixteen_cores() -> Vec<(u8, u64)> {
    (0..16).map(|core| (0, 0b11 << (2 * core))).collect()
}

fn of(fast: usize, efficient: usize, low: usize, paired: bool) -> Shape {
    Shape { fast, efficient, low, paired }
}

fn held(word: &str, allowed: u64) -> Option<Held> {
    held_by(shape_of(word).expect(word), &sixteen_cores(), &L3S, allowed)
}

fn simulated(word: &str) -> Simulation {
    let shape = shape_of(word).expect(word);
    Simulation { word: word.to_owned(), shape, held: held(word, u64::MAX).expect(word), pc: 32 }
}

#[test]
fn a_processor_is_told_by_its_cores_and_its_threads() {
    for (word, shape) in [
        ("4c8t", of(4, 0, 0, true)),
        ("8C8T", of(8, 0, 0, false)),
        ("1c1t", of(1, 0, 0, false)),
        ("4p4e12t", of(4, 4, 0, true)),
        ("8p8e16t", of(8, 8, 0, false)),
        ("6p8e2l22t", of(6, 8, 2, true)),
    ] {
        assert_eq!(shape_of(word), Some(shape), "{word}");
    }
    let wrong = [
        "4c", "8t", "c8t", "4c8", "4c9t", "0c0t", "4p8t", "8e8t", "4e4p12t", "4p4e4e16t", "65c65t", "4 c 8 t", "ryzen",
        "99999999999999999999c1t", "4é8t",
    ];
    for word in wrong {
        assert_eq!(shape_of(word), None, "{word}");
        let said = asked_in(Some(word)).expect_err(word);
        assert!(said.starts_with(&format!("{SWITCH}={word} ")) && said.contains(EXAMPLES), "{said}");
    }
    assert_eq!(asked_in(None), Ok(None));
    assert_eq!(asked_in(Some("  ")), Ok(None));
    assert_eq!(asked_in(Some(" 4c8t ")), Ok(Some(("4c8t".to_owned(), of(4, 0, 0, true)))));
    for example in EXAMPLES.split(", ").flat_map(|word| word.split(" or ")) {
        assert!(shape_of(example).is_some(), "{example}");
    }
}

#[test]
fn it_runs_on_whole_cores_beside_the_smallest_cache_first() {
    let all = |fast, efficient, low| Some(Held { fast, efficient, low });
    assert_eq!(held("4c8t", u64::MAX), all(0x00FF_0000, 0, 0));
    assert_eq!(held("8c16t", u64::MAX), all(0xFFFF_0000, 0, 0));
    assert_eq!(held("8c8t", u64::MAX), all(0x5555_0000, 0, 0));
    assert_eq!(held("4p4e12t", u64::MAX), all(0x00FF_0000, 0x5500_0000, 0));
    assert_eq!(held("6p8e2l22t", u64::MAX), all(0x0FFF_0000, 0x5000_0555, 0x5000));
    assert_eq!(held("4c8t", 0xFFFF), all(0xFF, 0, 0));
    assert_eq!(held("4c4t", 0x5555_5555), all(0x0055_0000, 0, 0));
    for (word, allowed) in [("16p1e33t", u64::MAX), ("12p8e32t", u64::MAX), ("4c8t", 0x5555_5555), ("4c8t", 0x3F)] {
        assert_eq!(held(word, allowed), None, "{word} within {allowed:#x}");
    }
}

#[test]
fn a_process_it_starts_runs_on_the_same_processors() {
    for word in NAMED {
        let first = held(word, u64::MAX).expect(word);
        assert_eq!(first.all().count_ones() as usize, shape_of(word).expect(word).processors(), "{word}");
        assert_eq!(held(word, first.all()), Some(first), "{word}");
    }
}

#[test]
fn the_layer_reads_the_cores_of_that_processor_alone() {
    let read = |word: &str| {
        let posed = simulated(word);
        HybridTopology::from_masks(&posed.cores(sixteen_cores()), &posed.caches(L3S.to_vec()), posed.held.all()).expect(word)
    };
    let small = read("4c8t");
    assert!(!small.is_hybrid && small.lpe_lps.is_empty());
    assert_eq!((small.p_phys_cores, small.p_lps), (4, (16..24).collect()));
    let hybrid = read("6p8e2l22t");
    assert!(hybrid.is_hybrid);
    assert_eq!(
        (hybrid.p_phys_cores, hybrid.p_lps.len(), hybrid.ring_e_lps.len(), hybrid.lpe_lps),
        (6, 12, 8, vec![12, 14])
    );
}

fn sets(word: &str) -> Vec<CpuSet> {
    let posed = simulated(word);
    (0..32u8)
        .map(|index| CpuSet {
            id: 256 + u32::from(index),
            group: 0,
            index,
            core: index & !1,
            class: 0,
            cache: index & 16,
            parked: false,
            rank: 0,
        })
        .filter_map(|set| posed.set(set))
        .collect()
}

#[test]
fn the_processors_of_the_fast_cores_are_counted() {
    let whole = ["4c8t", "6c12t", "8c8t", "8c16t", "6p8e20t", "8p8e24t", "8p8e16t", "16c32t"];
    assert_eq!(whole.map(|word| fast_of(&sets(word), 0, &[])), [8, 12, 8, 16, 12, 16, 8, 32].map(Some));
    assert_eq!(fast_of(&sets("16c32t"), 0xFFF, &[]), Some(12));
    assert_eq!(fast_of(&sets("16c32t"), 0, &[256, 257, 258]), Some(3));
    assert_eq!(fast_of(&[], 0, &[]), None);
}

#[test]
fn two_threads_of_one_core_count_as_one_core() {
    let whole = ["6c6t", "6c12t", "8c8t", "2p4e6t", "6p4e16t", "16c32t"];
    assert_eq!(whole.map(|word| cores_of(&sets(word), 0, &[])), [6, 6, 8, 6, 10, 16]);
    assert_eq!(["6c6t", "2p4e6t"].map(|word| fast_of(&sets(word), 0, &[])), [6, 2].map(Some));
    assert_eq!([0b0101_0101_0101, 0b1111_1100].map(|mask| cores_of(&sets("16c32t"), mask, &[])), [6, 3]);
    assert_eq!(cores_of(&sets("16c32t"), 0, &[256, 257, 258]), 2);
    assert_eq!(cores_of(&[], 0, &[]), 0);
}

#[test]
fn background_work_prefers_the_efficient_cores_of_that_processor() {
    let small = sets("4c8t");
    assert_eq!(small.iter().map(|set| set.index).collect::<Vec<_>>(), (16..24).collect::<Vec<_>>());
    assert_eq!(efficient_of(&small, 0x00FF_0000, &[]), None);
    let hybrid = sets("6p8e2l22t");
    assert_eq!(hybrid.len(), 22);
    assert_eq!(
        efficient_of(&hybrid, simulated("6p8e2l22t").held.all() as usize, &[]),
        Some([0, 2, 4, 6, 8, 10, 28, 30].map(|index| 256 + index).to_vec())
    );
}

#[test]
fn the_log_says_the_processor_is_simulated() {
    let said = simulated("6p8e2l22t").line();
    for part in ["SIMULATED", "counts as 6p8e2l22t", "6 fast cores, 8 efficient, 2 low-power", "22 logical processors in place of 32", "0x5fff5555"]
    {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(simulated("4c8t").line().contains(": 4 cores, 8 logical processors in place of 32"));
}

#[test]
fn a_process_counts_and_runs_as_that_processor() {
    if std::env::var_os(CHILD).is_some() {
        return as_that_processor();
    }
    let name = concat!(module_path!(), "::a_process_counts_and_runs_as_that_processor");
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
        .envs([(CHILD, "1"), (SWITCH, "2c2t")])
        .output()
        .expect("a process of its own");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&output.stderr));
}

fn as_that_processor() {
    use windows_sys::Win32::System::Threading::GetCurrentProcessorNumber;
    let before = std::thread::available_parallelism().expect("the PC's count").get();
    pose().expect("two cores");
    let posed = POSED.get().expect("posed");
    let mask = posed.held.all();
    assert_eq!(super::super::affinity().map(|(process, _)| process as u64), Some(mask));
    assert_eq!((mask.count_ones(), usable(), on_this_pc(), processors(), posed.pc), (2, 2, Some(2), Some(2), before));
    assert_eq!(ranked_cpu_sets().iter().fold(0, |all, set| all | 1u64 << set.processor), mask);
    assert!(hybrid_topology().is_none_or(|seen| !seen.is_hybrid && seen.p_phys_cores == 2));
    let ran = std::thread::scope(|scope| {
        let busy = || {
            let (started, mut ran) = (Instant::now(), 0u64);
            while started.elapsed() < Duration::from_millis(50) {
                ran |= 1 << unsafe { GetCurrentProcessorNumber() };
            }
            ran
        };
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(busy)).collect();
        threads.into_iter().map(|thread| thread.join().expect("a thread")).fold(0, |all, ran| all | ran)
    });
    assert_eq!(ran, mask);
}
