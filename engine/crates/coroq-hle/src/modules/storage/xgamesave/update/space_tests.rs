// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Source, manifest, stage_kept};
use std::path::Path;

#[test]
fn copies_of_unlinked_blobs_are_checked_for_room_before_any_is_written() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("coroq-save-room-{}-{unique}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let old = root.join("old");
    std::fs::write(&old, b"keep").unwrap();
    let blobs = [
        ("new", Source::Data(b"123")),
        ("first copy", Source::Kept(old.clone())),
        ("linked", Source::Kept(old.clone())),
        ("second copy", Source::Kept(old.clone())),
    ];
    let manifest_len = manifest("slot", "", &["new", "first copy", "linked", "second copy"]).len();
    let link = |_: &Path, to: &Path| {
        if to.ends_with("2") {
            std::fs::File::create_new(to).map(drop)
        } else {
            Err(std::io::ErrorKind::Unsupported.into())
        }
    };
    let needed = manifest_len as u64 + 3 + 4 + 4;

    let staged = root.join("too-small");
    std::fs::create_dir(&staged).unwrap();
    let error = stage_kept(&staged, &blobs, manifest_len, link, |_| Some(needed - 1)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
    assert!(!staged.join("1").exists() && !staged.join("3").exists());
    assert_eq!(std::fs::read(&old).unwrap(), b"keep");

    let staged = root.join("fits");
    std::fs::create_dir(&staged).unwrap();
    stage_kept(&staged, &blobs, manifest_len, link, |_| Some(needed)).unwrap();
    assert_eq!(std::fs::metadata(staged.join("2")).unwrap().len(), 0);
    for i in [1, 3] {
        assert_eq!(std::fs::read(staged.join(i.to_string())).unwrap(), b"keep");
    }

    let staged = root.join("unknown");
    std::fs::create_dir(&staged).unwrap();
    stage_kept(&staged, &blobs, manifest_len, |_, _| Err(std::io::ErrorKind::CrossesDevices.into()), |_| None).unwrap();
    for i in [1, 2, 3] {
        assert_eq!(std::fs::read(staged.join(i.to_string())).unwrap(), b"keep");
    }
    assert_eq!(std::fs::read(&old).unwrap(), b"keep");
    std::fs::remove_dir_all(root).unwrap();
}
