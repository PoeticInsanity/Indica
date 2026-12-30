// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ANNOUNCED: [Event; 8] = [
    Event::WriteBack,
    Event::Flip,
    Event::TransientRelease,
    Event::TransientKick,
    Event::TransientRetired,
    Event::Material,
    Event::RecordPool,
    Event::InstanceLists,
];

pub(super) fn noted(address: usize, len: usize, event: Event) {
    if event != Event::Layer {
        crate::tape::note(crate::tape::Hook::HeapWritten, &[address as u64, len as u64, event as u64], &[]);
    }
}

pub(super) fn owned(ranges: &[(usize, usize)]) {
    if crate::tape::taking() {
        let bytes: Vec<u8> = ranges.iter().flat_map(|&(a, b)| [a as u64, b as u64]).flat_map(u64::to_le_bytes).collect();
        crate::tape::note(crate::tape::Hook::CardsOwn, &[ranges.len() as u64], &[(0, &bytes)]);
    }
}

pub(crate) fn facts() -> Vec<u64> {
    let flags = [HOOKED.load(Ordering::Relaxed), NOT_FED.load(Ordering::Relaxed)].map(u64::from);
    flags.into_iter().chain(feed().cards_own.iter().flat_map(|&(a, b)| [a as u64, b as u64])).collect()
}

pub(crate) fn stand(words: &[u64]) {
    let Some(([hooked, not_fed], own)) = words.split_first_chunk::<2>() else { return };
    if *hooked != 0 {
        self::hooked();
    }
    if *not_fed != 0 {
        refused(0, 0, "the recording had none");
    }
    owned_again(own);
}

pub(crate) fn owned_again(words: &[u64]) {
    let ranges: Vec<(usize, usize)> = words.as_chunks::<2>().0.iter().map(|&[a, b]| (a as usize, b as usize)).collect();
    cards_own(&ranges);
}

pub(crate) fn sent_again(ranges: impl Iterator<Item = (usize, usize)>) {
    let own = feed().cards_own.clone();
    cards_own(&[]);
    ranges.for_each(|(at, len)| {
        frame_pages::sent_again(at, len);
        image_heaps::in_card::sent_again(at, len);
        written(at, len, Event::WriteBack);
    });
    cards_own(&own);
}

pub(crate) fn gives_back(event: u64) -> bool {
    event == Event::TransientRelease as u64
}

pub(crate) fn written_again(address: u64, len: u64, event: u64) {
    if let Some(&event) = ANNOUNCED.get(event as usize) {
        written(address as usize, len as usize, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_announcement_comes_back_as_its_kind() {
        for (n, event) in ANNOUNCED.into_iter().enumerate() {
            assert_eq!(event as usize, n);
        }
        assert_eq!(ANNOUNCED.len() + 1, EVENTS);
    }
}
