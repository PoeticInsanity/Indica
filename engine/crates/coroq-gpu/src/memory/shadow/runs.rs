// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) fn changed_runs(now: &[u8], was: &[u8]) -> Vec<(usize, usize)> {
    #[cfg(target_arch = "x86_64")]
    {
        let n = now.len().min(was.len());
        if n >= 64 && avx512_on() {
            return unsafe { changed_runs_avx512(now, was) };
        }
        if n >= 32 && std::arch::is_x86_feature_detected!("avx2") {
            return unsafe { changed_runs_avx2(now, was) };
        }
        if n >= 16 {
            return unsafe { changed_runs_sse2(now, was) };
        }
    }
    changed_runs_scalar(now, was)
}

#[cfg(target_arch = "x86_64")]
fn avx512_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let detected =
            std::arch::is_x86_feature_detected!("avx512f") && std::arch::is_x86_feature_detected!("avx512bw");
        let off = std::env::var("COROQ_SHADOW_AVX512").ok().as_deref().map(str::trim) == Some("0");
        let on = detected && !off;
        tracing::info!(
            "host copies: changes found {} bytes at a time (COROQ_SHADOW_AVX512 {})",
            if on { 64 } else { 32 },
            match (off, detected) {
                (true, _) => "=0: AVX-512 avoided",
                (false, true) => "on: AVX-512 detected",
                (false, false) => "on, but the processor has no AVX-512",
            }
        );
        on
    })
}

fn changed_runs_scalar(now: &[u8], was: &[u8]) -> Vec<(usize, usize)> {
    let n = now.len().min(was.len());
    let mut runs = Vec::new();
    let mut i = 0;
    while i < n {
        while i + 8 <= n && now[i..i + 8] == was[i..i + 8] {
            i += 8;
        }
        while i < n && now[i] == was[i] {
            i += 1;
        }
        if i >= n {
            break;
        }
        let first = i;
        while i < n && now[i] != was[i] {
            i += 1;
        }
        runs.push((first, i - first));
    }
    runs
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn scan_masks<const WIDTH: usize>(
    now: &[u8],
    was: &[u8],
    differences: impl Fn(&[u8; WIDTH], &[u8; WIDTH]) -> u64,
) -> Vec<(usize, usize)> {
    let n = now.len().min(was.len());
    let mut runs = Vec::new();
    let mut open = None;
    let (a, tail) = now[..n].as_chunks::<WIDTH>();
    let (b, _) = was[..n].as_chunks::<WIDTH>();
    let mut i = 0;
    'blocks: loop {
        let uniform = if open.is_some() { u64::MAX >> (64 - WIDTH) } else { 0 };
        let diff = loop {
            if i == a.len() {
                break 'blocks;
            }
            let diff = differences(&a[i], &b[i]);
            if diff != uniform {
                break diff;
            }
            i += 1;
        };
        let previous = (diff << 1) | u64::from(open.is_some());
        let mut edges = (diff ^ previous) & (u64::MAX >> (64 - WIDTH));
        while edges != 0 {
            let at = i * WIDTH + edges.trailing_zeros() as usize;
            if let Some(first) = open.take() {
                runs.push((first, at - first));
            } else {
                open = Some(at);
            }
            edges &= edges - 1;
        }
        i += 1;
    }
    for i in n - tail.len()..n {
        if now[i] != was[i] {
            open.get_or_insert(i);
        } else if let Some(first) = open.take() {
            runs.push((first, i - first));
        }
    }
    if let Some(first) = open {
        runs.push((first, n - first));
    }
    runs
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn changed_runs_sse2(now: &[u8], was: &[u8]) -> Vec<(usize, usize)> {
    use std::arch::x86_64::*;
    scan_masks::<16>(now, was, |a, b| unsafe {
        let a = _mm_loadu_si128(a.as_ptr().cast());
        let b = _mm_loadu_si128(b.as_ptr().cast());
        u64::from(!(_mm_movemask_epi8(_mm_cmpeq_epi8(a, b)) as u16))
    })
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn changed_runs_avx2(now: &[u8], was: &[u8]) -> Vec<(usize, usize)> {
    use std::arch::x86_64::*;
    scan_masks::<32>(now, was, |a, b| unsafe {
        let a = _mm256_loadu_si256(a.as_ptr().cast());
        let b = _mm256_loadu_si256(b.as_ptr().cast());
        u64::from(!(_mm256_movemask_epi8(_mm256_cmpeq_epi8(a, b)) as u32))
    })
}

#[allow(clippy::incompatible_msrv)]
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw")]
unsafe fn changed_runs_avx512(now: &[u8], was: &[u8]) -> Vec<(usize, usize)> {
    use std::arch::x86_64::*;
    scan_masks::<64>(now, was, |a, b| unsafe {
        let a = _mm512_loadu_si512(a.as_ptr().cast());
        let b = _mm512_loadu_si512(b.as_ptr().cast());
        _mm512_cmpneq_epi8_mask(a, b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(a: &[u8], b: &[u8]) {
        let reference = changed_runs_scalar(a, b);
        assert_eq!(changed_runs(a, b), reference);
        #[cfg(target_arch = "x86_64")]
        unsafe {
            assert_eq!(changed_runs_sse2(a, b), reference);
            if std::arch::is_x86_feature_detected!("avx2") {
                assert_eq!(changed_runs_avx2(a, b), reference);
            }
            if std::arch::is_x86_feature_detected!("avx512f") && std::arch::is_x86_feature_detected!("avx512bw") {
                assert_eq!(changed_runs_avx512(a, b), reference);
            }
        }
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    #[test]
    fn changed_runs_matches_scalar_across_edge_cases_and_fuzz() {
        for len in [0usize, 1, 7, 8, 15, 16, 17, 31, 32, 33, 63, 64, 65, 95, 96, 128, 257] {
            let a = vec![0x5Au8; len];
            let b = vec![0x5Au8; len];
            check(&a, &b);
            let c = vec![0xA5u8; len];
            check(&a, &c);
        }

        let base = [0x11u8; 104];
        for start in 0..32 {
            let a = &base[start..start + 72];
            for pos in 0..72 {
                let mut b = a.to_vec();
                b[pos] ^= 0xFF;
                check(a, &b);
                assert_eq!(changed_runs(a, &b), vec![(pos, 1)]);
            }
        }

        let short = vec![1u8; 40];
        let long = vec![2u8; 96];
        check(&short, &long);
        check(&long, &short);

        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for case in 0..64 {
            let len = 4096 - (case % 33);
            let a: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            let mut b = a.clone();
            match case % 4 {
                0 => {
                    for _ in 0..12 {
                        let off = rng.below(len);
                        let run = (1 + rng.below(64)).min(len - off);
                        for byte in &mut b[off..off + run] {
                            *byte ^= 1;
                        }
                    }
                }
                1 => {
                    for j in (0..len).step_by(4) {
                        b[j] ^= 0x0F;
                        if j + 1 < len {
                            b[j + 1] ^= 0xF0;
                        }
                    }
                }
                2 => {
                    let off = 17 + (case % 31);
                    let end = (len - 19).max(off);
                    for byte in &mut b[off..end] {
                        *byte = byte.wrapping_add(1);
                    }
                }
                _ => {}
            }
            check(&a, &b);
        }
    }

    #[test]
    fn changed_runs_known_answers_across_vector_boundaries() {
        let a = vec![0u8; 300];
        let with = |runs: &[(usize, usize)]| {
            let mut b = a.clone();
            for &(at, n) in runs {
                b[at..at + n].fill(0xEE);
            }
            b
        };
        let cases: &[&[(usize, usize)]] = &[
            &[(0, 300)],
            &[(0, 1)],
            &[(299, 1)],
            &[(15, 2), (31, 2), (63, 2)],
            &[(60, 10)],
            &[(16, 16), (64, 64), (192, 64)],
            &[(1, 254)],
            &[(0, 64), (65, 63), (129, 171)],
            &[(10, 1), (12, 1), (14, 1), (127, 2), (255, 45)],
        ];
        for runs in cases {
            let b = with(runs);
            check(&a, &b);
            assert_eq!(changed_runs(&a, &b), runs.to_vec());
        }
    }

    #[test]
    fn changed_runs_matches_scalar_from_unaligned_starts_with_tails() {
        let mut rng = Rng(0xD1B5_4A32_D192_ED03);
        let backing: Vec<u8> = (0..1024).map(|_| rng.next() as u8).collect();
        for _ in 0..4000 {
            let start = rng.below(64);
            let len = rng.below(700);
            let a = &backing[start..start + len];
            let mut other = backing.clone();
            let b_start = rng.below(64);
            other.copy_within(start..start + len, b_start);
            let b = &mut other[b_start..b_start + len];
            for _ in 0..rng.below(8) {
                if len == 0 {
                    break;
                }
                let width = [16, 32, 64][rng.below(3)];
                let mark = rng.below(len / width + 1) * width;
                let at = (mark + rng.below(5)).saturating_sub(2).min(len - 1);
                let n = (1 + rng.below(3 * width)).min(len - at);
                for byte in &mut b[at..at + n] {
                    *byte = !*byte;
                }
            }
            check(a, b);
            let cut = rng.below(len + 1);
            check(a, &b[..cut]);
            check(&b[..cut], a);
        }
    }
}
