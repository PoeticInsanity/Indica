// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::super::{created, manifest::Manifest};

const SWITCH: &str = "COROQ_PRECOMPILE_READ_THREADS";
const MOST_THREADS: usize = 8;
const LEAST_SHARE: usize = 1024;

pub(super) type Read = (String, Option<String>);

fn threads_from(asked: Option<&str>, cap: usize, logical: usize) -> usize {
    let allowed = if cap == 0 { logical } else { cap.min(logical) };
    asked.and_then(|v| v.trim().parse().ok()).unwrap_or(MOST_THREADS).min(allowed).max(1)
}

fn threads() -> usize {
    static LOGICAL: OnceLock<usize> = OnceLock::new();
    let logical = *LOGICAL.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    threads_from(std::env::var(SWITCH).ok().as_deref(), super::thread_cap(), logical)
}

fn in_order<S: Default, U: Send>(
    count: usize,
    threads: usize,
    each: impl Fn(&mut S, usize) -> Option<U> + Sync,
) -> Vec<U> {
    let share = count.div_ceil(threads).max(LEAST_SHARE);
    let each = &each;
    let part = move |from: usize| {
        let mut own = S::default();
        (from..count.min(from + share)).filter_map(|i| each(&mut own, i)).collect::<Vec<U>>()
    };
    if share >= count {
        return part(0);
    }
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..count).step_by(share).map(|from| scope.spawn(move || part(from))).collect();
        let mut all = Vec::with_capacity(count);
        for part in parts {
            all.extend(part.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        all
    })
}

fn read(keys: &mut created::Keys, item: &created::Listed) -> Option<Read> {
    let (key, targets) = keys.of(item);
    Some((key, targets.map(str::to_owned)))
}

pub(super) fn keys(list: &[created::Listed]) -> Vec<Read> {
    in_order(list.len(), threads(), |keys, i| read(keys, &list[i]))
}

pub(super) fn listed(manifest: &Manifest) -> Vec<created::Listed> {
    in_order(manifest.records.len(), threads(), |(), i| manifest.listed_at(i))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use super::*;

    #[test]
    fn shares_read_beside_each_other_come_back_in_order() {
        for (count, threads) in [(0, 8), (1, 8), (LEAST_SHARE, 8), (LEAST_SHARE + 1, 8), (10_000, 3), (10_000, 1), (9_999, 64)] {
            let kept = in_order(count, threads, |(), i| (i % 7 != 3).then_some(i));
            assert_eq!(kept, (0..count).filter(|i| i % 7 != 3).collect::<Vec<_>>(), "{count} by {threads}");
        }
    }

    #[test]
    fn a_panic_of_a_share_is_the_callers() {
        let read =
            std::panic::catch_unwind(|| in_order(5_000, 4, |(), i| if i == 4_321 { panic!("share") } else { Some(i) }));
        assert_eq!(read.unwrap_err().downcast_ref::<&str>(), Some(&"share"));
    }

    #[test]
    fn the_threads_stay_within_the_pc_and_the_launchers_count() {
        for (asked, cap, logical, threads) in
            [(None, 0, 32, 8), (None, 4, 32, 4), (None, 0, 6, 6), (Some("1"), 0, 32, 1), (Some("16"), 0, 32, 16), (Some("0"), 0, 32, 1), (Some("x"), 0, 32, 8), (None, 12, 4, 4)]
        {
            assert_eq!(threads_from(asked, cap, logical), threads, "{asked:?} {cap} {logical}");
        }
    }

    #[test]
    #[ignore = "requires COROQ_TEST_PIPELINE_FOLDER and COROQ_TEST_PIPELINE_MANIFEST"]
    fn a_whole_list_is_read_alike_and_sooner() {
        let folder = std::env::var_os("COROQ_TEST_PIPELINE_FOLDER").expect("folder of created-pipelines.bin");
        let manifest = std::env::var_os("COROQ_TEST_PIPELINE_MANIFEST").expect("manifest file");
        let clock = |what: &str, began: Instant| println!("{what}: {:.0?}", began.elapsed());
        let began = Instant::now();
        let list = created::offline_list(Path::new(&folder)).unwrap();
        clock("list parsed", began);
        let began = Instant::now();
        let manifest = super::super::super::manifest::read(Path::new(&manifest)).unwrap();
        clock("manifest parsed", began);
        let began = Instant::now();
        let records = in_order(manifest.records.len(), 1, |(), i| manifest.listed_at(i));
        clock("manifest's records on one thread", began);
        for list in [&list, &records] {
            let began = Instant::now();
            let each: Vec<Read> = list.iter().map(|item| (item.key(), item.graphics().map(|g| g.target_set()))).collect();
            clock(&format!("{} keys on one thread, each state written out again", list.len()), began);
            let began = Instant::now();
            let one = in_order(list.len(), 1, |keys, i| read(keys, &list[i]));
            clock(&format!("{} keys on one thread", list.len()), began);
            assert!(one == each);
            for threads in [2, 4, 8, 16] {
                let began = Instant::now();
                let several = in_order(list.len(), threads, |keys, i| read(keys, &list[i]));
                clock(&format!("{} keys on {threads} threads", list.len()), began);
                assert!(one == several);
            }
        }
        for threads in [2, 4, 8, 16] {
            let began = Instant::now();
            let read = in_order(manifest.records.len(), threads, |(), i| manifest.listed_at(i));
            clock(&format!("manifest's records on {threads} threads"), began);
            assert!(read.len() == records.len() && read.iter().zip(&records).all(|(a, b)| a.shaders == b.shaders));
        }
    }
}
