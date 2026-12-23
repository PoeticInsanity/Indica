// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) static PROGRAMS_IN_FILE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn engine_heap_count_asked(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(crate) fn engine_heap_count_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| engine_heap_count_asked(std::env::var("COROQ_ENGINE_HEAP_COUNT").ok().as_deref()))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Figures {
    pub(crate) mimalloc: Option<(u64, u64)>,
    pub(crate) tuned: bool,
    pub(crate) given_back: [u64; 2],
    pub(crate) engine_blocks: Option<u64>,
    pub(crate) kept: [u64; 4],
    pub(crate) in_file: u64,
    pub(crate) pipelines: [u64; 3],
    pub(crate) ngx: [u64; 2],
    pub(crate) arena: u64,
}

fn now() -> Figures {
    Figures {
        mimalloc: crate::heap::mimalloc_commit(),
        tuned: crate::heap::mimalloc_tuned(),
        given_back: crate::heap::quiet::given_back(),
        engine_blocks: crate::out_of_memory::engine_heap_bytes(),
        kept: crate::pipeline::kept(),
        in_file: PROGRAMS_IN_FILE.load(Relaxed),
        pipelines: crate::pipeline::kept_pipelines(),
        ngx: crate::presentation::upscale::ngx_memory::live(),
        arena: crate::memory::pager::committed(),
    }
}

pub(crate) fn text(f: &Figures) -> String {
    let mb = |b: u64| b >> 20;
    let given_back = match f.given_back {
        [0, _] => String::new(),
        [bytes, longest_us] => format!(
            ", {} MB given back to Windows by its own thread since the start, {:.1} ms at the most at once",
            mb(bytes),
            longest_us as f64 / 1e3
        ),
    };
    let heap = match f.mimalloc {
        Some((now, peak)) => format!(
            "mimalloc ({} MB committed, {} MB at the most, {}{given_back})",
            mb(now),
            mb(peak),
            if f.tuned { "tuned: COROQ_MIMALLOC_TUNE=1" } else { "its own defaults" }
        ),
        None => "the system's heap".to_owned(),
    };
    let blocks = match f.engine_blocks {
        Some(b) => format!("{} MB handed out by its allocator, the title's heaps' among them", mb(b)),
        None => "their bytes not counted (COROQ_ENGINE_HEAP_COUNT=1 counts them)".to_owned(),
    };
    let [containers, container_bytes, translations, code_bytes] = f.kept;
    let [for_draws, compute, released] = f.pipelines;
    format!(
        "commit: the host's part as the layer counts it, without a walk: the engine's blocks on {heap}, {blocks}; \
         shader containers {containers} ({} MB, {} MB of them read in their file), translations {translations} ({} MB \
         of host code); host pipelines kept alive since the start {} ({for_draws} for draws, {compute} compute), made \
         unasked and released {released}; NGX's resources held now {} ({} MB, on the card); the streamed arena {} MB \
         committed",
        mb(container_bytes),
        mb(f.in_file),
        mb(code_bytes),
        for_draws + compute,
        f.ngx[0],
        mb(f.ngx[1]),
        mb(f.arena),
    )
}

pub(crate) fn line() {
    tracing::info!("{}", text(&now()));
}
