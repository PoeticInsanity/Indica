// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod apu;
pub mod audio;
pub mod audio_endpoint;
mod audio_return;
pub mod audio_start;
mod decode_lead;
pub mod dsp;
pub mod health;
pub mod media_foundation;
mod offload;
mod output_watch;
mod outputs;
pub(super) mod priority;
pub mod quiet_exit;
mod realtime;
mod realtime_host;
mod resident;
pub mod session;
mod silent;
pub(in crate::modules) mod title_priority;
pub mod speech;
pub mod xaudio2;
