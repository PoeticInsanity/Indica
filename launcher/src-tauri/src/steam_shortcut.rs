//! Windows Steam shortcut for the game: reuses the existing "Grand Theft Auto VI"
//! non-Steam entry (appid 3566208421 and its grid art) but points it at this
//! installation's quick-play launcher. Steam must be closed while `shortcuts.vdf`
//! is written; the caller can opt in to closing and reopening it automatically.
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, async_runtime};

use crate::{
    Launcher, Reply, begin_operation,
    config::Config,
    reply,
    shortcut::{Outcome, launcher_path},
};

pub(crate) const APP_ID: u32 = 3_566_208_421;
pub(crate) const APP_NAME: &str = "Grand Theft Auto VI";
pub(crate) const LAUNCH_OPTIONS: &str = "--play";

/// Total time one shortcut operation may wait for optional artwork downloads.
const ART_DOWNLOAD_BUDGET: Duration = Duration::from_secs(20);
/// Cap each connection attempt; also limited by the remaining total budget.
const ART_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// One official Steam grid artwork asset. The bytes are downloaded on demand
/// and checked against the exact pinned size and SHA-256 before use; the
/// artwork is no longer embedded in the launcher executable.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GridFile {
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

/// Original artwork quality and animation are preserved: these are the exact
/// files tracked in the Indica repository under `launcher/src-tauri/resources/steam-grid`.
/// The release tag is immutable; this URL becomes available once the final
/// source commit is published to its source branch and tagged `v0.2.0-exp.4`.
/// Verification uses the pinned hash, so altered or partial downloads are
/// never written to the cache or Steam's grid folder.
pub(crate) const GRID_BASE_URL: &str =
    "https://raw.githubusercontent.com/PoeticInsanity/Indica/v0.2.0-exp.4/launcher/src-tauri/resources/steam-grid";

pub(crate) const GRID_FILES: &[GridFile] = &[
    GridFile {
        name: "3566208421.jpg",
        size: 3_532_188,
        sha256: "a036f43c1a5da73634e91b7b160406f86fe43bfadde33f294c5c0c702c802b26",
    },
    GridFile {
        name: "3566208421_hero.png",
        size: 35_501_816,
        sha256: "2f50d643de8c507ead39f69e73e335b940b15969e13b510e59013bfc76b70ec8",
    },
    GridFile {
        name: "3566208421_icon.png",
        size: 24_279,
        sha256: "ca03776f710d21ddea3c599ba5f5b1d56471736370ec4b1e992eb57ee546dacb",
    },
    GridFile {
        name: "3566208421_logo.png",
        size: 47_299,
        sha256: "6b1f6822c8d2997a983806f79a2cd2e93a432668ea84b34bd323ffeb1f28914a",
    },
    GridFile {
        name: "3566208421p.png",
        size: 778_053,
        sha256: "1ac8f0630ed935a1be6eada2864ed60b11fc964d0c95997812c0894f01316f46",
    },
];

/// What happened when optional Steam artwork was prepared for the shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ArtworkStatus {
    /// At least one missing artwork file was installed and none were skipped.
    Installed,
    /// Every target grid file already existed (custom or previous art kept).
    Kept,
    /// Some missing artwork was not installed (offline, slow or failed).
    Skipped,
}

/// Result of creating/updating a Steam shortcut, including optional artwork.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateSteamShortcutResult {
    outcome: Outcome,
    artwork: ArtworkStatus,
}

/// Where official Steam artwork comes from and where verified downloads are cached.
pub(crate) struct SteamArt<'a> {
    pub files: &'a [GridFile],
    pub base_url: &'a str,
    pub cache_dir: &'a Path,
    pub download_budget: Duration,
}

impl<'a> SteamArt<'a> {
    pub(crate) fn production(cache_dir: &'a Path) -> Self {
        Self {
            files: GRID_FILES,
            base_url: GRID_BASE_URL,
            cache_dir,
            download_budget: ART_DOWNLOAD_BUDGET,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ArtTally {
    installed: usize,
    skipped: usize,
    network_failed: bool,
}

impl ArtTally {
    fn status(self) -> ArtworkStatus {
        if self.skipped > 0 {
            ArtworkStatus::Skipped
        } else if self.installed > 0 {
            ArtworkStatus::Installed
        } else {
            ArtworkStatus::Kept
        }
    }

    fn add(&mut self, other: ArtTally) {
        self.installed += other.installed;
        self.skipped += other.skipped;
        self.network_failed |= other.network_failed;
    }
}

fn art_bytes_valid(bytes: &[u8], file: &GridFile) -> bool {
    bytes.len() as u64 == file.size
        && hex::encode(Sha256::digest(bytes)).eq_ignore_ascii_case(file.sha256)
}

fn read_cached_art(cache_dir: &Path, file: &GridFile) -> Option<Vec<u8>> {
    let path = cache_dir.join(file.name);
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() != file.size {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    art_bytes_valid(&bytes, file).then_some(bytes)
}

fn download_art(
    client: &reqwest::blocking::Client,
    url: &str,
    file: &GridFile,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let mut response = client
        .get(url)
        .timeout(timeout)
        .send()
        .with_context(|| format!("downloading Steam artwork {}", file.name))?;
    ensure!(
        response.status().is_success(),
        "Steam artwork {} returned HTTP {}",
        file.name,
        response.status()
    );
    if let Some(length) = response.content_length() {
        ensure!(
            length == file.size,
            "Steam artwork {} size mismatch ({length} bytes, expected {})",
            file.name,
            file.size
        );
    }
    let mut bytes = Vec::with_capacity(file.size as usize);
    response
        .by_ref()
        .take(file.size + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("reading Steam artwork {}", file.name))?;
    ensure!(
        bytes.len() as u64 == file.size,
        "Steam artwork {} size mismatch ({} bytes, expected {})",
        file.name,
        bytes.len(),
        file.size
    );
    ensure!(
        art_bytes_valid(&bytes, file),
        "Steam artwork {} SHA-256 mismatch",
        file.name
    );
    Ok(bytes)
}

fn cache_art(art: &SteamArt<'_>, file: &GridFile, bytes: &[u8]) {
    if let Err(error) = crate::settings::atomic_write(&art.cache_dir.join(file.name), bytes) {
        eprintln!("Steam artwork cache write failed for {}: {error}", file.name);
    }
}

fn install_art_file(
    target: &Path,
    file: &GridFile,
    bytes: &[u8],
    tally: &mut ArtTally,
) {
    match write_new_art(target, bytes) {
        Ok(true) => tally.installed += 1,
        Ok(false) => {} // appeared concurrently; never overwrite it
        Err(error) => {
            eprintln!("Could not write Steam artwork {}: {error}", file.name);
            tally.skipped += 1;
        }
    }
}

/// Create a grid file only when absent. Existing files are always left alone,
/// so custom Steam artwork is never overwritten.
fn write_new_art(target: &Path, bytes: &[u8]) -> Result<bool> {
    match fs::OpenOptions::new().write(true).create_new(true).open(target) {
        Ok(mut file) => {
            if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(target);
                return Err(error).with_context(|| format!("Writing {}", target.display()));
            }
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error).with_context(|| format!("Creating {}", target.display())),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Map(Vec<Field>),
    String(Vec<u8>),
    Int32(i32),
    Float32([u8; 4]),
    Pointer([u8; 4]),
    Wide(Vec<u16>),
    Color([u8; 4]),
    UInt64([u8; 8]),
    Int64([u8; 8]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    key: Vec<u8>,
    value: Value,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .context("shortcuts.vdf is truncated")?;
        ensure!(end <= self.data.len(), "shortcuts.vdf is truncated");
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn cstr(&mut self) -> Result<&'a [u8]> {
        let rest = &self.data[self.pos..];
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .context("shortcuts.vdf has an unterminated string")?;
        let value = &rest[..len];
        self.pos += len + 1;
        Ok(value)
    }

    fn parse_root(&mut self) -> Result<(Vec<u8>, Vec<Field>, usize)> {
        ensure!(self.take(1)?[0] == 0x00, "Unsupported shortcuts.vdf header");
        let key = self.cstr()?.to_vec();
        ensure!(key == b"shortcuts", "Unsupported shortcuts.vdf root");
        let fields = self.parse_map_body()?;
        let mut trailers = 0;
        while self.pos < self.data.len() {
            ensure!(
                self.take(1)?[0] == 0x08,
                "Unsupported shortcuts.vdf trailer"
            );
            trailers += 1;
        }
        ensure!(trailers > 0, "shortcuts.vdf is missing its terminator");
        Ok((key, fields, trailers))
    }

    fn parse_map_body(&mut self) -> Result<Vec<Field>> {
        let mut fields = Vec::new();
        loop {
            let kind = self.take(1)?[0];
            if kind == 0x08 {
                return Ok(fields);
            }
            fields.push(self.parse_field(kind)?);
        }
    }

    fn parse_field(&mut self, kind: u8) -> Result<Field> {
        let key = self.cstr()?.to_vec();
        let value = match kind {
            0x00 => Value::Map(self.parse_map_body()?),
            0x01 => Value::String(self.cstr()?.to_vec()),
            0x02 => Value::Int32(i32::from_le_bytes(self.take(4)?.try_into().unwrap())),
            0x03 => Value::Float32(self.take(4)?.try_into().unwrap()),
            0x04 => Value::Pointer(self.take(4)?.try_into().unwrap()),
            0x05 => {
                let mut units = Vec::new();
                loop {
                    let unit = u16::from_le_bytes(self.take(2)?.try_into().unwrap());
                    if unit == 0 {
                        break;
                    }
                    units.push(unit);
                }
                Value::Wide(units)
            }
            0x06 => Value::Color(self.take(4)?.try_into().unwrap()),
            0x07 => Value::UInt64(self.take(8)?.try_into().unwrap()),
            0x0a => Value::Int64(self.take(8)?.try_into().unwrap()),
            other => bail!("Unsupported shortcuts.vdf field type {other:#04x}"),
        };
        Ok(Field { key, value })
    }
}

fn encode_field(out: &mut Vec<u8>, field: &Field) {
    match &field.value {
        Value::Map(children) => {
            out.push(0x00);
            out.extend_from_slice(&field.key);
            out.push(0);
            for child in children {
                encode_field(out, child);
            }
            out.push(0x08);
        }
        Value::String(bytes) => {
            out.push(0x01);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(bytes);
            out.push(0);
        }
        Value::Int32(value) => {
            out.push(0x02);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::Float32(raw) => {
            out.push(0x03);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(raw);
        }
        Value::Pointer(raw) => {
            out.push(0x04);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(raw);
        }
        Value::Wide(units) => {
            out.push(0x05);
            out.extend_from_slice(&field.key);
            out.push(0);
            for unit in units {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out.extend_from_slice(&[0, 0]);
        }
        Value::Color(raw) => {
            out.push(0x06);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(raw);
        }
        Value::UInt64(raw) => {
            out.push(0x07);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(raw);
        }
        Value::Int64(raw) => {
            out.push(0x0a);
            out.extend_from_slice(&field.key);
            out.push(0);
            out.extend_from_slice(raw);
        }
    }
}

fn encode(root_key: &[u8], entries: &[Field], trailers: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(0x00);
    out.extend_from_slice(root_key);
    out.push(0);
    for entry in entries {
        encode_field(&mut out, entry);
    }
    out.push(0x08);
    out.extend(std::iter::repeat_n(0x08, trailers));
    out
}

fn string_field(key: &str, value: impl AsRef<[u8]>) -> Field {
    Field {
        key: key.as_bytes().to_vec(),
        value: Value::String(value.as_ref().to_vec()),
    }
}

fn int_field(key: &str, value: i32) -> Field {
    Field {
        key: key.as_bytes().to_vec(),
        value: Value::Int32(value),
    }
}

fn field_index(fields: &[Field], key: &str) -> Option<usize> {
    fields.iter().position(|field| field.key == key.as_bytes())
}

fn string_value(fields: &[Field], key: &str) -> Option<String> {
    match &fields[field_index(fields, key)?].value {
        Value::String(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

fn entry_appid(fields: &[Field]) -> Option<u32> {
    match &fields[field_index(fields, "appid")?].value {
        Value::Int32(value) => Some(*value as u32),
        _ => None,
    }
}

fn set_string(fields: &mut Vec<Field>, key: &str, value: impl AsRef<[u8]>) {
    let value = Value::String(value.as_ref().to_vec());
    match field_index(fields, key) {
        Some(index) => fields[index].value = value,
        None => fields.push(Field {
            key: key.as_bytes().to_vec(),
            value,
        }),
    }
}

fn set_int(fields: &mut Vec<Field>, key: &str, value: i32) {
    match field_index(fields, key) {
        Some(index) => fields[index].value = Value::Int32(value),
        None => fields.push(int_field(key, value)),
    }
}

fn entry_map(field: &Field) -> Option<&[Field]> {
    match &field.value {
        Value::Map(fields) => Some(fields),
        _ => None,
    }
}

fn entry_map_mut(field: &mut Field) -> Option<&mut Vec<Field>> {
    match &mut field.value {
        Value::Map(fields) => Some(fields),
        _ => None,
    }
}

/// Quotes a path the way Steam stores `Exe` and `StartDir`.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn apply_entry(fields: &mut Vec<Field>, exe: &Path, icon: &str) {
    let dir = exe.parent().map(quoted).unwrap_or_default();
    set_string(fields, "AppName", APP_NAME);
    set_string(fields, "Exe", quoted(exe));
    set_string(fields, "StartDir", dir);
    set_string(fields, "icon", icon);
    set_string(fields, "LaunchOptions", LAUNCH_OPTIONS);
    set_int(fields, "IsHidden", 0);
    set_int(fields, "AllowDesktopConfig", 1);
    set_int(fields, "AllowOverlay", 1);
}

fn new_entry(index: usize, exe: &Path, icon: &str) -> Field {
    let dir = exe.parent().map(quoted).unwrap_or_default();
    let mut fields = vec![
        int_field("appid", APP_ID as i32),
        string_field("AppName", APP_NAME),
        string_field("Exe", quoted(exe)),
        string_field("StartDir", dir),
        string_field("icon", icon),
        string_field("ShortcutPath", ""),
        string_field("LaunchOptions", LAUNCH_OPTIONS),
        int_field("IsHidden", 0),
        int_field("AllowDesktopConfig", 1),
        int_field("AllowOverlay", 1),
        int_field("OpenVR", 0),
        int_field("Devkit", 0),
        string_field("DevkitGameID", ""),
        int_field("DevkitOverrideAppID", 0),
        int_field("LastPlayTime", 0),
        string_field("FlatpakAppID", ""),
        string_field("sortas", ""),
    ];
    fields.push(Field {
        key: b"tags".to_vec(),
        value: Value::Map(Vec::new()),
    });
    Field {
        key: index.to_string().into_bytes(),
        value: Value::Map(fields),
    }
}

fn next_entry_index(entries: &[Field]) -> usize {
    entries
        .iter()
        .filter_map(|field| std::str::from_utf8(&field.key).ok()?.parse::<usize>().ok())
        .max()
        .map_or(0, |max| max + 1)
}

fn parse_existing(data: &[u8]) -> Result<Parsed> {
    let mut reader = Reader { data, pos: 0 };
    let (key, entries, trailers) = reader.parse_root()?;
    Ok(Parsed {
        key,
        entries,
        trailers,
    })
}

struct Parsed {
    key: Vec<u8>,
    entries: Vec<Field>,
    trailers: usize,
}

impl Parsed {
    fn add(&mut self, exe: &Path, icon: &str) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|field| entry_map(field).and_then(entry_appid) == Some(APP_ID))
        {
            if let Some(fields) = entry_map_mut(entry) {
                apply_entry(fields, exe, icon);
            }
            return true;
        }
        let index = next_entry_index(&self.entries);
        self.entries.push(new_entry(index, exe, icon));
        false
    }

    fn remove(&mut self) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|field| entry_map(field).and_then(entry_appid) != Some(APP_ID));
        if self.entries.len() == before {
            return false;
        }
        // Steam expects shortcut keys to run 0..n-1 in order.
        for (index, field) in self.entries.iter_mut().enumerate() {
            field.key = index.to_string().into_bytes();
        }
        true
    }

    fn encode(&self) -> Vec<u8> {
        encode(&self.key, &self.entries, self.trailers)
    }
}

fn add_shortcut(data: Option<&[u8]>, exe: &Path, icon: &str) -> Result<(Vec<u8>, bool)> {
    let mut parsed = match data {
        Some(bytes) => parse_existing(bytes).context("Reading shortcuts.vdf")?,
        None => Parsed {
            key: b"shortcuts".to_vec(),
            entries: Vec::new(),
            trailers: 1,
        },
    };
    let existed = parsed.add(exe, icon);
    Ok((parsed.encode(), existed))
}

fn remove_shortcut(data: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut parsed = parse_existing(data).context("Reading shortcuts.vdf")?;
    Ok(parsed.remove().then(|| parsed.encode()))
}

fn first_entry_exe(data: &[u8]) -> Option<(String, String)> {
    let parsed = parse_existing(data).ok()?;
    let entry = parsed
        .entries
        .iter()
        .find(|field| entry_map(field).and_then(entry_appid) == Some(APP_ID))?;
    let fields = entry_map(entry)?;
    let exe = string_value(fields, "Exe").unwrap_or_default();
    let start_dir = string_value(fields, "StartDir").unwrap_or_default();
    Some((exe, start_dir))
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

#[derive(Clone, Debug)]
struct SteamInstall {
    root: PathBuf,
    /// Steam's stored folder string (usually `c:/program files (x86)/steam`).
    display: String,
}

impl SteamInstall {
    fn userdata(&self) -> PathBuf {
        self.root.join("userdata")
    }

    fn shortcut_path(&self, account: &str) -> PathBuf {
        self.userdata()
            .join(account)
            .join("config")
            .join("shortcuts.vdf")
    }

    fn grid_dir(&self, account: &str) -> PathBuf {
        self.userdata().join(account).join("config").join("grid")
    }

    fn icon_path(&self, account: &str) -> String {
        format!(
            "{}\\userdata\\{account}\\config\\grid\\{APP_ID}_icon.png",
            self.display.trim_end_matches(['\\', '/'])
        )
    }
}

fn steam_accounts(steam: &SteamInstall) -> Vec<String> {
    let Ok(dir) = fs::read_dir(steam.userdata()) else {
        return Vec::new();
    };
    let mut accounts: Vec<(u32, String)> = dir
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.parse::<u32>().ok().filter(|id| *id != 0)?;
            let config = entry.path().join("config");
            (config.is_dir() || config.join("shortcuts.vdf").is_file()).then_some((id, name))
        })
        .collect();
    accounts.sort_by_key(|(id, _)| *id);
    accounts.into_iter().map(|(_, name)| name).collect()
}

fn write_grid_until(
    steam: &SteamInstall,
    account: &str,
    art: &SteamArt<'_>,
    deadline: Instant,
    allow_network: bool,
) -> Result<ArtTally> {
    let dir = steam.grid_dir(account);
    fs::create_dir_all(&dir).with_context(|| format!("Creating {}", dir.display()))?;
    // Any existing grid file belongs to the player (custom art) or was already
    // installed; never replace it. Only missing official files are filled in.
    let mut tally = ArtTally::default();
    let mut missing = Vec::new();
    for file in art.files {
        let target = dir.join(file.name);
        if target.symlink_metadata().is_ok() {
            continue;
        }
        if let Some(bytes) = read_cached_art(art.cache_dir, file) {
            install_art_file(&target, file, &bytes, &mut tally);
        } else {
            missing.push(file);
        }
    }
    let mut allow_network = allow_network;
    let mut client = None;
    for (index, file) in missing.iter().enumerate() {
        let remaining_count = missing.len() - index;
        if !allow_network {
            tally.skipped += remaining_count;
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            tally.skipped += remaining_count;
            break;
        }
        if client.is_none() {
            match reqwest::blocking::Client::builder()
                .connect_timeout(ART_CONNECT_TIMEOUT.min(remaining))
                .user_agent(format!("Indica-Launcher/{}", env!("CARGO_PKG_VERSION")))
                .build()
            {
                Ok(built) => client = Some(built),
                Err(error) => {
                    eprintln!("Steam artwork client unavailable: {error}");
                    tally.network_failed = true;
                    tally.skipped += remaining_count;
                    break;
                }
            }
        }
        let Some(client) = client.as_ref() else {
            tally.skipped += remaining_count;
            break;
        };
        let url = format!("{}/{}", art.base_url.trim_end_matches('/'), file.name);
        match download_art(client, &url, file, remaining) {
            Ok(bytes) => {
                cache_art(art, file, &bytes);
                let target = dir.join(file.name);
                install_art_file(&target, file, &bytes, &mut tally);
            }
            Err(error) => {
                eprintln!("Steam artwork unavailable for {}: {error}", file.name);
                tally.network_failed = true;
                tally.skipped += 1;
                // Do not repeat slow connect/transfer waits for the rest of
                // this optional artwork set; remaining files stay skipped.
                allow_network = false;
            }
        }
    }
    Ok(tally)
}

#[cfg(test)]
fn write_grid(steam: &SteamInstall, account: &str, art: &SteamArt<'_>) -> Result<ArtTally> {
    write_grid_until(
        steam,
        account,
        art,
        Instant::now() + art.download_budget,
        true,
    )
}

fn backup_and_write(path: &Path, original: Option<&[u8]>, data: &[u8]) -> Result<()> {
    if let Some(original) = original {
        let backup = path.with_extension("vdf.indica-backup");
        crate::settings::atomic_write(&backup, original)
            .with_context(|| format!("Backing up {}", path.display()))?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    }
    crate::settings::atomic_write(path, data).with_context(|| format!("Writing {}", path.display()))
}

fn add_to_accounts(
    steam: &SteamInstall,
    accounts: &[String],
    exe: &Path,
    art: &SteamArt<'_>,
) -> Result<(Outcome, ArtworkStatus)> {
    let mut plans = Vec::new();
    for account in accounts {
        let path = steam.shortcut_path(account);
        let original = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error).with_context(|| format!("Reading {}", path.display())),
        };
        let (data, existed) = add_shortcut(original.as_deref(), exe, &steam.icon_path(account))?;
        plans.push((account, path, original, data, existed));
    }
    let deadline = Instant::now() + art.download_budget;
    let mut allow_network = true;
    let mut tally = ArtTally::default();
    for (account, _, _, _, _) in &plans {
        let account_tally = write_grid_until(steam, account, art, deadline, allow_network)?;
        allow_network &= !account_tally.network_failed;
        tally.add(account_tally);
    }
    let mut updated = false;
    for (_, path, original, data, existed) in &plans {
        backup_and_write(path, original.as_deref(), data)?;
        updated |= *existed;
    }
    Ok((
        if updated {
            Outcome::Updated
        } else {
            Outcome::Created
        },
        tally.status(),
    ))
}

fn remove_from_accounts(steam: &SteamInstall, accounts: &[String]) -> Result<Outcome> {
    let mut plans = Vec::new();
    for account in accounts {
        let path = steam.shortcut_path(account);
        let original = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error).with_context(|| format!("Reading {}", path.display())),
        };
        let Some(original) = original else { continue };
        if let Some(data) = remove_shortcut(&original)? {
            plans.push((path, original, data));
        }
    }
    if plans.is_empty() {
        return Ok(Outcome::Absent);
    }
    for (path, original, data) in &plans {
        backup_and_write(path, Some(original), data)?;
    }
    Ok(Outcome::Removed)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SteamShortcutStatus {
    steam_found: bool,
    steam_running: bool,
    accounts: usize,
    entry_found: bool,
    entry_exe: Option<String>,
    entry_start_dir: Option<String>,
    target_exe: String,
    target_dir: String,
}

fn build_status(steam: Option<SteamInstall>, exe: &Path, running: bool) -> SteamShortcutStatus {
    let target_dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut status = SteamShortcutStatus {
        steam_found: steam.is_some(),
        steam_running: false,
        accounts: 0,
        entry_found: false,
        entry_exe: None,
        entry_start_dir: None,
        target_exe: exe.display().to_string(),
        target_dir: target_dir.display().to_string(),
    };
    let Some(steam) = steam else { return status };
    let accounts = steam_accounts(&steam);
    status.accounts = accounts.len();
    status.steam_running = running && !accounts.is_empty();
    for account in &accounts {
        let Ok(bytes) = fs::read(steam.shortcut_path(account)) else {
            continue;
        };
        if let Some((entry_exe, start_dir)) = first_entry_exe(&bytes) {
            status.entry_found = true;
            status.entry_exe = Some(unquote(&entry_exe).to_owned());
            status.entry_start_dir = Some(unquote(&start_dir).to_owned());
            break;
        }
    }
    status
}

#[cfg(windows)]
mod host {
    use super::SteamInstall;
    use anyhow::{Context, Result, bail};
    use std::{
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::Command,
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                    TH32CS_SNAPPROCESS,
                },
                Registry::{
                    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
                },
            },
        },
        core::PCWSTR,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn reg_string(hkey: HKEY, subkey: &str, value: &str) -> Option<String> {
        let subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
        let value: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let mut buffer = [0u16; 1024];
        let mut bytes = (buffer.len() * 2) as u32;
        // SAFETY: both strings are NUL-terminated and the output buffer lives through the call.
        let status = unsafe {
            RegGetValueW(
                hkey,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if status.is_err() {
            return None;
        }
        let len = (bytes as usize / 2).saturating_sub(1).min(buffer.len());
        let text = String::from_utf16_lossy(&buffer[..len]);
        let text = text.trim_end_matches('\0').trim().to_owned();
        (!text.is_empty()).then_some(text)
    }

    fn find_steam() -> Option<SteamInstall> {
        let registered = reg_string(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath")
            .or_else(|| {
                reg_string(
                    HKEY_LOCAL_MACHINE,
                    "SOFTWARE\\WOW6432Node\\Valve\\Steam",
                    "InstallPath",
                )
            })
            .or_else(|| reg_string(HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath"));
        let candidates: Vec<String> = registered
            .into_iter()
            .chain([
                "C:\\Program Files (x86)\\Steam".to_owned(),
                "C:\\Program Files\\Steam".to_owned(),
            ])
            .collect();
        candidates.into_iter().find_map(|display| {
            let root = PathBuf::from(&display);
            (root.join("steam.exe").is_file() || root.join("userdata").is_dir())
                .then_some(SteamInstall { root, display })
        })
    }

    fn process_running(name: &str) -> bool {
        // SAFETY: the snapshot handle is closed before returning and each entry is initialized.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return false;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut running = false;
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(name)
                    {
                        running = true;
                        break;
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
            running
        }
    }

    pub(super) fn steam_running() -> bool {
        process_running("steam.exe")
    }

    pub(super) fn close_steam(steam: &SteamInstall) -> Result<()> {
        let exe = steam.root.join("steam.exe");
        Command::new(&exe)
            .arg("-shutdown")
            .current_dir(&steam.root)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("Asking Steam to close ({})", exe.display()))?;
        let deadline = Instant::now() + Duration::from_secs(30);
        while process_running("steam.exe") {
            if Instant::now() >= deadline {
                bail!("Steam did not close. Close it manually and try again.");
            }
            sleep(Duration::from_millis(200));
        }
        // Steam can briefly keep rewriting its config after steam.exe exits.
        sleep(Duration::from_millis(300));
        Ok(())
    }

    pub(super) fn relaunch_steam(steam: &SteamInstall) -> Result<()> {
        let exe = steam.root.join("steam.exe");
        Command::new(&exe)
            .current_dir(&steam.root)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("Reopening Steam ({})", exe.display()))?;
        Ok(())
    }

    pub(super) fn steam_install() -> Option<SteamInstall> {
        find_steam()
    }
}

#[cfg(not(windows))]
mod host {
    use super::SteamInstall;
    use anyhow::{Result, bail};

    pub(super) fn steam_running() -> bool {
        false
    }

    pub(super) fn close_steam(_: &SteamInstall) -> Result<()> {
        bail!("Steam shortcuts are available on Windows only.")
    }

    pub(super) fn relaunch_steam(_: &SteamInstall) -> Result<()> {
        Ok(())
    }

    pub(super) fn steam_install() -> Option<SteamInstall> {
        None
    }
}

use host::{close_steam, relaunch_steam, steam_install, steam_running};

fn with_steam_accounts<T>(
    exe: &Path,
    allow_close: bool,
    action: impl FnOnce(&SteamInstall, &[String]) -> Result<T>,
) -> Result<T> {
    ensure!(exe.is_absolute(), "Could not locate the launcher.");
    let steam =
        steam_install().context("Steam is not installed, or its folder could not be found.")?;
    let accounts = steam_accounts(&steam);
    ensure!(
        !accounts.is_empty(),
        "No Steam account was found. Sign in to Steam once, then try again."
    );
    let was_running = steam_running();
    if was_running {
        ensure!(
            allow_close,
            "Steam is running. Close Steam and try again, or turn on \"Close Steam automatically\"."
        );
        close_steam(&steam)?;
    }
    let result = action(&steam, &accounts);
    let reopened = if was_running {
        relaunch_steam(&steam)
    } else {
        Ok(())
    };
    match (result, reopened) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => {
            Err(error.context("The shortcut was saved, but Steam could not be reopened"))
        }
        (Ok(result), Ok(())) => Ok(result),
    }
}

fn create_shortcut(
    exe: &Path,
    allow_close: bool,
    art_cache: &Path,
) -> Result<CreateSteamShortcutResult> {
    with_steam_accounts(exe, allow_close, |steam, accounts| {
        let (outcome, artwork) =
            add_to_accounts(steam, accounts, exe, &SteamArt::production(art_cache))?;
        Ok(CreateSteamShortcutResult { outcome, artwork })
    })
}

fn remove_shortcut_action(exe: &Path, allow_close: bool) -> Result<Outcome> {
    with_steam_accounts(exe, allow_close, |steam, accounts| {
        remove_from_accounts(steam, accounts)
    })
}

#[tauri::command]
pub async fn steam_shortcut_status(app: AppHandle) -> Reply<SteamShortcutStatus> {
    let exe = reply(launcher_path(&app).context("Could not locate the launcher"))?;
    async_runtime::spawn_blocking(move || {
        let steam = steam_install();
        let running = steam.is_some() && steam_running();
        reply(Ok(build_status(steam, &exe, running)))
    })
    .await
    .map_err(|error| error.to_string())?
}

async fn change<T: Send + 'static>(
    app: AppHandle,
    run: impl FnOnce(&Path, bool, &Path) -> Result<T> + Send + 'static,
) -> Reply<T> {
    async_runtime::spawn_blocking(move || {
        let state = app.state::<Launcher>();
        let (_operation, settings) =
            begin_operation(&state, "Another launcher operation is in progress")?;
        drop(settings);
        let exe = reply(launcher_path(&app).context("Could not locate the launcher"))?;
        let allow_close = Config::read_saved(&state.base)
            .ok()
            .flatten()
            .is_some_and(|config| config.steam_close_running);
        let art_cache = app
            .path()
            .app_cache_dir()
            .unwrap_or_else(|_| state.base.join("cache"))
            .join("steam-grid");
        reply(run(&exe, allow_close, &art_cache))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn create_steam_shortcut(app: AppHandle) -> Reply<CreateSteamShortcutResult> {
    change(app, create_shortcut).await
}

#[tauri::command]
pub async fn remove_steam_shortcut(app: AppHandle) -> Reply<Outcome> {
    change(app, |exe, allow_close, _| remove_shortcut_action(exe, allow_close)).await
}

/// The shortcut fields written for a new entry, in the same shape Steam creates.
#[cfg(test)]
fn fixture_vdf() -> Vec<u8> {
    let other = Field {
        key: b"0".to_vec(),
        value: Value::Map(vec![
            int_field("appid", 12345),
            string_field("AppName", "Other Game"),
            string_field("Exe", "\"D:\\Games\\Other\\game.exe\""),
            string_field("StartDir", "\"D:\\Games\\Other\""),
            string_field("icon", ""),
            string_field("LaunchOptions", ""),
            int_field("AllowOverlay", 1),
            Field {
                key: b"tags".to_vec(),
                value: Value::Map(Vec::new()),
            },
        ]),
    };
    let ours = Field {
        key: b"1".to_vec(),
        value: Value::Map(vec![
            int_field("appid", APP_ID as i32),
            string_field("AppName", APP_NAME),
            string_field("Exe", "\"D:\\Games\\Larp More Better\\larp-launcher.exe\""),
            string_field("StartDir", "\"D:\\Games\\Larp More Better\""),
            string_field(
                "icon",
                "c:/program files (x86)/steam\\userdata\\167537869\\config\\grid\\3566208421_icon.png",
            ),
            string_field("ShortcutPath", ""),
            string_field("LaunchOptions", "--play"),
            int_field("IsHidden", 0),
            int_field("AllowDesktopConfig", 1),
            int_field("AllowOverlay", 1),
            int_field("OpenVR", 0),
            int_field("Devkit", 0),
            string_field("DevkitGameID", ""),
            int_field("DevkitOverrideAppID", 0),
            int_field("LastPlayTime", 0x6b26409c),
            string_field("FlatpakAppID", ""),
            string_field("sortas", ""),
            Field {
                key: b"tags".to_vec(),
                value: Value::Map(Vec::new()),
            },
        ]),
    };
    encode(b"shortcuts", &[other, ours], 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steam_at(root: &Path) -> SteamInstall {
        SteamInstall {
            root: root.to_path_buf(),
            display: "c:/program files (x86)/steam".to_owned(),
        }
    }

    fn account_fixture(root: &Path, account: &str, vdf: Option<&[u8]>) {
        let config = root.join("userdata").join(account).join("config");
        fs::create_dir_all(&config).unwrap();
        if let Some(bytes) = vdf {
            fs::write(config.join("shortcuts.vdf"), bytes).unwrap();
        }
    }

    #[test]
    fn fixture_round_trips_byte_for_byte() {
        let data = fixture_vdf();
        let parsed = parse_existing(&data).unwrap();
        assert_eq!(parsed.encode(), data);
    }

    #[test]
    fn adding_updates_the_existing_entry_and_preserves_other_games() {
        let data = fixture_vdf();
        let exe = Path::new("D:\\Games\\Indica\\Indica Launcher.exe");
        let icon =
            "c:/program files (x86)/steam\\userdata\\167537869\\config\\grid\\3566208421_icon.png";
        let (out, existed) = add_shortcut(Some(&data), exe, icon).unwrap();
        assert!(existed);
        let parsed = parse_existing(&out).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        let other = entry_map(&parsed.entries[0]).unwrap();
        assert_eq!(
            string_value(other, "AppName").as_deref(),
            Some("Other Game")
        );
        let ours = entry_map(&parsed.entries[1]).unwrap();
        assert_eq!(string_value(ours, "AppName").as_deref(), Some(APP_NAME));
        assert_eq!(
            string_value(ours, "Exe").as_deref(),
            Some("\"D:\\Games\\Indica\\Indica Launcher.exe\"")
        );
        assert_eq!(
            string_value(ours, "StartDir").as_deref(),
            Some("\"D:\\Games\\Indica\"")
        );
        assert_eq!(
            string_value(ours, "LaunchOptions").as_deref(),
            Some("--play")
        );
        assert_eq!(string_value(ours, "icon").as_deref(), Some(icon));
        assert_eq!(entry_appid(ours), Some(APP_ID));
        // Existing LastPlayTime is an int field and survives the update.
        assert!(
            ours.iter().any(
                |field| field.key == b"LastPlayTime" && field.value == Value::Int32(0x6b26409c)
            )
        );
        // The updated file keeps the untouched game's bytes at the start.
        let first_entry_end = data
            .windows(2)
            .position(|pair| pair == [0x08, 0x00])
            .unwrap()
            + 1;
        assert_eq!(&out[..first_entry_end], &data[..first_entry_end]);
    }

    #[test]
    fn adding_creates_an_entry_with_exact_steam_shape_when_missing() {
        let exe = Path::new("D:\\Games\\Indica\\Indica Launcher.exe");
        let icon =
            "c:/program files (x86)/steam\\userdata\\167537869\\config\\grid\\3566208421_icon.png";
        let (out, existed) = add_shortcut(None, exe, icon).unwrap();
        assert!(!existed);
        let parsed = parse_existing(&out).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].key, b"0");
        let fields = entry_map(&parsed.entries[0]).unwrap();
        let expected = [
            "appid",
            "AppName",
            "Exe",
            "StartDir",
            "icon",
            "ShortcutPath",
            "LaunchOptions",
            "IsHidden",
            "AllowDesktopConfig",
            "AllowOverlay",
            "OpenVR",
            "Devkit",
            "DevkitGameID",
            "DevkitOverrideAppID",
            "LastPlayTime",
            "FlatpakAppID",
            "sortas",
            "tags",
        ];
        let actual: Vec<_> = fields
            .iter()
            .map(|field| String::from_utf8_lossy(&field.key).into_owned())
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(entry_appid(fields), Some(APP_ID));
        assert_eq!(
            string_value(fields, "Exe").as_deref(),
            Some("\"D:\\Games\\Indica\\Indica Launcher.exe\"")
        );
        assert_eq!(
            string_value(fields, "StartDir").as_deref(),
            Some("\"D:\\Games\\Indica\"")
        );
        assert_eq!(
            string_value(fields, "LaunchOptions").as_deref(),
            Some("--play")
        );
        assert_eq!(out[out.len() - 2..], [0x08, 0x08]);
    }

    #[test]
    fn adding_appends_after_existing_entries_with_the_next_key() {
        let data = fixture_vdf();
        let exe = Path::new("D:\\Games\\Indica\\Indica Launcher.exe");
        let mut parsed = parse_existing(&data).unwrap();
        parsed
            .entries
            .retain(|field| entry_appid(entry_map(field).unwrap()) != Some(APP_ID));
        let without_ours = parsed.encode();
        let (out, existed) = add_shortcut(Some(&without_ours), exe, "icon.png").unwrap();
        assert!(!existed);
        let parsed = parse_existing(&out).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.entries[0].key, b"0");
        assert_eq!(parsed.entries[1].key, b"1");
        assert_eq!(
            entry_appid(entry_map(&parsed.entries[1]).unwrap()),
            Some(APP_ID)
        );
    }

    #[test]
    fn removing_deletes_only_our_entry_and_renumbers_remaining_keys() {
        let data = fixture_vdf();
        // Put our entry first so renumbering is observable.
        let mut parsed = parse_existing(&data).unwrap();
        parsed.entries.swap(0, 1);
        parsed.entries[0].key = b"0".to_vec();
        parsed.entries[1].key = b"1".to_vec();
        let data = parsed.encode();
        let out = remove_shortcut(&data).unwrap().unwrap();
        let parsed = parse_existing(&out).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].key, b"0");
        assert_eq!(
            entry_appid(entry_map(&parsed.entries[0]).unwrap()),
            Some(12345)
        );
        assert_eq!(remove_shortcut(&out).unwrap(), None);
    }

    #[test]
    fn malformed_files_are_refused_without_writing() {
        assert!(
            add_shortcut(
                Some(b"not a vdf"),
                Path::new("C:\\Indica\\Indica Launcher.exe"),
                "icon"
            )
            .is_err()
        );
        let mut truncated = fixture_vdf();
        truncated.truncate(truncated.len() - 20);
        assert!(
            add_shortcut(
                Some(&truncated),
                Path::new("C:\\Indica\\Indica Launcher.exe"),
                "icon"
            )
            .is_err()
        );
    }

    #[test]
    fn account_scan_skips_anonymous_and_non_account_folders() {
        let root = tempfile::tempdir().unwrap();
        let steam = steam_at(root.path());
        account_fixture(root.path(), "0", Some(&fixture_vdf()));
        account_fixture(root.path(), "167537869", Some(&fixture_vdf()));
        account_fixture(root.path(), "12345", Some(&fixture_vdf()));
        fs::create_dir_all(steam.userdata().join("not-an-account").join("config")).unwrap();
        fs::create_dir_all(steam.userdata().join("999").join("config")).unwrap();
        fs::create_dir_all(steam.userdata().join("777")).unwrap();
        assert_eq!(
            steam_accounts(&steam),
            vec!["999".to_owned(), "12345".to_owned(), "167537869".to_owned()]
        );
    }

    const TEST_ART_BYTES: &[u8] = b"official-art-fixture";
    const TEST_GRID_FILES: &[GridFile] = &[GridFile {
        name: "3566208421_icon.png",
        size: 20,
        sha256: "db9b6d999c18edc7f38b2436ecea9ad233f35d5529a2cadf662e50a99bca74f3",
    }];

    fn test_art<'a>(base_url: &'a str, cache_dir: &'a Path) -> SteamArt<'a> {
        SteamArt {
            files: TEST_GRID_FILES,
            base_url,
            cache_dir,
            download_budget: ART_DOWNLOAD_BUDGET,
        }
    }

    fn cached_test_art(cache: &Path) -> SteamArt<'_> {
        fs::create_dir_all(cache).unwrap();
        fs::write(cache.join("3566208421_icon.png"), TEST_ART_BYTES).unwrap();
        test_art("http://127.0.0.1:9", cache)
    }

    fn shortcut_fixture_accounts(root: &Path) -> SteamInstall {
        let steam = steam_at(root);
        account_fixture(root, "167537869", Some(&fixture_vdf()));
        account_fixture(root, "222", None);
        steam
    }

    #[test]
    fn add_updates_every_account_and_copies_grid_art() {
        let root = tempfile::tempdir().unwrap();
        let steam = shortcut_fixture_accounts(root.path());
        let cache = tempfile::tempdir().unwrap();
        let art = cached_test_art(cache.path());
        let exe = root
            .path()
            .join("Games")
            .join("Indica")
            .join("Indica Launcher.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"fixture").unwrap();
        let accounts = steam_accounts(&steam);
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Installed)
        );
        let updated = fs::read(steam.shortcut_path("167537869")).unwrap();
        let parsed = parse_existing(&updated).unwrap();
        let ours = parsed
            .entries
            .iter()
            .find(|field| entry_map(field).and_then(entry_appid) == Some(APP_ID))
            .unwrap();
        let fields = entry_map(ours).unwrap();
        assert_eq!(
            string_value(fields, "Exe").as_deref(),
            Some(format!("\"{}\"", exe.display()).as_str())
        );
        assert_eq!(
            string_value(fields, "icon").as_deref(),
            Some(format!("c:/program files (x86)/steam\\userdata\\167537869\\config\\grid\\{APP_ID}_icon.png").as_str())
        );
        // The backup holds the original file.
        assert_eq!(
            fs::read(
                steam
                    .shortcut_path("167537869")
                    .with_extension("vdf.indica-backup")
            )
            .unwrap(),
            fixture_vdf()
        );
        // The second account starts fresh with the same appid and art.
        let fresh = parse_existing(&fs::read(steam.shortcut_path("222")).unwrap()).unwrap();
        assert_eq!(fresh.entries.len(), 1);
        assert_eq!(
            entry_appid(entry_map(&fresh.entries[0]).unwrap()),
            Some(APP_ID)
        );
        for file in TEST_GRID_FILES {
            assert_eq!(fs::read(steam.grid_dir("222").join(file.name)).unwrap(), TEST_ART_BYTES);
            assert_eq!(
                fs::read(steam.grid_dir("167537869").join(file.name)).unwrap(),
                TEST_ART_BYTES
            );
        }
        // Adding again is an update, not a duplicate, and existing art is kept.
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Kept)
        );
        let again = parse_existing(&fs::read(steam.shortcut_path("167537869")).unwrap()).unwrap();
        assert_eq!(again.entries.len(), 2);
    }

    #[test]
    fn existing_custom_steam_artwork_is_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let steam = shortcut_fixture_accounts(root.path());
        let custom = steam.grid_dir("167537869").join("3566208421_icon.png");
        fs::create_dir_all(custom.parent().unwrap()).unwrap();
        fs::write(&custom, b"my custom steam art").unwrap();
        let cache = tempfile::tempdir().unwrap();
        let art = cached_test_art(cache.path());
        let exe = root.path().join("Indica Launcher.exe");
        fs::write(&exe, b"fixture").unwrap();
        let accounts = steam_accounts(&steam);
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Installed)
        );
        assert_eq!(fs::read(&custom).unwrap(), b"my custom steam art");
        assert_eq!(fs::read(steam.grid_dir("222").join("3566208421_icon.png")).unwrap(), TEST_ART_BYTES);
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Kept)
        );
        assert_eq!(fs::read(&custom).unwrap(), b"my custom steam art");
    }

    #[test]
    fn grid_base_url_is_pinned_to_exp4_release_tag() {
        assert_eq!(
            GRID_BASE_URL,
            "https://raw.githubusercontent.com/PoeticInsanity/Indica/v0.2.0-exp.4/launcher/src-tauri/resources/steam-grid"
        );
        assert!(!GRID_BASE_URL.contains("/main/"));
    }

    #[test]
    fn steam_shortcut_result_serializes_outcome_and_artwork() {
        let result = CreateSteamShortcutResult {
            outcome: Outcome::Created,
            artwork: ArtworkStatus::Skipped,
        };
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({"outcome": "created", "artwork": "skipped"})
        );
    }

    #[test]
    fn steam_art_downloads_verified_once_caches_and_degrades_offline() {
        use std::net::TcpListener;
        let root = tempfile::tempdir().unwrap();
        let steam = shortcut_fixture_accounts(root.path());
        let cache = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 512];
            let _ = stream.read(&mut request);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                TEST_ART_BYTES.len()
            )
            .unwrap();
            stream.write_all(TEST_ART_BYTES).unwrap();
        });
        let base = format!("http://127.0.0.1:{}", addr.port());
        let art = test_art(&base, cache.path());
        let accounts = steam_accounts(&steam);
        let exe = root.path().join("Indica Launcher.exe");
        fs::write(&exe, b"fixture").unwrap();
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Installed)
        );
        server.join().unwrap();
        let grid = steam.grid_dir("167537869").join("3566208421_icon.png");
        let cached = cache.path().join("3566208421_icon.png");
        assert_eq!(fs::read(&grid).unwrap(), TEST_ART_BYTES);
        assert_eq!(fs::read(&cached).unwrap(), TEST_ART_BYTES);
        // Cached art is reused with no server available.
        assert_eq!(
            write_grid(&steam, "222", &art).unwrap().status(),
            ArtworkStatus::Kept
        );
        assert_eq!(fs::read(steam.grid_dir("222").join("3566208421_icon.png")).unwrap(), TEST_ART_BYTES);

        // Offline with no cache: the shortcut is still created, just without art.
        let offline_root = tempfile::tempdir().unwrap();
        let offline_steam = shortcut_fixture_accounts(offline_root.path());
        let empty_cache = tempfile::tempdir().unwrap();
        let unavailable = format!("http://127.0.0.1:{}", addr.port());
        let offline_art = test_art(&unavailable, empty_cache.path());
        let exe2 = offline_root.path().join("Indica Launcher.exe");
        fs::write(&exe2, b"fixture").unwrap();
        let offline_accounts = steam_accounts(&offline_steam);
        assert_eq!(
            add_to_accounts(&offline_steam, &offline_accounts, &exe2, &offline_art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Skipped)
        );
        assert!(offline_steam.shortcut_path("167537869").is_file());
        assert!(!offline_steam.grid_dir("167537869").join("3566208421_icon.png").exists());
        assert!(!empty_cache.path().join("3566208421_icon.png").exists());
    }

    #[test]
    fn steam_art_download_wait_is_bounded_and_reports_skipped() {
        use std::net::TcpListener;
        use std::sync::mpsc;
        for partial in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let steam = shortcut_fixture_accounts(root.path());
            let cache = tempfile::tempdir().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let (release, wait) = mpsc::channel();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0u8; 512];
                let _ = stream.read(&mut request);
                if partial {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        TEST_ART_BYTES.len()
                    )
                    .unwrap();
                    stream.write_all(&TEST_ART_BYTES[..1]).unwrap();
                    stream.flush().unwrap();
                }
                let _ = wait.recv_timeout(Duration::from_secs(3));
            });
            let base = format!("http://127.0.0.1:{}", addr.port());
            let art = SteamArt {
                files: TEST_GRID_FILES,
                base_url: &base,
                cache_dir: cache.path(),
                download_budget: Duration::from_millis(150),
            };
            let exe = root.path().join("Indica Launcher.exe");
            fs::write(&exe, b"fixture").unwrap();
            let accounts = steam_accounts(&steam);
            let started = Instant::now();
            let result = add_to_accounts(&steam, &accounts, &exe, &art).unwrap();
            let elapsed = started.elapsed();
            let _ = release.send(());
            server.join().unwrap();
            assert_eq!(result, (Outcome::Updated, ArtworkStatus::Skipped), "partial={partial}");
            assert!(
                elapsed < Duration::from_secs(1),
                "artwork wait took {elapsed:?} (partial={partial})"
            );
            assert!(steam.shortcut_path("167537869").is_file());
            assert!(steam.shortcut_path("222").is_file());
            assert!(!cache.path().join("3566208421_icon.png").exists());
            assert!(!steam.grid_dir("167537869").join("3566208421_icon.png").exists());
        }
    }

    #[test]
    fn corrupted_steam_art_download_is_rejected_without_being_cached_or_installed() {
        use std::net::TcpListener;
        let root = tempfile::tempdir().unwrap();
        let steam = shortcut_fixture_accounts(root.path());
        let cache = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 512];
            let _ = stream.read(&mut request);
            let bad = b"wrong-artwork-bytes!";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bad.len()
            )
            .unwrap();
            stream.write_all(bad).unwrap();
        });
        let base = format!("http://127.0.0.1:{}", addr.port());
        let art = test_art(&base, cache.path());
        let exe = root.path().join("Indica Launcher.exe");
        fs::write(&exe, b"fixture").unwrap();
        let accounts = steam_accounts(&steam);
        assert_eq!(
            add_to_accounts(&steam, &accounts, &exe, &art).unwrap(),
            (Outcome::Updated, ArtworkStatus::Skipped)
        );
        server.join().unwrap();
        assert!(!cache.path().join("3566208421_icon.png").exists());
        assert!(!steam.grid_dir("167537869").join("3566208421_icon.png").exists());
        assert!(steam.shortcut_path("167537869").is_file());
    }

    #[test]
    fn remove_deletes_the_entry_in_every_account_and_reports_absent() {
        let root = tempfile::tempdir().unwrap();
        let steam = steam_at(root.path());
        account_fixture(root.path(), "167537869", Some(&fixture_vdf()));
        let art = steam.grid_dir("167537869").join("3566208421_icon.png");
        fs::create_dir_all(art.parent().unwrap()).unwrap();
        fs::write(&art, b"custom art").unwrap();
        let accounts = steam_accounts(&steam);
        assert_eq!(
            remove_from_accounts(&steam, &accounts).unwrap(),
            Outcome::Removed
        );
        let remaining =
            parse_existing(&fs::read(steam.shortcut_path("167537869")).unwrap()).unwrap();
        assert_eq!(remaining.entries.len(), 1);
        assert_eq!(
            entry_appid(entry_map(&remaining.entries[0]).unwrap()),
            Some(12345)
        );
        assert_eq!(
            remove_from_accounts(&steam, &accounts).unwrap(),
            Outcome::Absent
        );
        // Grid art is left in place.
        assert_eq!(fs::read(&art).unwrap(), b"custom art");
    }

    #[test]
    fn status_reports_entry_target_and_account_count() {
        let root = tempfile::tempdir().unwrap();
        let steam = steam_at(root.path());
        account_fixture(root.path(), "167537869", Some(&fixture_vdf()));
        let exe = root.path().join("Indica").join("Indica Launcher.exe");
        let status = build_status(Some(steam), &exe, true);
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["steamFound"], true);
        assert_eq!(json["steamRunning"], true);
        assert_eq!(json["accounts"], 1);
        assert_eq!(json["entryFound"], true);
        assert_eq!(
            json["entryExe"],
            "D:\\Games\\Larp More Better\\larp-launcher.exe"
        );
        assert_eq!(json["entryStartDir"], "D:\\Games\\Larp More Better");
        assert_eq!(json["targetExe"], exe.display().to_string());
        assert_eq!(
            json["targetDir"],
            exe.parent().unwrap().display().to_string()
        );
        let missing = serde_json::to_value(build_status(None, &exe, false)).unwrap();
        assert_eq!(missing["steamFound"], false);
        assert_eq!(missing["entryFound"], false);
    }
}
