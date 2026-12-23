// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::*;

const HEAD: usize = 24;

fn layout_bytes(layout: u64) -> Vec<u8> {
    let bytes = |len: usize| unsafe { std::slice::from_raw_parts(layout as *const u8, len) };
    let entries: usize = bytes(HEAD)[10..16].iter().map(|&n| usize::from(n)).sum();
    bytes(HEAD + entries * 4).to_vec()
}

pub(super) fn noted(table: u64, layout: u64) {
    if layout == 0 || !crate::tape::taking() {
        return;
    }
    let count = usize::from(unsafe { ((layout + 8) as *const u16).read_unaligned() });
    let mut bytes = unsafe { std::slice::from_raw_parts(table as *const u8, count * 32) }.to_vec();
    bytes.extend(layout_bytes(layout));
    crate::tape::note(crate::tape::Hook::TableFilled, &[table, layout, count as u64 * 32], &[(0, &bytes)]);
}

fn kept(layout: u64, bytes: &[u8]) -> u64 {
    static KEPT: Mutex<Option<HashMap<(u64, Vec<u8>), u64>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    *kept.get_or_insert_default().entry((layout, bytes.to_vec())).or_insert_with(|| {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), words.as_mut_ptr().cast(), bytes.len()) };
        words.leak().as_ptr() as u64
    })
}

pub(crate) fn filled_again(table: u64, layout: u64, slots: usize, bytes: &[u8]) {
    let (slots, layout_bytes) = bytes.split_at(slots.min(bytes.len()));
    unsafe { std::ptr::copy_nonoverlapping(slots.as_ptr(), table as *mut u8, slots.len()) };
    filled(table, kept(layout, layout_bytes));
}

pub(crate) fn persistent() -> Vec<u8> {
    let Some(persistent) = load_persistent() else { return Vec::new() };
    let mut out = Vec::new();
    for table in &persistent.tables {
        let bytes = layout_bytes(persistent.layouts[table.index as usize]);
        let head = [table.start, u64::from(table.index), persistent.layouts.len() as u64, bytes.len() as u64];
        out.extend(head.into_iter().flat_map(u64::to_le_bytes));
        out.extend(&bytes);
    }
    out
}

pub(crate) fn stand(mut bytes: &[u8]) -> usize {
    let mut tables = Vec::new();
    let mut layouts = Vec::new();
    while let Some((head, rest)) = bytes.split_first_chunk::<32>() {
        let [start, index, count, len] = std::array::from_fn(|n| u64::from_le_bytes(head[n * 8..n * 8 + 8].try_into().unwrap_or_default()));
        let Some((layout, rest)) = rest.split_at_checked(len as usize) else { break };
        layouts.resize(count as usize, 0);
        layouts[index as usize] = kept(0, layout);
        let slots = u64::from(u16::from_le_bytes([layout[8], layout[9]]));
        tables.push(Table { start, end: start + 32 * slots, index: index as u32 });
        bytes = rest;
    }
    let made = tables.len();
    let (low, high) = (tables.first().map_or(0, |t| t.start), tables.iter().map(|t| t.end).max().unwrap_or(0));
    let writes = layouts.iter().map(|_| AtomicU64::new(0)).collect();
    if made > 0 {
        let _ = PERSISTENT_TABLES.set(PersistentTables { tables, layouts: layouts.into(), writes, low, high });
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_is_kept_once_with_all_its_entries() {
        let mut layout = [0u32; 6 + 5];
        layout[2] = 7;
        layout[3] = u32::from_le_bytes([1, 0, 0, 1]);
        unsafe { layout.as_mut_ptr().cast::<u8>().add(11).write(3) };
        layout[6..].copy_from_slice(&[1 << 16, 2 << 16, 3 << 16, 4 << 16, 5 << 16]);
        let bytes = layout_bytes(layout.as_ptr() as u64);
        assert_eq!(bytes.len(), HEAD + 4 * 5);
        let [first, again, other] = [(8, &bytes[..]), (8, &bytes[..]), (16, &bytes[..])].map(|(at, bytes)| kept(at, bytes));
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert_eq!(layout_bytes(first), bytes);
    }
}
