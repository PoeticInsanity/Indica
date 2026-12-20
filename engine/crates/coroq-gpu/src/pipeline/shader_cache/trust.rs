// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use super::output::Basis;
use coroq_shader::emit::key;

pub(super) struct Trust {
    marker: PathBuf,
    rejected: AtomicBool,
    publication: Mutex<()>,
}

impl Trust {
    fn new(root: &Path, sources: &str, signature: [u8; 16]) -> Self {
        let marker = root.join(format!("translation-distrust-{}-{}", &sources[..16], key::hex(&signature)));
        let trust = Self {
            marker,
            rejected: AtomicBool::new(false),
            publication: Mutex::new(()),
        };
        trust.check_marker();
        if !trust.trusted() {
            tracing::info!(
                marker = %trust.marker.display(),
                "shader cache: the translation tables were found wrong on this PC before, every translation keeps \
                 its source key"
            );
        }
        trust
    }

    pub(super) fn trusted(&self) -> bool {
        !self.rejected.load(Ordering::Acquire)
    }

    pub(super) fn publication(&self) -> MutexGuard<'_, ()> {
        self.publication.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn check_marker(&self) {
        if !matches!(std::fs::symlink_metadata(&self.marker), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            let _guard = self.publication();
            self.rejected.store(true, Ordering::Release);
        }
    }

    pub(super) fn reject(&self, container: &[u8], id: &str, basis: Basis, actual: Option<u64>) {
        let Basis::Output { profile, signature, digest } = basis else {
            return;
        };
        {
            let _guard = self.publication();
            if self.rejected.swap(true, Ordering::AcqRel) {
                return;
            }
        }
        tracing::warn!(
            id = format_args!("{:016x}", key::program_id(container)),
            entry = id,
            profile = key::PROFILES.get(usize::from(profile)).copied().unwrap_or("?"),
            signature = %key::hex(&signature),
            expected = format_args!("{digest:016x}"),
            actual = ?actual.map(|d| format!("{d:016x}")),
            "shader cache: a translation differs from the release tables, they are no longer used on this PC"
        );
        if let Err(error) = std::fs::File::create_new(&self.marker)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            tracing::warn!(%error, "shader cache: the tables' withdrawal cannot be kept for the next starts");
        }
    }
}

#[derive(Default)]
pub(super) struct Trusts(Mutex<Vec<([u8; 16], Arc<Trust>)>>);

impl Trusts {
    pub(super) fn of(&self, root: &Path, sources: &str, signature: [u8; 16]) -> Arc<Trust> {
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, trust)) = list.iter().find(|(s, _)| *s == signature) {
            return trust.clone();
        }
        let trust = Arc::new(Trust::new(root, sources, signature));
        list.push((signature, trust.clone()));
        trust
    }

    pub(super) fn any_withdrawn(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, t)| !t.trusted())
    }
}
