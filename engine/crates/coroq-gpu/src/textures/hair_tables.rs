// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Mutex, OnceLock};

use crate::submission::descriptor::View;

const RESOLVE: [&str; 8] = [
    "1c8165626a581de4",
    "0ccc14877cbec21e",
    "a83a0864ccef9b67",
    "738350c1a01b713a",
    "d240837d597ce9d1",
    "f7fecc64e2b98ed5",
    "0c0380d9ec648626",
    "54bcc8478432ba15",
];

pub(crate) const VIEWS_AT: [u64; 2] = [31 * 32, 32 * 32];

struct Tables {
    named: [AtomicUsize; 2],
    released: AtomicU64,
    naming: Mutex<()>,
}

static TABLES: Tables = Tables::new();
static SAID: AtomicBool = AtomicBool::new(false);

impl Tables {
    const fn new() -> Tables {
        Tables {
            named: [const { AtomicUsize::new(0) }; 2],
            released: AtomicU64::new(0),
            naming: Mutex::new(()),
        }
    }

    fn note(&self, views: impl Fn() -> [Option<View>; 2]) {
        for _ in 0..2 {
            let released = self.released.load(Acquire);
            let views = views();
            if views.iter().zip(&self.named).all(|(view, table)| match view {
                Some(View::Shader(resource, _)) => table.load(Relaxed) == *resource,
                _ => true,
            }) {
                return;
            }
            let _naming = self.naming.lock().unwrap_or_else(|e| e.into_inner());
            if self.released.load(Acquire) != released {
                continue;
            }
            for (table, view) in self.named.iter().zip(views) {
                if let Some(View::Shader(resource, _)) = view {
                    table.store(resource, Relaxed);
                }
            }
            return;
        }
    }

    fn holds(&self, resource: usize) -> bool {
        resource != 0 && self.named.iter().any(|t| t.load(Relaxed) == resource)
    }

    fn forget(&self, resource: usize) {
        let _naming = self.naming.lock().unwrap_or_else(|e| e.into_inner());
        self.released.fetch_add(1, Release);
        for table in &self.named {
            if table.load(Relaxed) == resource {
                table.store(0, Relaxed);
            }
        }
    }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_HAIR_TABLES_AT_RECORDING").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "hair colour tables: the title's copies into the two tables its hair resolve reads {} \
             (COROQ_HAIR_TABLES_AT_RECORDING: on unless 0)",
            if on { "read their rows when recorded" } else { "read their rows at the submission" }
        );
        on
    })
}

pub(crate) fn resolves(hash: &str) -> bool {
    RESOLVE.contains(&hash)
}

pub(crate) fn note(views: impl Fn() -> [Option<View>; 2]) {
    TABLES.note(views);
}

pub(crate) fn forget(resource: usize) {
    if resource != 0 {
        TABLES.forget(resource);
    }
}

pub(crate) fn read_at_recording(footprint: bool, resource: usize) -> bool {
    let read = !footprint && TABLES.holds(resource) && on();
    if read && !SAID.swap(true, Relaxed) {
        tracing::info!("hair colour tables: a copy into them read when recorded, not at the submission (said once)");
    }
    read
}

#[cfg(test)]
pub(crate) fn named_for_test(resource: usize) {
    TABLES.note(|| [Some(View::Shader(resource, None)), None]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_the_textures_the_last_resolve_named_are_tables() {
        let tables = Tables::new();
        assert!(!tables.holds(0) && !tables.holds(0x10));
        tables.note(|| [Some(View::Shader(0x10, None)), Some(View::Shader(0x20, None))]);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));
        tables.note(|| [None, Some(View::Constant(0x30, 256))]);
        assert!(tables.holds(0x10) && tables.holds(0x20) && !tables.holds(0x30));
        tables.note(|| [Some(View::Shader(0x40, None)), None]);
        assert!(tables.holds(0x40) && !tables.holds(0x10));
    }

    #[test]
    fn a_released_table_is_forgotten_and_only_it() {
        let tables = Tables::new();
        tables.note(|| [Some(View::Shader(0x10, None)), Some(View::Shader(0x20, None))]);
        tables.forget(0x10);
        assert!(!tables.holds(0x10) && tables.holds(0x20));
        tables.forget(0x30);
        assert!(tables.holds(0x20));
        tables.note(|| [Some(View::Shader(0x10, None)), None]);
        assert!(tables.holds(0x10) && tables.holds(0x20));
    }

    #[test]
    fn a_texture_released_while_it_was_read_is_not_named() {
        let tables = Tables::new();
        let reads = Cell::new(0);
        tables.note(|| {
            reads.set(reads.get() + 1);
            if reads.get() > 1 {
                return [None, Some(View::Shader(0x20, None))];
            }
            tables.forget(0x10);
            [Some(View::Shader(0x10, None)), Some(View::Shader(0x20, None))]
        });
        assert_eq!(reads.get(), 2);
        assert!(!tables.holds(0x10) && tables.holds(0x20));
        tables.note(|| {
            tables.forget(0x30);
            [Some(View::Shader(0x30, None)), None]
        });
        assert!(!tables.holds(0x30) && tables.holds(0x20));
    }

    #[test]
    fn only_a_copy_into_a_table_texture_is_read_at_recording() {
        TABLES.note(|| [Some(View::Shader(0x7a10, None)), Some(View::Shader(0x7a20, None))]);
        assert!(read_at_recording(false, 0x7a10) && read_at_recording(false, 0x7a20));
        assert!(!read_at_recording(true, 0x7a10));
        assert!(!read_at_recording(false, 0x7a30) && !read_at_recording(false, 0));
        forget(0x7a10);
        assert!(!read_at_recording(false, 0x7a10) && read_at_recording(false, 0x7a20));
        forget(0x7a20);
    }

    #[test]
    fn the_resolve_is_told_by_its_whole_hash() {
        assert!(resolves("1c8165626a581de4") && resolves("54bcc8478432ba15"));
        assert!(!resolves("1c81") && !resolves(""));
    }
}
