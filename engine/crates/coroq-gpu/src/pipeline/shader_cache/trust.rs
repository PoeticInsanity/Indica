// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use super::output::Basis;
use coroq_shader::emit::key;

pub(super) struct Trust {
    marker: PathBuf,
    own: Option<PathBuf>,
    rejected: AtomicBool,
    publication: Mutex<()>,
}

pub(super) fn unlike_marker(root: &Path, here: &str) -> PathBuf {
    root.join(format!("generation-distrust-{}", &here[..here.len().min(16)]))
}

impl Trust {
    fn new(root: &Path, sources: &str, signature: [u8; 16], own: Option<PathBuf>) -> Self {
        let marker = root.join(format!("translation-distrust-{}-{}", &sources[..16], key::hex(&signature)));
        let trust = Self {
            marker,
            own,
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
        match std::fs::symlink_metadata(&self.marker) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) if marker_errors_trust() => {
                tracing::warn!(
                    %error,
                    marker = %self.marker.display(),
                    "shader cache: the distrust marker cannot be read (another program holds it, or no access): \
                     taken as absent, translations still checked against the release tables"
                );
            }
            _ => {
                let _guard = self.publication();
                self.rejected.store(true, Ordering::Release);
            }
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
        if let Err(error) = std::fs::File::create_new(self.own.as_ref().unwrap_or(&self.marker))
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            tracing::warn!(%error, "shader cache: the tables' withdrawal cannot be kept for the next starts");
        }
    }
}

fn marker_errors_trust() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DISTRUST_MARKER_LENIENT").map_or(true, |v| !matches!(v.trim(), "0" | "off"));
        tracing::info!(
            on,
            "shader cache: a distrust marker that cannot be read is taken as absent, not as a withdrawal of the \
             release tables for the whole session (COROQ_DISTRUST_MARKER_LENIENT, =0: any read error withdraws them)"
        );
        on
    })
}

#[derive(Default)]
pub(super) struct Trusts(Mutex<Vec<([u8; 16], Arc<Trust>)>>);

impl Trusts {
    pub(super) fn of(&self, root: &Path, sources: &str, signature: [u8; 16]) -> Arc<Trust> {
        self.of_with(root, sources, signature, None)
    }

    pub(super) fn before(&self, root: &Path, sources: &str, signature: [u8; 16], here: &str) -> Arc<Trust> {
        self.of_with(root, sources, signature, Some(unlike_marker(root, here)))
    }

    fn of_with(&self, root: &Path, sources: &str, signature: [u8; 16], own: Option<PathBuf>) -> Arc<Trust> {
        let mut list = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, trust)) = list.iter().find(|(s, _)| *s == signature) {
            return trust.clone();
        }
        let trust = Arc::new(Trust::new(root, sources, signature, own));
        list.push((signature, trust.clone()));
        trust
    }

    pub(super) fn any_withdrawn(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, t)| !t.trusted())
    }
}
