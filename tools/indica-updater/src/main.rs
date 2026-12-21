//! Indica standalone updater.
//!
//! Embeds one update payload (zip with `update.json` and the changed files)
//! and applies it in place to an existing Indica install, keeping saves,
//! settings, cache, and trainer configuration untouched.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Cursor, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
const VERSION_FILE: &str = "indica-version.txt";

type Res<T> = Result<T, String>;

#[derive(Debug, Deserialize)]
struct Manifest {
    format: u32,
    version: String,
    build_id: String,
    #[serde(default)]
    created: String,
    files: Vec<FileEntry>,
}

#[derive(Debug, Deserialize)]
struct FileEntry {
    path: String,
    size: u64,
    sha256: String,
}

struct Payload {
    manifest: Manifest,
    files: Vec<(String, Vec<u8>)>,
}

#[derive(Serialize, Deserialize)]
struct BackupManifest {
    format: u32,
    target: String,
    from_version: Option<String>,
    to_version: String,
    build_id: String,
    created_utc: String,
    files: Vec<BackupFile>,
}

#[derive(Serialize, Deserialize)]
struct BackupFile {
    path: String,
    existed: bool,
    #[serde(default)]
    sha256: Option<String>,
}

#[derive(Default)]
struct Args {
    dir: Option<PathBuf>,
    yes: bool,
    force: bool,
    dry_run: bool,
    info: bool,
    no_pause: bool,
    no_launch: bool,
    rollback: Option<PathBuf>,
}

fn usage() -> &'static str {
    "Indica Update - in-place updater for private Indica builds

USAGE:
    Indica-Update-<version>.exe [--dir <Indica folder>] [--yes] [--dry-run]
    Indica-Update-<version>.exe --info
    Indica-Update-<version>.exe --rollback <backup folder> [--yes]

OPTIONS:
    --dir <folder>      Indica install folder (default: detected automatically)
    --yes, -y           Apply without prompting (no pause, no auto-launch)
    --dry-run           Verify payload and show what would be replaced
    --force             Re-apply even when the installed version is newer
    --info              Show the embedded update package and exit
    --no-launch         Do not offer to start Indica Launcher after updating
    --no-pause          Do not wait for Enter before closing
    --rollback <dir>    Restore files from a backup made by this updater
    --help, -h          Show this help

The updater replaces only the files in its embedded package. It never touches
data\\, cache\\, launcher configuration, saves, or Kerosene/ViceHook settings.
A backup of replaced files is written to <install>\\backups\\ before changes."
}

fn main() {
    let result = parse_args().and_then(run);
    if let Err(e) = result {
        eprintln!("\nError: {e}");
        if io::stdin().is_terminal() {
            eprintln!("Press Enter to close...");
            let mut line = String::new();
            let _ = io::stdin().read_line(&mut line);
        }
        std::process::exit(1);
    }
}

fn parse_args() -> Res<Args> {
    let mut args = Args::default();
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--dir" => {
                args.dir = Some(PathBuf::from(
                    it.next().ok_or("--dir needs a folder path")?,
                ));
            }
            "--rollback" => {
                args.rollback = Some(PathBuf::from(
                    it.next().ok_or("--rollback needs a backup folder path")?,
                ));
            }
            "--yes" | "-y" => args.yes = true,
            "--force" => args.force = true,
            "--dry-run" => args.dry_run = true,
            "--info" => args.info = true,
            "--no-pause" => args.no_pause = true,
            "--no-launch" => args.no_launch = true,
            "--help" | "-h" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument '{other}'\n\n{}", usage())),
        }
    }
    Ok(args)
}

fn run(args: Args) -> Res<()> {
    let interactive = !args.yes && io::stdin().is_terminal() && io::stdout().is_terminal();
    let result = run_inner(&args, interactive);
    if interactive && !args.no_pause {
        print!("\nPress Enter to close...");
        let _ = io::stdout().flush();
        let mut line = String::new();
        let _ = io::stdin().read_line(&mut line);
    }
    result
}

fn run_inner(args: &Args, interactive: bool) -> Res<()> {
    if let Some(backup) = &args.rollback {
        return rollback_update(backup, args, interactive);
    }

    let payload = load_payload()?;
    if args.info {
        print_info(&payload);
        return Ok(());
    }

    let dir = match &args.dir {
        Some(dir) => validate_dir(dir)?,
        None => locate_install(interactive)?,
    };

    let manifest = &payload.manifest;
    let installed = read_installed_version(&dir);
    if let (Some(cur), Some(new)) = (
        installed.as_deref().and_then(parse_version),
        parse_version(&manifest.version),
    ) {
        if cur > new && !args.force {
            return Err(format!(
                "installed version {} is newer than this updater ({}); pass --force to downgrade",
                installed.as_deref().unwrap_or(""),
                manifest.version
            ));
        }
        if cur == new && !args.force {
            let differing = differing_files(&dir, &payload.files);
            if differing.is_empty() {
                println!(
                    "Indica v{} is already installed at {} (all update files match).",
                    manifest.version,
                    dir.display()
                );
                return Ok(());
            }
            println!(
                "Indica v{} is installed at {}, but these files differ: {}",
                manifest.version,
                dir.display(),
                differing.join(", ")
            );
        }
    }

    println!();
    println!("  Indica Update");
    println!("  -------------");
    println!(
        "  Package : Indica v{} (build {})",
        manifest.version, manifest.build_id
    );
    println!("  Install : {}", dir.display());
    match &installed {
        Some(v) if v != &manifest.version => println!("  Version : v{v} -> v{}", manifest.version),
        Some(v) => println!("  Version : v{v} (re-apply)"),
        None => println!("  Version : (not recorded) -> v{}", manifest.version),
    }
    println!("  Files   :");
    for entry in &manifest.files {
        println!(
            "    {:<28} {:>12} bytes  {}",
            entry.path,
            entry.size,
            short_hash(&entry.sha256)
        );
    }
    println!(
        "  Kept    : data\\, cache\\, launcher settings, saves, Kerosene/ViceHook settings"
    );
    println!();

    check_dir_writable(&dir)?;
    let mut locked = locked_targets(&dir, &payload.files)?;
    if !locked.is_empty() {
        if !interactive {
            return Err(format!(
                "these files are in use: {} - close Indica Launcher and the game, then run the updater again",
                locked.join(", ")
            ));
        }
        loop {
            println!("In use: {}", locked.join(", "));
            print!(
                "Close Indica Launcher and the game, then press Enter to try again (or type q to cancel): "
            );
            let _ = io::stdout().flush();
            let mut line = String::new();
            if io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("update cancelled (no input)".into());
            }
            if matches!(
                line.trim().to_ascii_lowercase().as_str(),
                "q" | "quit" | "n" | "no"
            ) {
                return Err("update cancelled".into());
            }
            locked = locked_targets(&dir, &payload.files)?;
            if locked.is_empty() {
                break;
            }
        }
    }

    if args.dry_run {
        println!("Dry run complete: payload verified, no files changed.");
        return Ok(());
    }

    if !args.yes {
        if !interactive {
            return Err("no terminal to confirm the update; re-run with --yes".into());
        }
        if !confirm("Apply update? [Y/n] ")? {
            println!("Update cancelled.");
            return Ok(());
        }
    }

    let stamp = utc_stamp();
    let backup_dir = unique_backup_dir(&dir, &manifest.version, &stamp);
    let backup_files = backup_dir.join("files");
    fs::create_dir_all(&backup_files)
        .map_err(|e| format!("cannot create backup folder {}: {e}", backup_dir.display()))?;

    let mut backup_entries = Vec::new();
    for (rel, _) in &payload.files {
        let target = dir.join(rel);
        if target.is_file() {
            let data = fs::read(&target)
                .map_err(|e| format!("cannot read {} for backup: {e}", target.display()))?;
            let hash = sha256_hex(&data);
            let backup_path = backup_files.join(rel);
            if let Some(parent) = backup_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("cannot create backup folder {}: {e}", parent.display())
                })?;
            }
            fs::write(&backup_path, &data)
                .map_err(|e| format!("cannot write backup {}: {e}", backup_path.display()))?;
            backup_entries.push(BackupFile {
                path: rel.clone(),
                existed: true,
                sha256: Some(hash),
            });
        } else {
            backup_entries.push(BackupFile {
                path: rel.clone(),
                existed: false,
                sha256: None,
            });
        }
    }
    let backup_manifest = BackupManifest {
        format: 1,
        target: dir.to_string_lossy().into_owned(),
        from_version: installed.clone(),
        to_version: manifest.version.clone(),
        build_id: manifest.build_id.clone(),
        created_utc: stamp,
        files: backup_entries,
    };
    fs::write(
        backup_dir.join("backup.json"),
        serde_json::to_string_pretty(&backup_manifest)
            .map_err(|e| format!("cannot encode backup record: {e}"))?,
    )
    .map_err(|e| format!("cannot write backup record: {e}"))?;

    let apply_result = (|| -> Res<()> {
        for (rel, data) in &payload.files {
            write_payload_file(&dir, rel, data)?;
        }
        for (rel, data) in &payload.files {
            let target = dir.join(rel);
            let on_disk = fs::read(&target)
                .map_err(|e| format!("cannot verify {}: {e}", target.display()))?;
            if sha256_hex(&on_disk) != sha256_hex(data) {
                return Err(format!("verification failed after writing {rel}"));
            }
        }
        Ok(())
    })();

    if let Err(error) = apply_result {
        return match restore_from_backup(&backup_dir, &dir) {
            Ok(()) => Err(format!(
                "update failed: {error}; previous files restored from {}",
                backup_dir.display()
            )),
            Err(restore_error) => Err(format!(
                "update failed: {error}; rollback also failed: {restore_error} (backup kept at {})",
                backup_dir.display()
            )),
        };
    }

    println!(
        "Updated to Indica v{} (build {}).",
        manifest.version, manifest.build_id
    );
    println!("Data, cache, launcher settings, saves, and trainer settings were not touched.");
    println!("Backup of replaced files: {}", backup_dir.display());
    println!("Rollback if needed: this updater --rollback \"{}\"", backup_dir.display());

    if interactive && !args.no_launch && !args.yes && confirm("Launch Indica Launcher now? [Y/n] ")? {
        let launcher = dir.join("Indica Launcher.exe");
        match Command::new(&launcher).current_dir(&dir).spawn() {
            Ok(_) => println!("Launched Indica Launcher."),
            Err(e) => println!("Could not launch {}: {e}", launcher.display()),
        }
    }
    Ok(())
}

fn load_payload() -> Res<Payload> {
    let mut archive = ZipArchive::new(Cursor::new(PAYLOAD))
        .map_err(|e| format!("embedded update package is unreadable: {e}"))?;
    let manifest_text = {
        let mut entry = archive
            .by_name("update.json")
            .map_err(|e| format!("embedded update package has no update.json: {e}"))?;
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|e| format!("cannot read update.json: {e}"))?;
        text
    };
    let manifest: Manifest = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("update.json is invalid: {e}"))?;
    if manifest.format != 1 {
        return Err(format!("unsupported update package format {}", manifest.format));
    }
    if manifest.version.trim().is_empty() || manifest.build_id.trim().is_empty() {
        return Err("update package is missing its version or build id".into());
    }
    if manifest.files.is_empty() {
        return Err("update package lists no files".into());
    }

    let mut files = Vec::new();
    for entry in &manifest.files {
        validate_rel_path(&entry.path)?;
        if entry.path == "update.json" {
            return Err(format!("invalid payload file name '{}'", entry.path));
        }
        let mut zf = archive
            .by_name(&entry.path)
            .map_err(|_| format!("payload is missing '{}'", entry.path))?;
        let mut data = Vec::new();
        zf.read_to_end(&mut data)
            .map_err(|e| format!("cannot read '{}' from payload: {e}", entry.path))?;
        if data.len() as u64 != entry.size {
            return Err(format!(
                "payload size mismatch for '{}': expected {}, got {}",
                entry.path,
                entry.size,
                data.len()
            ));
        }
        let actual = sha256_hex(&data);
        if !actual.eq_ignore_ascii_case(&entry.sha256) {
            return Err(format!(
                "payload hash mismatch for '{}': expected {}, got {actual}",
                entry.path, entry.sha256
            ));
        }
        files.push((entry.path.clone(), data));
    }
    Ok(Payload { manifest, files })
}

fn print_info(payload: &Payload) {
    println!("Indica Update package");
    println!("  version  : {}", payload.manifest.version);
    println!("  build id : {}", payload.manifest.build_id);
    if !payload.manifest.created.is_empty() {
        println!("  created  : {}", payload.manifest.created);
    }
    println!("  files    :");
    for entry in &payload.manifest.files {
        println!(
            "    {:<28} {:>12} bytes  {}",
            entry.path, entry.size, entry.sha256
        );
    }
}

fn validate_rel_path(rel: &str) -> Res<()> {
    if rel.is_empty() || rel.contains('\0') || rel.contains(':') {
        return Err(format!("unsafe path in update package: '{rel}'"));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("absolute path in update package: '{rel}'"));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(format!("unsafe path in update package: '{rel}'"));
        }
    }
    Ok(())
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn short_hash(hash: &str) -> String {
    let mut prefix: String = hash.chars().take(12).collect();
    if hash.chars().count() > 12 {
        prefix.push_str("...");
    }
    prefix
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn read_installed_version(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(VERSION_FILE)).ok()?;
    let line = text.lines().next()?.trim().trim_start_matches('v');
    if line.is_empty() {
        None
    } else {
        Some(line.to_owned())
    }
}

fn is_install_dir(dir: &Path) -> bool {
    dir.join("indica.exe").is_file() && dir.join("Indica Launcher.exe").is_file()
}

fn validate_dir(dir: &Path) -> Res<PathBuf> {
    let dir = normalize_dir(dir);
    if !dir.is_dir() {
        return Err(format!("'{}' is not a folder", dir.display()));
    }
    if !is_install_dir(&dir) {
        return Err(format!(
            "'{}' does not look like an Indica install (expected indica.exe and Indica Launcher.exe)",
            dir.display()
        ));
    }
    Ok(dir)
}

fn normalize_dir(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if path.is_file() && name.eq_ignore_ascii_case("indica.exe") {
        if let Some(parent) = path.parent() {
            return parent.to_path_buf();
        }
    }
    path.to_path_buf()
}

fn candidate_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut add = |path: PathBuf| {
        let text = path.to_string_lossy().to_ascii_lowercase();
        if !text.is_empty() && !out.iter().any(|p: &PathBuf| p.to_string_lossy().to_ascii_lowercase() == text) {
            out.push(path);
        }
    };
    if let Some(value) = env::var_os("INDICA_DIR") {
        if !value.is_empty() {
            add(PathBuf::from(value));
        }
    }
    if let Some(appdata) = env::var_os("APPDATA") {
        let config = PathBuf::from(appdata)
            .join("com.poeticinsanity.indica")
            .join("launcher-config.json");
        if let Some(dir) = install_from_launcher_config(&config) {
            add(dir);
        }
    }
    for key in [
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Indica",
        r"HKCU\Software\Indica",
    ] {
        for value in ["InstallLocation", "InstallDir"] {
            if let Some(dir) = reg_query(key, value) {
                add(PathBuf::from(dir));
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        add(cwd);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            add(parent.to_path_buf());
        }
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        add(PathBuf::from(local).join("Indica"));
    }
    out
}

fn install_from_launcher_config(path: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let larp = value.pointer("/paths/larpExe")?.as_str()?;
    let exe = Path::new(larp);
    Some(exe.parent()?.to_path_buf())
}

fn reg_query(key: &str, value: &str) -> Option<String> {
    let output = Command::new("reg")
        .args(["query", key, "/v", value])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("REG_SZ") {
            let found = rest.trim();
            if !found.is_empty() {
                return Some(found.to_owned());
            }
        }
    }
    None
}

fn locate_install(interactive: bool) -> Res<PathBuf> {
    if let Some(dir) = candidate_dirs().into_iter().find(|dir| is_install_dir(dir)) {
        return Ok(dir);
    }
    if interactive {
        loop {
            print!("Enter your Indica install folder (or press Enter to cancel): ");
            let _ = io::stdout().flush();
            let mut line = String::new();
            if io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("update cancelled (no input)".into());
            }
            let text = line.trim().trim_matches('"');
            if text.is_empty() {
                return Err("update cancelled".into());
            }
            let dir = normalize_dir(Path::new(text));
            if is_install_dir(&dir) {
                return Ok(dir);
            }
            println!("That folder does not contain indica.exe and Indica Launcher.exe.");
        }
    }
    Err("could not find an Indica install automatically; pass --dir <Indica folder>".into())
}

fn differing_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Vec<String> {
    let mut differing = Vec::new();
    for (rel, data) in files {
        let target = dir.join(rel);
        match fs::read(&target) {
            Ok(on_disk) if sha256_hex(&on_disk) == sha256_hex(data) => {}
            _ => differing.push(rel.clone()),
        }
    }
    differing
}

fn check_dir_writable(dir: &Path) -> Res<()> {
    let probe = dir.join(format!(".indica-update-probe-{}", std::process::id()));
    fs::write(&probe, b"").map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

fn locked_targets(dir: &Path, files: &[(String, Vec<u8>)]) -> Res<Vec<String>> {
    let mut locked = Vec::new();
    for (rel, _) in files {
        let target = dir.join(rel);
        if target.is_file() && OpenOptions::new().write(true).open(&target).is_err() {
            locked.push(rel.clone());
        }
    }
    Ok(locked)
}

fn write_atomic(target: &Path, data: &[u8]) -> Res<()> {
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("invalid target path {}", target.display()))?;
    let tmp = target.with_file_name(format!("{name}.indica-update.tmp"));
    fs::write(&tmp, data).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    if target.exists() {
        if let Err(e) = fs::remove_file(target) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("cannot replace {}: {e}", target.display()));
        }
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot move update into {}: {e}", target.display()));
    }
    Ok(())
}

fn write_payload_file(dir: &Path, rel: &str, data: &[u8]) -> Res<()> {
    validate_rel_path(rel)?;
    let target = dir.join(rel);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
    }
    write_atomic(&target, data)
}

fn unique_backup_dir(dir: &Path, version: &str, stamp: &str) -> PathBuf {
    let backups = dir.join("backups");
    let first = backups.join(format!("update-{version}-{stamp}"));
    if !first.exists() {
        return first;
    }
    for n in 2..1000 {
        let candidate = backups.join(format!("update-{version}-{stamp}-{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

fn restore_from_backup(backup_dir: &Path, target_dir: &Path) -> Res<()> {
    let text = fs::read_to_string(backup_dir.join("backup.json"))
        .map_err(|e| format!("cannot read backup record: {e}"))?;
    let backup: BackupManifest =
        serde_json::from_str(&text).map_err(|e| format!("backup record is invalid: {e}"))?;
    if backup.format != 1 {
        return Err(format!("unsupported backup format {}", backup.format));
    }
    for file in &backup.files {
        validate_rel_path(&file.path)?;
        let target = target_dir.join(&file.path);
        if file.existed {
            let saved = backup_dir.join("files").join(&file.path);
            let data = fs::read(&saved)
                .map_err(|e| format!("cannot read backup {}: {e}", saved.display()))?;
            if let Some(expected) = &file.sha256 {
                if !sha256_hex(&data).eq_ignore_ascii_case(expected) {
                    return Err(format!("backup file '{}' failed verification", file.path));
                }
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create folder {}: {e}", parent.display()))?;
            }
            write_atomic(&target, &data)?;
        } else if target.exists() {
            fs::remove_file(&target)
                .map_err(|e| format!("cannot remove {}: {e}", target.display()))?;
        }
    }
    Ok(())
}

fn rollback_update(backup_dir: &Path, args: &Args, interactive: bool) -> Res<()> {
    let backup_dir = normalize_dir(backup_dir);
    let text = fs::read_to_string(backup_dir.join("backup.json"))
        .map_err(|e| format!("cannot read backup record in {}: {e}", backup_dir.display()))?;
    let backup: BackupManifest =
        serde_json::from_str(&text).map_err(|e| format!("backup record is invalid: {e}"))?;
    if backup.format != 1 {
        return Err(format!("unsupported backup format {}", backup.format));
    }
    let dir = match &args.dir {
        Some(dir) => validate_dir(dir)?,
        None => PathBuf::from(&backup.target),
    };
    if !dir.is_dir() {
        return Err(format!("rollback target '{}' is not a folder", dir.display()));
    }
    println!();
    println!("  Indica Update - Rollback");
    println!("  ------------------------");
    println!("  Backup  : {}", backup_dir.display());
    println!("  Install : {}", dir.display());
    println!(
        "  Version : v{} -> {}",
        backup.to_version,
        backup.from_version.as_deref().unwrap_or("previous files")
    );
    println!("  Files   :");
    for file in &backup.files {
        println!(
            "    {:<28} {}",
            file.path,
            if file.existed { "restore from backup" } else { "remove (was not present)" }
        );
    }
    println!();

    let placeholders: Vec<(String, Vec<u8>)> = backup
        .files
        .iter()
        .filter(|f| f.existed)
        .map(|f| (f.path.clone(), Vec::new()))
        .collect();
    check_dir_writable(&dir)?;
    let mut locked = locked_targets(&dir, &placeholders)?;
    if !locked.is_empty() {
        if !interactive {
            return Err(format!(
                "these files are in use: {} - close Indica Launcher and the game, then run the updater again",
                locked.join(", ")
            ));
        }
        loop {
            println!("In use: {}", locked.join(", "));
            print!(
                "Close Indica Launcher and the game, then press Enter to try again (or type q to cancel): "
            );
            let _ = io::stdout().flush();
            let mut line = String::new();
            if io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("rollback cancelled (no input)".into());
            }
            if matches!(
                line.trim().to_ascii_lowercase().as_str(),
                "q" | "quit" | "n" | "no"
            ) {
                return Err("rollback cancelled".into());
            }
            locked = locked_targets(&dir, &placeholders)?;
            if locked.is_empty() {
                break;
            }
        }
    }
    if args.dry_run {
        println!("Dry run complete: no files changed.");
        return Ok(());
    }
    if !args.yes {
        if !interactive {
            return Err("no terminal to confirm the rollback; re-run with --yes".into());
        }
        if !confirm("Roll back these files? [Y/n] ")? {
            println!("Rollback cancelled.");
            return Ok(());
        }
    }
    restore_from_backup(&backup_dir, &dir)?;
    println!("Rollback complete. Start Indica Launcher to use the restored files.");
    Ok(())
}

fn confirm(prompt: &str) -> Res<bool> {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Ok(false);
    }
    let answer = line.trim().to_ascii_lowercase();
    Ok(answer.is_empty() || answer == "y" || answer == "yes")
}

fn utc_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}
