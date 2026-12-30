// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod allocators;
pub(crate) mod barriers;
pub mod clear_part;
pub mod descriptor;
pub(crate) mod draw;
pub use draw::shading_rate::offered as shading_rates;
pub(crate) mod fills_at_close;
pub mod frame;
pub(crate) mod indirect;
pub(crate) mod keep_contents;
pub mod list;
pub mod query;
pub mod queue;
pub mod record_lean;
pub(crate) mod record_workers;
pub(crate) mod retire;
pub(crate) mod recycling;
pub(crate) mod sensitive;
pub mod slotfree;
pub mod split_proof;
pub(crate) mod spread_counts;
pub mod table_binds;
pub mod tablefill;
