// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use coroq_pipeline::{PackfileOptions, PackfileStore, ReadOutcome, WriterHook, packfile_cache_enabled};

const NAME: &str = "blobs";
const SCOPE_DOMAIN: &[u8] = b"kelvaroq-pipeline-blobs-pack-v1\0";
const QUEUE_BYTES: u64 = 128 << 20;
const ROOM_PATIENCE: Duration = Duration::from_secs(30);
const STAMP: char = 'p';

fn scope_digest(dir: &Path) -> [u8; 32] {
    let mut h = blake3::Hasher::new();
    h.update(SCOPE_DOMAIN);
    if let Some(leaf) = dir.file_name() {
        h.update(leaf.as_encoded_bytes());
    }
    *h.finalize().as_bytes()
}

fn key_of(name: &str) -> [u8; 32] {
    *blake3::hash(name.as_bytes()).as_bytes()
}

fn below_normal() -> WriterHook {
    WriterHook(Arc::new(|| {
        thread_local! {
            static SET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if !SET.replace(true) {
            unsafe {
                use windows::Win32::System::Threading::*;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
        }
    }))
}

pub(super) fn store() -> Option<&'static PackfileStore> {
    static PACK: OnceLock<Option<PackfileStore>> = OnceLock::new();
    PACK.get_or_init(|| {
        let dir = super::entries()?;
        if !packfile_cache_enabled() {
            return None;
        }
        let options = PackfileOptions {
            max_queue_bytes: QUEUE_BYTES,
            writer_thread_name: Some("coroq-blob-pack".to_owned()),
            before_batch: Some(below_normal()),
            ..PackfileOptions::default()
        };
        match PackfileStore::open_with_options(&dir, NAME, scope_digest(&dir), options) {
            Ok(store) => {
                let stats = store.open_stats();
                tracing::info!(
                    folder = %dir.display(),
                    entries = stats.live_entries,
                    data_mb = stats.data_bytes >> 20,
                    rebuilt_index = stats.rebuilt_index,
                    merged_shards = stats.merged_shards,
                    merged_records = stats.merged_shard_records,
                    read_only = store.is_read_only(),
                    shard = store.writes_shard(),
                    "pipeline blobs: packfile opened (entries of older versions, one file each, still read)"
                );
                Some(store)
            }
            Err(error) => {
                tracing::warn!(%error, folder = %dir.display(), "pipeline blobs: packfile not opened, one file per entry");
                None
            }
        }
    })
    .as_ref()
}

pub(super) fn read(name: &str) -> Option<ReadOutcome> {
    match store()?.get_checked(&key_of(name)) {
        ReadOutcome::Miss => None,
        found => Some(found),
    }
}

pub(super) fn contains(name: &str) -> bool {
    store().is_some_and(|pack| pack.contains(&key_of(name)))
}

pub(super) fn write(name: &str, blob: &[u8], replace: bool) -> Option<std::io::Result<()>> {
    let pack = store().filter(|pack| !pack.is_read_only() && !pack.write_failed())?;
    Some(if pack.put_bytes_waiting(key_of(name), blob, replace, ROOM_PATIENCE, || true) {
        Ok(())
    } else {
        Err(std::io::Error::other("the packfile's queue stayed full"))
    })
}

pub(super) fn stamp(name: &str) -> Option<String> {
    let (len, crc) = store()?.locate(&key_of(name))?;
    Some(format!("{STAMP}{len}-{crc:08x}"))
}

pub(super) fn is_stamp(stamp: &str) -> bool {
    stamp.starts_with(STAMP)
}

pub(super) fn flush(timeout: Duration) -> bool {
    store().is_none_or(|pack| matches!(pack.flush_timeout(timeout), Ok(true)))
}

pub(super) fn merge_shards(dir: &Path, tidy: bool) -> anyhow::Result<Option<super::Merged>> {
    if !packfile_cache_enabled() {
        return Ok(None);
    }
    PackfileStore::merge_and_tidy(dir, NAME, scope_digest(dir), tidy).map(Some)
}

pub(super) fn tidy() -> Option<anyhow::Result<coroq_pipeline::CompactStats>> {
    store().filter(|pack| pack.worth_compacting()).map(PackfileStore::compact)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stamp_of_the_pack_is_told_from_a_file_stamp() {
        assert!(super::is_stamp("p1024-0badf00d"));
        assert!(!super::is_stamp("1024-1700000000000000000"));
    }

    #[test]
    fn the_scope_follows_the_folder_name_alone() {
        let a = super::scope_digest(std::path::Path::new("C:/one/blobs"));
        assert_eq!(a, super::scope_digest(std::path::Path::new("D:/two/blobs")));
        assert_ne!(a, super::scope_digest(std::path::Path::new("C:/one/blobs-pix")));
    }
}
