// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::sandbox::Masks;
use serde_json::{Value, json};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Base {
    Profile,
    AppData,
    Codex,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entry {
    Plain,
    Stdio,
    Code,
    Local,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Json(&'static [&'static str], Entry),
    Toml,
    Print,
}

const SERVER: &str = "indica";

fn ours_named(name: &str) -> bool {
    name == SERVER
}

pub struct Client {
    pub id: &'static str,
    pub name: &'static str,
    base: Base,
    path: &'static str,
    form: Form,
}

pub const CLIENTS: &[Client] = &[
    Client { id: "claude-desktop", name: "Claude Desktop", base: Base::AppData, path: "Claude\\claude_desktop_config.json", form: Form::Json(&["mcpServers"], Entry::Plain) },
    Client { id: "claude-code", name: "Claude Code", base: Base::Profile, path: ".claude.json", form: Form::Json(&["mcpServers"], Entry::Code) },
    Client { id: "cursor", name: "Cursor", base: Base::Profile, path: ".cursor\\mcp.json", form: Form::Json(&["mcpServers"], Entry::Plain) },
    Client { id: "vscode", name: "VS Code", base: Base::AppData, path: "Code\\User\\mcp.json", form: Form::Json(&["servers"], Entry::Stdio) },
    Client { id: "windsurf", name: "Windsurf", base: Base::Profile, path: ".codeium\\windsurf\\mcp_config.json", form: Form::Json(&["mcpServers"], Entry::Plain) },
    Client { id: "codex", name: "Codex", base: Base::Codex, path: "config.toml", form: Form::Toml },
    Client { id: "gemini", name: "Gemini CLI", base: Base::Profile, path: ".gemini\\settings.json", form: Form::Json(&["mcpServers"], Entry::Plain) },
    Client { id: "lmstudio", name: "LM Studio", base: Base::Profile, path: ".lmstudio\\mcp.json", form: Form::Json(&["mcpServers"], Entry::Plain) },
    Client { id: "opencode", name: "OpenCode", base: Base::Profile, path: ".config\\opencode\\opencode.json", form: Form::Json(&["mcp", "servers"], Entry::Local) },
    Client { id: "zed", name: "Zed", base: Base::AppData, path: "Zed\\settings.json", form: Form::Print },
    Client { id: "continue", name: "Continue", base: Base::Profile, path: ".continue\\config.yaml", form: Form::Print },
    Client { id: "generic", name: "Other client", base: Base::Profile, path: "", form: Form::Print },
];

impl Client {
    pub fn mode(&self) -> &'static str {
        if self.form == Form::Print { "print" } else { "install" }
    }
}

pub fn find(id: &str) -> Option<&'static Client> {
    CLIENTS.iter().find(|c| c.id == id)
}
fn either(ids: &[&str]) -> String {
    match ids.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}
fn ids(writable: bool) -> String {
    either(&CLIENTS.iter().filter(|c| !writable || c.form != Form::Print).map(|c| c.id).collect::<Vec<_>>())
}

pub struct Homes {
    profile: PathBuf,
    appdata: PathBuf,
    codex: PathBuf,
    pub masks: Masks,
}
impl Homes {
    pub fn here() -> Result<Homes, String> {
        if let Some(root) = std::env::var_os("COROQ_MCP_CLIENT_HOME").filter(|v| !v.is_empty()) {
            let profile = PathBuf::from(root);
            let appdata = profile.join("AppData").join("Roaming");
            let masks = Masks::of(vec![(appdata.display().to_string(), "%APPDATA%"), (profile.display().to_string(), "%USERPROFILE%")]);
            return Ok(Homes { codex: profile.join(".codex"), appdata, profile, masks });
        }
        let profile = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or("USERPROFILE is not set: the clients' folders are unknown")?;
        let appdata = std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map_or_else(|| profile.join("AppData").join("Roaming"), PathBuf::from);
        let codex = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()).map_or_else(|| profile.join(".codex"), PathBuf::from);
        Ok(Homes { profile, appdata, codex, masks: Masks::new() })
    }
    fn base(&self, b: Base) -> &Path {
        match b {
            Base::Profile => &self.profile,
            Base::AppData => &self.appdata,
            Base::Codex => &self.codex,
        }
    }
    pub fn file(&self, c: &Client) -> PathBuf {
        c.path.split('\\').fold(self.base(c.base).to_path_buf(), |p, part| p.join(part))
    }
    fn marker(&self, c: &Client) -> PathBuf {
        if c.id == "claude-code" {
            return self.profile.join(".claude");
        }
        let file = self.file(c);
        file.parent().map_or(file.clone(), Path::to_path_buf)
    }
    fn found(&self, c: &Client) -> bool {
        !c.path.is_empty() && (self.marker(c).is_dir() || (c.id == "claude-code" && self.file(c).is_file()))
    }
    fn shown(&self, p: &Path) -> String {
        self.masks.text(&p.display().to_string())
    }
}

fn entry_json(e: Entry, exe: &str) -> String {
    let exe = Value::String(exe.to_string());
    match e {
        Entry::Plain => format!(r#"{{"command":{exe},"args":["mcp"]}}"#),
        Entry::Stdio => format!(r#"{{"type":"stdio","command":{exe},"args":["mcp"]}}"#),
        Entry::Code => format!(r#"{{"type":"stdio","command":{exe},"args":["mcp"],"env":{{}}}}"#),
        Entry::Local => format!(r#"{{"type":"local","command":[{exe},"mcp"]}}"#),
    }
}
fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
fn toml_block(exe: &str, eol: &str) -> String {
    [format!("[mcp_servers.{SERVER}]"), format!("command = {}", toml_string(exe)), "args = [\"mcp\"]".to_string()].map(|l| l + eol).concat()
}
fn yaml_string(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn print_config(kind: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    config_text(kind, &exe.to_string_lossy()).ok_or_else(|| format!("--print-config: {}, not {kind}", ids(false)))
}
pub(crate) fn config_text(kind: &str, exe: &str) -> Option<String> {
    let pretty = |v: Value| serde_json::to_string_pretty(&v).unwrap_or_default();
    Some(match kind {
        "claude-desktop" => pretty(json!({"mcpServers": {"indica": {"command": exe, "args": ["mcp"]}}})),
        "claude-code" => format!("claude mcp add indica -- \"{exe}\" mcp"),
        "generic" => pretty(json!({"name": "indica", "transport": "stdio", "command": exe, "args": ["mcp"]})),
        "codex" => toml_block(exe, "\n").trim_end().to_string(),
        "zed" => format!(
            "// Merge into Zed's settings.json (Zed > Settings > Open Settings).\n{}",
            pretty(json!({"context_servers": {"indica": {"source": "custom", "command": exe, "args": ["mcp"], "env": {}}}}))
        ),
        "continue" => format!(
            "# Merge into Continue's config.yaml (%USERPROFILE%\\.continue\\config.yaml).\nmcpServers:\n  - name: indica\n    command: {}\n    args: [mcp]",
            yaml_string(exe)
        ),
        other => match find(other)?.form {
            Form::Json(path, e) => {
                let mut map = serde_json::Map::new();
                map.insert(SERVER.to_string(), serde_json::from_str::<Value>(&entry_json(e, exe)).ok()?);
                let mut value = Value::Object(map);
                for key in path.iter().rev() {
                    let mut parent = serde_json::Map::new();
                    parent.insert((*key).to_string(), value);
                    value = Value::Object(parent);
                }
                pretty(value)
            }
            _ => return None,
        },
    })
}

#[derive(Clone)]
enum Node {
    Raw(String),
    Arr(Vec<Node>),
    Obj(Vec<Member>),
}
#[derive(Clone)]
struct Member {
    raw: String,
    name: String,
    value: Node,
}
impl Member {
    fn new(name: &str, value: Node) -> Member {
        Member { raw: Value::String(name.to_string()).to_string(), name: name.to_string(), value }
    }
}
struct Reader<'a> {
    s: &'a str,
    i: usize,
}
impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn string(&mut self) -> Option<String> {
        let start = self.i;
        if self.peek()? != b'"' {
            return None;
        }
        self.i += 1;
        loop {
            match self.peek()? {
                b'\\' => self.i += 2,
                b'"' => break,
                _ => self.i += 1,
            }
        }
        self.i += 1;
        self.s.get(start..self.i).map(String::from)
    }
    fn value(&mut self) -> Option<Node> {
        self.ws();
        match self.peek()? {
            b'{' => {
                self.i += 1;
                let mut members = Vec::new();
                self.ws();
                if self.peek()? == b'}' {
                    self.i += 1;
                    return Some(Node::Obj(members));
                }
                loop {
                    self.ws();
                    let raw = self.string()?;
                    let name = serde_json::from_str::<String>(&raw).ok()?;
                    self.ws();
                    if self.peek()? != b':' {
                        return None;
                    }
                    self.i += 1;
                    let value = self.value()?;
                    members.push(Member { raw, name, value });
                    self.ws();
                    match self.peek()? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Some(Node::Obj(members));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek()? == b']' {
                    self.i += 1;
                    return Some(Node::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.peek()? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Some(Node::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(Node::Raw),
            _ => {
                let start = self.i;
                while self.peek().is_some_and(|b| !matches!(b, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')) {
                    self.i += 1;
                }
                (self.i > start).then(|| Node::Raw(self.s[start..self.i].to_string()))
            }
        }
    }
}
impl Node {
    fn parse(s: &str) -> Option<Node> {
        let mut r = Reader { s, i: 0 };
        let node = r.value()?;
        r.ws();
        (r.i == s.len()).then_some(node)
    }
    fn write(&self, indent: usize, out: &mut String) {
        let pad = |out: &mut String, n: usize| out.extend(std::iter::repeat_n(' ', n));
        match self {
            Node::Raw(t) => out.push_str(t),
            Node::Arr(items) if items.is_empty() => out.push_str("[]"),
            Node::Obj(members) if members.is_empty() => out.push_str("{}"),
            Node::Arr(items) => {
                out.push_str("[\n");
                for (i, v) in items.iter().enumerate() {
                    pad(out, indent + 2);
                    v.write(indent + 2, out);
                    out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
                }
                pad(out, indent);
                out.push(']');
            }
            Node::Obj(members) => {
                out.push_str("{\n");
                for (i, m) in members.iter().enumerate() {
                    pad(out, indent + 2);
                    out.push_str(&m.raw);
                    out.push_str(": ");
                    m.value.write(indent + 2, out);
                    out.push_str(if i + 1 < members.len() { ",\n" } else { "\n" });
                }
                pad(out, indent);
                out.push('}');
            }
        }
    }
    fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(0, &mut out);
        out
    }
}

enum Plan {
    Keep(&'static str),
    Write(String, &'static str),
}
fn split_bom(text: &str) -> (&'static str, &str) {
    text.strip_prefix('\u{feff}').map_or(("", text), |body| ("\u{feff}", body))
}
fn nested_object(path: &[&str], wanted: &Node) -> Node {
    let mut node = Node::Obj(vec![Member::new(SERVER, wanted.clone())]);
    for key in path.iter().rev() {
        node = Node::Obj(vec![Member::new(key, node)]);
    }
    node
}
fn plan_into(members: &mut Vec<Member>, path: &[&str], prefix: &str, wanted: &Node, entry: &str, remove: bool) -> Result<Option<&'static str>, String> {
    let Some((head, rest)) = path.split_first() else { return Err("empty configuration path".into()) };
    let label = format!("{prefix}{head}");
    let found = members.iter().position(|m| m.name == *head);
    if rest.is_empty() {
        let Some(i) = found else {
            if remove {
                return Ok(None);
            }
            members.push(Member::new(head, nested_object(&[], wanted)));
            return Ok(Some("installed"));
        };
        let Node::Obj(servers) = &mut members[i].value else { return Err(format!("\"{label}\" is not an object")) };
        let ours: Vec<usize> = servers.iter().enumerate().filter(|(_, m)| ours_named(&m.name)).map(|(n, _)| n).collect();
        if remove {
            if ours.is_empty() {
                return Ok(None);
            }
            servers.retain(|m| !ours_named(&m.name));
            return Ok(Some("removed"));
        }
        if ours.is_empty() {
            servers.push(Member::new(SERVER, wanted.clone()));
            return Ok(Some("installed"));
        }
        if ours.len() == 1
            && servers[ours[0]].name == SERVER
            && serde_json::from_str::<Value>(&servers[ours[0]].value.pretty()).ok() == serde_json::from_str::<Value>(entry).ok()
        {
            return Ok(Some("unchanged"));
        }
        servers[ours[0]] = Member::new(SERVER, wanted.clone());
        let mut seen = false;
        servers.retain(|m| {
            if !ours_named(&m.name) {
                return true;
            }
            let keep = !seen;
            seen = true;
            keep
        });
        return Ok(Some("updated"));
    }
    let Some(i) = found else {
        if remove {
            return Ok(None);
        }
        members.push(Member::new(head, nested_object(rest, wanted)));
        return Ok(Some("installed"));
    };
    let Node::Obj(children) = &mut members[i].value else { return Err(format!("\"{label}\" is not an object")) };
    plan_into(children, rest, &format!("{label}."), wanted, entry, remove)
}
fn plan_json(existing: Option<&str>, path: &[&str], entry: &str, remove: bool) -> Result<Plan, String> {
    let wanted = Node::parse(entry).ok_or("the entry is not JSON")?;
    let (bom, mut doc) = match existing {
        None if remove => return Ok(Plan::Keep("absent")),
        None => ("", Node::Obj(Vec::new())),
        Some(text) => {
            let (bom, body) = split_bom(text);
            if body.trim().is_empty() {
                (bom, Node::Obj(Vec::new()))
            } else {
                match serde_json::from_str::<Value>(body) {
                    Ok(v) if v.is_object() => {}
                    Ok(_) => return Err("not a JSON object".into()),
                    Err(e) => return Err(format!("not plain JSON ({e})")),
                }
                (bom, Node::parse(body).ok_or("not plain JSON")?)
            }
        }
    };
    let Node::Obj(top) = &mut doc else { return Err("not a JSON object".into()) };
    match plan_into(top, path, "", &wanted, entry, remove)? {
        None => Ok(Plan::Keep("absent")),
        Some("unchanged") => Ok(Plan::Keep("unchanged")),
        Some(status) => Ok(Plan::Write(format!("{bom}{}\n", doc.pretty()), status)),
    }
}

struct Line {
    start: usize,
    end: usize,
    head: Option<Vec<String>>,
    key: Option<Vec<String>>,
    blank: bool,
}
fn dotted(s: &str) -> Option<(Vec<String>, &str)> {
    let mut parts = Vec::new();
    let mut s = s.trim_start();
    loop {
        let (part, rest) = if let Some(r) = s.strip_prefix('"') {
            let b = r.as_bytes();
            let (mut i, mut end) = (0, None);
            while i < b.len() {
                match b[i] {
                    b'\\' => i += 2,
                    b'"' => {
                        end = Some(i);
                        break;
                    }
                    _ => i += 1,
                }
            }
            let end = end?;
            (r[..end].replace("\\\"", "\"").replace("\\\\", "\\"), &r[end + 1..])
        } else if let Some(r) = s.strip_prefix('\'') {
            let end = r.find('\'')?;
            (r[..end].to_string(), &r[end + 1..])
        } else {
            let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(s.len());
            if end == 0 {
                return None;
            }
            (s[..end].to_string(), &s[end..])
        };
        parts.push(part);
        let rest = rest.trim_start();
        match rest.strip_prefix('.') {
            Some(r) => s = r.trim_start(),
            None => return Some((parts, rest)),
        }
    }
}
fn header(t: &str) -> Option<Vec<String>> {
    let (inner, close) = match t.strip_prefix("[[") {
        Some(x) => (x, "]]"),
        None => (t.strip_prefix('[')?, "]"),
    };
    let (path, rest) = dotted(inner)?;
    let rest = rest.strip_prefix(close)?.trim_start();
    (rest.is_empty() || rest.starts_with('#')).then_some(path)
}
fn scan(s: &str, depth: &mut i32, ml: &mut Option<&'static str>) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'#' => return,
            q @ (b'"' | b'\'') => {
                let triple = if q == b'"' { "\"\"\"" } else { "'''" };
                if s[i..].starts_with(triple) {
                    match s[i + 3..].find(triple) {
                        Some(j) => i += 6 + j,
                        None => {
                            *ml = Some(triple);
                            return;
                        }
                    }
                    continue;
                }
                i += 1;
                while i < b.len() && b[i] != q {
                    if q == b'"' && b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'[' | b'{' => {
                *depth += 1;
                i += 1;
            }
            b']' | b'}' => {
                *depth = (*depth - 1).max(0);
                i += 1;
            }
            _ => i += 1,
        }
    }
}
fn toml_lines(src: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let (mut depth, mut ml, mut table, mut at) = (0i32, None::<&'static str>, Vec::<String>::new(), 0usize);
    for raw in src.split_inclusive('\n') {
        let start = at;
        at += raw.len();
        let text = raw.trim_end_matches(['\n', '\r']);
        let t = text.trim_start();
        let mut line = Line { start, end: at, head: None, key: None, blank: false };
        if let Some(d) = ml {
            if let Some(i) = text.find(d) {
                ml = None;
                scan(&text[i + 3..], &mut depth, &mut ml);
            }
        } else if depth > 0 {
            scan(text, &mut depth, &mut ml);
        } else if t.is_empty() || t.starts_with('#') {
            line.blank = true;
        } else if let Some(path) = t.starts_with('[').then(|| header(t)).flatten() {
            table = path.clone();
            line.head = Some(path);
        } else if let Some((path, rest)) = dotted(t)
            && let Some(value) = rest.strip_prefix('=')
        {
            line.key = Some(table.iter().cloned().chain(path).collect());
            scan(value, &mut depth, &mut ml);
        }
        out.push(line);
    }
    out
}
fn ours(path: &[String]) -> bool {
    path.len() >= 2 && path[0] == "mcp_servers" && ours_named(&path[1])
}
fn toml_ranges(src: &str) -> Result<(Vec<Line>, Vec<(usize, usize)>), String> {
    let lines = toml_lines(src);
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].head.as_deref().is_some_and(ours) {
            let mut j = i + 1;
            while j < lines.len() && lines[j].head.as_deref().is_none_or(ours) {
                j += 1;
            }
            let mut k = j;
            while k > i + 1 && lines[k - 1].blank {
                k -= 1;
            }
            ranges.push((i, k));
            i = j;
            continue;
        }
        if let Some(key) = &lines[i].key
            && key[0] == "mcp_servers"
            && (key.len() == 1 || ours_named(&key[1]))
        {
            return Err("mcp_servers is written there as an inline table or dotted keys".into());
        }
        i += 1;
    }
    Ok((lines, ranges))
}
fn same_text(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_string();
    norm(a) == norm(b)
}
fn plan_toml(existing: Option<&str>, exe: &str, remove: bool) -> Result<Plan, String> {
    let (bom, body) = split_bom(existing.unwrap_or(""));
    let eol = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let block = toml_block(exe, eol);
    let (lines, ranges) = toml_ranges(body)?;
    let span = |(a, b): (usize, usize)| (lines[a].start, lines[b - 1].end);
    if ranges.is_empty() {
        if remove {
            return Ok(Plan::Keep("absent"));
        }
        let mut out = body.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(eol);
        }
        if !out.is_empty() {
            out.push_str(eol);
        }
        out.push_str(&block);
        return Ok(Plan::Write(format!("{bom}{out}"), "installed"));
    }
    if !remove && ranges.len() == 1 {
        let (from, to) = span(ranges[0]);
        if same_text(&body[from..to], &block) {
            return Ok(Plan::Keep("unchanged"));
        }
    }
    let mut out = String::with_capacity(body.len() + block.len());
    let mut cursor = 0;
    for (n, &(a, b)) in ranges.iter().enumerate() {
        let (mut from, to) = span((a, b));
        if remove && body[to..].trim().is_empty() && a > 0 && body[lines[a - 1].start..lines[a - 1].end].trim().is_empty() {
            from = lines[a - 1].start;
        }
        out.push_str(&body[cursor..from]);
        if !remove && n == 0 {
            out.push_str(&block);
        }
        cursor = to;
    }
    out.push_str(&body[cursor..]);
    Ok(Plan::Write(format!("{bom}{out}"), if remove { "removed" } else { "updated" }))
}

pub struct Fail {
    pub code: &'static str,
    pub exit: u8,
    pub message: String,
}
fn fail(code: &'static str, exit: u8, message: String) -> Fail {
    Fail { code, exit, message }
}
pub struct Ask<'a> {
    pub name: &'a str,
    pub file: &'a Path,
    pub remove: bool,
    pub entry: &'a str,
    pub new_file: bool,
}
pub struct Done {
    pub status: &'static str,
    pub file: PathBuf,
    pub backup: Option<PathBuf>,
}

fn stamp_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 15 && b[8] == b'-' && b.iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit())
}
fn prune(folder: &Path, name: &str) {
    let prefix = format!("{name}.indica-");
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut found: Vec<((String, u32), PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().to_string();
            let mid = file.strip_prefix(&prefix)?.strip_suffix(".bak")?;
            let (stamp, count) = match (mid.get(..15), mid.get(15..)) {
                (Some(s), Some("")) => (s, 1),
                (Some(s), Some(rest)) => (s, rest.strip_prefix('-')?.parse().ok()?),
                _ => return None,
            };
            (stamp_ok(stamp) && e.file_type().is_ok_and(|t| t.is_file())).then(|| ((stamp.to_string(), count), e.path()))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in found.into_iter().skip(3) {
        let _ = std::fs::remove_file(path);
    }
}
fn commit(file: &Path, text: &str, existed: bool) -> std::io::Result<Option<PathBuf>> {
    let folder = file.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    let name = file.file_name().ok_or_else(|| std::io::Error::other("no file name"))?.to_string_lossy().to_string();
    let backup = if existed {
        let stamp = super::stamp();
        let mut backup = folder.join(format!("{name}.indica-{stamp}.bak"));
        let mut n = 2;
        while backup.exists() {
            backup = folder.join(format!("{name}.indica-{stamp}-{n}.bak"));
            n += 1;
        }
        std::fs::copy(file, &backup)?;
        prune(folder, &name);
        Some(backup)
    } else {
        None
    };
    let temp = folder.join(format!("{name}.indica-{}.tmp", std::process::id()));
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    })()
    .and_then(|_| std::fs::rename(&temp, file));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok(backup)
}

fn print_only(c: &Client) -> Fail {
    fail("refused.print-only", 6, format!("Indica does not write {}'s configuration: coroq-cli mcp --print-config {} prints it to copy", c.name, c.id))
}
pub(crate) fn writable(id: &str, flag: &str) -> Result<&'static Client, Fail> {
    let c = find(id).ok_or_else(|| fail("usage.bad-argument", 2, format!("{flag}: {}, not {id}", ids(true))))?;
    if c.form == Form::Print {
        return Err(print_only(c));
    }
    Ok(c)
}
pub(crate) fn apply(c: &Client, homes: &Homes, exe: &str, remove: bool, ask: &mut dyn FnMut(&Ask) -> Result<(), Fail>) -> Result<Done, Fail> {
    let file = homes.file(c);
    if !homes.found(c) {
        return Err(fail("missing.client", 3, format!("the client is not installed here: {} missing", homes.shown(&homes.marker(c)))));
    }
    let refused = |why: &str| fail("refused.client-config", 6, format!("{}: {why}; nothing was written", homes.shown(&file)));
    if c.id == "opencode" && !remove {
        let jsonc = file.with_extension("jsonc");
        if std::fs::symlink_metadata(&jsonc).is_ok() {
            return Err(refused(&format!("{} is beside it; edit that file by hand or use the OpenCode command line", homes.shown(&jsonc))));
        }
    }
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(refused("a link, not a file"));
    }
    let existing = match std::fs::read(&file) {
        Ok(bytes) => Some(String::from_utf8(bytes).map_err(|_| refused("not UTF-8 text"))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(fail("failed.run", 1, format!("{}: {e}", homes.shown(&file)))),
    };
    let (plan, shown) = match c.form {
        Form::Json(path, e) => {
            let entry = entry_json(e, exe);
            let shown = Node::parse(&entry)
                .map(|n| {
                    let keys = path.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(" > ");
                    format!("{keys} > \"{SERVER}\": {}", n.pretty())
                })
                .unwrap_or_default();
            (plan_json(existing.as_deref(), path, &entry, remove), shown)
        }
        Form::Toml => (plan_toml(existing.as_deref(), exe, remove), toml_block(exe, "\n")),
        Form::Print => return Err(print_only(c)),
    };
    match plan.map_err(|why| refused(&why))? {
        Plan::Keep(status) => Ok(Done { status, file, backup: None }),
        Plan::Write(text, status) => {
            ask(&Ask { name: c.name, file: &file, remove, entry: &shown, new_file: existing.is_none() })?;
            let backup = commit(&file, &text, existing.is_some()).map_err(|e| fail("failed.run", 1, format!("{}: {e}", homes.shown(&file))))?;
            Ok(Done { status, file, backup })
        }
    }
}

fn confirm(yes: bool, a: &Ask) -> Result<(), Fail> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(fail("consent.not-confirmed", 7, "not confirmed, so nothing was written: add --yes to write without a question".into()));
    }
    let what = if a.remove { format!("Remove indica from {}'s configuration", a.name) } else { format!("Add indica to {}'s configuration", a.name) };
    let note = if a.new_file { "a new file" } else { "a backup is kept beside it" };
    let entry = a.entry.lines().map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n");
    let mut err = std::io::stderr().lock();
    let _ = write!(err, "{what}:\n  {} ({note})\n{entry}\nWrite it? [y/N] ", a.file.display());
    let _ = err.flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    if matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(fail("consent.not-confirmed", 7, "not confirmed, so nothing was written".into()))
    }
}
fn line(pairs: &[(&str, Value)]) -> String {
    let body: Vec<String> = pairs.iter().map(|(k, v)| format!("{}:{v}", Value::from(*k))).collect();
    format!("{{{}}}", body.join(","))
}
fn report(f: &Fail, json: bool) {
    if json {
        println!("{}", line(&[("event", json!("error")), ("message", json!(crate::problem::sentence(&f.message))), ("error_code", json!(f.code))]));
    } else {
        crate::problem::say(f.code, &f.message, None, f.exit);
    }
}
pub fn change(id: &str, remove: bool, yes: bool, json: bool) -> u8 {
    let flag = if remove { "--uninstall" } else { "--install" };
    let done = (|| -> Result<(&'static Client, Homes, Done), Fail> {
        let c = writable(id, flag)?;
        let homes = Homes::here().map_err(|e| fail("failed.run", 1, e))?;
        let exe = std::env::current_exe().map_err(|e| fail("failed.run", 1, e.to_string()))?;
        let done = apply(c, &homes, &exe.to_string_lossy(), remove, &mut |a| confirm(yes, a))?;
        Ok((c, homes, done))
    })();
    let (c, homes, done) = match done {
        Ok(d) => d,
        Err(f) => {
            report(&f, json);
            return f.exit;
        }
    };
    if json {
        let backup = done.backup.as_deref().map_or(Value::Null, |b| json!(homes.shown(b)));
        println!(
            "{}",
            line(&[("event", json!("result")), ("client", json!(c.id)), ("name", json!(c.name)), ("file", json!(homes.shown(&done.file))), ("backup", backup), ("status", json!(done.status))])
        );
        return 0;
    }
    let file = done.file.display();
    let backup = done.backup.as_deref().map(|b| format!(" Backup: {}.", b.display())).unwrap_or_default();
    match done.status {
        "installed" => println!("Added indica to {}: {file}.{backup} Restart {} to load it.", c.name, c.name),
        "updated" => println!("Updated indica in {}: {file}.{backup} Restart {} to load it.", c.name, c.name),
        "removed" => println!("Removed indica from {}: {file}.{backup}", c.name),
        "unchanged" => println!("indica is already in {}: {file}. Nothing was written.", c.name),
        _ => println!("indica is not in {}: {file}. Nothing was written.", c.name),
    }
    0
}

pub(crate) struct Row {
    pub client: &'static Client,
    pub file: Option<PathBuf>,
    pub found: bool,
    pub installed: bool,
}
fn installed(c: &Client, homes: &Homes) -> bool {
    let Ok(text) = std::fs::read_to_string(homes.file(c)) else { return false };
    let (_, body) = split_bom(&text);
    match c.form {
        Form::Json(path, _) => serde_json::from_str::<Value>(body).is_ok_and(|v| {
            let mut current = &v;
            for key in path {
                let Some(next) = current.get(*key) else { return false };
                current = next;
            }
            current.get(SERVER).is_some()
        }),
        Form::Toml => toml_ranges(body).is_ok_and(|(lines, r)| {
            r.iter().any(|&(a, _)| lines[a].head.as_deref().is_some_and(|head| head.get(1).is_some_and(|name| name == SERVER)))
        }),
        Form::Print => false,
    }
}
pub(crate) fn rows(homes: &Homes) -> Vec<Row> {
    CLIENTS
        .iter()
        .map(|c| {
            let print = c.form == Form::Print;
            Row { client: c, file: (!print).then(|| homes.file(c)), found: homes.found(c), installed: !print && installed(c, homes) }
        })
        .collect()
}
pub fn list(json: bool) -> u8 {
    let homes = match Homes::here() {
        Ok(h) => h,
        Err(e) => {
            let f = fail("failed.run", 1, e);
            report(&f, json);
            return f.exit;
        }
    };
    let rows = rows(&homes);
    if json {
        for r in &rows {
            let mode = r.client.mode();
            let file = r.file.as_deref().map_or(Value::Null, |f| json!(homes.shown(f)));
            println!(
                "{}",
                line(&[
                    ("event", json!("client")),
                    ("id", json!(r.client.id)),
                    ("name", json!(r.client.name)),
                    ("mode", json!(mode)),
                    ("file", file),
                    ("found", json!(r.found)),
                    ("installed", json!(r.installed)),
                ])
            );
        }
        println!("{}", line(&[("event", json!("result")), ("clients", json!(rows.len()))]));
        return 0;
    }
    let mut out = String::new();
    for r in &rows {
        let state = match (&r.file, r.found, r.installed) {
            (None, true, _) => "here, print only",
            (None, false, _) => "print only",
            (Some(_), false, _) => "not here",
            (Some(_), true, true) => "indica added",
            (Some(_), true, false) => "indica not added",
        };
        let place = r.file.as_deref().map_or_else(|| format!("coroq-cli mcp --print-config {}", r.client.id), |f| f.display().to_string());
        out.push_str(&format!("{:<15} {:<15} {:<16} {place}\n", r.client.id, r.client.name, state));
    }
    out.push_str("coroq-cli mcp --install <client> adds indica to a client; --print-config <client> prints its entry to copy.");
    println!("{out}");
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    static ENV: Mutex<()> = Mutex::new(());
    const EXE: &str = r"C:\Program Files\Indica\coroq-cli.exe";

    struct Home {
        root: PathBuf,
        homes: Homes,
        _guard: MutexGuard<'static, ()>,
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
    fn home(name: &str) -> Home {
        let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("coroq-clients-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        unsafe { std::env::set_var("COROQ_MCP_CLIENT_HOME", &root) };
        let homes = Homes::here().unwrap();
        unsafe { std::env::remove_var("COROQ_MCP_CLIENT_HOME") };
        Home { root, homes, _guard: guard }
    }
    fn yes(_: &Ask) -> Result<(), Fail> {
        Ok(())
    }
    fn run(h: &Home, id: &str, remove: bool) -> Result<Done, Fail> {
        apply(find(id).unwrap(), &h.homes, EXE, remove, &mut yes)
    }
    fn backups(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".bak")).collect();
        names.sort();
        names
    }
    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn the_override_replaces_the_profile() {
        let h = home("override");
        assert_eq!(h.homes.file(find("claude-desktop").unwrap()), h.root.join("AppData").join("Roaming").join("Claude").join("claude_desktop_config.json"));
        assert_eq!(h.homes.file(find("codex").unwrap()), h.root.join(".codex").join("config.toml"));
        assert_eq!(h.homes.shown(&h.homes.file(find("cursor").unwrap())), "%USERPROFILE%\\.cursor\\mcp.json");
        assert_eq!(h.homes.shown(&h.homes.file(find("vscode").unwrap())), "%APPDATA%\\Code\\User\\mcp.json");
    }

    #[test]
    fn a_json_client_keeps_the_other_servers() {
        let h = home("json");
        let folder = h.root.join(".cursor");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("mcp.json");
        std::fs::write(&file, "{\"zeta\": 1, \"mcpServers\": {\"other\": {\"command\": \"o.exe\", \"args\": [], \"n\": 1.50}}, \"alpha\": true}").unwrap();
        let done = run(&h, "cursor", false).ok().unwrap();
        assert_eq!(done.status, "installed");
        assert!(done.backup.as_deref().is_some_and(Path::is_file));
        let text = read(&file);
        assert!(text.ends_with("}\n"));
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["mcpServers"]["other"], json!({"command": "o.exe", "args": [], "n": 1.50}));
        assert_eq!(v["mcpServers"]["indica"], json!({"command": EXE, "args": ["mcp"]}));
        assert!(text.contains("\"n\": 1.50"));
        assert!(text.find("\"zeta\"") < text.find("\"mcpServers\"") && text.find("\"mcpServers\"") < text.find("\"alpha\""));
        assert!(text.find("\"other\"") < text.find("\"indica\""));
        let again = run(&h, "cursor", false).ok().unwrap();
        assert_eq!(again.status, "unchanged");
        assert!(again.backup.is_none());
        assert_eq!(read(&file).matches("\"indica\"").count(), 1);
        std::fs::write(&file, read(&file).replace("Indica\\\\coroq-cli.exe", "Old\\\\coroq-cli.exe")).unwrap();
        let updated = run(&h, "cursor", false).ok().unwrap();
        assert_eq!(updated.status, "updated");
        assert_eq!(serde_json::from_str::<Value>(&read(&file)).unwrap()["mcpServers"]["indica"]["command"], EXE);
        let removed = run(&h, "cursor", true).ok().unwrap();
        assert_eq!(removed.status, "removed");
        let v: Value = serde_json::from_str(&read(&file)).unwrap();
        assert!(v["mcpServers"].get("indica").is_none());
        assert_eq!(v["mcpServers"]["other"]["command"], "o.exe");
        assert_eq!(v["zeta"], 1);
        assert_eq!(run(&h, "cursor", true).ok().unwrap().status, "absent");
    }

    #[test]
    fn a_new_file_is_written_without_a_backup() {
        let h = home("new");
        std::fs::create_dir_all(h.root.join(".cursor")).unwrap();
        let done = run(&h, "cursor", false).ok().unwrap();
        assert_eq!(done.status, "installed");
        assert!(done.backup.is_none());
        assert_eq!(
            read(&done.file),
            "{\n  \"mcpServers\": {\n    \"indica\": {\n      \"command\": \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\",\n      \"args\": [\n        \"mcp\"\n      ]\n    }\n  }\n}\n"
        );
        assert!(backups(&h.root.join(".cursor")).is_empty());
    }

    #[test]
    fn each_client_gets_its_own_entry() {
        let h = home("entries");
        std::fs::create_dir_all(h.root.join("AppData").join("Roaming").join("Code").join("User")).unwrap();
        let vscode = run(&h, "vscode", false).ok().unwrap();
        let v: Value = serde_json::from_str(&read(&vscode.file)).unwrap();
        assert_eq!(v, json!({"servers": {"indica": {"type": "stdio", "command": EXE, "args": ["mcp"]}}}));
        assert_eq!(run(&h, "claude-code", false).err().unwrap().code, "missing.client");
        std::fs::create_dir_all(h.root.join(".claude")).unwrap();
        let code = run(&h, "claude-code", false).ok().unwrap();
        assert_eq!(code.file, h.root.join(".claude.json"));
        let v: Value = serde_json::from_str(&read(&code.file)).unwrap();
        assert_eq!(v["mcpServers"]["indica"], json!({"type": "stdio", "command": EXE, "args": ["mcp"], "env": {}}));
    }

    #[test]
    fn opencode_uses_nested_mcp_servers_and_local_entry() {
        let h = home("opencode");
        let folder = h.root.join(".config").join("opencode");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("opencode.json");
        let listed = rows(&h.homes);
        let row = listed.iter().find(|r| r.client.id == "opencode").unwrap();
        assert!(row.found && !row.installed);
        assert_eq!(h.homes.shown(&row.file.clone().unwrap()), "%USERPROFILE%\\.config\\opencode\\opencode.json");
        let mut shown = String::new();
        let done = apply(find("opencode").unwrap(), &h.homes, EXE, false, &mut |a| {
            shown = a.entry.to_string();
            assert!(a.new_file);
            Ok(())
        })
        .ok()
        .unwrap();
        assert_eq!(done.status, "installed");
        assert!(done.backup.is_none());
        assert!(shown.starts_with("\"mcp\" > \"servers\" > \"indica\": {") && shown.contains("\"type\": \"local\"") && shown.contains("coroq-cli.exe"), "{shown}");
        let text = read(&file);
        assert_eq!(
            text,
            "{\n  \"mcp\": {\n    \"servers\": {\n      \"indica\": {\n        \"type\": \"local\",\n        \"command\": [\n          \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\",\n          \"mcp\"\n        ]\n      }\n    }\n  }\n}\n"
        );
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["mcp"]["servers"]["indica"], json!({"type": "local", "command": [EXE, "mcp"]}));
        assert!(rows(&h.homes).into_iter().any(|r| r.client.id == "opencode" && r.found && r.installed));
        assert_eq!(run(&h, "opencode", false).ok().unwrap().status, "unchanged");
        assert_eq!(run(&h, "opencode", true).ok().unwrap().status, "removed");
        let v: Value = serde_json::from_str(&read(&file)).unwrap();
        assert!(v["mcp"]["servers"].get("indica").is_none());
        assert_eq!(run(&h, "opencode", true).ok().unwrap().status, "absent");
    }

    #[test]
    fn opencode_keeps_other_keys_servers_and_order() {
        let h = home("opencode-keep");
        let folder = h.root.join(".config").join("opencode");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("opencode.json");
        let before = "{\n  \"$schema\": \"test-schema\",\n  \"mcp\": {\n    \"theme\": \"x\",\n    \"servers\": {\n      \"other\": {\"type\": \"local\", \"command\": [\"o.exe\"]}\n    }\n  },\n  \"alpha\": true\n}\n";
        std::fs::write(&file, before).unwrap();
        let done = run(&h, "opencode", false).ok().unwrap();
        assert_eq!(done.status, "installed");
        assert!(done.backup.as_deref().is_some_and(Path::is_file));
        let text = read(&file);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["$schema"], "test-schema");
        assert_eq!(v["mcp"]["theme"], "x");
        assert_eq!(v["mcp"]["servers"]["other"], json!({"type": "local", "command": ["o.exe"]}));
        assert_eq!(v["mcp"]["servers"]["indica"], json!({"type": "local", "command": [EXE, "mcp"]}));
        assert_eq!(v["alpha"], true);
        assert!(text.find("\"$schema\"") < text.find("\"mcp\"") && text.find("\"mcp\"") < text.find("\"alpha\""));
        assert!(text.find("\"theme\"") < text.find("\"servers\""));
        assert!(text.find("\"other\"") < text.find("\"indica\""));
        assert!(text.contains("\"o.exe\"") && !text.contains("\"args\""));
        std::fs::write(&file, read(&file).replace("Indica\\\\coroq-cli.exe", "Old\\\\coroq-cli.exe")).unwrap();
        let updated = run(&h, "opencode", false).ok().unwrap();
        assert_eq!(updated.status, "updated");
        assert_eq!(serde_json::from_str::<Value>(&read(&file)).unwrap()["mcp"]["servers"]["indica"], json!({"type": "local", "command": [EXE, "mcp"]}));
        let removed = run(&h, "opencode", true).ok().unwrap();
        assert_eq!(removed.status, "removed");
        let v: Value = serde_json::from_str(&read(&file)).unwrap();
        assert!(v["mcp"]["servers"].get("indica").is_none());
        assert_eq!(v["mcp"]["servers"]["other"], json!({"type": "local", "command": ["o.exe"]}));
        assert_eq!(v["mcp"]["theme"], "x");
        assert_eq!(v["$schema"], "test-schema");
        assert_eq!(v["alpha"], true);
    }

    #[test]
    fn opencode_refuses_jsonc_sibling_bad_types_and_jsonc_comments() {
        let h = home("opencode-refuse");
        let folder = h.root.join(".config").join("opencode");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("opencode.json");
        let row = rows(&h.homes).into_iter().find(|r| r.client.id == "opencode").unwrap();
        assert!(row.found && !row.installed);
        std::fs::write(folder.join("opencode.jsonc"), "{}\n").unwrap();
        let asked = std::cell::Cell::new(false);
        let f = apply(find("opencode").unwrap(), &h.homes, EXE, false, &mut |_| { asked.set(true); Ok(()) }).err().unwrap();
        assert_eq!((f.code, f.exit), ("refused.client-config", 6));
        assert!(f.message.contains("opencode.jsonc"), "{}", f.message);
        assert!(!asked.get() && !file.exists());
        assert!(backups(&folder).is_empty());
        std::fs::remove_file(folder.join("opencode.jsonc")).unwrap();
        let before = "{\n  // mine\n  \"mcp\": {\"servers\": {\"indica\": {\"type\": \"local\", \"command\": [\"x\", \"mcp\"]},},},\n}\n";
        std::fs::write(&file, before).unwrap();
        for remove in [false, true] {
            let asked = std::cell::Cell::new(false);
            let f = apply(find("opencode").unwrap(), &h.homes, EXE, remove, &mut |_| { asked.set(true); Ok(()) }).err().unwrap();
            assert_eq!((f.code, f.exit), ("refused.client-config", 6));
            assert!(!asked.get());
        }
        assert_eq!(read(&file), before);
        assert!(backups(&folder).is_empty());
        for bad in ["{\"mcp\": []}", "{\"mcp\": {\"servers\": \"x\"}}", "[]"] {
            std::fs::write(&file, bad).unwrap();
            for remove in [false, true] {
                assert_eq!(run(&h, "opencode", remove).err().unwrap().code, "refused.client-config", "{bad} remove={remove}");
            }
            assert_eq!(read(&file), bad);
            assert!(backups(&folder).is_empty());
        }
    }

    #[test]
    fn a_file_with_comments_is_left_alone() {
        let h = home("jsonc");
        let folder = h.root.join(".gemini");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.json");
        let before = "{\n  // mine\n  \"mcpServers\": {\"a\": {\"command\": \"a\"},},\n}\n";
        std::fs::write(&file, before).unwrap();
        for remove in [false, true] {
            let f = run(&h, "gemini", remove).err().unwrap();
            assert_eq!((f.code, f.exit), ("refused.client-config", 6));
            assert!(f.message.contains("%USERPROFILE%\\.gemini\\settings.json"), "{}", f.message);
        }
        assert_eq!(read(&file), before);
        assert!(backups(&folder).is_empty());
        std::fs::write(&file, "{\"mcpServers\": [1]}").unwrap();
        assert_eq!(run(&h, "gemini", false).err().unwrap().code, "refused.client-config");
        std::fs::write(&file, "[1]").unwrap();
        assert_eq!(run(&h, "gemini", false).err().unwrap().code, "refused.client-config");
    }

    #[test]
    fn a_missing_client_is_said() {
        let h = home("missing");
        let f = run(&h, "cursor", false).err().unwrap();
        assert_eq!((f.code, f.exit), ("missing.client", 3));
        assert_eq!(f.message, "the client is not installed here: %USERPROFILE%\\.cursor missing");
        assert!(!h.root.join(".cursor").exists());
        assert_eq!(run(&h, "codex", true).err().unwrap().code, "missing.client");
    }

    #[test]
    fn a_refused_question_writes_nothing() {
        let h = home("refused");
        std::fs::create_dir_all(h.root.join(".lmstudio")).unwrap();
        let f = apply(find("lmstudio").unwrap(), &h.homes, EXE, false, &mut |_| Err(fail("consent.not-confirmed", 7, "no".into()))).err().unwrap();
        assert_eq!((f.code, f.exit), ("consent.not-confirmed", 7));
        assert!(!h.homes.file(find("lmstudio").unwrap()).exists());
    }

    #[test]
    fn print_only_clients_refuse_to_be_written() {
        for id in ["zed", "continue", "generic"] {
            let f = writable(id, "--install").err().unwrap();
            assert_eq!((f.code, f.exit), ("refused.print-only", 6));
            assert!(f.message.contains(&format!("--print-config {id}")));
        }
        let f = writable("notepad", "--uninstall").err().unwrap();
        assert_eq!((f.code, f.exit), ("usage.bad-argument", 2));
        assert_eq!(f.message, "--uninstall: claude-desktop, claude-code, cursor, vscode, windsurf, codex, gemini, lmstudio or opencode, not notepad");
        assert!(writable("windsurf", "--install").is_ok());
    }

    #[test]
    fn codex_toml_is_edited_in_place() {
        let h = home("codex");
        let folder = h.root.join(".codex");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.toml");
        let head = "model = \"o3\"\n# keep\n\n[mcp_servers.other]\ncommand = \"other.exe\"\nargs = [\n  \"[x]\",\n]\n";
        let tail = "\n[profiles.fast]\nmodel = \"o4-mini\"\nnote = \"\"\"\n[mcp_servers.indica]\n\"\"\"\n";
        std::fs::write(&file, format!("{head}{tail}")).unwrap();
        let done = run(&h, "codex", false).ok().unwrap();
        assert_eq!(done.status, "installed");
        let block = "[mcp_servers.indica]\ncommand = \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\"\nargs = [\"mcp\"]\n";
        assert_eq!(read(&file), format!("{head}{tail}\n{block}"));
        assert_eq!(run(&h, "codex", false).ok().unwrap().status, "unchanged");
        assert_eq!(run(&h, "codex", true).ok().unwrap().status, "removed");
        assert_eq!(read(&file), format!("{head}{tail}"));
        let old = "[mcp_servers.indica]\ncommand = \"old.exe\"\nargs = []\n\n[mcp_servers.indica.env]\nA = \"1\"\n";
        std::fs::write(&file, format!("{head}\n{old}{tail}")).unwrap();
        let updated = run(&h, "codex", false).ok().unwrap();
        assert_eq!(updated.status, "updated");
        assert_eq!(read(&file), format!("{head}\n{block}{tail}"));
        assert_eq!(run(&h, "codex", true).ok().unwrap().status, "removed");
        assert_eq!(read(&file), format!("{head}\n{tail}"));
        std::fs::write(&file, "[mcp_servers]\nindica = { command = \"x\" }\n").unwrap();
        assert_eq!(run(&h, "codex", false).err().unwrap().code, "refused.client-config");
        std::fs::write(&file, "a = 1\r\n").unwrap();
        run(&h, "codex", false).ok().unwrap();
        assert_eq!(read(&file), "a = 1\r\n\r\n[mcp_servers.indica]\r\ncommand = \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\"\r\nargs = [\"mcp\"]\r\n");
        assert!(toml_string("a\"b\\c").eq("\"a\\\"b\\\\c\""));
    }

    #[test]
    fn backups_keep_the_three_newest() {
        let h = home("backups");
        let folder = h.root.join(".cursor");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("mcp.json"), "{}").unwrap();
        for n in 1..=4 {
            std::fs::write(folder.join(format!("mcp.json.indica-2020010{n}-000000.bak")), "{}").unwrap();
        }
        std::fs::write(folder.join("other.json.indica-20200101-000000.bak"), "{}").unwrap();
        run(&h, "cursor", false).ok().unwrap();
        run(&h, "cursor", true).ok().unwrap();
        let left = backups(&folder);
        let mine: Vec<&String> = left.iter().filter(|n| n.starts_with("mcp.json.")).collect();
        assert_eq!(mine.len(), 3, "{left:?}");
        assert!(mine.iter().any(|n| n.as_str() == "mcp.json.indica-20200104-000000.bak"), "{left:?}");
        assert_eq!(mine.iter().filter(|n| !n.contains("-2020")).count(), 2, "{left:?}");
        assert!(left.contains(&"other.json.indica-20200101-000000.bak".to_string()));
    }

    #[test]
    fn rows_say_what_is_here() {
        let h = home("rows");
        std::fs::create_dir_all(h.root.join(".cursor")).unwrap();
        std::fs::create_dir_all(h.root.join(".codex")).unwrap();
        run(&h, "codex", false).ok().unwrap();
        let rows = rows(&h.homes);
        assert_eq!(rows.len(), CLIENTS.len());
        let row = |id: &str| rows.iter().find(|r| r.client.id == id).unwrap();
        assert!(row("cursor").found && !row("cursor").installed);
        assert!(row("codex").found && row("codex").installed);
        assert!(!row("windsurf").found);
        assert!(row("zed").file.is_none() && !row("generic").found);
    }

    #[test]
    fn print_config_keeps_its_text() {
        assert_eq!(
            config_text("claude-desktop", EXE).unwrap(),
            "{\n  \"mcpServers\": {\n    \"indica\": {\n      \"args\": [\n        \"mcp\"\n      ],\n      \"command\": \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\"\n    }\n  }\n}"
        );
        assert_eq!(
            config_text("generic", EXE).unwrap(),
            "{\n  \"args\": [\n    \"mcp\"\n  ],\n  \"command\": \"C:\\\\Program Files\\\\Indica\\\\coroq-cli.exe\",\n  \"name\": \"indica\",\n  \"transport\": \"stdio\"\n}"
        );
        assert_eq!(config_text("claude-code", EXE).unwrap(), "claude mcp add indica -- \"C:\\Program Files\\Indica\\coroq-cli.exe\" mcp");
        assert!(config_text("codex", EXE).unwrap().starts_with("[mcp_servers.indica]\ncommand = "));
        assert!(config_text("zed", EXE).unwrap().contains("\"context_servers\""));
        assert!(config_text("continue", "C:\\it's\\coroq-cli.exe").unwrap().contains("command: 'C:\\it''s\\coroq-cli.exe'"));
        assert!(config_text("vscode", EXE).unwrap().contains("\"servers\""));
        let opencode: Value = serde_json::from_str(&config_text("opencode", EXE).unwrap()).unwrap();
        assert_eq!(opencode["mcp"]["servers"]["indica"], json!({"type": "local", "command": [EXE, "mcp"]}));
        assert!(config_text("opencode", EXE).unwrap().starts_with("{\n  \"mcp\":"));
        assert!(config_text("notepad", EXE).is_none());
        for c in CLIENTS {
            assert!(config_text(c.id, EXE).is_some(), "{}", c.id);
        }
    }
}
