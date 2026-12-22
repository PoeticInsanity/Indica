// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const MB: u64 = 1 << 20;

fn sum(b: [u64; CATEGORIES]) -> u64 {
    b.iter().sum()
}

#[test]
fn small_category_budgets_keep_the_titles_and_large_ones_scale() {
    let title = [1029, 96, 100, 80, 100, 16, 8, 16, 1, 0].map(|c| c * MB);
    let (own, asked) = (3977 * MB, 2000 * MB);
    let got = keep_small(&title, asked, own);
    assert_eq!(got[5..], title[5..]);
    for (c, got) in title[..5].iter().zip(&got[..5]) {
        let exact = c * (asked / MB) / (own / MB);
        assert!(*got <= exact && exact - got < 64 * 1024, "{c}: {got} is not {exact} to 64 KiB");
        assert_eq!(got & 0xFFFF, 0);
    }
    let x = [1029, 96, 100, 80, 100, 64, 8, 64, 1, 0].map(|c| c * MB);
    let got_x = keep_small(&x, asked, own);
    assert_eq!(got_x[5..], x[5..]);
    assert_eq!(got_x[..5], got[..5]);
    assert_eq!(keep_small(&title, own, own), title);
}

#[test]
fn category_budgets_stay_within_the_lowered_pool() {
    let title = [1029, 96, 100, 80, 100, 64, 8, 64, 1, 0].map(|c| c * MB);
    for own in [3977 * MB, sum(title)] {
        for asked in (138 * MB..own).step_by(37 * MB as usize) {
            let got = keep_small(&title, asked, own);
            assert!(sum(got) <= asked, "{own} to {asked}: {} past the pool", sum(got));
            assert_eq!(got[5..], title[5..], "{own} to {asked}");
            for (c, got) in title[..5].iter().zip(&got[..5]) {
                let ratio = ((u128::from(*c) * u128::from(asked) / u128::from(own)) as u64) & !0xFFFF;
                assert!(*got <= ratio, "{own} to {asked}: {got} above the ratio's {ratio}");
            }
        }
    }
    let got = keep_small(&title, 2000 * MB, 3977 * MB);
    assert_eq!(got[0], ((u128::from(1029 * MB) * 2000 / 3977) as u64) & !0xFFFF);
    let small_total = title[5..].iter().sum::<u64>();
    let exact = keep_small(&title, small_total, 3977 * MB);
    assert_eq!(exact[5..], title[5..]);
    assert!(exact[..5].iter().all(|&c| c == 0));
    assert_eq!(sum(exact), small_total);
    let tiny = keep_small(&title, 100 * MB, 3977 * MB);
    assert!(sum(tiny) <= 100 * MB);
    assert_eq!(tiny[5], ((u128::from(64 * MB) * 100 / 3977) as u64) & !0xFFFF);
}

#[test]
fn an_integrated_chips_target_follows_the_memory_it_shares() {
    let target = |card: u64, budget: u64| Mode::Auto.target(card * MB, budget * MB, true, true) / MB;
    assert_eq!([target(421, 7582), target(128, 17581)], [210, 64]);
    assert_eq!([target(421 + 7829, 7582), target(128 + 18349, 17581)], [3600, 0]);
}
