// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod census;
pub(crate) mod frame_replay;
pub(crate) mod inspect;
pub(crate) mod manifest;
#[cfg(feature = "overlay-shot")]
pub(crate) mod overlay_shot;
pub(crate) mod shader;
pub(crate) mod shader_generation;
pub(crate) mod shader_manifest;
pub(crate) mod translate;
