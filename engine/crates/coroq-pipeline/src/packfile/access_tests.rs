// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("coroq-packfile-access-{label}-{}-{seq}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(i: u64) -> [u8; 32] {
    *blake3::hash(&i.to_le_bytes()).as_bytes()
}

fn opened(dir: &Path, access: ProcessAccess) -> PackfileStore {
    let options = PackfileOptions { access: Some(access), ..PackfileOptions::default() };
    PackfileStore::open_with_options(dir, "blobs", [3; 32], options).unwrap()
}

fn record(len: usize) -> u64 {
    (DATA_RECORD_HEAD + len) as u64
}

#[test]
fn a_shard_handle_reads_the_pack_and_its_own_records_and_the_owner_merges_them_once() {
    let dir = TempDir::new("shard");
    {
        let owner = opened(&dir.0, ProcessAccess::Owner);
        owner.put(key(1), b"one".to_vec()).unwrap();
        owner.flush().unwrap();
    }
    let first = opened(&dir.0, ProcessAccess::Shard("7-1".to_owned()));
    assert!(first.writes_shard() && !first.is_read_only());
    assert_eq!(first.get(&key(1)).as_deref(), Some(&b"one"[..]));
    assert!(first.try_put(key(2), Arc::from(&b"two"[..]), true));
    assert_eq!(first.get(&key(2)).as_deref(), Some(&b"two"[..]));
    assert_eq!(first.locate(&key(2)), Some((3, payload_crc(b"two"))));
    assert!(first.contains(&key(2)));
    first.delete(key(1));
    assert!(!first.contains(&key(1)));
    assert_eq!(first.get_checked(&key(1)), ReadOutcome::Miss);
    first.flush().unwrap();

    let second = opened(&dir.0, ProcessAccess::Shard("7-2".to_owned()));
    assert!(second.contains(&key(1)), "another worker's shard is not seen before the merge");
    second.put(key(2), b"two".to_vec()).unwrap();
    second.put(key(3), b"three".to_vec()).unwrap();

    let (busy, owned) = PackfileStore::merge_now(&dir.0, "blobs", [3; 32]).unwrap();
    assert!(!owned, "a shard still written keeps the owner from merging");
    assert_eq!(busy.busy_shards, 1);
    drop((first, second));

    let (stats, owned) = PackfileStore::merge_now(&dir.0, "blobs", [3; 32]).unwrap();
    assert!(owned);
    assert_eq!(stats.merged_shards, 2);
    let expected = FILE_HEADER_LEN + record(3) + record(3) + DATA_RECORD_HEAD as u64 + record(5);
    assert_eq!(stats.data_bytes, expected, "the record two workers made is kept once");

    let reopened = opened(&dir.0, ProcessAccess::Owner);
    assert!(!reopened.is_read_only());
    assert_eq!(reopened.get(&key(1)), None);
    assert_eq!(reopened.get(&key(2)).as_deref(), Some(&b"two"[..]));
    assert_eq!(reopened.get(&key(3)).as_deref(), Some(&b"three"[..]));
    let mut names: Vec<String> =
        std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["blobs.data", "blobs.index", "blobs.lock"]);
}

#[test]
fn a_read_only_handle_never_takes_the_lock_nor_keeps_a_put() {
    let dir = TempDir::new("read-only");
    let reader = opened(&dir.0, ProcessAccess::ReadOnly);
    assert!(reader.is_read_only());
    assert!(!reader.try_put(key(1), Arc::from(&b"kept?"[..]), true));
    let owner = opened(&dir.0, ProcessAccess::Owner);
    assert!(!owner.is_read_only());
    owner.put(key(1), b"owned".to_vec()).unwrap();
    owner.flush().unwrap();
    assert_eq!(owner.locate(&key(1)), Some((5, payload_crc(b"owned"))));
    assert_eq!(reader.get(&key(1)), None, "a read-only handle serves what was on disk when it opened");
}

#[test]
fn a_pack_is_compacted_only_once_a_quarter_of_it_and_256_mib_are_dead() {
    assert!(!compaction_worth(0, 1 << 30));
    assert!(!compaction_worth(255 << 20, 300 << 20));
    assert!(compaction_worth(256 << 20, 1 << 30));
    assert!(!compaction_worth(256 << 20, (1 << 30) + 1));
    assert!(compaction_worth(4 << 30, 8 << 30));
}

#[test]
fn the_dead_bytes_count_what_was_replaced_or_deleted_and_a_tidy_leaves_a_small_pack() {
    let dir = TempDir::new("tidy");
    {
        let owner = opened(&dir.0, ProcessAccess::Owner);
        owner.put(key(1), vec![7u8; 1000]).unwrap();
        owner.put(key(2), b"kept".to_vec()).unwrap();
        owner.flush().unwrap();
        assert_eq!(owner.dead_bytes(), 0);
        owner.put(key(1), vec![8u8; 1000]).unwrap();
        owner.delete(key(1));
        owner.flush().unwrap();
        assert_eq!(owner.dead_bytes(), 2 * record(1000) + DATA_RECORD_HEAD as u64);
        assert!(!owner.worth_compacting());
    }
    let (_, owned, compacted) = PackfileStore::merge_and_tidy(&dir.0, "blobs", [3; 32], true).unwrap();
    assert!(owned && compacted.is_none());
    let reopened = opened(&dir.0, ProcessAccess::Owner);
    assert_eq!(reopened.get(&key(2)).as_deref(), Some(&b"kept"[..]));
    assert_eq!(reopened.get(&key(1)), None);
    let compacted = reopened.compact().unwrap();
    assert_eq!(compacted.live_entries, 1);
    assert_eq!(reopened.dead_bytes(), 0);
    assert_eq!(reopened.get(&key(2)).as_deref(), Some(&b"kept"[..]));
}
