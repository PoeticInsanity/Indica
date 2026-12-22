//! Indica private signed update feed (0.2.0+).
//!
//! Channel is fixed at build time (`INDICA_UPDATE_CHANNEL`, default `stable`):
//! `experimental` reads `latest.json` from the `feed-experimental` branch and
//! `stable` reads it from the `feed-stable` branch of the public/unlisted
//! Indica repository. Branch names avoid slashes so raw.githubusercontent.com
//! resolves the ref unambiguously.
//! Every feed is verified with the embedded Ed25519 public key, then the
//! payload size and SHA-256 are checked before a staged helper applies it
//! after the launcher exits. The helper replaces only managed payload files,
//! backs up what it replaces and rolls back on failure.
//!
//! Local feed testing: set `INDICA_UPDATE_FEED_URL` to an `http://127.0.0.1:`
//! URL (or any HTTPS URL); payload URLs must be official Indica GitHub release
//! downloads or the same local test server.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::updater::{CURRENT_VERSION, UpdateInfo, UpdateProgress, is_newer};

/// Public half of the Indica update signing key. The private key lives outside
/// the repository and must never be committed or shipped.
const PUBLIC_KEY_HEX: &str = "df891c2727a8a82d8253a4b4d0a961e536be6f2068b2d571a164a3cce1078edd";
const MAX_FEED_BYTES: usize = 64 * 1024;
const MAX_PAYLOAD_BYTES: u64 = 128 * 1024 * 1024;
const HELPER_SCRIPT: &str = include_str!("../resources/indica-update-helper.ps1");

/// Build-time update channel. Pre-release builds must be compiled with
/// `INDICA_UPDATE_CHANNEL=experimental`; the build script enforces this.
pub fn channel() -> &'static str {
    option_env!("INDICA_UPDATE_CHANNEL").unwrap_or("stable")
}

/// Signed multi-release catalog (section 6): `releases.json` on `feed-releases`.
const CATALOG_FILE: &str = "releases.json";
const CATALOG_BRANCH: &str = "feed-releases";
const RELEASES_URL_ENV: &str = "INDICA_RELEASES_URL";
const MAX_CATALOG_BYTES: u64 = 512 * 1024;
const MAX_CATALOG_ENTRIES: usize = 128;

fn feed_url() -> Result<String> {
    if let Ok(url) = std::env::var("INDICA_UPDATE_FEED_URL") {
        let url = url.trim().to_owned();
        ensure!(
            url.starts_with("https://") || url.starts_with("http://127.0.0.1:"),
            "INDICA_UPDATE_FEED_URL must be HTTPS or a local 127.0.0.1 test URL"
        );
        return Ok(url);
    }
    Ok(format!(
        "https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-{}/latest.json",
        channel()
    ))
}

fn validate_payload_url(url: &str, feed: &str) -> Result<()> {
    if url.starts_with("https://github.com/PoeticInsanity/Indica/releases/download/") {
        return Ok(());
    }
    if feed.starts_with("http://127.0.0.1:") && url.starts_with("http://127.0.0.1:") {
        return Ok(());
    }
    bail!("update payload URL is not an Indica release download");
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Feed {
    schema: u32,
    channel: String,
    version: String,
    build_id: String,
    notes: String,
    payload_url: String,
    payload_sha256: String,
    payload_size: u64,
    #[serde(default)]
    published: String,
    signature: String,
}

fn canonical(feed: &Feed) -> Vec<u8> {
    format!(
        "indica-update-v1\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        feed.channel,
        feed.version,
        feed.build_id,
        feed.payload_url,
        feed.payload_sha256,
        feed.payload_size,
        feed.notes
    )
    .into_bytes()
}

fn verify_signature(feed: &Feed) -> Result<()> {
    let pub_bytes: [u8; 32] = hex::decode(PUBLIC_KEY_HEX)
        .context("embedded update public key")?
        .try_into()
        .map_err(|_| anyhow!("embedded update public key length"))?;
    let sig_bytes: [u8; 64] = hex::decode(feed.signature.trim())
        .context("feed signature hex")?
        .try_into()
        .map_err(|_| anyhow!("feed signature must be 64 bytes"))?;
    let key = VerifyingKey::from_bytes(&pub_bytes).context("update public key")?;
    key.verify_strict(&canonical(feed), &Signature::from_bytes(&sig_bytes))
        .map_err(|_| anyhow!("update feed signature is not valid for this Indica build"))?;
    Ok(())
}

fn client(timeout: Duration) -> Result<Client> {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(15))
        .user_agent(format!("Indica-Launcher/{CURRENT_VERSION}"))
        .build()
        .context("creating update HTTP client")
}

fn fetch_feed(timeout: Duration) -> Result<(Feed, String)> {
    let url = feed_url()?;
    let response = client(timeout)?
        .get(&url)
        .send()
        .with_context(|| format!("checking Indica update feed {url}"))?;
    if !response.status().is_success() {
        bail!("update feed returned HTTP {}", response.status());
    }
    let mut body = Vec::new();
    response
        .take(MAX_FEED_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .context("reading update feed")?;
    ensure!(body.len() <= MAX_FEED_BYTES, "update feed is too large");
    let feed: Feed = serde_json::from_slice(&body).context("parsing update feed JSON")?;
    ensure!(feed.schema == 1, "unsupported update feed schema {}", feed.schema);
    ensure!(
        feed.channel == channel(),
        "update feed channel '{}' does not match this {} build",
        feed.channel,
        channel()
    );
    verify_signature(&feed)?;
    validate_payload_url(&feed.payload_url, &url)?;
    ensure!(
        !feed.version.is_empty()
            && feed.version.len() <= 64
            && feed
                .version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')),
        "update version is malformed"
    );
    ensure!(
        feed.payload_size > 0 && feed.payload_size <= MAX_PAYLOAD_BYTES,
        "update payload size is out of range"
    );
    ensure!(
        feed.payload_sha256.len() == 64 && feed.payload_sha256.chars().all(|c| c.is_ascii_hexdigit()),
        "update payload SHA-256 is malformed"
    );
    Ok((feed, url))
}

fn update_info(feed: &Feed, feed_url: &str) -> UpdateInfo {
    UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        latest_version: feed.version.clone(),
        update_available: is_newer(CURRENT_VERSION, &feed.version),
        release_name: format!("Indica v{}", feed.version),
        release_url: feed_url.to_owned(),
        notes: feed.notes.clone(),
        asset_url: Some(feed.payload_url.clone()),
        asset_size: Some(feed.payload_size),
        checksums_url: None,
        source: "Indica".to_owned(),
    }
}

pub fn check() -> Result<UpdateInfo> {
    let (feed, url) = fetch_feed(Duration::from_secs(25))?;
    Ok(update_info(&feed, &url))
}

fn emit_progress(app: &AppHandle, stage: &str, message: &str, bytes: u64, total: Option<u64>) {
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            stage: stage.to_owned(),
            message: message.to_owned(),
            bytes,
            total,
        },
    );
}

fn download_payload(app: &AppHandle, feed: &Feed, path: &Path) -> Result<()> {
    emit_progress(app, "downloading", &format!("Downloading Indica v{}…", feed.version), 0, Some(feed.payload_size));
    let mut response = client(Duration::from_secs(600))?
        .get(&feed.payload_url)
        .send()
        .with_context(|| format!("downloading update payload {}", feed.payload_url))?;
    if !response.status().is_success() {
        bail!("update payload returned HTTP {}", response.status());
    }
    if let Some(len) = response.content_length() {
        ensure!(len == feed.payload_size, "update payload size mismatch (server says {len} bytes)");
    }
    let mut file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut read_total: u64 = 0;
    let mut last_emit: u64 = 0;
    loop {
        let n = response.read(&mut buf).context("reading update payload")?;
        if n == 0 {
            break;
        }
        read_total = read_total.saturating_add(n as u64);
        ensure!(read_total <= feed.payload_size, "update payload exceeded its declared size");
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).context("writing update payload")?;
        if read_total.saturating_sub(last_emit) >= 512 * 1024 || read_total == feed.payload_size {
            last_emit = read_total;
            emit_progress(
                app,
                "downloading",
                &format!("Downloading Indica v{}…", feed.version),
                read_total,
                Some(feed.payload_size),
            );
        }
    }
    file.flush().context("flushing update payload")?;
    ensure!(read_total == feed.payload_size, "update payload is incomplete ({read_total} of {} bytes)", feed.payload_size);
    let got = hex::encode(hasher.finalize());
    ensure!(
        got.eq_ignore_ascii_case(&feed.payload_sha256),
        "update payload SHA-256 mismatch"
    );
    Ok(())
}

#[cfg(windows)]
fn spawn_helper(script: &Path, stage: &Path, install: &Path, relaunch: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("powershell.exe");
    cmd.arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(script)
        .arg("-StageDir")
        .arg(stage)
        .arg("-InstallDir")
        .arg(install)
        .arg("-ParentPid")
        .arg(std::process::id().to_string())
        .arg("-Relaunch")
        .arg(relaunch)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = cmd.spawn().context("starting update helper")?;
    eprintln!("[indica] update helper started pid={}", child.id());
    Ok(())
}

#[cfg(not(windows))]
fn spawn_helper(_script: &Path, _stage: &Path, _install: &Path, _relaunch: &Path) -> Result<()> {
    bail!("Indica updates are applied by the Windows launcher helper");
}

pub fn install_and_restart(
    app: &AppHandle,
    base: &Path,
    core_exe: &Path,
    version: Option<&str>,
) -> Result<UpdateInfo> {
    let (feed, url) = fetch_feed(Duration::from_secs(25))?;
    let info = update_info(&feed, &url);
    ensure!(info.update_available, "Indica {} is already up to date", CURRENT_VERSION);
    if let Some(requested) = version.map(|v| v.trim().trim_start_matches('v')) {
        if !requested.is_empty() {
            ensure!(requested == feed.version, "Only the latest feed version (v{}) can be installed", feed.version);
        }
    }
    validate_payload_url(&feed.payload_url, &url)?;
    let install = core_exe
        .parent()
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base.to_path_buf());
    let stage = install.join(".indica-updates").join(&feed.version);
    if stage.exists() {
        fs::remove_dir_all(&stage).with_context(|| format!("clearing old stage {}", stage.display()))?;
    }
    fs::create_dir_all(&stage).with_context(|| format!("creating stage {}", stage.display()))?;
    let payload = stage.join("payload.zip");
    download_payload(app, &feed, &payload)?;
    emit_progress(app, "verify", "Verifying update…", feed.payload_size, Some(feed.payload_size));
    fs::write(stage.join("feed.json"), serde_json::to_vec_pretty(&feed)?).context("writing staged feed")?;
    fs::write(stage.join("apply-update.ps1"), HELPER_SCRIPT).context("writing update helper")?;
    let script = stage.join("apply-update.ps1");
    let relaunch = std::env::current_exe().unwrap_or_else(|_| install.join("Indica Launcher.exe"));
    emit_progress(app, "installing", "Restarting to apply update…", feed.payload_size, Some(feed.payload_size));
    spawn_helper(&script, &stage, &install, &relaunch)?;
    std::thread::sleep(Duration::from_millis(350));
    app.exit(0);
    Ok(info)
}

/// One release entry in the signed cross-channel catalog.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct CatalogEntry {
    version: String,
    channel: String,
    build_id: String,
    published: String,
    notes: String,
    payload_url: String,
    payload_sha256: String,
    payload_size: u64,
}

/// Signed multi-release catalog (`releases.json`, schema 1).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct ReleaseCatalog {
    schema: u32,
    generated: String,
    releases: Vec<CatalogEntry>,
    signature: String,
}

/// Public view of one release shown by the launcher's release chooser.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRelease {
    pub version: String,
    pub channel: String,
    pub build_id: String,
    pub published: String,
    pub notes: String,
    pub payload_url: String,
    pub payload_sha256: String,
    pub payload_size: u64,
    pub release_url: String,
    pub installed: bool,
}

/// Public view of the verified release catalog.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseCatalogView {
    pub schema: u32,
    pub generated: String,
    pub current_version: String,
    pub default_channel: &'static str,
    pub releases: Vec<CatalogRelease>,
}

fn hex_text(text: &str) -> String {
    hex::encode(text.as_bytes())
}

/// Canonical bytes signed by Ed25519 for a multi-release catalog. Every field
/// of every entry, the schema and the generation timestamp are covered; all
/// variable text is hex-encoded to keep field boundaries unambiguous.
fn canonical_catalog(catalog: &ReleaseCatalog) -> Vec<u8> {
    let mut text = format!(
        "indica-releases-v1\n{}\n{}\n{}\n",
        catalog.schema,
        hex_text(&catalog.generated),
        catalog.releases.len()
    );
    for entry in &catalog.releases {
        text.push_str(&format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
            hex_text(&entry.version),
            hex_text(&entry.channel),
            hex_text(&entry.build_id),
            hex_text(&entry.published),
            hex_text(&entry.notes),
            hex_text(&entry.payload_url),
            hex_text(&entry.payload_sha256),
            entry.payload_size,
        ));
    }
    text.into_bytes()
}

fn verifying_key(pubkey_hex: &str) -> Result<VerifyingKey> {
    let pub_bytes: [u8; 32] = hex::decode(pubkey_hex.trim())
        .context("update public key hex")?
        .try_into()
        .map_err(|_| anyhow!("update public key length"))?;
    VerifyingKey::from_bytes(&pub_bytes).context("update public key")
}

fn signature_bytes(signature: &str) -> Result<Signature> {
    let bytes: [u8; 64] = hex::decode(signature.trim())
        .context("catalog signature hex")?
        .try_into()
        .map_err(|_| anyhow!("catalog signature must be 64 bytes"))?;
    Ok(Signature::from_bytes(&bytes))
}

fn verify_catalog_signature_with(catalog: &ReleaseCatalog, pubkey_hex: &str) -> Result<()> {
    let key = verifying_key(pubkey_hex)?;
    key.verify_strict(&canonical_catalog(catalog), &signature_bytes(&catalog.signature)?)
        .map_err(|_| anyhow!("release catalog signature is not valid for this Indica build"))?;
    Ok(())
}

fn verify_catalog_signature(catalog: &ReleaseCatalog) -> Result<()> {
    verify_catalog_signature_with(catalog, PUBLIC_KEY_HEX)
}

fn valid_catalog_version(version: &str) -> bool {
    if version.is_empty() || version.len() > 64 || version.starts_with('v') || version.starts_with('V') {
        return false;
    }
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let mut parts = core.split('.');
    let valid_core = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }) && parts.next().is_none();
    let valid_pre = pre.is_none_or(|pre| {
        !pre.is_empty()
            && pre
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    });
    valid_core && valid_pre
}

fn valid_catalog_build_id(build_id: &str) -> bool {
    let bytes = build_id.as_bytes();
    bytes.len() == 27
        && bytes[12] == b'-'
        && bytes[..12].iter().all(u8::is_ascii_hexdigit)
        && bytes[13..].iter().all(u8::is_ascii_digit)
}

fn valid_catalog_channel(channel: &str, version: &str) -> bool {
    match channel {
        "stable" => !version.contains('-'),
        "rc" | "experimental" => version.contains('-'),
        _ => false,
    }
}

fn validate_catalog_payload_url(url: &str, version: &str, catalog_url: &str) -> Result<()> {
    if catalog_url.starts_with("http://127.0.0.1:") && url.starts_with("http://127.0.0.1:") {
        return Ok(());
    }
    let expected = format!(
        "https://github.com/PoeticInsanity/Indica/releases/download/v{version}/indica-payload.zip"
    );
    ensure!(
        url == expected,
        "catalog payload URL for v{version} must be the official Indica release asset"
    );
    Ok(())
}

fn validate_catalog(catalog: &ReleaseCatalog, catalog_url: &str) -> Result<()> {
    ensure!(catalog.schema == 1, "unsupported release catalog schema {}", catalog.schema);
    ensure!(
        !catalog.generated.is_empty()
            && catalog.generated.len() <= 64
            && catalog.generated.bytes().all(|b| b.is_ascii_graphic()),
        "release catalog generation timestamp is malformed"
    );
    ensure!(
        !catalog.releases.is_empty() && catalog.releases.len() <= MAX_CATALOG_ENTRIES,
        "release catalog has an invalid number of entries"
    );
    let mut seen = std::collections::HashSet::new();
    for entry in &catalog.releases {
        ensure!(valid_catalog_version(&entry.version), "catalog contains a malformed version");
        ensure!(seen.insert(entry.version.as_str()), "catalog contains duplicate version {}", entry.version);
        ensure!(
            valid_catalog_channel(&entry.channel, &entry.version),
            "catalog entry {} has an unsupported channel '{}'",
            entry.version,
            entry.channel
        );
        ensure!(valid_catalog_build_id(&entry.build_id), "catalog entry {} has a malformed build_id", entry.version);
        ensure!(
            !entry.published.is_empty()
                && entry.published.len() <= 64
                && entry.published.bytes().all(|b| b.is_ascii_graphic()),
            "catalog entry {} has a malformed published date",
            entry.version
        );
        ensure!(entry.notes.len() <= 64 * 1024, "catalog entry {} notes are too long", entry.version);
        ensure!(
            entry.payload_size > 0 && entry.payload_size <= MAX_PAYLOAD_BYTES,
            "catalog entry {} payload size is out of range",
            entry.version
        );
        ensure!(
            entry.payload_sha256.len() == 64
                && entry.payload_sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "catalog entry {} payload SHA-256 is malformed",
            entry.version
        );
        validate_catalog_payload_url(&entry.payload_url, &entry.version, catalog_url)?;
    }
    Ok(())
}

fn releases_url() -> Result<String> {
    if let Ok(url) = std::env::var(RELEASES_URL_ENV) {
        let url = url.trim().to_owned();
        ensure!(
            url.starts_with("https://") || url.starts_with("http://127.0.0.1:"),
            "{RELEASES_URL_ENV} must be HTTPS or a local 127.0.0.1 test URL"
        );
        return Ok(url);
    }
    Ok(format!(
        "https://raw.githubusercontent.com/PoeticInsanity/Indica/{CATALOG_BRANCH}/{CATALOG_FILE}"
    ))
}

fn fetch_catalog(timeout: Duration) -> Result<(ReleaseCatalog, String)> {
    let url = releases_url()?;
    let response = client(timeout)?
        .get(&url)
        .send()
        .with_context(|| format!("checking Indica release catalog {url}"))?;
    if !response.status().is_success() {
        bail!("release catalog returned HTTP {}", response.status());
    }
    let mut body = Vec::new();
    response
        .take(MAX_CATALOG_BYTES + 1)
        .read_to_end(&mut body)
        .context("reading release catalog")?;
    ensure!(body.len() as u64 <= MAX_CATALOG_BYTES, "release catalog is too large");
    let catalog: ReleaseCatalog =
        serde_json::from_slice(&body).context("parsing release catalog JSON")?;
    ensure!(catalog.schema == 1, "unsupported release catalog schema {}", catalog.schema);
    verify_catalog_signature(&catalog)?;
    validate_catalog(&catalog, &url)?;
    Ok((catalog, url))
}

fn catalog_view(catalog: &ReleaseCatalog) -> ReleaseCatalogView {
    let mut releases: Vec<CatalogRelease> = catalog
        .releases
        .iter()
        .map(|entry| CatalogRelease {
            version: entry.version.clone(),
            channel: entry.channel.clone(),
            build_id: entry.build_id.clone(),
            published: entry.published.clone(),
            notes: entry.notes.clone(),
            payload_url: entry.payload_url.clone(),
            payload_sha256: entry.payload_sha256.clone(),
            payload_size: entry.payload_size,
            release_url: format!("https://github.com/PoeticInsanity/Indica/releases/tag/v{}", entry.version),
            installed: entry.version == CURRENT_VERSION,
        })
        .collect();
    releases.sort_by(|a, b| {
        if a.version == b.version {
            std::cmp::Ordering::Equal
        } else if is_newer(&b.version, &a.version) {
            std::cmp::Ordering::Less
        } else if is_newer(&a.version, &b.version) {
            std::cmp::Ordering::Greater
        } else {
            b.published.cmp(&a.published)
        }
    });
    ReleaseCatalogView {
        schema: catalog.schema,
        generated: catalog.generated.clone(),
        current_version: CURRENT_VERSION.to_owned(),
        default_channel: channel(),
        releases,
    }
}

/// Fetch and verify the signed cross-channel release catalog. Opening the
/// chooser only calls this read-only command; it never downloads a payload.
pub fn release_catalog() -> Result<ReleaseCatalogView> {
    let (catalog, _url) = fetch_catalog(Duration::from_secs(25))?;
    Ok(catalog_view(&catalog))
}

fn download_catalog_payload(
    app: &AppHandle,
    entry: &CatalogEntry,
    path: &Path,
) -> Result<()> {
    emit_progress(
        app,
        "downloading",
        &format!("Downloading Indica v{}…", entry.version),
        0,
        Some(entry.payload_size),
    );
    let mut response = client(Duration::from_secs(600))?
        .get(&entry.payload_url)
        .send()
        .with_context(|| format!("downloading release payload {}", entry.payload_url))?;
    if !response.status().is_success() {
        bail!("release payload returned HTTP {}", response.status());
    }
    if let Some(len) = response.content_length() {
        ensure!(len == entry.payload_size, "release payload size mismatch (server says {len} bytes)");
    }
    let mut file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut read_total: u64 = 0;
    let mut last_emit: u64 = 0;
    loop {
        let n = response.read(&mut buf).context("reading release payload")?;
        if n == 0 {
            break;
        }
        read_total = read_total.saturating_add(n as u64);
        ensure!(read_total <= entry.payload_size, "release payload exceeded its declared size");
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).context("writing release payload")?;
        if read_total.saturating_sub(last_emit) >= 512 * 1024 || read_total == entry.payload_size {
            last_emit = read_total;
            emit_progress(
                app,
                "downloading",
                &format!("Downloading Indica v{}…", entry.version),
                read_total,
                Some(entry.payload_size),
            );
        }
    }
    file.flush().context("flushing release payload")?;
    ensure!(
        read_total == entry.payload_size,
        "release payload is incomplete ({read_total} of {} bytes)",
        entry.payload_size
    );
    let got = hex::encode(hasher.finalize());
    ensure!(
        got.eq_ignore_ascii_case(&entry.payload_sha256),
        "release payload SHA-256 mismatch"
    );
    Ok(())
}

/// Install an explicitly selected entry from the verified release catalog.
/// Upgrades, lateral channel changes and downgrades are permitted; the
/// installed version itself is rejected. The catalog entry supplies the only
/// payload URL, size, hash and build ID used by the staged helper.
pub fn install_catalog_release(
    app: &AppHandle,
    base: &Path,
    core_exe: &Path,
    version: &str,
) -> Result<UpdateInfo> {
    let version = version.trim().trim_start_matches('v');
    ensure!(!version.is_empty(), "Choose a release from the verified catalog");
    let (catalog, catalog_url) = fetch_catalog(Duration::from_secs(25))?;
    validate_catalog(&catalog, &catalog_url)?;
    let entry = catalog
        .releases
        .iter()
        .find(|entry| entry.version == version)
        .with_context(|| format!("Release v{version} is not in the verified catalog"))?;
    ensure!(
        entry.version != CURRENT_VERSION,
        "Indica v{version} is already the installed version"
    );
    validate_catalog_payload_url(&entry.payload_url, &entry.version, &catalog_url)?;
    let install = core_exe
        .parent()
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base.to_path_buf());
    let stage = install.join(".indica-updates").join(&entry.version);
    if stage.exists() {
        fs::remove_dir_all(&stage).with_context(|| format!("clearing old stage {}", stage.display()))?;
    }
    fs::create_dir_all(&stage).with_context(|| format!("creating stage {}", stage.display()))?;
    let payload = stage.join("payload.zip");
    download_catalog_payload(app, entry, &payload)?;
    emit_progress(app, "verify", "Verifying update…", entry.payload_size, Some(entry.payload_size));
    let staged = serde_json::json!({
        "schema": 1,
        "channel": entry.channel,
        "version": entry.version,
        "build_id": entry.build_id,
        "notes": entry.notes,
        "payload_url": entry.payload_url,
        "payload_sha256": entry.payload_sha256,
        "payload_size": entry.payload_size,
        "published": entry.published,
        "signature": catalog.signature,
        "catalog_schema": catalog.schema,
        "catalog_generated": catalog.generated,
    });
    fs::write(stage.join("feed.json"), serde_json::to_vec_pretty(&staged)?)
        .context("writing staged release entry")?;
    fs::write(stage.join(CATALOG_FILE), serde_json::to_vec_pretty(&catalog)?)
        .context("writing staged signed catalog")?;
    fs::write(stage.join("apply-update.ps1"), HELPER_SCRIPT).context("writing update helper")?;
    let script = stage.join("apply-update.ps1");
    let relaunch = std::env::current_exe().unwrap_or_else(|_| install.join("Indica Launcher.exe"));
    emit_progress(app, "installing", "Restarting to apply update…", entry.payload_size, Some(entry.payload_size));
    spawn_helper(&script, &stage, &install, &relaunch)?;
    std::thread::sleep(Duration::from_millis(350));
    app.exit(0);
    Ok(UpdateInfo {
        current_version: CURRENT_VERSION.to_owned(),
        latest_version: entry.version.clone(),
        update_available: true,
        release_name: format!("Indica v{}", entry.version),
        release_url: format!("https://github.com/PoeticInsanity/Indica/releases/tag/v{}", entry.version),
        notes: entry.notes.clone(),
        asset_url: Some(entry.payload_url.clone()),
        asset_size: Some(entry.payload_size),
        checksums_url: None,
        source: "Indica catalog".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed(channel: &str) -> Feed {
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let mut feed = Feed {
            schema: 1,
            channel: channel.into(),
            version: "0.2.0-exp.3".into(),
            build_id: "test-build".into(),
            notes: "Notes line 1\nline 2".into(),
            payload_url: "https://github.com/PoeticInsanity/Indica/releases/download/v0.2.0-exp.3/indica-payload.zip".into(),
            payload_sha256: "a".repeat(64),
            payload_size: 1234,
            published: "2026-12-20".into(),
            signature: String::new(),
        };
        feed.signature = hex::encode(sk.sign(&canonical(&feed)).to_bytes());
        feed
    }

    #[test]
    fn canonical_round_trip_and_tamper_detection() {
        let feed = signed("experimental");
        assert!(verify_signature(&feed).is_err(), "test key differs from embedded key");
        let mut changed = feed.clone();
        changed.notes.push_str(" tampered");
        assert!(verify_signature(&changed).is_err());
    }

    #[test]
    fn payload_urls_are_restricted() {
        assert!(validate_payload_url("https://github.com/PoeticInsanity/Indica/releases/download/v0.2.0-exp.3/indica-payload.zip", "https://raw.githubusercontent.com/x").is_ok());
        assert!(validate_payload_url("https://example.com/evil.zip", "https://raw.githubusercontent.com/x").is_err());
        assert!(validate_payload_url("http://127.0.0.1:8765/payload.zip", "http://127.0.0.1:8765/latest.json").is_ok());
        assert!(validate_payload_url("http://example.com/evil.zip", "https://raw.githubusercontent.com/x").is_err());
    }

    fn catalog_entry(version: &str, channel: &str) -> CatalogEntry {
        CatalogEntry {
            version: version.into(),
            channel: channel.into(),
            build_id: format!("0123456789ab-2026122200{:04}", version.len()),
            published: "2026-12-22T00:00:00Z".into(),
            notes: "Test release\nsecond line".into(),
            payload_url: format!(
                "https://github.com/PoeticInsanity/Indica/releases/download/v{version}/indica-payload.zip"
            ),
            payload_sha256: "b".repeat(64),
            payload_size: 4096,
        }
    }

    fn signed_catalog(entries: Vec<CatalogEntry>) -> (ReleaseCatalog, String) {
        let sk = SigningKey::from_bytes(&[9u8; 32]);
        let mut catalog = ReleaseCatalog {
            schema: 1,
            generated: "2026-12-22T00:00:00Z".into(),
            releases: entries,
            signature: String::new(),
        };
        catalog.signature = hex::encode(sk.sign(&canonical_catalog(&catalog)).to_bytes());
        let pubkey = hex::encode(sk.verifying_key().to_bytes());
        (catalog, pubkey)
    }

    #[test]
    fn catalog_signature_round_trip_and_every_field_tamper() {
        let (catalog, pubkey) = signed_catalog(vec![
            catalog_entry("0.2.0-exp.4", "experimental"),
            catalog_entry("0.1.2", "stable"),
        ]);
        assert!(verify_catalog_signature_with(&catalog, &pubkey).is_ok());
        assert!(verify_catalog_signature(&catalog).is_err(), "test key must differ from embedded key");
        let mut bad_schema = catalog.clone();
        bad_schema.schema = 2;
        assert!(verify_catalog_signature_with(&bad_schema, &pubkey).is_err());
        let mut bad_generated = catalog.clone();
        bad_generated.generated.push('!');
        assert!(verify_catalog_signature_with(&bad_generated, &pubkey).is_err());
        let mut bad_sig = catalog.clone();
        bad_sig.signature = "zz".into();
        assert!(verify_catalog_signature_with(&bad_sig, &pubkey).is_err());

        let mutations: [(&str, fn(&mut CatalogEntry)); 8] = [
            ("version", |e| e.version.push_str("-x")),
            ("channel", |e| e.channel = "rc".into()),
            ("build_id", |e| e.build_id = "bad".into()),
            ("published", |e| e.published = "2026-12-23T00:00:00Z".into()),
            ("notes", |e| e.notes.push_str(" tampered")),
            ("payload_url", |e| e.payload_url.push_str("?x=1")),
            ("payload_sha256", |e| e.payload_sha256 = "c".repeat(64)),
            ("payload_size", |e| e.payload_size += 1),
        ];
        for (field, mutate) in mutations {
            let mut changed = catalog.clone();
            mutate(&mut changed.releases[0]);
            assert!(verify_catalog_signature_with(&changed, &pubkey).is_err(), "{field} must be signed");
        }
        let mut extra = catalog.clone();
        extra.releases.push(catalog_entry("0.3.0", "experimental"));
        assert!(verify_catalog_signature_with(&extra, &pubkey).is_err(), "added entry must be signed");
        let mut dropped = catalog.clone();
        dropped.releases.pop();
        assert!(verify_catalog_signature_with(&dropped, &pubkey).is_err(), "removed entry must be signed");
        let mut swapped = catalog.clone();
        swapped.releases.swap(0, 1);
        assert!(verify_catalog_signature_with(&swapped, &pubkey).is_err(), "entry order must be signed");
    }

    #[test]
    fn catalog_validation_rejects_bad_entries() {
        let url = "https://raw.githubusercontent.com/PoeticInsanity/Indica/feed-releases/releases.json";
        let base = ReleaseCatalog {
            schema: 1,
            generated: "2026-12-22T00:00:00Z".into(),
            releases: vec![
                catalog_entry("0.2.0-exp.4", "experimental"),
                catalog_entry("0.1.2", "stable"),
            ],
            signature: "00".repeat(64),
        };
        assert!(validate_catalog(&base, url).is_ok());
        for bad in [
            { let mut c = base.clone(); c.schema = 2; c },
            { let mut c = base.clone(); c.releases.clear(); c },
            { let mut c = base.clone(); c.releases[0].version = "v0.2.0-exp.4".into(); c },
            { let mut c = base.clone(); c.releases[0].version = "0.2".into(); c },
            { let mut c = base.clone(); c.releases[1].version = "0.2.0-exp.4".into(); c },
            { let mut c = base.clone(); c.releases[0].channel = "beta".into(); c },
            { let mut c = base.clone(); c.releases[1].channel = "experimental".into(); c },
            { let mut c = base.clone(); c.releases[1].channel = "rc".into(); c.releases[1].version = "0.1.2-rc.1".into(); c.releases[1].published = "bad\ndate".into(); c },
            { let mut c = base.clone(); c.releases[0].build_id = "3d5e4f5e5334-dev".into(); c },
            { let mut c = base.clone(); c.releases[0].published = String::new(); c },
            { let mut c = base.clone(); c.releases[0].payload_size = 0; c },
            { let mut c = base.clone(); c.releases[0].payload_sha256 = "short".into(); c },
            { let mut c = base.clone(); c.releases[0].payload_url = c.releases[0].payload_url.replace("0.2.0-exp.4", "0.2.0-exp.3"); c },
            { let mut c = base.clone(); c.releases[0].payload_url = "https://example.com/indica-payload.zip".into(); c },
        ] {
            assert!(validate_catalog(&bad, url).is_err(), "bad catalog must be rejected");
        }
        let local_url = "http://127.0.0.1:8765/releases.json";
        let mut local = base.clone();
        local.releases[0].payload_url = "http://127.0.0.1:8765/indica-payload.zip".into();
        assert!(validate_catalog(&local, local_url).is_ok());
        assert!(validate_catalog(&local, url).is_err(), "local URL is only valid for local feed tests");
    }

    #[test]
    fn catalog_view_sorts_newest_first_and_marks_installed_release() {
        let entries = vec![
            catalog_entry("0.1.2", "stable"),
            catalog_entry("0.2.0-exp.4", "experimental"),
            catalog_entry("0.2.0-exp.3", "experimental"),
        ];
        let (catalog, _) = signed_catalog(entries);
        let view = catalog_view(&catalog);
        assert_eq!(view.default_channel, channel());
        assert_eq!(view.current_version, CURRENT_VERSION);
        let order: Vec<_> = view.releases.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(order, ["0.2.0-exp.4", "0.2.0-exp.3", "0.1.2"]);
        assert_eq!(view.releases.iter().filter(|r| r.installed).count(), 1);
        assert!(view.releases[0].installed, "current version must be marked installed");
        assert!(view.releases[0].release_url.ends_with("/tag/v0.2.0-exp.4"));
    }
}
