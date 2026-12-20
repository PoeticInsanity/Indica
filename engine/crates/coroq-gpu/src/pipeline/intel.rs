// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::vendor_profile::{self, Lever};
use coroq_shader::emit::IntelProfile;

pub(crate) fn configure(vendor: u32) {
    let value = |lever: Lever| std::env::var(lever.switch()).ok();
    let amd = coroq_shader::emit::amd_profile().key() != 0;
    let profile = select(
        value(Lever::ArcTableAtomics).as_deref(),
        value(Lever::ArcPermBytes).as_deref(),
        vendor,
        amd,
    );
    coroq_shader::emit::set_intel_profile(profile);
    tracing::info!(
        target: "coroq_gpu::host",
        table_atomics = profile.table_atomics(),
        vendor = format_args!("{vendor:#06x}"),
        amd_dialect = amd,
        "Arc table atomics: buffer atomics through views of 32-bit integers typed, translations of their own \
         (COROQ_ARC_TABLE_ATOMICS: auto on Intel cards, 0 off, 1 on)"
    );
    tracing::info!(
        target: "coroq_gpu::host",
        perm_bytes = profile.perm_bytes(),
        "Arc byte permutes: constant byte permutes taken a byte at a time, which the Intel compiler cannot turn \
         into its faulty byte swap (COROQ_ARC_PERM_BYTES: auto on Intel cards, 0 off, 1 on)"
    );
}

fn select(table_atomics: Option<&str>, perm_bytes: Option<&str>, vendor: u32, amd: bool) -> IntelProfile {
    let on = |lever: Lever, value: Option<&str>| vendor_profile::state(lever, value, vendor) == Some(true);
    IntelProfile::select(
        on(Lever::ArcTableAtomics, table_atomics) && !amd,
        on(Lever::ArcPermBytes, perm_bytes) && !amd,
    )
}

pub(crate) fn table_atomics() -> bool {
    coroq_shader::emit::intel_profile().table_atomics()
}
