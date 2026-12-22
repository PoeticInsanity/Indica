// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

pub(super) mod file;

fn sharing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        enabled(
            std::env::var("COROQ_SHARE_SHADER_CONTAINERS")
                .ok()
                .as_deref(),
        )
    })
}

fn enabled(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(super) enum ContainerBytes {
    Shared(Arc<[u8]>),
    Private(Vec<u8>),
    InFile(Arc<file::View>, Range<usize>),
    Of(Arc<super::Shader>),
}

impl ContainerBytes {
    pub(super) fn of(shader: &Arc<super::Shader>) -> Self {
        Self::Of(Arc::clone(shader))
    }

    pub(super) fn copy(bytes: &[u8]) -> Self {
        Self::new(bytes, sharing())
    }

    fn new(bytes: &[u8], share: bool) -> Self {
        if share {
            Self::Shared(Arc::from(bytes))
        } else {
            Self::Private(bytes.to_vec())
        }
    }
}

impl Default for ContainerBytes {
    fn default() -> Self {
        Self::Private(Vec::new())
    }
}

pub(super) static SHARED_BYTES: AtomicU64 = AtomicU64::new(0);

impl Clone for ContainerBytes {
    fn clone(&self) -> Self {
        match self {
            Self::Shared(bytes) => {
                SHARED_BYTES.fetch_add(bytes.len() as u64, Relaxed);
                Self::Shared(Arc::clone(bytes))
            }
            Self::Private(bytes) => Self::Private(bytes.clone()),
            Self::InFile(view, at) => {
                SHARED_BYTES.fetch_add(at.len() as u64, Relaxed);
                Self::InFile(Arc::clone(view), at.clone())
            }
            Self::Of(shader) => Self::Of(Arc::clone(shader)),
        }
    }
}

impl std::ops::Deref for ContainerBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Shared(bytes) => bytes,
            Self::Private(bytes) => bytes,
            Self::InFile(view, at) => &view[at.clone()],
            Self::Of(shader) => &shader.container,
        }
    }
}

impl AsRef<[u8]> for ContainerBytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
