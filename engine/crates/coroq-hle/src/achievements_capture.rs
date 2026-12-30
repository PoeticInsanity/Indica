// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded, opt-in offline achievement capture for Indica 0.4.0 experimental beta.
//!
//! The engine observes genuine title-generated XSAPI `progressUpdate` token requests
//! while keeping the existing offline `E_GAMEUSER_FAILED_TO_GET_TOKEN` path and async
//! semantics unchanged. Capture is inert unless `COROQ_ACHIEVEMENTS=1`, a valid
//! `COROQ_ACHIEVEMENTS_SESSION` and an absolute normalized `COROQ_DATA_DIR` are set.
//! Raw URLs, bodies, tokens, headers and payload values are never logged or copied
//! into bridge files; only normalized nine-field events are written.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
pub const MAX_URL_BYTES: usize = 4096;
pub const MAX_ENTRIES_PER_PAYLOAD: usize = 256;
pub const MAX_JSON_DEPTH: usize = 16;
pub const MAX_ACHIEVEMENT_ID: u32 = 2_147_483_647;
pub const MAX_PENDING_FILES: usize = 512;
pub const MAX_QUEUE: usize = 32;
pub const MAX_EVENT_FILE_BYTES: usize = 8 * 1024;

pub const TITLE_ID: &str = "7952987A";
const TITLE_ID_NUMERIC: u64 = 2_035_456_122;
const SOURCE: &str = "engine_local";
const ENV_ACHIEVEMENTS: &str = "COROQ_ACHIEVEMENTS";
const ENV_SESSION: &str = "COROQ_ACHIEVEMENTS_SESSION";
const ENV_DATA_DIR: &str = "COROQ_DATA_DIR";
const BRIDGE_DIR_NAME: &str = "achievements-bridge";
const PENDING_DIR_NAME: &str = "pending";
const MAX_SESSION_BYTES: usize = 32;
const MAX_EVENT_ID_BYTES: usize = 64;

/// Strict fast URL gate for the title's achievements update endpoint.
///
/// Accepts `https://achievements.xboxlive.com/users/<user>/achievements/<scid>/update`
/// with case-insensitive scheme/host, optional `:443`, ASCII graphic path segments,
/// no `.`/`..` segments, no query/fragment, and a bounded length.
pub fn is_achievements_update_url(url: &str) -> bool {
    if url.len() < 50 || url.len() > MAX_URL_BYTES || url.contains('?') || url.contains('#') {
        return false;
    }
    let Some(rest) = strip_ascii_prefix(url, "https://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    if !(authority.eq_ignore_ascii_case("achievements.xboxlive.com")
        || authority.eq_ignore_ascii_case("achievements.xboxlive.com:443"))
    {
        return false;
    }
    let mut parts = path.split('/');
    if parts.next() != Some("users") {
        return false;
    }
    let Some(user) = parts.next() else {
        return false;
    };
    if parts.next() != Some("achievements") {
        return false;
    }
    let Some(scid) = parts.next() else {
        return false;
    };
    if parts.next() != Some("update") || parts.next().is_some() {
        return false;
    }
    valid_path_segment(user) && valid_path_segment(scid)
}

fn strip_ascii_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        s.get(prefix.len()..)
    } else {
        None
    }
}

fn valid_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && seg
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'\\' && b != b'?')
}

/// Strict bounded RFC 8259 parser for the title's `progressUpdate` payload.
///
/// Mirrors the audited Python harness: UTF-8 only (no BOM), max 64 KiB, depth <= 16,
/// unique object keys, no NaN/Infinity literals, optional matching title binding,
/// `action == "progressUpdate"`, at most 256 entries, and duplicate achievement IDs
/// reject the whole payload. Extra root/item fields are ignored and never copied.
pub fn parse_progress_update(body: &[u8]) -> Option<Vec<(u32, u8)>> {
    if body.is_empty() || body.len() > MAX_PAYLOAD_BYTES {
        return None;
    }
    if body.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let root = parse_json(text)?;
    let JsonValue::Object(obj) = root else {
        return None;
    };
    if !check_title_binding(&obj) {
        return None;
    }
    if obj.get("action").and_then(JsonValue::as_str) != Some("progressUpdate") {
        return None;
    }
    let Some(JsonValue::Array(items)) = obj.get("achievements") else {
        return None;
    };
    if items.len() > MAX_ENTRIES_PER_PAYLOAD {
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for item in items {
        let JsonValue::Object(entry) = item else {
            return None;
        };
        let id = parse_achievement_id(entry.get("id")?)?;
        if !seen.insert(id) {
            return None;
        }
        let percent = parse_percent(entry.get("percentComplete")?)?;
        out.push((id, percent));
    }
    Some(out)
}

fn check_title_binding(root: &BTreeMap<String, JsonValue>) -> bool {
    for key in ["titleId", "title_id"] {
        if let Some(value) = root.get(key) {
            let valid = match value {
                JsonValue::Number(JsonNumber::Int { negative, digits }) => {
                    !*negative && digits.parse::<u64>().ok() == Some(TITLE_ID_NUMERIC)
                }
                JsonValue::String(value) => {
                    value.eq_ignore_ascii_case(TITLE_ID)
                        || value.eq_ignore_ascii_case("0x7952987A")
                        || value == "2035456122"
                }
                _ => false,
            };
            if !valid {
                return false;
            }
        }
    }
    true
}

fn parse_achievement_id(value: &JsonValue) -> Option<u32> {
    let id = match value {
        JsonValue::Number(JsonNumber::Int { negative, digits }) => {
            if *negative || digits.len() > 10 {
                return None;
            }
            digits.parse::<u32>().ok()?
        }
        JsonValue::Number(JsonNumber::Float(value)) => {
            if !value.is_finite()
                || value.fract() != 0.0
                || *value < 1.0
                || *value > f64::from(MAX_ACHIEVEMENT_ID)
            {
                return None;
            }
            *value as u32
        }
        JsonValue::String(value) => {
            if value.is_empty()
                || value.len() > 10
                || !value.bytes().all(|b| b.is_ascii_digit())
                || (value.len() > 1 && value.starts_with('0'))
            {
                return None;
            }
            value.parse::<u32>().ok()?
        }
        _ => return None,
    };
    (1..=MAX_ACHIEVEMENT_ID).contains(&id).then_some(id)
}

fn parse_percent(value: &JsonValue) -> Option<u8> {
    match value {
        JsonValue::Number(JsonNumber::Int { negative, digits }) => {
            if *negative {
                return Some(0);
            }
            if digits.len() > 3 {
                return Some(100);
            }
            let value = digits.parse::<u32>().ok()?;
            Some(value.min(100) as u8)
        }
        JsonValue::Number(JsonNumber::Float(value)) => {
            if !value.is_finite() {
                return None;
            }
            if *value <= 0.0 {
                Some(0)
            } else if *value >= 100.0 {
                Some(100)
            } else {
                Some(value.floor() as u8)
            }
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
enum JsonNumber {
    Int { negative: bool, digits: String },
    Float(f64),
}

#[derive(Debug)]
enum JsonValue {
    Null,
    Bool,
    Number(JsonNumber),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(value) => Some(value),
            _ => None,
        }
    }
}

fn parse_json(text: &str) -> Option<JsonValue> {
    check_json_depth(text)?;
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let value = parser.value(0)?;
    parser.skip_ws();
    (parser.pos == parser.bytes.len()).then_some(value)
}

fn check_json_depth(text: &str) -> Option<()> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in text.as_bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
        } else if byte == b'[' || byte == b'{' {
            depth += 1;
            if depth > MAX_JSON_DEPTH {
                return None;
            }
        } else if byte == b']' || byte == b'}' {
            if depth == 0 {
                return None;
            }
            depth -= 1;
        }
    }
    (depth == 0 && !in_string).then_some(())
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl JsonParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Option<JsonValue> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'n' => {
                self.literal(b"null")?;
                Some(JsonValue::Null)
            }
            b't' => {
                self.literal(b"true")?;
                Some(JsonValue::Bool)
            }
            b'f' => {
                self.literal(b"false")?;
                Some(JsonValue::Bool)
            }
            b'"' => Some(JsonValue::String(self.string()?)),
            b'[' => {
                self.pos += 1;
                self.array(depth + 1)
            }
            b'{' => {
                self.pos += 1;
                self.object(depth + 1)
            }
            b'-' | b'0'..=b'9' => Some(JsonValue::Number(self.number()?)),
            _ => None,
        }
    }

    fn literal(&mut self, word: &[u8]) -> Option<()> {
        let end = self.pos.checked_add(word.len())?;
        if self.bytes.get(self.pos..end)? == word {
            self.pos = end;
            Some(())
        } else {
            None
        }
    }

    fn array(&mut self, depth: usize) -> Option<JsonValue> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonValue::Array(Vec::new()));
        }
        let mut items = Vec::new();
        loop {
            items.push(self.value(depth)?);
            self.skip_ws();
            match self.bump()? {
                b',' => {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        return None;
                    }
                }
                b']' => return Some(JsonValue::Array(items)),
                _ => return None,
            }
        }
    }

    fn object(&mut self, depth: usize) -> Option<JsonValue> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonValue::Object(BTreeMap::new()));
        }
        let mut map = BTreeMap::new();
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            if self.bump()? != b':' {
                return None;
            }
            let value = self.value(depth)?;
            if map.insert(key, value).is_some() {
                return None;
            }
            self.skip_ws();
            match self.bump()? {
                b',' => {
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        return None;
                    }
                }
                b'}' => return Some(JsonValue::Object(map)),
                _ => return None,
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        if self.bump()? != b'"' {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let byte = self.bump()?;
            match byte {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => match self.bump()? {
                    b'"' => out.push(b'"'),
                    b'\\' => out.push(b'\\'),
                    b'/' => out.push(b'/'),
                    b'b' => out.push(0x08),
                    b'f' => out.push(0x0c),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'u' => {
                        let first = self.hex4()?;
                        let ch = if (0xD800..=0xDBFF).contains(&first) {
                            if self.bump()? != b'\\' || self.bump()? != b'u' {
                                return None;
                            }
                            let second = self.hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&second) {
                                return None;
                            }
                            let code = 0x1_0000
                                + ((u32::from(first) - 0xD800) << 10)
                                + (u32::from(second) - 0xDC00);
                            char::from_u32(code)?
                        } else if (0xDC00..=0xDFFF).contains(&first) {
                            return None;
                        } else {
                            char::from_u32(u32::from(first))?
                        };
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    _ => return None,
                },
                0x00..=0x1F => return None,
                _ => out.push(byte),
            }
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self.bump()?;
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return None,
            };
            value = (value << 4) | u16::from(digit);
        }
        Some(value)
    }

    fn number(&mut self) -> Option<JsonNumber> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => {
                self.pos += 1;
                if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                    return None;
                }
            }
            b'1'..=b'9' => {
                self.pos += 1;
                while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        if is_float {
            let value = raw.parse::<f64>().ok()?;
            Some(JsonNumber::Float(value))
        } else {
            let negative = raw.starts_with('-');
            let digits = raw.trim_start_matches('-');
            let negative = negative && digits != "0";
            Some(JsonNumber::Int {
                negative,
                digits: digits.to_owned(),
            })
        }
    }
}

/// In-memory monotonic state for one capture session. Sequence starts at 1.
#[derive(Debug)]
pub struct CaptureState {
    last_percent: BTreeMap<u32, u8>,
    next_sequence: u64,
}

impl Default for CaptureState {
    fn default() -> Self {
        Self {
            last_percent: BTreeMap::new(),
            next_sequence: 1,
        }
    }
}

/// Deterministic synchronous capture core for synthetic E2E tests; never reads env.
///
/// `bridge_dir` is the `<bridge>` root (the directory that contains `pending`).
/// Returns the number of normalized event files successfully written.
pub fn capture_to_bridge(
    method: &str,
    url: &str,
    body: &[u8],
    observed_at_utc: &str,
    session_id: &str,
    bridge_dir: &Path,
    state: &mut CaptureState,
) -> usize {
    if !method.eq_ignore_ascii_case("POST")
        || !is_achievements_update_url(url)
        || body.is_empty()
        || body.len() > MAX_PAYLOAD_BYTES
        || !valid_session_id(session_id)
        || !is_valid_utc_timestamp(observed_at_utc)
        || !is_normalized_absolute_path(bridge_dir)
    {
        return 0;
    }
    capture_payload(body, observed_at_utc, session_id, bridge_dir, state)
}

fn capture_payload(
    body: &[u8],
    observed_at_utc: &str,
    session_id: &str,
    bridge_dir: &Path,
    state: &mut CaptureState,
) -> usize {
    let Some(entries) = parse_progress_update(body) else {
        return 0;
    };
    let mut written = 0usize;
    for (achievement_id, percent) in entries {
        if let Some(&previous) = state.last_percent.get(&achievement_id)
            && percent <= previous
        {
            continue;
        }
        let sequence = state.next_sequence;
        if !write_pending_event(
            bridge_dir,
            session_id,
            achievement_id,
            percent,
            observed_at_utc,
            sequence,
        ) {
            break;
        }
        state.last_percent.insert(achievement_id, percent);
        written += 1;
        let Some(next) = sequence.checked_add(1) else {
            break;
        };
        state.next_sequence = next;
    }
    written
}

fn valid_session_id(session: &str) -> bool {
    (1..=MAX_SESSION_BYTES).contains(&session.len())
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_event_id(event_id: &str) -> bool {
    (1..=MAX_EVENT_ID_BYTES).contains(&event_id.len())
        && event_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_normalized_absolute_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.is_absolute()
        && path.components().all(|part| {
            matches!(
                part,
                Component::Prefix(_) | Component::RootDir | Component::Normal(_)
            )
        })
}

fn pending_has_room(pending: &Path) -> bool {
    let Ok(entries) = fs::read_dir(pending) else {
        return false;
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.len() > 5 && name.to_ascii_lowercase().ends_with(".json") {
            count += 1;
            if count >= MAX_PENDING_FILES {
                return false;
            }
        }
    }
    true
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static QUEUE_DROPPED: AtomicU64 = AtomicU64::new(0);
static WRITE_FAILURES: AtomicU64 = AtomicU64::new(0);

fn write_pending_event(
    bridge_dir: &Path,
    session_id: &str,
    achievement_id: u32,
    percent: u8,
    observed_at_utc: &str,
    sequence: u64,
) -> bool {
    let event_id = format!("{session_id}-{sequence}");
    if !valid_event_id(&event_id) {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    let json = format!(
        r#"{{"schema":1,"event_id":"{}","session_id":"{}","title_id":"{}","achievement_id":{},"percent":{},"observed_at_utc":"{}","sequence":{},"source":"{}"}}"#,
        event_id, session_id, TITLE_ID, achievement_id, percent, observed_at_utc, sequence, SOURCE
    );
    if json.len() > MAX_EVENT_FILE_BYTES {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    let pending = bridge_dir.join(PENDING_DIR_NAME);
    if fs::create_dir_all(&pending).is_err() {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    if !pending_has_room(&pending) {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    let target = pending.join(format!("{event_id}.json"));
    if !matches!(target.try_exists(), Ok(false)) {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    let mut temp = pending.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Relaxed)
    ));
    let mut temp_file = None;
    for _ in 0..8 {
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => {
                temp_file = Some(file);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                temp = pending.join(format!(
                    ".tmp-{}-{}",
                    std::process::id(),
                    TEMP_COUNTER.fetch_add(1, Relaxed)
                ));
            }
            Err(_) => break,
        }
    }
    let Some(mut file) = temp_file else {
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    };
    let written = file
        .write_all(json.as_bytes())
        .and_then(|_| file.sync_all())
        .is_ok();
    drop(file);
    if !written {
        let _ = fs::remove_file(&temp);
        WRITE_FAILURES.fetch_add(1, Relaxed);
        return false;
    }
    let linked = fs::hard_link(&temp, &target).is_ok();
    let _ = fs::remove_file(&temp);
    if !linked {
        WRITE_FAILURES.fetch_add(1, Relaxed);
    }
    linked
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CaptureConfig {
    session_id: String,
    bridge_dir: PathBuf,
}

fn resolve_env_config_from(
    achievements: Option<&str>,
    session: Option<&str>,
    data_dir: Option<&str>,
) -> Option<CaptureConfig> {
    if achievements != Some("1") {
        return None;
    }
    let session = session?;
    if !valid_session_id(session) {
        return None;
    }
    let data_dir = Path::new(data_dir?);
    if !is_normalized_absolute_path(data_dir) || !data_dir.is_dir() {
        return None;
    }
    Some(CaptureConfig {
        session_id: session.to_owned(),
        bridge_dir: data_dir.join(BRIDGE_DIR_NAME),
    })
}

fn capture_enabled_by(value: Option<&str>) -> bool {
    value == Some("1")
}

/// True only when the engine-side capture gate is explicitly enabled.
pub fn capture_is_enabled() -> bool {
    let value = std::env::var(ENV_ACHIEVEMENTS).ok();
    capture_enabled_by(value.as_deref())
}

struct Queued {
    observed_at_utc: String,
    body: Vec<u8>,
}

struct Worker {
    queue: Arc<(Mutex<VecDeque<Queued>>, Condvar)>,
}

impl Worker {
    fn enqueue(&self, observed_at_utc: String, body: &[u8]) -> bool {
        let (lock, ready) = &*self.queue;
        let mut queue = lock.lock().unwrap_or_else(|error| error.into_inner());
        if queue.len() >= MAX_QUEUE {
            QUEUE_DROPPED.fetch_add(1, Relaxed);
            return false;
        }
        queue.push_back(Queued {
            observed_at_utc,
            body: body.to_vec(),
        });
        ready.notify_one();
        true
    }
}

static WORKER: OnceLock<Option<Worker>> = OnceLock::new();

fn spawn_worker(config: CaptureConfig) -> Option<Worker> {
    let queue: Arc<(Mutex<VecDeque<Queued>>, Condvar)> =
        Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
    let worker_queue = Arc::clone(&queue);
    let spawned = std::thread::Builder::new()
        .name("coroq-achievements-capture".into())
        .spawn(move || {
            let mut state = CaptureState::default();
            loop {
                let item = {
                    let (lock, ready) = &*worker_queue;
                    let mut queue = lock.lock().unwrap_or_else(|error| error.into_inner());
                    while queue.is_empty() {
                        queue = ready.wait(queue).unwrap_or_else(|error| error.into_inner());
                    }
                    queue.pop_front()
                };
                let Some(item) = item else {
                    continue;
                };
                let _ = capture_payload(
                    &item.body,
                    &item.observed_at_utc,
                    &config.session_id,
                    &config.bridge_dir,
                    &mut state,
                );
            }
        });
    spawned.ok().map(|_| Worker { queue })
}

fn worker() -> Option<&'static Worker> {
    WORKER
        .get_or_init(|| {
            let achievements = std::env::var(ENV_ACHIEVEMENTS).ok();
            let session = std::env::var(ENV_SESSION).ok();
            let data_dir = std::env::var(ENV_DATA_DIR).ok();
            let config = resolve_env_config_from(
                achievements.as_deref(),
                session.as_deref(),
                data_dir.as_deref(),
            )?;
            spawn_worker(config)
        })
        .as_ref()
}

/// Hook/worker enqueue entry. No-op unless capture is enabled and the request passes
/// the strict method/URL/body gate; never blocks on disk or network.
pub fn on_token_request(method: &str, url: &str, body: &[u8]) {
    if !capture_is_enabled() {
        return;
    }
    if !method.eq_ignore_ascii_case("POST")
        || !is_achievements_update_url(url)
        || body.is_empty()
        || body.len() > MAX_PAYLOAD_BYTES
    {
        return;
    }
    let Some(worker) = worker() else {
        return;
    };
    let Some(observed_at_utc) = format_utc_now() else {
        QUEUE_DROPPED.fetch_add(1, Relaxed);
        return;
    };
    worker.enqueue(observed_at_utc, body);
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_valid_utc_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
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
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let mut value = 0u32;
        for &byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + u32::from(byte - b'0');
        }
        Some(value)
    };
    let Some(year) = number(0..4) else {
        return false;
    };
    let Some(month) = number(5..7) else {
        return false;
    };
    let Some(day) = number(8..10) else {
        return false;
    };
    let Some(hour) = number(11..13) else {
        return false;
    };
    let Some(minute) = number(14..16) else {
        return false;
    };
    let Some(second) = number(17..19) else {
        return false;
    };
    year != 0
        && (1..=12).contains(&month)
        && day != 0
        && day <= days_in_month(year, month)
        && hour <= 23
        && minute <= 59
        && second <= 59
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

fn format_utc_epoch(seconds: i64) -> Option<String> {
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    if !(1..=9999).contains(&year) {
        return None;
    }
    let hour = time / 3600;
    let minute = (time % 3600) / 60;
    let second = time % 60;
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

fn format_utc_now() -> Option<String> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    format_utc_epoch(i64::try_from(seconds).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    const URL: &str =
        "https://achievements.xboxlive.com/users/2533274790000001/achievements/SCID123/update";
    const UTC: &str = "2026-12-27T20:00:00Z";
    const UTC_LATER: &str = "2026-12-27T20:00:01Z";
    const SESSION: &str = "session_01";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Relaxed);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "coroq-achievements-capture-{label}-{}-{stamp}-{n}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn payload(entries: &str) -> Vec<u8> {
        format!(r#"{{"action":"progressUpdate","titleId":2035456122,"achievements":[{entries}]}}"#)
            .into_bytes()
    }

    fn event(id: &str, percent: &str) -> String {
        format!(r#"{{"id":{id},"percentComplete":{percent}}}"#)
    }

    #[test]
    fn url_gate_accepts_only_exact_update_endpoint() {
        assert!(is_achievements_update_url(URL));
        assert!(is_achievements_update_url(
            "HTTPS://ACHIEVEMENTS.XBOXLIVE.COM:443/users/2533274790000001/achievements/SCID123/update"
        ));
        assert!(is_achievements_update_url(
            "https://Achievements.XboxLive.com/users/user-1/achievements/scid_2/update"
        ));
        for bad in [
            "",
            "http://achievements.xboxlive.com/users/u/achievements/s/update",
            "https://achievements.xboxlive.com:444/users/u/achievements/s/update",
            "https://achievements.xboxlive.com/users//achievements/s/update",
            "https://achievements.xboxlive.com/users/u/achievements//update",
            "https://achievements.xboxlive.com/users/u/achievements/s/update/",
            "https://achievements.xboxlive.com/users/u/achievements/s/update/extra",
            "https://achievements.xboxlive.com/users/../achievements/s/update",
            "https://achievements.xboxlive.com/users/./achievements/s/update",
            "https://achievements.xboxlive.com/users/u/achievements/s/update?x=1",
            "https://achievements.xboxlive.com/users/u/achievements/s/update#frag",
            "https://evil.example/users/u/achievements/s/update",
            "https://achievements.xboxlive.com.evil/users/u/achievements/s/update",
            "https://achievements.xboxlive.com/users/u\\x/achievements/s/update",
            "https://achievements.xboxlive.com/users/u/achievements/s/update ",
        ] {
            assert!(!is_achievements_update_url(bad), "{bad:?}");
        }
        let oversized = format!("{URL}{}", "a".repeat(MAX_URL_BYTES));
        assert!(!is_achievements_update_url(&oversized));
    }

    #[test]
    fn parser_accepts_valid_payloads_title_forms_and_extra_fields() {
        let body = payload(&format!(
            "{},{}",
            event("\"101\"", "25"),
            event("202", "42.9")
        ));
        assert_eq!(
            parse_progress_update(&body),
            Some(vec![(101, 25), (202, 42)])
        );
        assert_eq!(parse_progress_update(&payload("")), Some(Vec::new()));
        for title in [
            r#""titleId":"7952987A""#,
            r#""titleId":"7952987a""#,
            r#""titleId":"0x7952987a""#,
            r#""titleId":"2035456122""#,
            r#""titleId":2035456122"#,
            r#""title_id":"0x7952987A""#,
            r#""titleId":2035456122,"title_id":"7952987A""#,
        ] {
            let raw = format!(
                r#"{{"action":"progressUpdate",{title},"achievements":[{{"id":1,"percentComplete":1}}]}}"#
            );
            assert_eq!(
                parse_progress_update(raw.as_bytes()),
                Some(vec![(1, 1)]),
                "{title}"
            );
        }
        let with_extra = br#"{
            "action":"progressUpdate",
            "titleId":2035456122,
            "request_url":"https://synthetic.invalid/SECRET_URL",
            "authorization":"SECRET_HEADER",
            "reported_at_utc":"1999-01-01T00:00:00Z",
            "sequence":9999,
            "achievements":[{"id":"5","percentComplete":25,"note":"SECRET_NOTE"}]
        }"#;
        assert_eq!(parse_progress_update(with_extra), Some(vec![(5, 25)]));
        let at_limit = format!(
            r#"{{"action":"progressUpdate","achievements":[],"x":{}{} }}"#,
            "[".repeat(15),
            "]".repeat(15)
        );
        assert_eq!(parse_progress_update(at_limit.as_bytes()), Some(Vec::new()));
    }

    #[test]
    fn parser_rejects_malformed_strict_json_and_limits() {
        for bad in [
            b"".as_slice(),
            b"   \n",
            b"\xef\xbb\xbf{}",
            b"\xff\xfe",
            b"not json",
            b"{'action':'progressUpdate','achievements':[]}",
            br#"{"action":"progressUpdate","achievements":[]} trailing"#,
            br#"{"action":"progressUpdate","achievements":[],}"#,
            br#"{"action":"progressUpdate","achievements":[],"x":NaN}"#,
            br#"{"action":"progressUpdate","achievements":[],"x":Infinity}"#,
            br#"{"action":"progressUpdate","achievements":[],"x":-Infinity}"#,
            br#"{"action":"wrong","action":"progressUpdate","achievements":[]}"#,
            br#"{"action":"progressUpdate","achievements":[],"achievements":[]}"#,
            br#"{"action":"progressUpdate","achievements":[],"x":[1,]}"#,
            br#"{"action":"progressUpdate","achievements":[],"x":{"a":1,"a":2}}"#,
        ] {
            assert_eq!(
                parse_progress_update(bad),
                None,
                "{:?}",
                String::from_utf8_lossy(bad)
            );
        }
        let over_limit = format!(
            r#"{{"action":"progressUpdate","achievements":[],"x":{}{} }}"#,
            "[".repeat(16),
            "]".repeat(16)
        );
        assert_eq!(parse_progress_update(over_limit.as_bytes()), None);
        let deep = format!("{}1{}", "[".repeat(100), "]".repeat(100));
        assert_eq!(parse_progress_update(deep.as_bytes()), None);
        let base = payload(&event("\"1\"", "50"));
        let mut exact = base.clone();
        exact.resize(MAX_PAYLOAD_BYTES, b' ');
        assert_eq!(parse_progress_update(&exact), Some(vec![(1, 50)]));
        let mut oversized = exact.clone();
        oversized.push(b' ');
        assert_eq!(parse_progress_update(&oversized), None);
    }

    #[test]
    fn parser_enforces_title_action_shape_and_duplicate_ids() {
        let entry = event("\"1\"", "10");
        for title in [
            r#""titleId":"7952987B""#,
            r#""titleId":"0x0""#,
            r#""titleId":"""#,
            r#""titleId":"02035456122""#,
            r#""titleId":"2035456122 ""#,
            r#""titleId":"0""#,
            r#""titleId":-1"#,
            r#""titleId":true"#,
            r#""titleId":2035456122.0"#,
            r#""titleId":null"#,
            r#""titleId":["7952987A"]"#,
            r#""titleId":{"title":"7952987A"}"#,
        ] {
            let raw = format!(
                r#"{{"action":"progressUpdate",{title},"achievements":[{}]}}"#,
                entry
            );
            assert_eq!(parse_progress_update(raw.as_bytes()), None, "{title}");
        }
        for raw in [
            br#"{"action":"AchievementsUpdate","achievements":[]}"#.as_slice(),
            br#"{"action":"progressupdate","achievements":[]}"#,
            br#"{"achievements":[]}"#,
            br#"{"action":null,"achievements":[]}"#,
            br#"{"action":1,"achievements":[]}"#,
            b"[]",
            b"\"text\"",
            b"1",
            b"null",
            b"true",
            br#"{"action":"progressUpdate"}"#,
            br#"{"action":"progressUpdate","achievements":{}}"#,
            br#"{"action":"progressUpdate","achievements":"x"}"#,
            br#"{"action":"progressUpdate","achievements":null}"#,
            br#"{"action":"progressUpdate","achievements":["not-an-object"]}"#,
            br#"{"action":"progressUpdate","achievements":[null]}"#,
            br#"{"action":"progressUpdate","achievements":[[1,2]]}"#,
            br#"{"action":"progressUpdate","achievements":[{"id":"1"}]}"#,
            br#"{"action":"progressUpdate","achievements":[{"percentComplete":10}]}"#,
            br#"{"action":"progressUpdate","achievements":[{}]}"#,
            br#"{"action":"progressUpdate","achievements":[{"id":"1","percentComplete":10},{"id":1,"percentComplete":20}]}"#,
        ] {
            assert_eq!(parse_progress_update(raw), None, "{:?}", String::from_utf8_lossy(raw));
        }
        let too_many = (1..=257)
            .map(|id| event(&id.to_string(), "1"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(parse_progress_update(&payload(&too_many)), None);
        let exactly_256 = (1..=256)
            .map(|id| event(&id.to_string(), "1"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            parse_progress_update(&payload(&exactly_256)).map(|v| v.len()),
            Some(256)
        );
    }

    #[test]
    fn parser_handles_id_and_percent_edges_like_the_python_harness() {
        for (raw_id, expected) in [
            ("1", 1u32),
            ("\"1\"", 1),
            ("2147483647", MAX_ACHIEVEMENT_ID),
            ("\"2147483647\"", MAX_ACHIEVEMENT_ID),
            ("1.0", 1),
            ("4096.0", 4096),
        ] {
            let body = payload(&event(raw_id, "1"));
            assert_eq!(
                parse_progress_update(&body),
                Some(vec![(expected, 1)]),
                "{raw_id}"
            );
        }
        for raw_id in [
            "0",
            "-1",
            "2147483648",
            "1.5",
            "1e20",
            "1e999",
            "true",
            "false",
            "null",
            "\"\"",
            "\"0\"",
            "\"0001\"",
            "\"+1\"",
            "\"-1\"",
            "\" 1\"",
            "\"1 \"",
            "\"1.0\"",
            "\"abc\"",
            "\"2147483648\"",
            "\"00000000001\"",
            "\"\u{0661}\"",
            "[]",
            "{}",
        ] {
            let body = payload(&event(raw_id, "1"));
            assert_eq!(parse_progress_update(&body), None, "{raw_id}");
        }
        for (raw_percent, expected) in [
            ("0", 0u8),
            ("100", 100),
            ("-5", 0),
            ("101", 100),
            ("1000000", 100),
            ("0.0", 0),
            ("-0.5", 0),
            ("42.9", 42),
            ("99.9", 99),
            ("99.999", 99),
            ("100.0", 100),
            ("150.5", 100),
            ("1e-9", 0),
        ] {
            let body = payload(&event("1", raw_percent));
            assert_eq!(
                parse_progress_update(&body),
                Some(vec![(1, expected)]),
                "{raw_percent}"
            );
        }
        for bad in [
            "true", "false", "null", "\"50\"", "\"100\"", "[]", "{}", "\"\"", "1e999",
        ] {
            let body = payload(&event("1", bad));
            assert_eq!(parse_progress_update(&body), None, "{bad}");
        }
    }

    #[test]
    fn utc_formatter_and_validator_handle_epochs_and_leap_years() {
        assert_eq!(format_utc_epoch(0).as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(
            format_utc_epoch(-1).as_deref(),
            Some("1969-12-31T23:59:59Z")
        );
        assert_eq!(
            format_utc_epoch(1_709_164_800).as_deref(),
            Some("2024-02-29T00:00:00Z")
        );
        assert_eq!(
            format_utc_epoch(951_782_400).as_deref(),
            Some("2000-02-29T00:00:00Z")
        );
        assert_eq!(
            format_utc_epoch(1_798_401_600).as_deref(),
            Some("2026-12-27T20:00:00Z")
        );
        assert_eq!(
            format_utc_epoch(1_798_761_599).as_deref(),
            Some("2026-12-31T23:59:59Z")
        );
        assert!(is_valid_utc_timestamp("2024-02-29T23:59:59Z"));
        assert!(is_valid_utc_timestamp("2000-02-29T00:00:00Z"));
        assert!(is_valid_utc_timestamp(UTC));
        for bad in [
            "",
            "2026-12-26T20:00:00+00:00",
            "2026-12-26T20:00:00z",
            "2026-12-26t20:00:00Z",
            "2026-12-26 20:00:00Z",
            "2026-12-26T20:00:00.000Z",
            "2026-12-26T20:00Z",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-12-32T00:00:00Z",
            "2026-12-26T24:00:00Z",
            "2026-12-26T20:60:00Z",
            "2026-12-26T20:00:60Z",
            "0000-01-01T00:00:00Z",
            "2026-12-26T20:00:00Z\n",
            " 2026-12-26T20:00:00Z",
            "\u{0662}\u{0660}\u{0662}\u{0666}-12-26T20:00:00Z",
        ] {
            assert!(!is_valid_utc_timestamp(bad), "{bad:?}");
        }
    }

    #[test]
    fn deterministic_capture_writes_exact_nine_field_events_and_is_monotonic() {
        let dir = TempDir::new("capture");
        let bridge = dir.path().join("achievements-bridge");
        let mut state = CaptureState::default();
        assert_eq!(state.next_sequence, 1);
        assert_eq!(state.last_percent.len(), 0);
        let first = payload(&format!("{},{}", event("\"1\"", "10"), event("2", "50")));
        assert_eq!(
            capture_to_bridge("POST", URL, &first, UTC, SESSION, &bridge, &mut state),
            2
        );
        assert_eq!(state.next_sequence, 3);
        let pending = bridge.join("pending");
        for (event_id, id, percent, seq) in [("session_01-1", 1, 10, 1), ("session_01-2", 2, 50, 2)]
        {
            let path = pending.join(format!("{event_id}.json"));
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.len() <= MAX_EVENT_FILE_BYTES);
            assert_eq!(
                text,
                format!(
                    r#"{{"schema":1,"event_id":"{event_id}","session_id":"session_01","title_id":"7952987A","achievement_id":{id},"percent":{percent},"observed_at_utc":"{UTC}","sequence":{seq},"source":"engine_local"}}"#
                )
            );
        }
        let ignored = payload(&format!("{},{}", event("2", "50"), event("1", "5")));
        assert_eq!(
            capture_to_bridge(
                "POST", URL, &ignored, UTC_LATER, SESSION, &bridge, &mut state
            ),
            0
        );
        let next = payload(&format!(
            "{}, {}, {}",
            event("1", "11"),
            event("2", "49"),
            event("3", "0")
        ));
        assert_eq!(
            capture_to_bridge("POST", URL, &next, UTC_LATER, SESSION, &bridge, &mut state),
            2
        );
        assert_eq!(state.next_sequence, 5);
        assert_eq!(fs::read_dir(&pending).unwrap().count(), 4);
        let rejected = payload(&format!("{},{}", event("1", "20"), event("1", "30")));
        assert_eq!(
            capture_to_bridge(
                "POST", URL, &rejected, UTC_LATER, SESSION, &bridge, &mut state
            ),
            0
        );
        assert_eq!(state.next_sequence, 5);
        let after = payload(&event("1", "20"));
        assert_eq!(
            capture_to_bridge("POST", URL, &after, UTC_LATER, SESSION, &bridge, &mut state),
            1
        );
        assert!(pending.join("session_01-5.json").is_file());
        assert_eq!(state.next_sequence, 6);
    }

    #[test]
    fn deterministic_capture_rejects_bad_inputs_without_touching_state_or_dir() {
        let dir = TempDir::new("invalid");
        let bridge = dir.path().join("bridge");
        let body = payload(&event("1", "10"));
        let mut state = CaptureState::default();
        assert_eq!(
            capture_to_bridge("GET", URL, &body, UTC, SESSION, &bridge, &mut state),
            0
        );
        assert_eq!(
            capture_to_bridge(
                "POST",
                "https://evil.example/update",
                &body,
                UTC,
                SESSION,
                &bridge,
                &mut state
            ),
            0
        );
        assert_eq!(
            capture_to_bridge("POST", URL, b"", UTC, SESSION, &bridge, &mut state),
            0
        );
        assert_eq!(
            capture_to_bridge(
                "POST",
                URL,
                &vec![b' '; MAX_PAYLOAD_BYTES + 1],
                UTC,
                SESSION,
                &bridge,
                &mut state
            ),
            0
        );
        assert_eq!(
            capture_to_bridge(
                "POST",
                URL,
                &body,
                "2026-02-29T00:00:00Z",
                SESSION,
                &bridge,
                &mut state
            ),
            0
        );
        assert_eq!(
            capture_to_bridge("POST", URL, &body, UTC, "bad session", &bridge, &mut state),
            0
        );
        assert_eq!(
            capture_to_bridge(
                "POST",
                URL,
                &body,
                UTC,
                SESSION,
                Path::new("relative/bridge"),
                &mut state
            ),
            0
        );
        assert_eq!(
            capture_to_bridge("POST", URL, &payload(""), UTC, SESSION, &bridge, &mut state),
            0
        );
        assert_eq!(state.next_sequence, 1);
        assert!(!bridge.exists());
        let data = TempDir::new("data");
        let missing = data.path().join("does-not-exist");
        let missing_text = missing.to_str().unwrap();
        assert_eq!(
            resolve_env_config_from(None, Some(SESSION), Some(missing_text)),
            None
        );
        assert_eq!(
            resolve_env_config_from(Some("0"), Some(SESSION), Some(missing_text)),
            None
        );
        assert_eq!(
            resolve_env_config_from(Some("1"), None, Some(missing_text)),
            None
        );
        assert_eq!(
            resolve_env_config_from(Some("1"), Some("bad session"), Some(missing_text)),
            None
        );
        assert_eq!(
            resolve_env_config_from(Some("1"), Some(SESSION), Some("relative")),
            None
        );
        assert_eq!(
            resolve_env_config_from(Some("1"), Some(SESSION), Some(missing_text)),
            None
        );
        let not_dir = data.path().join("file.txt");
        fs::write(&not_dir, b"x").unwrap();
        assert_eq!(
            resolve_env_config_from(Some("1"), Some(SESSION), not_dir.to_str()),
            None
        );
        let config = resolve_env_config_from(Some("1"), Some(SESSION), data.path().to_str())
            .expect("valid env config");
        assert_eq!(config.session_id, SESSION);
        assert_eq!(config.bridge_dir, data.path().join("achievements-bridge"));
        assert_eq!(
            resolve_env_config_from(
                Some("1"),
                Some(SESSION),
                Some(data.path().to_str().unwrap())
            ),
            Some(config)
        );
    }

    #[test]
    fn deterministic_capture_enforces_pending_cap_atomic_no_overwrite_and_cleanup() {
        let dir = TempDir::new("cap");
        let bridge = dir.path().join("bridge");
        let pending = bridge.join("pending");
        fs::create_dir_all(&pending).unwrap();
        for i in 0..MAX_PENDING_FILES {
            fs::write(pending.join(format!("existing-{i}.json")), b"{}").unwrap();
        }
        fs::write(pending.join("ignored.tmp"), b"tmp").unwrap();
        let mut state = CaptureState::default();
        let body = payload(&event("1", "10"));
        assert_eq!(
            capture_to_bridge("POST", URL, &body, UTC, SESSION, &bridge, &mut state),
            0
        );
        assert_eq!(state.next_sequence, 1);
        assert_eq!(
            fs::read_dir(&pending)
                .unwrap()
                .filter(|entry| entry
                    .as_ref()
                    .ok()
                    .and_then(|entry| entry
                        .file_name()
                        .to_str()
                        .map(|name| name.ends_with(".json")))
                    .unwrap_or(false))
                .count(),
            MAX_PENDING_FILES
        );
        assert!(!pending.join("session_01-1.json").exists());
        assert!(fs::read_dir(&pending).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp-")
        }));

        let dir2 = TempDir::new("overwrite");
        let bridge2 = dir2.path().join("bridge");
        let pending2 = bridge2.join("pending");
        fs::create_dir_all(&pending2).unwrap();
        fs::write(pending2.join("session_01-1.json"), b"KEEP").unwrap();
        let mut state2 = CaptureState::default();
        assert_eq!(
            capture_to_bridge("POST", URL, &body, UTC, SESSION, &bridge2, &mut state2),
            0
        );
        assert_eq!(
            fs::read(pending2.join("session_01-1.json")).unwrap(),
            b"KEEP"
        );
        assert_eq!(state2.next_sequence, 1);
        assert!(fs::read_dir(&pending2).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp-")
        }));

        let dir3 = TempDir::new("file");
        let bridge_file = dir3.path().join("not-a-dir");
        fs::write(&bridge_file, b"x").unwrap();
        let mut state3 = CaptureState::default();
        assert_eq!(
            capture_to_bridge("POST", URL, &body, UTC, SESSION, &bridge_file, &mut state3),
            0
        );
        assert_eq!(state3.next_sequence, 1);
    }

    #[test]
    fn pending_event_never_contains_raw_url_body_tokens_or_headers() {
        let dir = TempDir::new("hygiene");
        let bridge = dir.path().join("bridge");
        let url =
            "https://achievements.xboxlive.com/users/USER_SECRET/achievements/SCID_SECRET/update";
        let body = br#"{"action":"progressUpdate","titleId":"7952987A","authorization":"TOKEN_SECRET","request_url":"URL_SECRET","achievements":[{"id":1,"percentComplete":10,"note":"BODY_SECRET"}]}"#;
        let mut state = CaptureState::default();
        assert_eq!(
            capture_to_bridge("POST", url, body, UTC, SESSION, &bridge, &mut state),
            1
        );
        let text = fs::read_to_string(bridge.join("pending/session_01-1.json")).unwrap();
        for secret in [
            "USER_SECRET",
            "SCID_SECRET",
            "TOKEN_SECRET",
            "URL_SECRET",
            "BODY_SECRET",
            "https://",
        ] {
            assert!(!text.contains(secret), "{secret}");
        }
        assert_eq!(text.matches("\":").count(), 9);
        assert!(valid_event_id("session_01-1"));
        assert!(valid_session_id(SESSION));
        assert_eq!(capture_enabled_by(Some("1")), true);
        assert_eq!(capture_enabled_by(None), false);
        assert_eq!(capture_enabled_by(Some("0")), false);
        assert_eq!(capture_enabled_by(Some("true")), false);
    }

    #[test]
    fn hook_gate_is_inert_for_disabled_or_invalid_requests() {
        let before = WORKER.get().is_none();
        on_token_request("GET", URL, b"{}");
        on_token_request("POST", "https://evil.example/update", b"{}");
        on_token_request("POST", URL, b"");
        let oversized = vec![b' '; MAX_PAYLOAD_BYTES + 1];
        on_token_request("POST", URL, &oversized);
        assert!(before);
        assert!(WORKER.get().is_none());
    }

    #[test]
    fn bounded_queue_drops_newest_when_full() {
        let worker = Worker {
            queue: Arc::new((Mutex::new(VecDeque::new()), Condvar::new())),
        };
        for index in 0..MAX_QUEUE {
            assert!(worker.enqueue(UTC.to_owned(), format!("body-{index}").as_bytes()));
        }
        assert!(!worker.enqueue(UTC.to_owned(), b"body-newest"));
        let (lock, _) = &*worker.queue;
        let queue = lock.lock().unwrap();
        assert_eq!(queue.len(), MAX_QUEUE);
        assert_eq!(queue.front().unwrap().body, b"body-0");
        assert_eq!(queue.back().unwrap().body, b"body-31");
    }

    #[test]
    fn hook_and_capture_sources_have_no_raw_request_logging() {
        let hook = include_str!("modules/online/xuser.rs");
        assert!(!hook.contains("url = text(url)"));
        assert!(!hook.contains("tracing::debug!(\n        url"));
        assert!(hook.contains("is_achievements_update_url"));
        assert!(hook.contains("MAX_PAYLOAD_BYTES"));
        assert!(hook.contains("bounded_c_string"));
    }
}
