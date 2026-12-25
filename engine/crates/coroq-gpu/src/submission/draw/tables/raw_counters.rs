// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::RootType;
use coroq_shader::emit::HostShader;

use crate::host::vendor_profile::{self, Lever};
use crate::submission::descriptor::View;

#[cfg(test)]
mod tests;

const TABLE_WORD: u32 = 5;

const PROGRAMS: [(&str, &[u32]); 17] = [
    ("08e50a381bf0a55d", &[11, 15]),
    ("0f9382de73901605", &[6]),
    ("0fa0a1fcb90a8d21", &[10, 14]),
    ("306e8053bb5c7b83", &[8]),
    ("381ef16494cc782d", &[10, 14]),
    ("3adb6fc86da11a5b", &[8]),
    ("3d121c93c7f9a057", &[9]),
    ("41d9434155880e8a", &[11, 15]),
    ("6d7fe7745ab9c6d8", &[11, 15]),
    ("8e5d070d8d4793ea", &[11, 15]),
    ("9ac4b1d124bf5473", &[8]),
    ("a74a0746279f960d", &[9, 11, 12]),
    ("aeb93e0888250bd3", &[9, 11, 12]),
    ("ca91c1392fd098a4", &[6]),
    ("caf96a3229145fa6", &[11]),
    ("d5f6125b52723fc9", &[6]),
    ("f76abe011ea678b3", &[6]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counters {
    pub(crate) slot: u8,
    pub(crate) entries: &'static [u32],
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var(Lever::ArcRawCounters.switch()).ok();
        let on = vendor_profile::state(Lever::ArcRawCounters, value.as_deref(), vendor_profile::vendor()) == Some(true);
        tracing::info!(
            on,
            "Arc ray counters: the layer's own programs that count the rays of each material add through a view of the \
             counters as bytes, where the title's is of 32-bit integers: past its first cells, the Intel Xe2 loses what \
             is added as bytes through that one (COROQ_ARC_RAW_COUNTERS: auto on Intel cards, 0 off, 1 on)"
        );
        on
    })
}

pub(crate) fn counters(hash: &str, host: &HostShader) -> Option<Counters> {
    let known = PROGRAMS.binary_search_by(|(program, _)| (*program).cmp(hash)).ok()?;
    let table = host.user_data.iter().find(|u| u.index == TABLE_WORD && u.root == RootType::Table)?;
    Some(Counters { slot: table.slot, entries: PROGRAMS[known].1 })
}

pub(in crate::submission::draw) fn of(hash: &str, host: &HostShader) -> Option<Counters> {
    if on() { counters(hash, host) } else { None }
}

pub(super) fn raw(view: &View) -> Option<View> {
    const BUFFER: u32 = 1;
    const R32_TYPELESS: u32 = 39;
    const R32_UINT: u32 = 42;
    const R32_SINT: u32 = 43;
    const RAW: u32 = 1;
    let mut view = view.clone();
    let desc = match &mut view {
        View::Unordered(_, _, Some(desc)) => &mut desc[..],
        View::Placed(true, resource, desc) if resource[0] == BUFFER => &mut desc[..],
        _ => return None,
    };
    if desc[1] != BUFFER || !matches!(desc[0], R32_UINT | R32_SINT) {
        return None;
    }
    (desc[0], desc[8]) = (R32_TYPELESS, RAW);
    Some(view)
}

pub(super) fn given(entry: u32, view: &View) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(entry, ?view, "Arc ray counters: a first program adds to its counters as bytes"));
}
