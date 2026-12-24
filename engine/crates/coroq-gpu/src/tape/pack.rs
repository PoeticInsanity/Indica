// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const MARK: u32 = 0x5041_5443;
const HEADER: usize = 40;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Kind {
    Facts = 1,
    Events = 2,
    Memory = 3,
    Changed = 4,
    Card = 5,
    Tables = 6,
    Shown = 7,
    Ranges = 8,
    Held = 9,
    Pieces = 10,
    Positions = 11,
    After = 12,
}

impl Kind {
    fn from(value: u32) -> Option<Kind> {
        use Kind::*;
        let all = [Facts, Events, Memory, Changed, Card, Tables, Shown, Ranges, Held, Pieces, Positions, After];
        all.into_iter().find(|&kind| kind as u32 == value)
    }
}

pub(super) struct Writer {
    file: Mutex<(File, u64)>,
    raw: AtomicU64,
    packed: AtomicU64,
    failed: Mutex<Option<String>>,
}

fn packed(bytes: &[u8]) -> Vec<u8> {
    let mut room = vec![0; zlib_rs::compress_bound(bytes.len())];
    let (packed, code) = zlib_rs::compress_slice(&mut room, bytes, zlib_rs::DeflateConfig::new(1));
    let len = if code == zlib_rs::ReturnCode::Ok { packed.len() } else { bytes.len() };
    if len >= bytes.len() {
        return bytes.to_vec();
    }
    room.truncate(len);
    room
}

impl Writer {
    pub(super) fn create(path: &Path) -> std::io::Result<Writer> {
        Ok(Writer {
            file: Mutex::new((File::create_new(path)?, 0)),
            raw: AtomicU64::new(0),
            packed: AtomicU64::new(0),
            failed: Mutex::new(None),
        })
    }

    pub(super) fn put(&self, kind: Kind, a: u64, b: u64, bytes: &[u8]) {
        let packed = packed(bytes);
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(&MARK.to_le_bytes());
        header[4..8].copy_from_slice(&(kind as u32).to_le_bytes());
        header[8..16].copy_from_slice(&a.to_le_bytes());
        header[16..24].copy_from_slice(&b.to_le_bytes());
        header[24..32].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        header[32..].copy_from_slice(&(packed.len() as u64).to_le_bytes());
        self.raw.fetch_add(bytes.len() as u64, Relaxed);
        self.packed.fetch_add((HEADER + packed.len()) as u64, Relaxed);
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let written = file.0.write_all(&header).and_then(|()| file.0.write_all(&packed));
        file.1 += (HEADER + packed.len()) as u64;
        if let Err(e) = written {
            self.failed.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| e.to_string());
        }
    }

    pub(super) fn sizes(&self) -> [u64; 2] {
        [self.raw.load(Relaxed), self.packed.load(Relaxed)]
    }

    pub(super) fn failed(&self) -> Option<String> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(super) fn emptied(&self) -> std::io::Result<()> {
        self.file.lock().unwrap_or_else(|e| e.into_inner()).0.set_len(0)
    }

    pub(super) fn flush(&self) -> std::io::Result<()> {
        self.file.lock().unwrap_or_else(|e| e.into_inner()).0.sync_all()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Chunk {
    pub(super) kind: Kind,
    pub(super) a: u64,
    pub(super) b: u64,
    pub(super) raw: usize,
    packed: usize,
    at: u64,
}

impl Chunk {
    #[cfg(test)]
    pub(super) fn end(&self) -> u64 {
        self.at + self.packed as u64
    }
}

pub(super) struct Reader {
    path: std::path::PathBuf,
    pub(super) chunks: Vec<Chunk>,
}

impl Reader {
    pub(super) fn open(path: &Path) -> anyhow::Result<Reader> {
        let mut file = std::io::BufReader::with_capacity(4096, File::open(path)?);
        let len = file.get_ref().metadata()?.len();
        let mut chunks = Vec::new();
        let mut at = 0;
        while at + HEADER as u64 <= len {
            let mut header = [0; HEADER];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut header)?;
            let u32_at = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap_or_default());
            let u64_at = |i: usize| u64::from_le_bytes(header[i..i + 8].try_into().unwrap_or_default());
            let kind = Kind::from(u32_at(4)).filter(|_| u32_at(0) == MARK);
            let kind = kind.ok_or_else(|| anyhow::anyhow!("{}: not a recording at {at:#x}", path.display()))?;
            let (raw, packed) = (u64_at(24) as usize, u64_at(32) as usize);
            if at + (HEADER + packed) as u64 > len {
                break;
            }
            chunks.push(Chunk { kind, a: u64_at(8), b: u64_at(16), raw, packed, at: at + HEADER as u64 });
            at += (HEADER + packed) as u64;
        }
        Ok(Reader { path: path.to_owned(), chunks })
    }

    pub(super) fn without_its_chunks(&self) -> Reader {
        Reader { path: self.path.clone(), chunks: Vec::new() }
    }

    pub(super) fn until(&mut self, last: impl Fn(&Chunk) -> bool) {
        if let Some(at) = self.chunks.iter().position(last) {
            self.chunks.truncate(at + 1);
        }
    }

    pub(super) fn of(&self, kind: Kind) -> impl Iterator<Item = &Chunk> {
        self.chunks.iter().filter(move |chunk| chunk.kind == kind)
    }

    pub(super) fn bytes(&self, chunk: &Chunk) -> anyhow::Result<Vec<u8>> {
        Source::open(self)?.read(chunk)
    }

    pub(super) fn in_order(&self, chunks: &[Chunk], mut take: impl FnMut(&Chunk, Vec<u8>) -> anyhow::Result<()>) -> anyhow::Result<()> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let (send, receive) = std::sync::mpsc::sync_channel(workers());
            for _ in 0..workers().min(chunks.len()) {
                let (send, next) = (send.clone(), &next);
                scope.spawn(move || {
                    let mut source = Source::open(self);
                    while let Some((n, chunk)) = Some(next.fetch_add(1, Relaxed)).and_then(|n| Some((n, chunks.get(n)?))) {
                        let bytes = match &mut source {
                            Ok(source) => source.read(chunk),
                            Err(e) => Err(anyhow::anyhow!("{}: {e}", self.path.display())),
                        };
                        if send.send((n, bytes)).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(send);
            let (mut early, mut wanted) = (std::collections::BTreeMap::new(), 0);
            for (n, bytes) in receive {
                early.insert(n, bytes?);
                while let Some(bytes) = early.remove(&wanted) {
                    take(&chunks[wanted], bytes)?;
                    wanted += 1;
                }
            }
            anyhow::ensure!(wanted == chunks.len(), "a reader stopped");
            Ok(())
        })
    }

    pub(super) fn each<T: Send>(
        &self,
        chunks: &[Chunk],
        read: impl Fn(&Chunk, Vec<u8>) -> anyhow::Result<T> + Sync,
    ) -> anyhow::Result<Vec<T>> {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = Mutex::new(Vec::with_capacity(chunks.len()));
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..workers().min(chunks.len()))
                .map(|_| {
                    scope.spawn(|| -> anyhow::Result<()> {
                        let mut source = Source::open(self)?;
                        while let Some((n, chunk)) = Some(next.fetch_add(1, Relaxed)).and_then(|n| Some((n, chunks.get(n)?))) {
                            let value = read(chunk, source.read(chunk)?)?;
                            done.lock().unwrap_or_else(|e| e.into_inner()).push((n, value));
                        }
                        Ok(())
                    })
                })
                .collect();
            workers.into_iter().try_for_each(|w| w.join().unwrap_or_else(|_| Err(anyhow::anyhow!("a reader stopped"))))
        })?;
        let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
        done.sort_unstable_by_key(|(n, _)| *n);
        Ok(done.into_iter().map(|(_, value)| value).collect())
    }
}

pub(super) fn workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 24)
}

struct Source {
    file: File,
}

impl Source {
    fn open(reader: &Reader) -> std::io::Result<Source> {
        Ok(Source { file: File::open(&reader.path)? })
    }

    fn read(&mut self, chunk: &Chunk) -> anyhow::Result<Vec<u8>> {
        let mut packed = vec![0; chunk.packed];
        self.file.seek(SeekFrom::Start(chunk.at))?;
        self.file.read_exact(&mut packed)?;
        if chunk.packed == chunk.raw {
            return Ok(packed);
        }
        let mut raw = vec![0; chunk.raw];
        let (out, code) = zlib_rs::decompress_slice(&mut raw, &packed, zlib_rs::InflateConfig::default());
        anyhow::ensure!(code == zlib_rs::ReturnCode::Ok && out.len() == chunk.raw, "a chunk of {:?} is damaged", chunk.kind);
        Ok(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_come_back_from_several_writers() {
        let path = std::env::temp_dir().join(format!("coroq-tape-pack-{}.bin", std::process::id()));
        let noise = |seed: u64, len: usize| -> Vec<u8> {
            (0..len as u64).map(|n| (n.wrapping_mul(seed | 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8).collect()
        };
        let sizes = [0usize, 1, 4096, 100_000];
        let writer = Writer::create(&path).expect("a file");
        std::thread::scope(|scope| {
            for thread in 0..4u64 {
                let (writer, noise) = (&writer, &noise);
                scope.spawn(move || {
                    for (n, &len) in sizes.iter().enumerate() {
                        writer.put(Kind::Memory, thread, n as u64, &vec![thread as u8; len]);
                        writer.put(Kind::Card, thread, n as u64, &noise(thread * 7 + n as u64, len));
                    }
                });
            }
        });
        writer.flush().expect("flushed");
        assert_eq!(writer.failed(), None);
        assert_eq!(writer.sizes()[0], 2 * 4 * sizes.iter().sum::<usize>() as u64);
        let reader = Reader::open(&path).expect("read");
        assert_eq!(reader.chunks.len(), 32);
        let read = reader.each(&reader.chunks, |chunk, bytes| Ok((chunk.kind, chunk.a, chunk.b, bytes))).expect("all");
        for (kind, thread, n, bytes) in read {
            let len = sizes[n as usize];
            assert!(bytes == if kind == Kind::Memory { vec![thread as u8; len] } else { noise(thread * 7 + n, len) });
        }
        std::fs::remove_file(&path).expect("removed");
    }

    #[test]
    fn a_file_cut_short_is_read_to_its_last_whole_chunk() {
        let path = std::env::temp_dir().join(format!("coroq-tape-cut-{}.bin", std::process::id()));
        let writer = Writer::create(&path).expect("a file");
        (0..3u64).for_each(|n| writer.put(Kind::Facts, n, 0, &[n as u8; 100]));
        drop(writer);
        let kept = |len: Option<u64>| {
            if let Some(len) = len {
                File::options().write(true).open(&path).and_then(|file| file.set_len(len)).expect("cut");
            }
            Reader::open(&path).expect("read").chunks
        };
        let whole = kept(None);
        assert_eq!(whole.len(), 3);
        for (len, left) in [(whole[2].end() - 1, 2), (whole[1].end() + 5, 2), (whole[0].end(), 1), (3, 0)] {
            assert_eq!(kept(Some(len)).len(), left);
        }
        std::fs::remove_file(&path).expect("removed");
    }
}
