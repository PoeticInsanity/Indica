// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only F10 Achievements view protocol.
//!
//! The menu thread never opens, stats or parses `view.json`. It only toggles
//! visibility on a worker handle and reads the in-memory snapshot. The worker
//! thread owns the bounded file read and strict validation, and blocks on a
//! condition variable whenever the Achievements tab is not visible.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub(crate) const MAX_VIEW_BYTES: usize = 524_288;
pub(crate) const BASE_COUNT: u8 = 54;
const COMPLETION_ID: i64 = 1000;
const TITLE_ID: &str = "7952987A";
const JSON_DEPTH: usize = 16;
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const BRIDGE_DIR: &str = "achievements-bridge";
const VIEW_FILE: &str = "view.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CatalogEntry {
    pub id: u8,
    pub name: String,
    pub description: String,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BaseEntry {
    pub catalog: CatalogEntry,
    pub percent: u8,
    /// First ten characters of a valid non-null unlock date, when unlocked.
    pub unlocked_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Completion {
    pub name: String,
    pub description: String,
    pub unlocked: bool,
    pub completed_base_count: u8,
    pub total_base_count: u8,
    pub unlocked_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AchievementView {
    pub profile_id: String,
    pub profile_name: String,
    pub updated_at: Option<String>,
    pub warning: bool,
    pub base: Vec<BaseEntry>,
    pub completion: Completion,
    pub unlocked_base: u8,
    pub has_progress: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ViewState {
    Loading,
    Unavailable,
    Invalid,
    Valid(AchievementView),
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState::Loading
    }
}

impl AchievementView {
    pub(crate) fn profile_label(&self, default_name: &str) -> String {
        if !self.profile_name.is_empty() {
            self.profile_name.clone()
        } else if self.profile_id == "default" {
            default_name.to_owned()
        } else {
            self.profile_id.clone()
        }
    }
}

/// True only when `COROQ_ACHIEVEMENTS`, trimmed, is exactly `"1"`.
pub(crate) fn gate_on() -> bool {
    gate_value(std::env::var("COROQ_ACHIEVEMENTS").ok().as_deref())
}

fn gate_value(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

pub(crate) fn valid_data_dir(raw: &str) -> Option<PathBuf> {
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

pub(crate) fn view_path(data_dir: &Path) -> PathBuf {
    data_dir.join(BRIDGE_DIR).join(VIEW_FILE)
}

/// Classifies a bounded read of `view.json`. Called only from the worker.
fn read_and_classify(path: &Path) -> ViewState {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return ViewState::Unavailable,
    };
    let mut bytes = Vec::with_capacity(64 * 1024);
    if file.by_ref().take(MAX_VIEW_BYTES as u64 + 1).read_to_end(&mut bytes).is_err() {
        return ViewState::Unavailable;
    }
    if bytes.len() > MAX_VIEW_BYTES {
        return ViewState::Invalid;
    }
    match parse_view(&bytes) {
        Some(view) => ViewState::Valid(view),
        None => ViewState::Invalid,
    }
}

fn load_from_data_dir(raw: &str) -> ViewState {
    let Some(data) = valid_data_dir(raw) else {
        return ViewState::Unavailable;
    };
    read_and_classify(&view_path(&data))
}

fn load_from_env() -> ViewState {
    let Some(raw) = std::env::var("COROQ_DATA_DIR").ok() else {
        return ViewState::Unavailable;
    };
    load_from_data_dir(&raw)
}

// ---------------------------------------------------------------------------
// Worker lifecycle

struct Inner {
    visible: bool,
    generation: u64,
    cached: Arc<ViewState>,
    revision: u64,
}

pub(crate) struct Core {
    inner: Mutex<Inner>,
    wake: Condvar,
    interval: Duration,
}

impl Core {
    fn new(interval: Duration, initial: ViewState) -> Arc<Core> {
        Arc::new(Core {
            inner: Mutex::new(Inner { visible: false, generation: 0, cached: Arc::new(initial), revision: 0 }),
            wake: Condvar::new(),
            interval,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, guard: std::sync::MutexGuard<'a, Inner>) -> std::sync::MutexGuard<'a, Inner> {
        self.wake.wait(guard).unwrap_or_else(|e| e.into_inner())
    }

    fn wait_timeout<'a>(&self, guard: std::sync::MutexGuard<'a, Inner>, timeout: Duration) -> std::sync::MutexGuard<'a, Inner> {
        let (guard, _) = self.wake.wait_timeout(guard, timeout).unwrap_or_else(|e| e.into_inner());
        guard
    }

    fn set_visible(&self, visible: bool) {
        let mut inner = self.lock();
        if inner.visible == visible {
            return;
        }
        inner.visible = visible;
        if visible {
            inner.generation = inner.generation.wrapping_add(1);
            inner.cached = Arc::new(ViewState::Loading);
            inner.revision = inner.revision.wrapping_add(1);
        }
        self.wake.notify_all();
    }

    fn snapshot(&self) -> Arc<ViewState> {
        Arc::clone(&self.lock().cached)
    }
}

fn worker_loop(core: Arc<Core>, loader: Box<dyn Fn() -> ViewState + Send>) {
    let interval = core.interval;
    let mut guard = core.lock();
    loop {
        while !guard.visible {
            guard = core.wait(guard);
        }
        let generation = guard.generation;
        let mut due = Instant::now();
        loop {
            if !guard.visible || guard.generation != generation {
                break;
            }
            let now = Instant::now();
            if now >= due {
                drop(guard);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&loader))
                    .unwrap_or(ViewState::Invalid);
                guard = core.lock();
                if !guard.visible || guard.generation != generation {
                    break;
                }
                guard.cached = Arc::new(result);
                guard.revision = guard.revision.wrapping_add(1);
                due = Instant::now() + interval;
                continue;
            }
            guard = core.wait_timeout(guard, due - now);
        }
    }
}

#[derive(Clone)]
pub(crate) struct Handle {
    core: Arc<Core>,
    inert: bool,
}

impl Handle {
    pub(crate) fn loading() -> Handle {
        Handle::stub(ViewState::Loading)
    }

    pub(crate) fn stub(state: ViewState) -> Handle {
        Handle { core: Core::new(REFRESH_INTERVAL, state), inert: true }
    }

    pub(crate) fn production(gate_on: bool) -> Handle {
        if !gate_on {
            return Handle::loading();
        }
        let core = Core::new(REFRESH_INTERVAL, ViewState::Loading);
        let worker_core = Arc::clone(&core);
        let spawned = thread::Builder::new()
            .name("coroq-ach-view".into())
            .spawn(move || worker_loop(worker_core, Box::new(load_from_env)));
        match spawned {
            Ok(_) => {
                tracing::debug!("achievements view: worker started (no reads until the tab is visible)");
                Handle { core, inert: false }
            }
            Err(_) => {
                tracing::warn!("achievements view: no worker thread; the tab stays unavailable");
                Handle::stub(ViewState::Unavailable)
            }
        }
    }

    pub(crate) fn set_visible(&self, visible: bool) {
        if !self.inert {
            self.core.set_visible(visible);
        }
    }

    pub(crate) fn snapshot(&self) -> Arc<ViewState> {
        self.core.snapshot()
    }

    #[cfg(test)]
    fn core(&self) -> &Arc<Core> {
        &self.core
    }
}

#[cfg(test)]
pub(crate) fn test_handle(interval: Duration, loader: impl Fn() -> ViewState + Send + 'static) -> Handle {
    let core = Core::new(interval, ViewState::Loading);
    let worker_core = Arc::clone(&core);
    let _ = thread::Builder::new()
        .name("coroq-ach-test-view".into())
        .spawn(move || worker_loop(worker_core, Box::new(loader)));
    Handle { core, inert: false }
}

// ---------------------------------------------------------------------------
// Bounded strict JSON (RFC 8259, unique object keys, depth <= 16)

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
// Pure parser and validator

/// Parses and validates one bounded `view.json` payload. Any malformed,
/// out-of-range, duplicate-key or inconsistent data returns `None`.
pub(crate) fn parse_view(bytes: &[u8]) -> Option<AchievementView> {
    if bytes.is_empty() || bytes.len() > MAX_VIEW_BYTES || bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let root = parse_strict_json(text)?;
    if !matches!(root, Json::Object(_)) {
        return None;
    }
    if root.get("schema").and_then(Json::as_int) != Some(1) {
        return None;
    }
    if root.get("title_id").and_then(Json::as_str) != Some(TITLE_ID) {
        return None;
    }
    let profile_id = root.get("profile_id").and_then(Json::as_str)?;
    if profile_id.is_empty() || profile_id.chars().count() > 64 || profile_id.chars().any(char::is_control) {
        return None;
    }
    let profile_name = root.get("profile_name").and_then(Json::as_str)?;
    if profile_name.chars().count() > 64
        || profile_name.chars().any(char::is_control)
        || profile_name.trim() != profile_name
    {
        return None;
    }
    let updated_at = nullable_utc(&root, "updated_at_utc")?;
    let warning = root.get("warning").and_then(Json::as_bool)?;

    let catalog_values = root.get("catalog").and_then(Json::as_array)?;
    if catalog_values.len() != BASE_COUNT as usize {
        return None;
    }
    let mut catalog = Vec::with_capacity(catalog_values.len());
    for (index, value) in catalog_values.iter().enumerate() {
        if !matches!(value, Json::Object(_)) {
            return None;
        }
        let id = value.get("id").and_then(Json::as_int)?;
        if id < 1 || id > i64::from(BASE_COUNT) || id != index as i64 + 1 {
            return None;
        }
        let name = value.get("name").and_then(Json::as_str)?;
        let description = value.get("description").and_then(Json::as_str)?;
        if !valid_display_text(name, 128) || !valid_display_text(description, 256) {
            return None;
        }
        if value.get("target").and_then(Json::as_int) != Some(100) {
            return None;
        }
        let hidden = value.get("hidden").and_then(Json::as_bool)?;
        catalog.push(CatalogEntry { id: id as u8, name: name.to_owned(), description: description.to_owned(), hidden });
    }

    let Json::Object(entry_fields) = root.get("entries")? else { return None };
    let mut entries: Vec<Option<(u8, Option<String>)>> = vec![None; BASE_COUNT as usize + 1];
    let mut seen_ids: BTreeMap<u8, ()> = BTreeMap::new();
    for (key, value) in entry_fields {
        let id = canonical_catalog_id(key)?;
        if seen_ids.insert(id, ()).is_some() || !matches!(value, Json::Object(_)) {
            return None;
        }
        let percent = value.get("percent").and_then(Json::as_int)?;
        if !(0..=100).contains(&percent) {
            return None;
        }
        let unlocked_at = nullable_utc(value, "unlocked_at_utc")?;
        entries[id as usize] = Some((percent as u8, unlocked_at));
    }

    let completion_value = root.get("completion")?;
    if !matches!(completion_value, Json::Object(_)) {
        return None;
    }
    if completion_value.get("id").and_then(Json::as_int) != Some(COMPLETION_ID) {
        return None;
    }
    let completion_name = completion_value.get("name").and_then(Json::as_str)?;
    let completion_description = completion_value.get("description").and_then(Json::as_str)?;
    if !valid_display_text(completion_name, 128) || !valid_display_text(completion_description, 256) {
        return None;
    }
    if completion_value.get("target").and_then(Json::as_int) != Some(i64::from(BASE_COUNT)) {
        return None;
    }
    if completion_value.get("derived").and_then(Json::as_bool) != Some(true) {
        return None;
    }
    if completion_value.get("counted_in_base").and_then(Json::as_bool) != Some(false) {
        return None;
    }
    if completion_value.get("total_base_count").and_then(Json::as_int) != Some(i64::from(BASE_COUNT)) {
        return None;
    }
    let completed_base_count = completion_value.get("completed_base_count").and_then(Json::as_int)?;
    if !(0..=i64::from(BASE_COUNT)).contains(&completed_base_count) {
        return None;
    }
    let unlocked = completion_value.get("unlocked").and_then(Json::as_bool)?;
    let completion_unlocked_at = nullable_utc(completion_value, "unlocked_at_utc")?;

    let mut base = Vec::with_capacity(catalog.len());
    let mut computed_base = 0u8;
    for entry in catalog {
        let progress = entries[entry.id as usize].take();
        let percent = progress.as_ref().map_or(0, |(percent, _)| *percent);
        if percent == 100 {
            computed_base = computed_base.saturating_add(1);
        }
        let unlocked_date = if percent == 100 {
            progress.and_then(|(_, date)| date).map(|timestamp| timestamp[..10].to_owned())
        } else {
            None
        };
        base.push(BaseEntry { catalog: entry, percent, unlocked_date });
    }
    if i64::from(computed_base) != completed_base_count {
        return None;
    }
    if unlocked != (computed_base == BASE_COUNT) {
        return None;
    }
    if !unlocked && completion_unlocked_at.is_some() {
        return None;
    }
    let unlocked_date = if unlocked {
        completion_unlocked_at.map(|timestamp| timestamp[..10].to_owned())
    } else {
        None
    };
    let has_progress = base.iter().any(|entry| entry.percent > 0);
    Some(AchievementView {
        profile_id: profile_id.to_owned(),
        profile_name: profile_name.to_owned(),
        updated_at,
        warning,
        base,
        completion: Completion {
            name: completion_name.to_owned(),
            description: completion_description.to_owned(),
            unlocked,
            completed_base_count: computed_base,
            total_base_count: BASE_COUNT,
            unlocked_date,
        },
        unlocked_base: computed_base,
        has_progress,
    })
}

fn valid_display_text(text: &str, max_chars: usize) -> bool {
    !text.is_empty()
        && !text.trim().is_empty()
        && text.chars().count() <= max_chars
        && !text.chars().any(char::is_control)
}

fn canonical_catalog_id(key: &str) -> Option<u8> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    let value: u32 = key.parse().ok()?;
    (1..=u32::from(BASE_COUNT)).contains(&value).then_some(value as u8)
}

fn nullable_utc(value: &Json, key: &str) -> Option<Option<String>> {
    match value.get(key)? {
        Json::Null => Some(None),
        Json::String(text) if valid_utc(text) => Some(Some(text.clone())),
        _ => None,
    }
}

fn valid_utc(text: &str) -> bool {
    if !text.is_ascii() {
        return false;
    }
    let bytes = text.as_bytes();
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return false;
    }
    if bytes.len() == 20 {
        if bytes[19] != b'Z' {
            return false;
        }
    } else {
        if bytes[19] != b'.' || bytes[bytes.len() - 1] != b'Z' {
            return false;
        }
        let fraction = &bytes[20..bytes.len() - 1];
        if fraction.is_empty() || fraction.len() > 7 || !fraction.iter().all(u8::is_ascii_digit) {
            return false;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn catalog() -> Vec<Value> {
        (1..=54)
            .map(|id| {
                json!({
                    "id": id,
                    "name": format!("Achievement {id}"),
                    "description": format!("Description for achievement {id}."),
                    "target": 100,
                    "hidden": false,
                })
            })
            .collect()
    }

    fn valid_value() -> Value {
        let mut entries = serde_json::Map::new();
        entries.insert("1".into(), json!({"percent": 25, "unlocked_at_utc": null}));
        entries.insert("2".into(), json!({"percent": 100, "unlocked_at_utc": "2026-02-28T23:59:59.1234567Z"}));
        json!({
            "schema": 1,
            "title_id": "7952987A",
            "profile_id": "default",
            "profile_name": "",
            "updated_at_utc": "2026-12-28T12:00:00Z",
            "warning": false,
            "catalog": catalog(),
            "entries": Value::Object(entries),
            "completion": {
                "id": 1000,
                "name": "King of Leonida",
                "description": "Unlock all 54 base achievements.",
                "target": 54,
                "derived": true,
                "counted_in_base": false,
                "unlocked": false,
                "completed_base_count": 1,
                "total_base_count": 54,
                "unlocked_at_utc": null,
            },
        })
    }

    fn parse_value(value: &Value) -> Option<AchievementView> {
        parse_view(value.to_string().as_bytes())
    }

    fn valid_all_unlocked_value() -> Value {
        let mut value = valid_value();
        let mut entries = serde_json::Map::new();
        for id in 1..=54 {
            entries.insert(
                id.to_string(),
                json!({"percent": 100, "unlocked_at_utc": "2026-12-01T00:00:00Z"}),
            );
        }
        value["entries"] = Value::Object(entries);
        value["completion"]["unlocked"] = json!(true);
        value["completion"]["completed_base_count"] = json!(54);
        value["completion"]["unlocked_at_utc"] = json!("2026-12-28T12:00:00Z");
        value
    }

    #[test]
    fn parses_a_valid_view_with_absent_entries_at_zero() {
        let view = parse_value(&valid_value()).expect("valid view");
        assert_eq!(view.base.len(), 54);
        assert_eq!(view.unlocked_base, 1);
        assert!(view.has_progress);
        assert_eq!(view.base[0].percent, 25);
        assert_eq!(view.base[1].percent, 100);
        assert_eq!(view.base[1].unlocked_date.as_deref(), Some("2026-02-28"));
        assert_eq!(view.base[2].percent, 0);
        assert_eq!(view.base[2].unlocked_date, None);
        assert_eq!(view.completion.completed_base_count, 1);
        assert!(!view.completion.unlocked);
        assert_eq!(view.profile_label("Default"), "Default");
    }

    #[test]
    fn empty_entries_is_a_valid_empty_store() {
        let mut value = valid_value();
        value["entries"] = json!({});
        value["completion"]["completed_base_count"] = json!(0);
        let view = parse_value(&value).expect("valid empty view");
        assert!(!view.has_progress);
        assert_eq!(view.unlocked_base, 0);
        assert!(view.base.iter().all(|entry| entry.percent == 0 && entry.unlocked_date.is_none()));
    }

    #[test]
    fn unlocked_completion_requires_54_base_and_allows_unknown_date() {
        let mut value = valid_all_unlocked_value();
        value["completion"]["unlocked_at_utc"] = Value::Null;
        let view = parse_value(&value).expect("valid unlocked with unknown date");
        assert!(view.completion.unlocked);
        assert_eq!(view.completion.unlocked_date, None);
        assert_eq!(view.unlocked_base, 54);

        value["completion"]["completed_base_count"] = json!(53);
        value["completion"]["unlocked"] = json!(false);
        assert!(parse_value(&value).is_none(), "53/54 cannot unlock");
    }

    #[test]
    fn locked_completion_with_a_date_is_invalid() {
        let mut value = valid_value();
        value["completion"]["unlocked_at_utc"] = json!("2026-12-28T12:00:00Z");
        assert!(parse_value(&value).is_none());
    }

    #[test]
    fn extra_unknown_fields_are_ignored() {
        let mut value = valid_value();
        value["extra"] = json!({"anything": [1, 2, 3]});
        value["catalog"][0]["extra"] = json!(true);
        value["entries"]["1"]["extra"] = json!("x");
        value["completion"]["extra"] = json!(null);
        assert!(parse_value(&value).is_some());
    }

    #[test]
    fn rejects_timestamps_that_are_not_strict_real_utc() {
        for good in [
            "2026-12-28T12:00:00Z",
            "2026-12-28T12:00:00.1Z",
            "2026-12-28T12:00:00.1234567Z",
            "2024-02-29T00:00:00Z",
            "2000-02-29T23:59:59Z",
        ] {
            assert!(valid_utc(good), "{good}");
        }
        for bad in [
            "2026-12-28T12:00:00",
            "2026-12-28t12:00:00Z",
            "2026-12-28T12:00:00z",
            "2026-12-28T12:00:00.Z",
            "2026-12-28T12:00:00.12345678Z",
            "2026-12-28T24:00:00Z",
            "2026-12-28T12:60:00Z",
            "2026-12-28T12:00:60Z",
            "2026-02-29T12:00:00Z",
            "1900-02-29T12:00:00Z",
            "2026-13-01T12:00:00Z",
            "2026-00-01T12:00:00Z",
            "2026-04-31T12:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-12-28 12:00:00Z",
            "2026-12-28T12:00:00Z ",
            "\u{ff12}026-12-28T12:00:00Z",
        ] {
            assert!(!valid_utc(bad), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_root_fields_and_bom_and_malformed_input() {
        assert!(parse_view(b"").is_none());
        assert!(parse_view(b"[]").is_none());
        assert!(parse_view(b"{").is_none());
        let mut bytes = valid_value().to_string().into_bytes();
        bytes.insert(0, 0xEF);
        bytes.insert(1, 0xBB);
        bytes.insert(2, 0xBF);
        assert!(parse_view(&bytes).is_none());
        assert!(parse_view(b"{\"schema\":1,\"schema\":1}").is_none());
        assert!(parse_view(format!("{}\n1", valid_value()).as_bytes()).is_none());

        let mut value = valid_value();
        value["schema"] = json!(2);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["schema"] = json!(1.0);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["title_id"] = json!("7952987B");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["profile_id"] = json!("");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["profile_id"] = json!("a".repeat(65));
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["profile_id"] = json!("a\nb");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["profile_name"] = json!(" Bob ");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["profile_name"] = json!("a".repeat(65));
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["warning"] = json!(1);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["updated_at_utc"] = json!("2026-12-28T12:00:00");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value.as_object_mut().unwrap().remove("warning");
        assert!(parse_value(&value).is_none());
    }

    #[test]
    fn rejects_bad_catalog_shapes() {
        let mut value = valid_value();
        value["catalog"].as_array_mut().unwrap().pop();
        assert!(parse_value(&value).is_none(), "53 entries");
        let mut value = valid_value();
        value["catalog"].as_array_mut().unwrap().swap(0, 1);
        assert!(parse_value(&value).is_none(), "unsorted");
        let mut value = valid_value();
        value["catalog"][0]["id"] = json!(55);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["id"] = json!(1000);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["name"] = json!("   ");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["name"] = json!("a".repeat(129));
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["description"] = json!("a".repeat(257));
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["description"] = json!("bad\u{0007}text");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["target"] = json!(99);
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0]["hidden"] = json!("false");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["catalog"][0].as_object_mut().unwrap().remove("description");
        assert!(parse_value(&value).is_none());
    }

    #[test]
    fn rejects_bad_entry_keys_and_values() {
        for key in ["0", "55", "01", "1.0", "abc", "1000", "-1", ""] {
            let mut value = valid_value();
            value["entries"][key] = json!({"percent": 0, "unlocked_at_utc": null});
            assert!(parse_value(&value).is_none(), "{key}");
        }
        for percent in [json!(-1), json!(101), json!(25.0), json!("25"), json!(null)] {
            let mut value = valid_value();
            value["entries"]["1"]["percent"] = percent;
            assert!(parse_value(&value).is_none());
        }
        let mut value = valid_value();
        value["entries"]["1"]["unlocked_at_utc"] = json!("2026-02-30T00:00:00Z");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["entries"]["1"].as_object_mut().unwrap().remove("unlocked_at_utc");
        assert!(parse_value(&value).is_none());
        let mut value = valid_value();
        value["entries"]["1"] = json!(25);
        assert!(parse_value(&value).is_none());
    }

    #[test]
    fn rejects_inconsistent_completion() {
        let mutations: Vec<Box<dyn Fn(&mut Value)>> = vec![
            Box::new(|v| v["completion"]["id"] = json!(999)),
            Box::new(|v| v["completion"]["derived"] = json!(false)),
            Box::new(|v| v["completion"]["counted_in_base"] = json!(true)),
            Box::new(|v| v["completion"]["target"] = json!(53)),
            Box::new(|v| v["completion"]["total_base_count"] = json!(53)),
            Box::new(|v| v["completion"]["completed_base_count"] = json!(2)),
            Box::new(|v| v["completion"]["completed_base_count"] = json!(55)),
            Box::new(|v| v["completion"]["unlocked"] = json!(true)),
            Box::new(|v| v["completion"]["name"] = json!("")),
            Box::new(|v| v["completion"]["description"] = json!("a".repeat(257))),
            Box::new(|v| v["completion"]["unlocked_at_utc"] = json!("bad")),
        ];
        for mutate in mutations {
            let mut value = valid_value();
            mutate(&mut value);
            assert!(parse_value(&value).is_none());
        }
        let mut value = valid_value();
        value["completion"]["unlocked"] = json!(true);
        value["completion"]["unlocked_at_utc"] = json!(null);
        assert!(parse_value(&value).is_none(), "not unlocked with only 1 completed");
    }

    #[test]
    fn rejects_oversize_payloads() {
        let mut value = valid_value();
        value["padding"] = json!("x".repeat(MAX_VIEW_BYTES));
        assert!(value.to_string().len() > MAX_VIEW_BYTES);
        assert!(parse_view(value.to_string().as_bytes()).is_none());
    }

    #[test]
    fn gate_is_exactly_one_after_trimming() {
        for good in ["1", " 1 ", "\t1\n", " 1"] {
            assert!(gate_value(Some(good)), "{good:?}");
        }
        for bad in [None, Some(""), Some("  "), Some("0"), Some("01"), Some("1.0"), Some("true"), Some("1 1"), Some("on")] {
            assert!(!gate_value(bad), "{bad:?}");
        }
    }

    #[test]
    fn data_dir_must_be_normalized_absolute() {
        assert!(valid_data_dir("C:\\Users\\Test\\IndicaData").is_some());
        for bad in ["", "relative\\path", "C:\\Users\\..\\Data", "C:\\Users\\.\\Data", r"C:/Users/../Data", "\\\0", r"\rooted-only", "/rooted-only"] {
            assert!(valid_data_dir(bad).is_none(), "{bad:?}");
        }
        let base = valid_data_dir(r"C:\Data").unwrap();
        assert_eq!(view_path(&base), PathBuf::from(r"C:\Data\achievements-bridge\view.json"));
    }

    #[test]
    fn file_classification_distinguishes_missing_oversize_malformed_and_valid() {
        let base = std::env::temp_dir().join(format!("coroq-f10-ach-test-{}-{}", std::process::id(), 1));
        let _ = std::fs::remove_dir_all(&base);
        let bridge = base.join("achievements-bridge");
        std::fs::create_dir_all(&bridge).unwrap();
        assert_eq!(load_from_data_dir(base.to_str().unwrap()), ViewState::Unavailable);
        let file = bridge.join("view.json");
        std::fs::write(&file, b"{not json").unwrap();
        assert_eq!(load_from_data_dir(base.to_str().unwrap()), ViewState::Invalid);
        std::fs::write(&file, br#"{"schema":2}"#).unwrap();
        assert_eq!(load_from_data_dir(base.to_str().unwrap()), ViewState::Invalid);
        std::fs::write(&file, vec![b' '; MAX_VIEW_BYTES + 1]).unwrap();
        assert_eq!(load_from_data_dir(base.to_str().unwrap()), ViewState::Invalid);
        let valid = valid_value().to_string();
        std::fs::write(&file, &valid).unwrap();
        assert!(matches!(load_from_data_dir(base.to_str().unwrap()), ViewState::Valid(_)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[derive(Default)]
    struct Gate {
        state: Mutex<(bool, bool)>,
        cv: Condvar,
    }

    impl Gate {
        fn block(&self) {
            let mut state = self.state.lock().unwrap();
            state.0 = true;
            self.cv.notify_all();
            while !state.1 {
                state = self.cv.wait(state).unwrap();
            }
        }

        fn release(&self) {
            let mut state = self.state.lock().unwrap();
            state.1 = true;
            self.cv.notify_all();
        }

        fn reset(&self) {
            let mut state = self.state.lock().unwrap();
            *state = (false, false);
        }
    }

    fn wait_for(mut check: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if check() {
                return true;
            }
            thread::sleep(Duration::from_millis(2));
        }
        check()
    }

    fn view_with_profile(profile_id: &str) -> AchievementView {
        let mut value = valid_value();
        value["profile_id"] = json!(profile_id);
        parse_value(&value).unwrap()
    }

    #[test]
    fn worker_reads_only_while_visible_and_resets_stale_data_on_entry() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let threads: Arc<Mutex<Vec<thread::ThreadId>>> = Arc::new(Mutex::new(Vec::new()));
        let gate = Arc::new(Gate::default());
        let tick = Arc::new(Mutex::new(0u32));
        let core = Core::new(Duration::from_millis(30), ViewState::Loading);
        let loader = {
            let calls = Arc::clone(&calls);
            let threads = Arc::clone(&threads);
            let gate = Arc::clone(&gate);
            let tick = Arc::clone(&tick);
            move || {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let id = thread::current().id();
                let mut seen = threads.lock().unwrap();
                if !seen.contains(&id) {
                    seen.push(id);
                }
                drop(seen);
                let n = {
                    let mut t = tick.lock().unwrap();
                    *t += 1;
                    *t
                };
                if n <= 3 {
                    gate.block();
                }
                let profile = match n {
                    1 => "default",
                    3 => "second",
                    _ => "third",
                };
                ViewState::Valid(view_with_profile(profile))
            }
        };
        let worker_core = Arc::clone(&core);
        let spawn = thread::Builder::new()
            .name("test-ach-worker".into())
            .spawn(move || worker_loop(worker_core, Box::new(loader)))
            .unwrap();

        thread::sleep(Duration::from_millis(90));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0, "no reads while hidden");
        assert_eq!(*core.snapshot(), ViewState::Loading);

        core.set_visible(true);
        assert!(wait_for(|| gate.state.lock().unwrap().0), "worker reached the loader promptly");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(*core.snapshot(), ViewState::Loading);
        assert_eq!(threads.lock().unwrap().len(), 1);
        assert!(!threads.lock().unwrap().contains(&thread::current().id()), "loader runs off the render thread");
        gate.release();
        assert!(wait_for(|| matches!(&*core.snapshot(), ViewState::Valid(v) if v.profile_id == "default")));

        gate.reset();
        assert!(wait_for(|| gate.state.lock().unwrap().0), "periodic refresh while visible");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        core.set_visible(false);
        assert_eq!(*core.snapshot(), ViewState::Valid(view_with_profile("default")));
        gate.release();
        thread::sleep(Duration::from_millis(140));
        let after_hide = calls.load(std::sync::atomic::Ordering::SeqCst);
        thread::sleep(Duration::from_millis(120));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), after_hide, "no timed reads once hidden");

        gate.reset();
        core.set_visible(true);
        assert_eq!(*core.snapshot(), ViewState::Loading, "entry clears the previous profile before any read");
        assert!(wait_for(|| gate.state.lock().unwrap().0), "fresh load on re-entry");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), after_hide + 1);
        gate.release();
        assert!(wait_for(|| matches!(&*core.snapshot(), ViewState::Valid(v) if v.profile_id == "second")));
        assert!(
            wait_for(|| matches!(&*core.snapshot(), ViewState::Valid(v) if v.profile_id == "third")),
            "periodic refresh replaces the visible profile without input"
        );
        core.set_visible(false);
        drop(core);
        let _ = spawn;
    }

    #[test]
    fn production_handle_is_inert_when_gate_is_off() {
        let handle = Handle::production(false);
        handle.set_visible(true);
        assert_eq!(*handle.snapshot(), ViewState::Loading);
        let stub = Handle::stub(ViewState::Invalid);
        stub.set_visible(true);
        assert_eq!(*stub.snapshot(), ViewState::Invalid);
        let core = handle.core();
        assert_eq!(core.lock().generation, 0);
    }
}
