// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SWITCH: &str = "COROQ_SAVE_SNAPSHOTS";
const KEEP: usize = 8;
const DEFAULT_MINUTES: u64 = 15;
const MOST_BYTES: u64 = 512 << 20;

static COMMITS: AtomicU64 = AtomicU64::new(0);
static COPIED: AtomicU64 = AtomicU64::new(0);
static PLACES: OnceLock<Option<Places>> = OnceLock::new();

struct Places {
    saves: PathBuf,
    into: PathBuf,
    at_exit: bool,
}

pub(super) fn committed() {
    COMMITS.fetch_add(1, Relaxed);
}

fn interval(value: Option<&str>) -> Option<Duration> {
    let minutes = match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None => DEFAULT_MINUTES,
        Some("" | "0" | "off" | "false" | "no") => return None,
        Some(v) => match v.parse::<u64>() {
            Ok(n) => n.clamp(1, 24 * 60),
            Err(_) => {
                tracing::warn!(value = v, "{SWITCH} is not a number of minutes, using {DEFAULT_MINUTES}");
                DEFAULT_MINUTES
            }
        },
    };
    Some(Duration::from_secs(minutes * 60))
}

fn folder(saves: &Path) -> Option<PathBuf> {
    let title = saves.parent()?;
    let data = title.parent()?;
    let name = data.file_name()?.to_string_lossy().into_owned();
    Some(data.with_file_name(format!("{name}-save-copies")).join(title.file_name()?))
}

fn launcher_keeps_a_copy(launcher: Option<&str>, history: Option<&str>) -> bool {
    launcher.is_some_and(|v| v.trim() == "1") && history.is_none_or(|v| v.trim() != "0")
}

pub(super) fn start(saves: &Path) {
    let mut every = None;
    let places = PLACES.get_or_init(|| {
        let Some(minutes) = interval(std::env::var(SWITCH).ok().as_deref()) else {
            tracing::info!("game save: timed copies of the saves are off ({SWITCH}=0)");
            return None;
        };
        let Some(into) = folder(saves) else {
            tracing::info!(saves = %saves.display(), "game save: timed copies of the saves are off (no folder beside the data folder)");
            return None;
        };
        every = Some(minutes);
        let launcher = std::env::var("COROQ_LAUNCHER").ok();
        let history = std::env::var("COROQ_SAVE_HISTORY").ok();
        let at_exit = !launcher_keeps_a_copy(launcher.as_deref(), history.as_deref());
        Some(Places { saves: saves.to_owned(), into, at_exit })
    });
    let (Some(every), Some(places)) = (every, places.as_ref()) else {
        return;
    };
    let spawned = std::thread::Builder::new().name("coroq-save-copies".into()).spawn(move || {
        loop {
            std::thread::sleep(every);
            let _saves = super::lock_storage();
            take(places);
        }
    });
    match spawned {
        Ok(_) => tracing::info!(
            minutes = every.as_secs() / 60,
            keep = KEEP,
            at_exit = places.at_exit,
            into = %places.into.display(),
            "game save: timed copies of the saves after the title saved ({SWITCH})"
        ),
        Err(e) => tracing::warn!(error = %e, "game save: timed copies of the saves could not start"),
    }
}

pub(super) fn on_exit() {
    if let Some(Some(places)) = PLACES.get()
        && places.at_exit
    {
        let _saves = super::lock_storage();
        take(places);
    }
}

fn take(places: &Places) {
    let commits = COMMITS.load(Relaxed);
    if commits == COPIED.load(Relaxed) {
        return;
    }
    match copy(&places.saves, &places.into, &stamp(SystemTime::now())) {
        Ok(Some(to)) => {
            COPIED.store(commits, Relaxed);
            tracing::info!(to = %to.display(), "game save: the saves copied");
        }
        Ok(None) => COPIED.store(commits, Relaxed),
        Err(e) => {
            static REPORTED: AtomicBool = AtomicBool::new(false);
            if !REPORTED.swap(true, Relaxed) {
                tracing::warn!(error = %e, os_error = ?e.raw_os_error(), "game save: a timed copy of the saves failed");
            }
        }
    }
}

fn stamp(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}_{:02}-{:02}-{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

fn copy(saves: &Path, into: &Path, name: &str) -> std::io::Result<Option<PathBuf>> {
    let Some(bytes) = size(saves)? else { return Ok(None) };
    if bytes == 0 || bytes > MOST_BYTES {
        return Ok(None);
    }
    std::fs::create_dir_all(into)?;
    let to = into.join(name);
    if to.exists() {
        return Ok(None);
    }
    let staged = into.join(format!("{name}.part"));
    if staged.exists() {
        std::fs::remove_dir_all(&staged)?;
    }
    if let Err(e) = copy_tree(saves, &staged).and_then(|()| std::fs::rename(&staged, &to)) {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    prune(into)?;
    Ok(Some(to))
}

fn passing(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "new" || e == "gone")
}

fn size(dir: &Path) -> std::io::Result<Option<u64>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut total = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !passing(&entry.path()) {
                total += size(&entry.path())?.unwrap_or(0);
            }
        } else if kind.is_file() {
            total += entry.metadata()?.len();
        }
    }
    Ok(Some(total))
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            if !passing(&src) {
                copy_tree(&src, &dst)?;
            }
        } else if kind.is_file() {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn prune(into: &Path) -> std::io::Result<()> {
    let mut copies: Vec<PathBuf> = std::fs::read_dir(into)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.extension().is_none_or(|e| e != "part"))
        .collect();
    copies.sort();
    let surplus = copies.len().saturating_sub(KEEP);
    for old in &copies[..surplus] {
        std::fs::remove_dir_all(old)?;
    }
    Ok(())
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_interval_is_on_by_default_and_off_only_when_asked() {
        assert_eq!(interval(None), Some(Duration::from_secs(15 * 60)));
        assert_eq!(interval(Some("5")), Some(Duration::from_secs(5 * 60)));
        assert_eq!(interval(Some("99999")), Some(Duration::from_secs(24 * 3600)));
        assert_eq!(interval(Some("soon")), Some(Duration::from_secs(15 * 60)));
        for off in ["0", "off", "OFF", "false", "no", ""] {
            assert_eq!(interval(Some(off)), None, "{off}");
        }
    }

    #[test]
    fn stamps_read_as_utc_dates_and_sort_in_time() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01_00-00-00Z");
        let at = UNIX_EPOCH + Duration::from_secs(1_797_691_800);
        assert_eq!(stamp(at), "2026-12-19_14-50-00Z");
        assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(951_782_400)), "2000-02-29_00-00-00Z");
        assert!(stamp(at) < stamp(at + Duration::from_secs(1)));
    }

    #[test]
    fn copies_go_beside_the_data_folder_and_the_launcher_keeps_the_exit_one() {
        let saves = Path::new(r"C:\Users\p\AppData\Local\Indica\data\7952987A\saves");
        assert_eq!(folder(saves).unwrap(), Path::new(r"C:\Users\p\AppData\Local\Indica\data-save-copies\7952987A"));
        assert_eq!(folder(Path::new(r"C:\saves")), None);
        assert!(launcher_keeps_a_copy(Some("1"), None));
        assert!(!launcher_keeps_a_copy(Some("1"), Some("0")));
        assert!(!launcher_keeps_a_copy(None, None));
    }

    #[test]
    fn copies_leave_updates_in_progress_out_and_keep_the_newest() {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("coroq-save-copies-{}-{unique}", std::process::id()));
        let saves = root.join("saves");
        fs::create_dir_all(saves.join("user/slot/v3")).unwrap();
        fs::create_dir_all(saves.join("user/slot/v4.new")).unwrap();
        fs::create_dir_all(saves.join("user/old.gone")).unwrap();
        fs::write(saves.join("user/slot/v3/0"), b"saved").unwrap();
        fs::write(saves.join("user/slot/v4.new/0"), b"half").unwrap();
        fs::write(saves.join("user/old.gone/0"), b"gone").unwrap();
        let into = root.join("copies");

        let to = copy(&saves, &into, "2026-12-19_00-00-00Z").unwrap().unwrap();
        assert_eq!(fs::read(to.join("user/slot/v3/0")).unwrap(), b"saved");
        assert!(!to.join("user/slot/v4.new").exists());
        assert!(!to.join("user/old.gone").exists());

        for i in 1..=KEEP + 2 {
            copy(&saves, &into, &format!("2026-12-19_00-00-{i:02}Z")).unwrap();
        }
        let mut left: Vec<_> = fs::read_dir(&into).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left.len(), KEEP);
        assert_eq!(left[0], "2026-12-19_00-00-03Z");

        assert_eq!(copy(&root.join("absent"), &into, "x").unwrap(), None);
        fs::remove_dir_all(root).unwrap();
    }
}
