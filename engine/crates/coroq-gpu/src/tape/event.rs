// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const WORDS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Blob {
    pub(super) owner: u16,
    pub(super) offset: u32,
    pub(super) bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Event {
    pub(super) order: u64,
    pub(super) thread: u16,
    pub(super) id: u16,
    pub(super) answer: u64,
    pub(super) words: Vec<u64>,
    pub(super) blobs: Vec<Blob>,
}

const HEADER: usize = 32;

fn padded(len: usize) -> usize {
    len.next_multiple_of(8)
}

impl Event {
    pub(super) fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(self.words.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.blobs.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.order.to_le_bytes());
        out.extend_from_slice(&self.thread.to_le_bytes());
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&self.answer.to_le_bytes());
        for word in &self.words {
            out.extend_from_slice(&word.to_le_bytes());
        }
        for blob in &self.blobs {
            out.extend_from_slice(&(blob.bytes.len() as u64).to_le_bytes());
            out.extend_from_slice(&u32::from(blob.owner).to_le_bytes());
            out.extend_from_slice(&blob.offset.to_le_bytes());
            out.extend_from_slice(&blob.bytes);
            out.resize(start + padded(out.len() - start), 0);
        }
        let len = (out.len() - start) as u32;
        out[start..start + 4].copy_from_slice(&len.to_le_bytes());
    }

    pub(super) fn read(bytes: &[u8]) -> Option<(Event, usize)> {
        let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
        let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let u64_at = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
        let len = u32_at(0)? as usize;
        let (words, blobs) = (usize::from(u16_at(4)?), usize::from(u16_at(6)?));
        let mut event = Event {
            order: u64_at(8)?,
            thread: u16_at(16)?,
            id: u16_at(18)?,
            answer: u64_at(24)?,
            words: (0..words).map(|n| u64_at(HEADER + n * 8)).collect::<Option<_>>()?,
            blobs: Vec::with_capacity(blobs),
        };
        let mut at = HEADER + words * 8;
        for _ in 0..blobs {
            let size = u64_at(at)? as usize;
            let (owner, offset) = (u32_at(at + 8)? as u16, u32_at(at + 12)?);
            event.blobs.push(Blob { owner, offset, bytes: bytes.get(at + 16..at + 16 + size)?.to_vec() });
            at = padded(at + 16 + size);
        }
        (at == len).then_some((event, len))
    }

    pub(super) fn all(mut bytes: &[u8]) -> Option<Vec<Event>> {
        let mut events = Vec::new();
        while !bytes.is_empty() {
            let (event, len) = Event::read(bytes)?;
            events.push(event);
            bytes = &bytes[len..];
        }
        Some(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_come_back_as_they_were_written() {
        let event = |order: u64, blobs: Vec<Blob>| Event {
            order,
            thread: 7,
            id: 0x0a0c,
            answer: 5,
            words: vec![1, u64::MAX, 3],
            blobs,
        };
        let events = [
            event(1, vec![Blob { owner: u16::MAX, offset: 2, bytes: vec![1, 2, 3] }, Blob { owner: 0, offset: 8, bytes: Vec::new() }]),
            event(2, Vec::new()),
        ];
        let mut bytes = Vec::new();
        events.iter().for_each(|e| e.write(&mut bytes));
        assert_eq!(Event::all(&bytes).as_deref(), Some(&events[..]));
        assert_eq!(Event::all(&bytes[..bytes.len() - 8]), None);
    }
}
