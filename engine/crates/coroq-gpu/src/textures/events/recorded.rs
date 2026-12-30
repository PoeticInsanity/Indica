// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

pub(crate) const ROW: usize = 13;

pub(crate) type Known = BTreeMap<u64, Arc<Hosted>>;

const SENT: u64 = 1 << 32;
const MADE: u64 = 1 << 33;
const LOADED: u64 = 1 << 34;
const RETRIED: u64 = 1 << 35;
const WAITING: u64 = 1 << 36;

pub(in crate::textures) fn paired(words: &[u32; 14]) -> [u64; 7] {
    std::array::from_fn(|n| u64::from(words[2 * n]) | u64::from(words[2 * n + 1]) << 32)
}

pub(in crate::textures) fn unpaired(words: &[u64]) -> [u32; 14] {
    std::array::from_fn(|n| (words[n / 2] >> (32 * (n % 2))) as u32)
}

pub(crate) fn name(hosted: &Arc<Hosted>) -> u64 {
    Arc::as_ptr(hosted) as u64
}

pub(super) fn readied(hosted: &Hosted) {
    if crate::tape::taking() && !hosted.told.swap(true, Relaxed) {
        crate::tape::note(crate::tape::Hook::TextureReady, &[std::ptr::from_ref(hosted) as u64], &[]);
    }
}

pub(crate) fn ready_again(hosted: &Hosted, ready: bool) {
    hosted.sent.store(u64::from(ready), Relaxed);
}

static WRITTEN_OVER: std::sync::Mutex<std::collections::BTreeSet<u64>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

pub(super) fn written_over(hosted: &Hosted) {
    if crate::tape::replaying() {
        WRITTEN_OVER.lock().unwrap_or_else(|e| e.into_inner()).insert(std::ptr::from_ref(hosted) as u64);
    }
}

pub(crate) fn those_written_over(known: &Known) -> Vec<u64> {
    let over = std::mem::take(&mut *WRITTEN_OVER.lock().unwrap_or_else(|e| e.into_inner()));
    known.iter().filter(|(_, hosted)| over.contains(&name(hosted))).map(|(&name, _)| name).collect()
}

pub(crate) fn names(tracked: &[u64], handed: &[u64]) -> std::collections::BTreeSet<u64> {
    let tracked = tracked.as_chunks::<ROW>().0.iter().map(|row| row[1]);
    let handed = handed.as_chunks::<{ crate::textures::mips::recorded::ROW }>().0.iter().map(|row| row[1]);
    tracked.chain(handed).collect()
}

fn row(address: u64, entry: &Entry, waiting: bool) -> [u64; ROW] {
    let hosted = &entry.hosted;
    let flag = |is: bool, bit: u64| if is { bit } else { 0 };
    let flags = flag(hosted.sent(), SENT)
        | flag(hosted.made().is_some(), MADE)
        | flag(hosted.rest.0 & D3D12_RESOURCE_STATE_COPY_SOURCE.0 != 0, LOADED)
        | flag(entry.retry_source, RETRIED)
        | flag(waiting, WAITING);
    let mut row = [0; ROW];
    row[..5].copy_from_slice(&[address, name(hosted), u64::from(entry.first) | flags, entry.serial, entry.shape.len]);
    row[5..12].copy_from_slice(&paired(&entry.key));
    row[12] = entry.kind as u64;
    row
}

pub(crate) fn takes(view: &View) -> bool {
    matches!(view, View::Placed(false, _, desc) if !crate::textures::mips::is_handle(address(desc))) && super::takes(view)
}

pub(crate) fn read_from(resource: &[u32; 14], desc: &[u32; 16]) -> Option<(usize, usize)> {
    let at = address(desc);
    if resource[0] == DIMENSION_BUFFER || at == 0 || crate::textures::mips::is_handle(at) {
        return None;
    }
    let shape = cached_shape(&crate::textures::resource::placed_desc_key(resource), crate::textures::resource::first_mip(desc), false)?;
    Some((at as usize, shape.size))
}

#[cfg(test)]
pub(crate) fn read_by_now() {
    const LONG: std::time::Duration = std::time::Duration::from_millis(100);
    let began = std::time::Instant::now();
    while began.elapsed() < LONG && with_drain_work(|q| q.uploads.iter().any(|upload| upload.late.pending())) {
        std::thread::yield_now();
    }
}

pub(crate) fn waits(row: &[u64; ROW]) -> bool {
    row[2] & WAITING != 0
}

pub(super) fn noted(address: u64) {
    if !crate::tape::taking() {
        return;
    }
    if let Some(row) = with_tracker(|r| r.entries.get(&address).map(|entry| row(address, entry, false))) {
        let bytes: Vec<u8> = row.into_iter().flat_map(u64::to_le_bytes).collect();
        crate::tape::note(crate::tape::Hook::TextureShown, &[address], &[(0, &bytes)]);
    }
}

pub(crate) fn rows() -> (Vec<u64>, Vec<Arc<Hosted>>) {
    with_tracker(|r| {
        let mut words = Vec::with_capacity(r.entries.len() * ROW);
        let mut textures = Vec::with_capacity(r.entries.len());
        let waiting = r.waiting.iter().flat_map(|(address, entries)| entries.iter().map(|e| (*address, e, true)));
        let mut standing: Vec<_> = r.entries.all().collect();
        standing.sort_unstable_by_key(|(address, _)| *address);
        for (address, entry, waits) in standing.into_iter().map(|(address, e)| (address, e, false)).chain(waiting) {
            words.extend(row(address, entry, waits));
            textures.push(entry.hosted.clone());
        }
        (words, textures)
    })
}

pub(crate) fn made(key: &[u32; 14], first: u32, address: u64, loaded: bool, kind: usize) -> Option<Arc<Hosted>> {
    let shape = cached_shape(key, first, crate::textures::mips::is_handle(address))?;
    let hosted = if loaded { Hosted::for_loaded(&shape) } else { Hosted::from_shape(&shape, kind).map(Arc::new) }?;
    hosted.texture(Maker::Thread)?;
    hosted.set_sent(1);
    Some(hosted)
}

pub(crate) fn textures(words: &[u64], known: &mut Known) -> usize {
    let mut lost = 0;
    for row in words.as_chunks::<ROW>().0 {
        let [address, named, of, ..] = *row;
        if of & SENT == 0 || known.contains_key(&named) {
            continue;
        }
        match made(&unpaired(&row[5..12]), of as u32, address, of & LOADED != 0, row[12] as usize) {
            Some(hosted) => drop(known.insert(named, hosted)),
            None => lost += 1,
        }
    }
    lost
}

pub(crate) fn stand(words: &[u64], known: &Known) -> [usize; 3] {
    let [mut entries, mut changed, mut lost] = [0; 3];
    for row in words.as_chunks::<ROW>().0 {
        let [address, named, of, ..] = *row;
        if waits(row) {
            continue;
        }
        let (key, first) = (unpaired(&row[5..12]), of as u32);
        let shape = cached_shape(&key, first, crate::textures::mips::is_handle(address));
        let Some((shape, hosted)) = shape.zip(known.get(&named).cloned()) else {
            lost += 1;
            continue;
        };
        entries += 1;
        let entry = Entry {
            key,
            retry_source: of & RETRIED != 0,
            first,
            serial: EVENT_SEQUENCE.fetch_add(1, Relaxed),
            kind: row[12] as usize,
            shape,
            hosted: hosted.clone(),
            hash: None,
            frame: crate::submission::frame::current(),
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
        };
        let replaced = with_tracker(|r| {
            let same = |e: &&mut Entry| Arc::ptr_eq(&e.hosted, &hosted) && e.first == first && e.key == key;
            if let Some(standing) = r.entries.get_mut(&address).filter(same) {
                standing.kind = entry.kind;
                return false;
            }
            hosted.attach_entry();
            if let Some(old) = r.entries.insert(address, entry) {
                old.hosted.detach_entry();
            }
            true
        });
        if replaced {
            changed += 1;
            invalidate_views(address);
        }
    }
    [entries, changed, lost]
}

pub(crate) fn left(words: &[u64]) -> usize {
    let standing: std::collections::BTreeSet<u64> = words.as_chunks::<ROW>().0.iter().map(|row| row[0]).collect();
    let mut gone: Vec<u64> = with_tracker(|r| {
        r.entries.all().map(|(address, _)| address).filter(|address| !standing.contains(address)).collect()
    });
    gone.sort_unstable();
    for &address in &gone {
        with_tracker(|r| r.clear_address(address));
        invalidate_views(address);
    }
    gone.len()
}

pub(crate) fn range_left(start: u64, len: u64) {
    release_range(start, len, RELEASES);
}

pub(crate) fn plane_filled_again([address, at, plane, set]: [u64; 4]) {
    fill_video_plane(address, at as usize, plane as u32, set as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_goes_through_a_row_unchanged() {
        let key: [u32; 14] = std::array::from_fn(|n| n as u32 * 0x1234_5671 + 7);
        assert_eq!(unpaired(&paired(&key)), key);
    }
}
