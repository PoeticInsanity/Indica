// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! In-game unlock toasts for genuine, already-persisted achievements.
//!
//! This is a read-only bridge consumer of the launcher's ack ledger: it watches
//! `<COROQ_DATA_DIR>\achievements-bridge\acks\acks.json`, selects unlock acks for the
//! current engine session, claims each event in `toasts\shown.json` before offering
//! it through the existing overlay notice queue, and never writes outside that file.
//! Every gate is opt-in and a disabled launch stays inert (no thread, no file I/O).

use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use coroq_gpu::overlay::notice::{self, Notice};

const EVERY: Duration = Duration::from_millis(400);
const ACK_MAX: u64 = 256 * 1024;
const SHOWN_MAX: u64 = 64 * 1024;
const SHOWN_MOST: usize = 256;
const JSON_DEPTH: usize = 16;
const TITLE: &str = "7952987A";
const NAME_MAX: usize = 160;
const ACK_MOST: usize = 256;
const KEY_NAMED: &str = "notice.achievementUnlocked";
const KEY_GENERIC: &str = "notice.achievementUnlockedNoName";
const ACK_DIR: &str = "acks";
const ACK_FILE: &str = "acks.json";
const TOASTS_DIR: &str = "toasts";
const SHOWN_FILE: &str = "shown.json";

static WARNED_SHOWN: AtomicBool = AtomicBool::new(false);

fn warn_shown_once() {
    if !WARNED_SHOWN.swap(true, Ordering::Relaxed) {
        tracing::warn!("achievement notices: shown ledger could not be saved; unlock toasts wait for it");
    }
}

#[derive(Clone, Debug, Default)]
struct EnvValues {
    achievements: Option<String>,
    session: Option<String>,
    notices: Option<String>,
    data_dir: Option<String>,
}

impl EnvValues {
    fn from_process() -> Self {
        let var = |name: &str| std::env::var(name).ok();
        Self {
            achievements: var("COROQ_ACHIEVEMENTS"),
            session: var("COROQ_ACHIEVEMENTS_SESSION"),
            notices: var("COROQ_ACHIEVEMENT_NOTICES"),
            data_dir: var("COROQ_DATA_DIR"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorkerConfig {
    session_id: String,
    bridge: PathBuf,
    notices_enabled: bool,
}

impl WorkerConfig {
    fn ack_path(&self) -> PathBuf {
        self.bridge.join(ACK_DIR).join(ACK_FILE)
    }

    fn shown_path(&self) -> PathBuf {
        self.bridge.join(TOASTS_DIR).join(SHOWN_FILE)
    }
}

fn valid_session(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn notices_setting_on(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn valid_data_dir(raw: &str) -> Option<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        return None;
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return None;
    }
    if raw.split(['\\', '/']).any(|part| part == "." || part == "..") {
        return None;
    }
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {}
            Component::CurDir | Component::ParentDir => return None,
        }
    }
    Some(path.to_path_buf())
}

fn config_from_values(values: &EnvValues, notice_enabled: impl FnOnce() -> bool) -> Option<WorkerConfig> {
    if values.achievements.as_deref() != Some("1") {
        return None;
    }
    let session = values.session.as_deref().filter(|s| valid_session(s))?;
    if !notices_setting_on(values.notices.as_deref()) {
        return None;
    }
    let data = valid_data_dir(values.data_dir.as_deref()?)?;
    if !notice_enabled() {
        return None;
    }
    Some(WorkerConfig {
        session_id: session.to_owned(),
        bridge: data.join("achievements-bridge"),
        notices_enabled: true,
    })
}

fn start_with_once(once: &OnceLock<()>, config: Option<WorkerConfig>, spawn: impl FnOnce(WorkerConfig) -> bool) -> bool {
    if once.get().is_some() {
        return false;
    }
    let mut started = false;
    once.get_or_init(|| {
        if let Some(config) = config {
            started = spawn(config);
        }
    });
    started
}

fn spawn_worker(config: WorkerConfig) -> bool {
    let spawned = thread::Builder::new()
        .name("coroq-ach-notices".into())
        .spawn(move || worker_loop(config, notice::offer));
    match spawned {
        Ok(_) => {
            tracing::info!("achievement notices: watching persisted unlock acks for unlock toasts");
            true
        }
        Err(_) => {
            tracing::warn!("achievement notices: no thread to watch persisted unlock acks");
            false
        }
    }
}

pub(super) fn start() {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.get().is_some() {
        return;
    }
    let values = EnvValues::from_process();
    let config = config_from_values(&values, notice::enabled);
    let off = config.is_none();
    let started = start_with_once(&ONCE, config, spawn_worker);
    if !started && off {
        tracing::info!("achievement notices: off (gates not met)");
    }
}

fn worker_loop(config: WorkerConfig, mut offer: impl FnMut(Notice)) {
    let mut scanner = Scanner::load(&config);
    loop {
        let _ = scanner.poll(&config, &mut offer);
        thread::park_timeout(EVERY);
    }
}

// ---------------------------------------------------------------------------
// Bounded strict JSON (RFC 8259, unique object keys, depth 16, finite numbers)

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        let Json::Object(fields) = self else { return None };
        fields.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_int(&self) -> Option<i64> {
        match self {
            Json::Number(text) if !text.contains(['.', 'e', 'E']) => text.parse::<i64>().ok(),
            _ => None,
        }
    }
}

fn parse_strict_json(text: &str) -> Option<Json> {
    let mut parser = Parser { bytes: text.as_bytes(), at: 0 };
    parser.space();
    let value = parser.value(0)?;
    parser.space();
    (parser.at == parser.bytes.len()).then_some(value)
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        self.space();
        match *self.bytes.get(self.at)? {
            b'n' => self.literal(b"null", Json::Null),
            b't' => self.literal(b"true", Json::Bool(true)),
            b'f' => self.literal(b"false", Json::Bool(false)),
            b'"' => self.string().map(Json::String),
            b'[' if depth < JSON_DEPTH => self.array(depth + 1),
            b'{' if depth < JSON_DEPTH => self.object(depth + 1),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn literal(&mut self, literal: &[u8], value: Json) -> Option<Json> {
        if self.bytes.get(self.at..self.at + literal.len())? == literal {
            self.at += literal.len();
            Some(value)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        match *self.bytes.get(self.at)? {
            b'0' => {
                self.at += 1;
                if matches!(self.bytes.get(self.at), Some(b'0'..=b'9')) {
                    return None;
                }
            }
            b'1'..=b'9' => {
                self.at += 1;
                while matches!(self.bytes.get(self.at), Some(b'0'..=b'9')) {
                    self.at += 1;
                }
            }
            _ => return None,
        }
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            let digits = self.at;
            while matches!(self.bytes.get(self.at), Some(b'0'..=b'9')) {
                self.at += 1;
            }
            if self.at == digits {
                return None;
            }
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            let digits = self.at;
            while matches!(self.bytes.get(self.at), Some(b'0'..=b'9')) {
                self.at += 1;
            }
            if self.at == digits {
                return None;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
        Some(Json::Number(text.to_owned()))
    }

    fn hex4(&mut self) -> Option<u16> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = *self.bytes.get(self.at)?;
            self.at += 1;
            let digit = match byte {
                b'0'..=b'9' => u16::from(byte - b'0'),
                b'a'..=b'f' => u16::from(byte - b'a') + 10,
                b'A'..=b'F' => u16::from(byte - b'A') + 10,
                _ => return None,
            };
            value = (value << 4) | digit;
        }
        Some(value)
    }

    fn string(&mut self) -> Option<String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out = String::new();
        let mut run = self.at;
        loop {
            let byte = *self.bytes.get(self.at)?;
            match byte {
                b'"' => {
                    out.push_str(std::str::from_utf8(&self.bytes[run..self.at]).ok()?);
                    self.at += 1;
                    return Some(out);
                }
                b'\\' => {
                    out.push_str(std::str::from_utf8(&self.bytes[run..self.at]).ok()?);
                    self.at += 1;
                    let escape = *self.bytes.get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let ch = if (0xD800..=0xDBFF).contains(&first) {
                                if self.bytes.get(self.at) != Some(&b'\\') || self.bytes.get(self.at + 1) != Some(&b'u') {
                                    return None;
                                }
                                self.at += 2;
                                let second = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return None;
                                }
                                let code = 0x1_0000 + ((u32::from(first - 0xD800) << 10) | u32::from(second - 0xDC00));
                                char::from_u32(code)?
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                return None;
                            } else {
                                char::from_u32(u32::from(first))?
                            };
                            out.push(ch);
                        }
                        _ => return None,
                    }
                    run = self.at;
                }
                0x00..=0x1F => return None,
                _ => self.at += 1,
            }
        }
    }

    fn array(&mut self, depth: usize) -> Option<Json> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.bytes.get(self.at) == Some(&b']') {
            self.at += 1;
            return Some(Json::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.space();
            match *self.bytes.get(self.at)? {
                b',' => {
                    self.at += 1;
                }
                b']' => {
                    self.at += 1;
                    return Some(Json::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn object(&mut self, depth: usize) -> Option<Json> {
        self.at += 1;
        let mut fields = Vec::new();
        self.space();
        if self.bytes.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Some(Json::Object(fields));
        }
        loop {
            self.space();
            let key = self.string()?;
            if fields.iter().any(|(existing, _)| existing == &key) {
                return None;
            }
            self.space();
            if self.bytes.get(self.at) != Some(&b':') {
                return None;
            }
            self.at += 1;
            let value = self.value(depth)?;
            fields.push((key, value));
            self.space();
            match *self.bytes.get(self.at)? {
                b',' => {
                    self.at += 1;
                }
                b'}' => {
                    self.at += 1;
                    return Some(Json::Object(fields));
                }
                _ => return None,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Validation, selection and toasts

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ack {
    event_id: String,
    session_id: String,
    title_id: String,
    achievement_id: i64,
    percent: i64,
    observed_at_utc: String,
    status: String,
    unlock: bool,
    unlocked_at_utc: Option<String>,
    name: Option<String>,
}

fn parse_ack(value: &Json) -> Option<Ack> {
    if !matches!(value, Json::Object(_)) {
        return None;
    }
    let text = |key: &str| value.get(key).and_then(Json::as_str).map(str::to_owned);
    let unlocked_at_utc = match value.get("unlocked_at_utc") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) => Some(text.clone()),
        Some(_) => return None,
    };
    let name = match value.get("name") {
        None | Some(Json::Null) => None,
        Some(Json::String(text)) => Some(text.clone()),
        Some(_) => None,
    };
    Some(Ack {
        event_id: text("event_id")?,
        session_id: text("session_id")?,
        title_id: text("title_id")?,
        achievement_id: value.get("achievement_id").and_then(Json::as_int)?,
        percent: value.get("percent").and_then(Json::as_int)?,
        observed_at_utc: text("observed_at_utc")?,
        status: text("status")?,
        unlock: value.get("unlock").and_then(Json::as_bool)?,
        unlocked_at_utc,
        name,
    })
}

fn valid_event_id(event_id: &str, session_id: &str) -> bool {
    if event_id.is_empty()
        || event_id.len() > 64
        || !event_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return false;
    }
    let Some(sequence) = event_id.strip_prefix(session_id).and_then(|rest| rest.strip_prefix('-')) else {
        return false;
    };
    if sequence.is_empty() || !sequence.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if sequence.len() > 1 && sequence.starts_with('0') {
        return false;
    }
    sequence.parse::<u64>().is_ok_and(|number| number.to_string() == sequence)
}

fn valid_shown_id(event_id: &str) -> bool {
    !event_id.is_empty()
        && event_id.len() <= 64
        && event_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_utc(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return false;
    }
    let digits = |from: usize, len: usize| -> Option<u32> {
        let part = bytes.get(from..from + len)?;
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some(part.iter().fold(0u32, |total, &byte| total * 10 + u32::from(byte - b'0')))
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        digits(0, 4),
        digits(5, 2),
        digits(8, 2),
        digits(11, 2),
        digits(14, 2),
        digits(17, 2),
    ) else {
        return false;
    };
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn eligible_ack(ack: &Ack, session_id: &str) -> bool {
    ack.title_id == TITLE
        && ack.session_id == session_id
        && ack.status == "persisted"
        && ack.unlock
        && ack.percent == 100
        && (1..=i64::from(i32::MAX)).contains(&ack.achievement_id)
        && valid_event_id(&ack.event_id, session_id)
        && valid_utc(&ack.observed_at_utc)
        && ack
            .unlocked_at_utc
            .as_deref()
            .is_some_and(|unlocked| unlocked == ack.observed_at_utc && valid_utc(unlocked))
}

fn sanitize_name(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let cleaned: String = raw.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut limited: String = trimmed.chars().take(NAME_MAX).collect();
    let shortened = limited.trim_end().len();
    limited.truncate(shortened);
    (!limited.is_empty()).then_some(limited)
}

fn texts_for(name: Option<&str>) -> Vec<(String, String)> {
    match name {
        Some(name) => super::notice::in_every_language(KEY_NAMED, &[name]),
        None => super::notice::in_every_language(KEY_GENERIC, &[]),
    }
}

fn notice_for(event_id: &str, texts: Vec<(String, String)>) -> Notice {
    Notice { id: format!("ach-unlock-{event_id}"), version: "1".to_owned(), texts }
}

fn read_ack_file(path: &Path) -> Vec<Ack> {
    let Some(bytes) = read_limited(path, ACK_MAX) else { return Vec::new() };
    let Ok(text) = std::str::from_utf8(&bytes) else { return Vec::new() };
    let Some(root) = parse_strict_json(text) else { return Vec::new() };
    if root.get("schema").and_then(Json::as_int) != Some(1) {
        return Vec::new();
    }
    let Some(entries) = root.get("acks").and_then(Json::as_array) else { return Vec::new() };
    if entries.len() > ACK_MOST {
        return Vec::new();
    }
    entries.iter().filter_map(parse_ack).collect()
}

fn read_limited(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.by_ref().take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    Some(bytes)
}

fn load_shown(path: &Path) -> Vec<String> {
    let Some(bytes) = read_limited(path, SHOWN_MAX) else { return Vec::new() };
    let Ok(text) = std::str::from_utf8(&bytes) else { return Vec::new() };
    let Some(root) = parse_strict_json(text) else { return Vec::new() };
    if root.get("schema").and_then(Json::as_int) != Some(1) {
        return Vec::new();
    }
    let Some(items) = root.get("shown").and_then(Json::as_array) else { return Vec::new() };
    let mut shown: Vec<String> = Vec::new();
    for item in items {
        let Some(id) = item.as_str() else { return Vec::new() };
        if !valid_shown_id(id) {
            return Vec::new();
        }
        if !shown.iter().any(|seen| seen == id) {
            shown.push(id.to_owned());
        }
    }
    if shown.len() > SHOWN_MOST {
        shown.drain(..shown.len() - SHOWN_MOST);
    }
    shown
}

fn save_shown(path: &Path, shown: &[String]) -> io::Result<()> {
    let mut text = serde_json::to_string(&serde_json::json!({ "schema": 1, "shown": shown }))
        .map_err(|e| io::Error::other(e.to_string()))?;
    text.push('\n');
    super::editor::replace(path, text)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AckStamp {
    Missing,
    TooLarge,
    Present { modified: Option<SystemTime>, len: u64 },
}

fn ack_stamp(path: &Path) -> AckStamp {
    let Ok(meta) = std::fs::metadata(path) else { return AckStamp::Missing };
    if !meta.is_file() {
        return AckStamp::Missing;
    }
    if meta.len() > ACK_MAX {
        return AckStamp::TooLarge;
    }
    AckStamp::Present { modified: meta.modified().ok(), len: meta.len() }
}

struct Scanner {
    shown: Vec<String>,
    ack_stamp: Option<AckStamp>,
}

impl Scanner {
    fn load(config: &WorkerConfig) -> Self {
        let shown = if config.notices_enabled { load_shown(&config.shown_path()) } else { Vec::new() };
        Self { shown, ack_stamp: None }
    }

    fn poll(&mut self, config: &WorkerConfig, offer: &mut dyn FnMut(Notice)) -> usize {
        if !config.notices_enabled {
            return 0;
        }
        let ack_path = config.ack_path();
        let stamp = ack_stamp(&ack_path);
        if self.ack_stamp == Some(stamp) {
            return 0;
        }
        self.ack_stamp = Some(stamp);
        let acks = match stamp {
            AckStamp::Present { .. } => read_ack_file(&ack_path),
            AckStamp::Missing | AckStamp::TooLarge => Vec::new(),
        };
        let mut offered = 0;
        for ack in acks {
            if !eligible_ack(&ack, &config.session_id) {
                continue;
            }
            if self.shown.iter().any(|id| id == &ack.event_id) {
                continue;
            }
            let name = sanitize_name(ack.name.as_deref());
            let texts = texts_for(name.as_deref());
            let notice = notice_for(&ack.event_id, texts);
            let before = self.shown.clone();
            self.shown.push(ack.event_id.clone());
            if self.shown.len() > SHOWN_MOST {
                let over = self.shown.len() - SHOWN_MOST;
                self.shown.drain(..over);
            }
            if let Err(_error) = save_shown(&config.shown_path(), &self.shown) {
                self.shown = before;
                warn_shown_once();
                continue;
            }
            offer(notice);
            offered += 1;
        }
        offered
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::fs;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::{Value, json};

    use super::super::lang::Lang;
    use super::super::locale;
    use super::*;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("coroq-ach-notice-{}-{label}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn bridge_for(dir: &TempDir) -> PathBuf {
        dir.path().join("data").join("achievements-bridge")
    }

    fn config_for(dir: &TempDir, session: &str, notices_enabled: bool) -> WorkerConfig {
        WorkerConfig {
            session_id: session.to_owned(),
            bridge: bridge_for(dir),
            notices_enabled,
        }
    }

    fn write_bytes(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("parent");
        }
        fs::write(path, bytes).expect("write");
    }

    fn write_str(path: &Path, text: &str) {
        write_bytes(path, text.as_bytes());
    }

    fn valid_ack(event_id: &str, session: &str) -> Value {
        json!({
            "event_id": event_id,
            "session_id": session,
            "title_id": "7952987A",
            "achievement_id": 1,
            "percent": 100,
            "observed_at_utc": "2026-12-27T20:00:00Z",
            "status": "persisted",
            "unlock": true,
            "unlocked_at_utc": "2026-12-27T20:00:00Z",
            "name": "Catalog achievement"
        })
    }

    fn ledger(acks: Vec<Value>) -> String {
        json!({ "schema": 1, "acks": acks }).to_string()
    }

    fn write_acks(config: &WorkerConfig, text: &str) {
        write_str(&config.ack_path(), text);
    }

    fn scan(config: &WorkerConfig, scanner: &mut Scanner) -> Vec<Notice> {
        let mut offers = Vec::new();
        let mut sink = |notice: Notice| offers.push(notice);
        let _ = scanner.poll(config, &mut sink);
        offers
    }

    fn run_ledger(label: &str, text: &str) -> Vec<Notice> {
        let dir = TempDir::new(label);
        let config = config_for(&dir, "sessA", true);
        write_acks(&config, text);
        let mut scanner = Scanner::load(&config);
        scan(&config, &mut scanner)
    }

    fn english(notice: &Notice) -> &str {
        notice.texts.iter().find(|(code, _)| code == "en").expect("en text").1.as_str()
    }

    #[test]
    fn gates_require_exact_opt_in_valid_session_notices_and_absolute_data_dir() {
        let dir = TempDir::new("gates");
        let data = dir.path().to_string_lossy().into_owned();
        let base = ||
            EnvValues {
                achievements: Some("1".into()),
                session: Some("Sess_1".into()),
                notices: None,
                data_dir: Some(data.clone()),
            };
        let config = config_from_values(&base(), || true).expect("all gates pass");
        assert_eq!(config.session_id, "Sess_1");
        assert_eq!(config.bridge, Path::new(&data).join("achievements-bridge"));
        assert!(config.notices_enabled);

        for bad in [None, Some(""), Some("0"), Some("true"), Some("1 "), Some(" 1"), Some("2")] {
            let mut values = base();
            values.achievements = bad.map(str::to_owned);
            assert!(config_from_values(&values, || true).is_none(), "achievements {bad:?}");
        }

        for good in ["a", "Abc_123-xyZ", &"a".repeat(32)] {
            let mut values = base();
            values.session = Some(good.into());
            assert!(config_from_values(&values, || true).is_some(), "session {good:?}");
        }
        for bad in ["", " ", "a b", "bad/dot", "bad.dot", "é", &"a".repeat(33), "abc\n"] {
            let mut values = base();
            values.session = Some(bad.into());
            assert!(config_from_values(&values, || true).is_none(), "session {bad:?}");
        }
        let mut missing = base();
        missing.session = None;
        assert!(config_from_values(&missing, || true).is_none());

        for (value, expected) in [(None, true), (Some("1"), true), (Some(""), true), (Some("00"), true), (Some(" 0 "), false), (Some("\t0\n"), false), (Some("0"), false)] {
            let mut values = base();
            values.notices = value.map(str::to_owned);
            assert_eq!(config_from_values(&values, || true).is_some(), expected, "notices {value:?}");
        }

        let mut notice_called = false;
        assert!(config_from_values(&base(), || {
            notice_called = true;
            false
        })
        .is_none());
        assert!(notice_called);
        let mut called = false;
        let mut no_notices = base();
        no_notices.notices = Some("0".into());
        assert!(config_from_values(&no_notices, || {
            called = true;
            true
        })
        .is_none());
        assert!(!called, "disabled achievements-opt-out does not even query notice::enabled");
        let mut bad_enable = base();
        bad_enable.achievements = Some("0".into());
        let mut called = false;
        assert!(config_from_values(&bad_enable, || {
            called = true;
            true
        })
        .is_none());
        assert!(!called);

        let good_dir = data.clone();
        for bad in [
            None,
            Some("".into()),
            Some("relative\\dir".into()),
            Some(".\\data".into()),
            Some("C:relative".into()),
            Some(format!("{good_dir}\\..\\other")),
            Some(format!("{good_dir}\\.")),
            Some(format!("{good_dir}\0bad")),
            Some("\\rooted-without-drive".into()),
        ] {
            let mut values = base();
            values.data_dir = bad.clone();
            assert!(config_from_values(&values, || true).is_none(), "data dir {bad:?}");
        }
        let mut values = base();
        values.data_dir = Some(format!("{good_dir}\\nested"));
        assert!(config_from_values(&values, || true).is_some());
    }

    #[test]
    fn disabled_gates_never_spawn_a_worker_or_touch_files() {
        let dir = TempDir::new("disabled");
        let data = dir.path().join("data");
        let values = EnvValues {
            achievements: None,
            session: Some("sessA".into()),
            notices: None,
            data_dir: Some(data.to_string_lossy().into_owned()),
        };
        let config = config_from_values(&values, || true);
        assert!(config.is_none());
        let mut spawned = 0;
        let once = OnceLock::new();
        assert!(!start_with_once(&once, config, |_| {
            spawned += 1;
            true
        }));
        assert!(!start_with_once(&once, None, |_| {
            spawned += 1;
            true
        }));
        assert_eq!(spawned, 0);
        assert!(!data.exists(), "disabled start creates no bridge directory");

        let mut calls = 0;
        let once = OnceLock::new();
        let enabled = WorkerConfig {
            session_id: "sessA".into(),
            bridge: bridge_for(&dir),
            notices_enabled: true,
        };
        assert!(start_with_once(&once, Some(enabled.clone()), |_| {
            calls += 1;
            true
        }));
        assert!(!start_with_once(&once, Some(enabled), |_| {
            calls += 1;
            true
        }));
        assert_eq!(calls, 1, "start is idempotent");
    }

    #[test]
    fn strict_json_parser_rejects_depth_duplicates_and_bad_numbers() {
        let depth = |levels: usize| format!("{}0{}", "[".repeat(levels), "]".repeat(levels));
        assert!(parse_strict_json(&depth(16)).is_some());
        assert!(parse_strict_json(&depth(17)).is_none());
        for bad in [
            "{\"a\":1,\"a\":2}",
            "{\"a\":[1,2,],\"b\":0}",
            "{\"a\":NaN}",
            "{\"a\":Infinity}",
            "{\"a\":01}",
            "{\"a\":.5}",
            "{\"a\":1.}",
            "{\"a\":1e}",
            "{\"a\":\"\\uD800\"}",
            "{\"a\":\"\\uDC00\"}",
            "{\"a\":\"\\x00\"}",
            "{\"a\":\"raw\ncontrol\"}",
            "{\"a\":1} trailing",
            "",
            " ",
            "[] {}",
        ] {
            assert!(parse_strict_json(bad).is_none(), "{bad:?}");
        }
        assert!(parse_strict_json("{\"a\":\"\\uD83D\\uDE00\"}").is_some());
        assert_eq!(parse_strict_json(" {\"a\":-12.5e+2} ").unwrap().get("a"), Some(&Json::Number("-12.5e+2".into())));
    }

    #[test]
    fn utc_timestamps_are_canonical_real_calendar_times() {
        for good in [
            "2026-12-27T20:00:00Z",
            "2024-02-29T00:00:00Z",
            "2000-02-29T23:59:59Z",
            "2026-01-31T01:02:03Z",
        ] {
            assert!(valid_utc(good), "{good}");
        }
        for bad in [
            "",
            "2026-12-27 20:00:00Z",
            "2026-12-27T20:00:00",
            "2026-12-27t20:00:00z",
            "2026-12-27T20:00:00+00:00",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "2023-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-12-27T24:00:00Z",
            "2026-12-27T20:60:00Z",
            "2026-12-27T20:00:60Z",
            "0000-01-01T00:00:00Z",
            "2026-12-27T20:00:00Z\n",
        ] {
            assert!(!valid_utc(bad), "{bad:?}");
        }
    }

    #[test]
    fn names_remove_controls_trim_truncate_and_fall_back() {
        assert_eq!(sanitize_name(None), None);
        assert_eq!(sanitize_name(Some("")), None);
        assert_eq!(sanitize_name(Some("   ")), None);
        assert_eq!(sanitize_name(Some("\u{7}\u{1}\n")), None);
        assert_eq!(sanitize_name(Some("  \u{7}First\u{1} Steps\n ")), Some("First Steps".into()));
        let long = "é".repeat(200);
        let limited = sanitize_name(Some(&long)).expect("limited name");
        assert_eq!(limited.chars().count(), NAME_MAX);
        let spaced = format!("  {}  ", "a".repeat(170));
        assert_eq!(sanitize_name(Some(&spaced)).unwrap().chars().count(), NAME_MAX);
    }

    #[test]
    fn localized_keys_exist_in_harmony_in_every_language() {
        let mut named_texts = HashSet::new();
        let mut generic_texts = HashSet::new();
        for &lang in &Lang::ALL {
            let named = locale::get(lang, KEY_NAMED).expect("named localization");
            let generic = locale::get(lang, KEY_GENERIC).expect("generic localization");
            assert!(!named.trim().is_empty() && !generic.trim().is_empty(), "{}", lang.code());
            assert!(!named.chars().any(char::is_control) && !generic.chars().any(char::is_control));
            assert_eq!(named.matches("{0}").count(), 1, "{} named placeholder", lang.code());
            assert!(!generic.contains('{') && !generic.contains('}'), "{} generic placeholder", lang.code());
            named_texts.insert(named);
            generic_texts.insert(generic);
        }
        assert_eq!(named_texts.len(), 9);
        assert_eq!(generic_texts.len(), 9);

        let named = texts_for(Some("First Steps"));
        let generic = texts_for(None);
        assert_eq!(named.len(), 9);
        assert_eq!(generic.len(), 9);
        assert_eq!(named.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(), Lang::ALL.map(Lang::code).to_vec());
        assert_eq!(generic.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(), Lang::ALL.map(Lang::code).to_vec());
        let mut seen_named = HashSet::new();
        let mut seen_generic = HashSet::new();
        for ((named_code, named), (generic_code, generic)) in named.iter().zip(&generic) {
            assert_eq!(named_code, generic_code);
            assert!(named.contains("First Steps"), "{named_code}: {named}");
            assert!(!named.contains("{0}") && !named.contains('{') && !named.contains('}'), "{named_code}: {named}");
            assert!(!generic.trim().is_empty() && !generic.contains('{') && !generic.contains('}'), "{generic_code}: {generic}");
            assert!(seen_named.insert(named.to_owned()));
            assert!(seen_generic.insert(generic.to_owned()));
        }
        assert_eq!(seen_named.len(), 9);
        assert_eq!(seen_generic.len(), 9);
    }

    #[test]
    fn valid_unlock_ack_offers_the_deterministic_localized_notice() {
        let dir = TempDir::new("valid");
        let config = config_for(&dir, "sessA", true);
        let ack = valid_ack("sessA-1", "sessA");
        write_acks(&config, &ledger(vec![ack]));
        let mut scanner = Scanner::load(&config);
        let offers = scan(&config, &mut scanner);
        assert_eq!(offers.len(), 1);
        let notice = &offers[0];
        assert_eq!(notice.id, "ach-unlock-sessA-1");
        assert_eq!(notice.version, "1");
        assert_eq!(notice.texts, texts_for(Some("Catalog achievement")));
        assert_eq!(notice.texts.len(), 9);
        assert!(english(notice).contains("Catalog achievement"));
        assert!(!english(notice).contains("{0}"));
        let raw = fs::read_to_string(config.shown_path()).expect("shown ledger");
        let shown: Value = serde_json::from_str(&raw).expect("shown json");
        assert_eq!(shown, json!({ "schema": 1, "shown": ["sessA-1"] }));
    }

    #[test]
    fn name_sanitizing_and_generic_fallback_reach_the_localized_text() {
        let mut ack = valid_ack("sessA-1", "sessA");
        ack["name"] = json!("  \u{7}First\u{1} Steps  ");
        let offers = run_ledger("named", &ledger(vec![ack]));
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].texts, texts_for(Some("First Steps")));
        assert!(!english(&offers[0]).contains('\u{7}'));

        for name in [json!("   "), json!("\u{7}\n"), Value::Null, json!(123), json!({"x": 1})] {
            let mut ack = valid_ack("sessA-2", "sessA");
            ack["name"] = name.clone();
            let offers = run_ledger("generic", &ledger(vec![ack]));
            assert_eq!(offers.len(), 1, "name {name}");
            assert_eq!(offers[0].texts, texts_for(None), "name {name}");
            assert!(english(&offers[0]).len() > 0);
            assert!(!offers[0].texts.iter().any(|(_, text)| text.contains('{') || text.contains('}')));
        }

        let long = "x".repeat(300);
        let mut ack = valid_ack("sessA-3", "sessA");
        ack["name"] = json!(long);
        let offers = run_ledger("long", &ledger(vec![ack]));
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].texts, texts_for(Some(&"x".repeat(NAME_MAX))));
    }

    #[test]
    fn only_persisted_current_session_unlocks_with_valid_fields_are_selected() {
        let valid = valid_ack("sessA-1", "sessA");
        let cases: [(&str, Box<dyn Fn(&mut Value)>); 27] = [
            ("ignored", Box::new(|a| a["status"] = json!("ignored"))),
            ("rejected", Box::new(|a| a["status"] = json!("rejected"))),
            ("other-status", Box::new(|a| a["status"] = json!("unknown"))),
            ("unlock-false", Box::new(|a| a["unlock"] = json!(false))),
            ("percent-99", Box::new(|a| a["percent"] = json!(99))),
            ("percent-float", Box::new(|a| a["percent"] = json!(100.0))),
            ("percent-string", Box::new(|a| a["percent"] = json!("100"))),
            ("percent-bool", Box::new(|a| a["percent"] = json!(true))),
            ("id-zero", Box::new(|a| a["achievement_id"] = json!(0))),
            ("id-negative", Box::new(|a| a["achievement_id"] = json!(-1))),
            ("id-float", Box::new(|a| a["achievement_id"] = json!(1.0))),
            ("id-string", Box::new(|a| a["achievement_id"] = json!("1"))),
            ("id-too-big", Box::new(|a| a["achievement_id"] = json!(2147483648i64))),
            ("wrong-title", Box::new(|a| a["title_id"] = json!("7952987B"))),
            ("old-session", Box::new(|a| a["session_id"] = json!("sessOld"))),
            ("event-other-prefix", Box::new(|a| a["event_id"] = json!("other-1"))),
            ("event-leading-zero", Box::new(|a| a["event_id"] = json!("sessA-01"))),
            ("event-no-seq", Box::new(|a| a["event_id"] = json!("sessA-"))),
            ("event-non-digit", Box::new(|a| a["event_id"] = json!("sessA-x"))),
            ("event-extra", Box::new(|a| a["event_id"] = json!("sessA-1-extra"))),
            ("event-too-long", Box::new(|a| a["event_id"] = json!(format!("sessA-{}", "1".repeat(60))))),
            ("observed-bad", Box::new(|a| a["observed_at_utc"] = json!("2026-02-30T00:00:00Z"))),
            ("observed-offset", Box::new(|a| a["observed_at_utc"] = json!("2026-12-27T20:00:00+00:00"))),
            ("unlocked-mismatch", Box::new(|a| a["unlocked_at_utc"] = json!("2026-12-27T20:00:01Z"))),
            ("unlocked-missing", Box::new(|a| {
                a.as_object_mut().unwrap().remove("unlocked_at_utc");
            })),
            ("unlocked-null", Box::new(|a| a["unlocked_at_utc"] = Value::Null)),
            ("unlocked-bad", Box::new(|a| a["unlocked_at_utc"] = json!("not-a-date"))),
        ];
        for (label, mutate) in cases {
            let mut ack = valid.clone();
            mutate(&mut ack);
            let offers = run_ledger("selection", &ledger(vec![ack]));
            assert!(offers.is_empty(), "{label}: {:?}", offers.first().map(|n| &n.id));
        }
        let wrong_session = run_ledger("warn", &ledger(vec![valid_ack("sessOld-1", "sessOld")]));
        assert!(wrong_session.is_empty());

        let mut leap = valid_ack("sessA-7", "sessA");
        leap["observed_at_utc"] = json!("2024-02-29T23:59:59Z");
        leap["unlocked_at_utc"] = json!("2024-02-29T23:59:59Z");
        leap["achievement_id"] = json!(54);
        let extra = run_ledger("extra", &ledger(vec![leap]));
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].id, "ach-unlock-sessA-7");

        let mut required = valid.clone();
        required.as_object_mut().unwrap().remove("status");
        assert!(run_ledger("missing", &ledger(vec![required])).is_empty());
        let mut wrong_type = valid.clone();
        wrong_type["unlock"] = json!("true");
        assert!(run_ledger("wrongtype", &ledger(vec![wrong_type])).is_empty());
    }

    #[test]
    fn duplicate_keys_depth_limits_corrupt_ledgers_and_bounds_are_rejected() {
        let bad_roots = [
            "not json".to_owned(),
            "[]".to_owned(),
            "{\"schema\":2,\"acks\":[]}".to_owned(),
            "{\"schema\":\"1\",\"acks\":[]}".to_owned(),
            "{\"schema\":1,\"acks\":{}}".to_owned(),
            "{\"schema\":1,\"acks\":[],\"schema\":1}".to_owned(),
            "{\"schema\":1,\"acks\":[{\"event_id\":\"sessA-1\",\"event_id\":\"sessA-1\",\"session_id\":\"sessA\",\"title_id\":\"7952987A\",\"achievement_id\":1,\"percent\":100,\"observed_at_utc\":\"2026-12-27T20:00:00Z\",\"status\":\"persisted\",\"unlock\":true,\"unlocked_at_utc\":\"2026-12-27T20:00:00Z\"}]}".to_owned(),
            "{\"schema\":1,\"acks\":[{\"event_id\":\"sessA-1\",\"percent\":NaN}]}".to_owned(),
        ];
        for text in bad_roots {
            assert!(run_ledger("badroot", &text).is_empty(), "{text}");
        }
        let deep = format!("{{\"schema\":1,\"acks\":[{}]}}", "[\"x\"],".repeat(1) + &"[".repeat(18) + &"]".repeat(18));
        assert!(run_ledger("deep", &deep).is_empty());

        let mut too_many = Vec::new();
        for index in 0..257 {
            let mut ack = valid_ack(&format!("sessA-{index}"), "sessA");
            ack["achievement_id"] = json!(index + 1);
            too_many.push(ack);
        }
        assert!(run_ledger("toomany", &ledger(too_many)).is_empty());

        let malformed_sibling = vec![valid_ack("sessA-1", "sessA"), json!({"event_id":"sessA-2"})];
        assert_eq!(run_ledger("sibling", &ledger(malformed_sibling)).len(), 1);

        let dir = TempDir::new("oversized");
        let config = config_for(&dir, "sessA", true);
        let mut big = format!("{{\"schema\":1,\"acks\":[{}]}}", valid_ack("sessA-1", "sessA"));
        big.push_str(&" ".repeat((ACK_MAX as usize) - big.len() + 1));
        assert!(big.len() as u64 > ACK_MAX);
        write_acks(&config, &big);
        let mut scanner = Scanner::load(&config);
        assert!(scan(&config, &mut scanner).is_empty());

        write_bytes(&config.ack_path(), b"{\"schema\":1,\"acks\":[{\"name\":\"\xff\"}]}");
        let mut scanner = Scanner::load(&config);
        assert!(scan(&config, &mut scanner).is_empty());
    }

    #[test]
    fn claim_before_offer_dedupe_replay_and_restart_never_duplicate() {
        let dir = TempDir::new("dedupe");
        let config = config_for(&dir, "sessA", true);
        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA")]));
        let mut scanner = Scanner::load(&config);
        let mut first = Vec::new();
        let shown_path = config.shown_path();
        {
            let mut sink = |notice: Notice| {
                let raw = fs::read_to_string(&shown_path).expect("shown ledger exists before offer");
                let shown: Value = serde_json::from_str(&raw).expect("shown json");
                assert_eq!(shown, json!({ "schema": 1, "shown": ["sessA-1"] }));
                first.push(notice);
            };
            assert_eq!(scanner.poll(&config, &mut sink), 1);
        }
        assert_eq!(first.len(), 1);
        let mut denied = |notice: Notice| panic!("repeated scan offered {}", notice.id);
        assert_eq!(scanner.poll(&config, &mut denied), 0, "repeated scan does not offer again");

        let mut restarted = Scanner::load(&config);
        assert!(scan(&config, &mut restarted).is_empty(), "loaded shown ledger blocks replay after restart");

        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA"), valid_ack("sessA-2", "sessA")]));
        let second = scan(&config, &mut restarted);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].id, "ach-unlock-sessA-2");
        let shown: Value = serde_json::from_str(&fs::read_to_string(config.shown_path()).unwrap()).unwrap();
        assert_eq!(shown, json!({ "schema": 1, "shown": ["sessA-1", "sessA-2"] }));

        let entries: Vec<_> = fs::read_dir(config.bridge.join("toasts")).expect("toasts dir").map(|e| e.unwrap().file_name()).collect();
        assert_eq!(entries.len(), 1, "atomic save leaves only shown.json: {entries:?}");
    }

    #[test]
    fn corrupt_or_missing_shown_ledger_starts_empty_and_is_rewritten_clean() {
        for (label, seed) in [
            ("missing", None),
            ("invalid-json", Some("not json")),
            ("duplicate", Some("{\"schema\":1,\"shown\":[\"sessA-1\"],\"shown\":[]}")),
            ("wrong-schema", Some("{\"schema\":2,\"shown\":[\"sessA-1\"]}")),
            ("wrong-type", Some("{\"schema\":1,\"shown\":\"sessA-1\"}")),
            ("bad-id", Some("{\"schema\":1,\"shown\":[\"bad id!\"]}")),
            ("oversized", Some("{\"schema\":1,\"shown\":[]}")),
        ] {
            let dir = TempDir::new("corrupt");
            let config = config_for(&dir, "sessA", true);
            if let Some(seed) = seed {
                let mut text = seed.to_owned();
                if label == "oversized" {
                    text.push_str(&" ".repeat(SHOWN_MAX as usize + 10));
                }
                write_str(&config.shown_path(), &text);
            }
            write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA")]));
            let mut scanner = Scanner::load(&config);
            let offers = scan(&config, &mut scanner);
            assert_eq!(offers.len(), 1, "{label}");
            let shown: Value = serde_json::from_str(&fs::read_to_string(config.shown_path()).unwrap()).unwrap();
            assert_eq!(shown, json!({ "schema": 1, "shown": ["sessA-1"] }), "{label}");
        }
    }

    #[test]
    fn shown_ledger_trims_to_256_oldest_first_and_rewrites_atomically() {
        let dir = TempDir::new("trim");
        let config = config_for(&dir, "sessA", true);
        let old: Vec<String> = (0..256).map(|index| format!("old-{index}")).collect();
        write_str(&config.shown_path(), &json!({ "schema": 1, "shown": old }).to_string());
        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA")]));
        let mut scanner = Scanner::load(&config);
        assert_eq!(scan(&config, &mut scanner).len(), 1);
        let raw = fs::read_to_string(config.shown_path()).expect("shown ledger");
        assert!((raw.len() as u64) <= SHOWN_MAX);
        let shown: Value = serde_json::from_str(&raw).unwrap();
        let list = shown["shown"].as_array().unwrap();
        assert_eq!(shown["schema"], 1);
        assert_eq!(list.len(), 256);
        assert_eq!(list[0], "old-1");
        assert_eq!(list[255], "sessA-1");
        assert!(!list.iter().any(|value| value == "old-0"));

        let oversized: Vec<String> = (0..300).map(|index| format!("very-long-{index:0>50}")).collect();
        let limited = TempDir::new("trim-load");
        let config = config_for(&limited, "sessA", true);
        write_str(&config.shown_path(), &json!({ "schema": 1, "shown": oversized }).to_string());
        let loaded = load_shown(&config.shown_path());
        assert_eq!(loaded.len(), 256);
        assert_eq!(loaded[0], format!("very-long-{:0>50}", 44));
    }

    #[test]
    fn ack_file_change_is_cached_by_mtime_length_and_new_acks_are_picked_up() {
        let dir = TempDir::new("cache");
        let config = config_for(&dir, "sessA", true);
        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA")]));
        let mut scanner = Scanner::load(&config);
        assert_eq!(scan(&config, &mut scanner).len(), 1);
        assert_eq!(scanner.poll(&config, &mut |_| panic!("cached stamp must not parse or offer")), 0);
        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA"), valid_ack("sessA-2", "sessA")]));
        let offers = scan(&config, &mut scanner);
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].id, "ach-unlock-sessA-2");
    }

    #[test]
    fn disabled_notice_config_does_no_io_and_never_offers() {
        let dir = TempDir::new("notices-off");
        let config = config_for(&dir, "sessA", false);
        write_acks(&config, &ledger(vec![valid_ack("sessA-1", "sessA")]));
        let mut scanner = Scanner::load(&config);
        let offers = scan(&config, &mut scanner);
        assert!(offers.is_empty());
        assert!(!config.shown_path().exists());
        assert_eq!(scanner.ack_stamp, None);
    }

    #[test]
    fn indica_beta_e2e_toast_probe() {
        let Ok(bridge) = std::env::var("INDICA_BETA_E2E_BRIDGE") else {
            return;
        };
        if bridge.is_empty() {
            return;
        }
        let session = std::env::var("INDICA_BETA_E2E_SESSION").expect("session");
        let label = std::env::var("INDICA_BETA_E2E_LABEL").unwrap_or_default();
        let config = WorkerConfig {
            session_id: session,
            bridge: PathBuf::from(bridge),
            notices_enabled: true,
        };
        let mut scanner = Scanner::load(&config);
        let notices = scan(&config, &mut scanner);
        let toasts: Vec<Value> = notices
            .into_iter()
            .map(|n| json!({"id": n.id, "version": n.version, "texts": n.texts}))
            .collect();
        println!("INDICA_BETA_E2E_TOASTS {}", json!({"label": label, "toasts": toasts}));
    }
}
