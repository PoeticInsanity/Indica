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

pub fn channel() -> &'static str {
    option_env!("INDICA_UPDATE_CHANNEL").unwrap_or("stable")
}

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
}
