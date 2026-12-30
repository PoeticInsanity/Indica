// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::*;
use crate::pipeline::blobs;
use crate::pipeline::manifest::DISPATCHED_FILE;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::submission::list::missing_tests::program;

#[test]
fn a_slow_one_made_first_is_noted_at_its_first_dispatch_like_any_other() {
    if !is_the_child() {
        let name = "a_slow_one_made_first_is_noted_at_its_first_dispatch_like_any_other";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    let folder = std::env::temp_dir().join(format!("coroq-dispatched-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    unsafe { std::env::set_var("COROQ_DRIVER_CACHE_TRIM", "0") };
    blobs::use_pipeline_cache(folder.clone());
    crate::host::install_warp();
    let [quick, slow, never] = [1, 2, 3].map(|n| Arc::new(Pending::new(vec![program(n)], None)));
    slow.asked.store(0, Ordering::Relaxed);
    slow.kept_drawn.store(true, Ordering::Relaxed);
    slow.slow.store(true, Ordering::Relaxed);
    let noted = || std::fs::read_to_string(folder.join(DISPATCHED_FILE)).unwrap_or_default();
    assert_eq!(noted(), "");
    for p in [&quick, &slow, &slow, &quick] {
        let began = Instant::now();
        while ready(p).is_none() {
            assert!(began.elapsed() < Duration::from_secs(60), "{}", p.key);
        }
    }
    blobs::end();
    let text = noted();
    let keys: Vec<&str> = text.lines().collect();
    assert_eq!(keys.len(), 2, "each of them once: {keys:?}");
    assert_eq!(keys.into_iter().collect::<BTreeSet<_>>(), BTreeSet::from([quick.key(), slow.key()]));
    assert!(!never.finished());
    let _ = std::fs::remove_dir_all(folder);
}
