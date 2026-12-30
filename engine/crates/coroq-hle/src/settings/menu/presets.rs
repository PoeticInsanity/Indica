// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use coroq_game::settings::PLAYER_OPTIONS;
use coroq_gpu::overlay::adapter;
use coroq_gpu::presentation::display;
use coroq_gpu::presentation::framegen::offer::Tier;
use coroq_gpu::presentation::upscale::dlss;
use serde_json::{Map, Value, json};

use super::super::{Pick, State, advised, editor, graphics, graphics_live, moved};
use super::model::sizes::output_of;
use super::model::{self, Item, card, choices, tell, tr};
use super::pick::{self, put_field};
use super::placement::{self, contract, words};

type Fields = graphics_live::Flat<Value>;

const LEFT: [&str; 9] =
    ["format", "version", "updated_by", "updated_at", "language", "console_request", "recommended", "preset", "custom"];
const ELSEWHERE: [&str; 17] = [
    "vram_limit_mb",
    "skip_intro",
    "display.monitor",
    "display.monitor_id",
    "display.color_filter",
    "display.hdr",
    "display.hdr_look",
    "display.hdr_peak",
    "display.hdr_paper_white",
    "display.hdr_black",
    "display.refresh",
    "audio.device",
    "audio.device_name",
    "title_settings.gamma",
    "title_settings.hdr_peak_brightness",
    "title_settings.hdr_black_level",
    "title_settings.hdr_brightness",
];
const RECORD: &str = "preset";
const CUSTOM: &str = "custom";
const FORMAT: &str = "coroq-preset";
const MOST_NAME: usize = 40;
const MOST_FILES: usize = 50;
const MOST_BYTES: u64 = 64 * 1024;
const LOOK_AGAIN: Duration = Duration::from_secs(2);

fn rules() -> &'static Value {
    &contract()["presets"]
}

fn on(switch: &Value) -> bool {
    std::env::var(switch.as_str().unwrap_or_default()).as_deref().map(str::trim) != Ok("0")
}

pub(super) struct Machine {
    pub card: Option<Tier>,
    pub name: String,
    pub gib: f64,
    pub screen: Option<[u32; 2]>,
    pub lines: u32,
    pub generates: bool,
    pub traces: bool,
    pub xess: bool,
    pub console: &'static str,
    pub latency: Option<String>,
    pub recommended: Map<String, Value>,
}

fn recommended(now: &Fields) -> Map<String, Value> {
    now.get("recommended").and_then(Value::as_object).cloned().unwrap_or_default()
}

fn machine(s: &State, now: &Fields) -> Machine {
    use coroq_gpu::raytracing::structures::{Standing, standing};
    let (name, mib) = adapter::card().unwrap_or_default();
    let latency = model::option(s, "reflex").filter(|&i| !card::latency_off(s, i)).map(Item::Setting).filter(|&item| model::visible(s, item));
    let (screen, series_s) = (display::next_monitor(), model::launch(s).series_s());
    Machine {
        card: card::tier(),
        name,
        gib: whole_gib(mib),
        screen,
        lines: output_of(now, screen, series_s).pixels[1],
        generates: model::option(s, "frame_generation").is_some_and(|i| model::fixed(s, Item::Setting(i)).is_none()),
        traces: !matches!(standing(), Standing::BelowTier11(_)),
        xess: dlss::not_offered(3).is_none(),
        console: if series_s { "series-s" } else { "series-x" },
        latency: latency.map(|item| model::label(s, item)),
        recommended: recommended(now),
    }
}

pub(super) fn whole_gib(mib: u64) -> f64 {
    if mib == 0 { 0. } else { ((mib + 512) >> 10).max(1) as f64 }
}

impl Machine {
    fn rtx(&self) -> bool {
        matches!(self.card, Some(Tier::Rtx20 | Tier::Rtx30 | Tier::Rtx40 | Tier::Rtx50))
    }

    fn upscaler(&self) -> &'static str {
        match self.card {
            _ if self.rtx() => "dlss",
            Some(Tier::Intel) if self.xess => "xess",
            _ => "fsr",
        }
    }

    fn value(&self, path: &str, now: &Fields) -> Option<Value> {
        let recommended = self.recommended.get(path).filter(|v| !v.is_null()).cloned();
        Some(match path {
            "upscaler" => json!(self.upscaler()),
            "dlss_mode" => recommended.unwrap_or_else(|| json!(if self.lines <= 1440 { "quality" } else { "performance" })),
            "frame_generation" => recommended.unwrap_or_else(|| json!("off")),
            "frame_generator" => {
                let turned_off = now.get("dlss_fg_rtx2030") == Some(&Value::Bool(false));
                let older = matches!(self.card, Some(Tier::Rtx20 | Tier::Rtx30));
                if older && turned_off { json!("fsr") } else { Value::Null }
            }
            "reflex" => recommended.unwrap_or_else(|| json!("on")),
            "ray_tracing_mode" if !self.traces => return None,
            "ray_tracing_mode" => recommended.unwrap_or_else(|| json!("dxr")),
            "texture_detail" => {
                let by_memory = if self.gib <= 0. || self.gib >= 12. { 0 } else if self.gib >= 8. { 1 } else { 2 };
                recommended.unwrap_or_else(|| json!(by_memory))
            }
            _ => Value::Null,
        })
    }

    fn meets(&self, when: &Value) -> bool {
        when.as_object().into_iter().flatten().all(|(rule, v)| match rule.as_str() {
            "output_lines_up_to" => v.as_u64().is_some_and(|most| u64::from(self.lines) <= most),
            "card_gib_under" => v.as_f64().is_some_and(|least| self.gib > 0. && self.gib < least),
            "card_gib_over" => v.as_f64().is_some_and(|most| self.gib > most),
            "generates" => v.as_bool() == Some(self.generates),
            _ => false,
        })
    }

    fn has(&self, needs: &Value) -> bool {
        let named = |key: &str| needs[key].as_str().is_some_and(|word| self.name.contains(word));
        (needs["card"].is_null() || named("card")) && !named("not") && needs["gib_from"].as_f64().is_none_or(|least| self.gib >= least)
    }
}

fn first_of(pc: &Machine, cases: bool) -> &'static str {
    let first = &rules()["first"];
    let case = first["cases"].as_array().into_iter().flatten().find(|case| cases && pc.meets(&case["when"]));
    case.unwrap_or(first)["preset"].as_str().unwrap_or("quality")
}

fn first(pc: &Machine) -> &'static str {
    first_of(pc, on(&rules()["first"]["switch"]))
}

#[derive(Clone, Copy)]
pub(super) struct Built(&'static Value);

impl Built {
    fn all() -> impl Iterator<Item = Built> {
        rules()["list"].as_array().into_iter().flatten().map(Built)
    }

    fn id(self) -> &'static str {
        self.0["preset"].as_str().unwrap_or_default()
    }

    fn text(self, key: &str) -> Option<&'static str> {
        self.0[key].as_str()
    }

    fn known(self, pc: &Machine) -> bool {
        on(&self.0["switch"]) && pc.has(&self.0["needs"])
    }

    fn barred(self, pc: &Machine) -> Option<String> {
        let console = self.text("console").filter(|&console| console != pc.console)?;
        let name = tr(if console == "series-s" { "panel.consoles.1" } else { "panel.consoles.0" });
        Some(tell("preset.other_console", &[&name, &tr("panel.console")]))
    }

    fn offered(self, pc: &Machine) -> bool {
        self.known(pc) && self.barred(pc).is_none()
    }

    fn elsewhere(pc: &Machine) -> impl Iterator<Item = Built> {
        Built::all().filter(|built| built.known(pc) && !built.offered(pc))
    }

    fn named(self) -> impl Iterator<Item = String> {
        let cases = self.0["cases"].as_array().into_iter().flatten().map(|case| &case["settings"]);
        std::iter::once(&self.0["settings"]).chain(cases).flat_map(|settings| flat(settings).into_keys())
    }

    fn settings(self, pc: &Machine) -> Fields {
        let mut fields = self
            .text("from")
            .and_then(|id| Built::all().find(|built| built.id() == id))
            .map_or_else(Fields::new, |base| base.settings(pc));
        fields.extend(flat(&self.0["settings"]));
        for case in self.0["cases"].as_array().into_iter().flatten().filter(|case| pc.meets(&case["when"])) {
            fields.extend(flat(&case["settings"]));
        }
        fields
    }
}

fn flat(settings: &Value) -> Fields {
    settings.as_object().map(editor::flat).unwrap_or_default()
}

fn nested<'a>(fields: impl Iterator<Item = (&'a String, &'a Value)>) -> Map<String, Value> {
    let mut out = Map::new();
    for (path, value) in fields {
        let _ = put_field(&mut out, path, Some(value.clone()));
    }
    out
}

fn paths(row: &str) -> Vec<String> {
    let mut paths: Vec<String> = contract()["menu"]["beside"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, beside)| beside.as_str() == Some(row))
        .map(|(key, _)| key.clone())
        .collect();
    if PLAYER_OPTIONS.iter().any(|o| o.key == row && o.target.writes_guest_block()) {
        paths.push(format!("title_settings.{row}"));
    } else if contract()["keys"].get(row).is_some() {
        paths.push(row.to_owned());
    }
    paths
}

fn row_of(path: &str) -> String {
    let key = path.strip_prefix("title_settings.").unwrap_or(path);
    contract()["menu"]["beside"][key].as_str().unwrap_or(key).to_owned()
}

fn scope<'a>(named: impl Iterator<Item = &'a String>, own: bool) -> Vec<Vec<String>> {
    let rules = rules();
    let groups: Vec<&str> = words(&rules["groups"]).collect();
    let outside: Vec<&str> = words(&rules["outside"]).collect();
    let mut rows: Vec<String> = placement::table()
        .groups
        .iter()
        .filter(|group| groups.contains(&group.name))
        .flat_map(|group| group.rows.iter().chain(&group.launcher).copied())
        .filter(|row| !outside.contains(row))
        .map(str::to_owned)
        .collect();
    if own {
        rows.extend(words(&rules["own"]).map(str::to_owned));
    }
    for row in named.map(|path| row_of(path)) {
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    rows.iter().map(|row| paths(row)).filter(|paths| !paths.is_empty()).collect()
}

fn effective(fields: &Fields, path: &str, pc: &Machine) -> Value {
    let key = &contract()["keys"][path];
    let usual = || match path {
        "dlss_mode" => json!(advised::in_file(Some(&pc.recommended))),
        _ if path.starts_with("title_settings.") => json!("default"),
        _ => key["default"].clone(),
    };
    let value = match fields.get(path) {
        None => key.get("absent").cloned().unwrap_or_else(usual),
        Some(Value::Null) => usual(),
        Some(value) => today(path, value, fields),
    };
    match (path, value) {
        ("upscaler", Value::String(word)) if word == "auto" => json!(pc.upscaler()),
        (_, value) => value.as_f64().map_or(value, |n| json!(n)),
    }
}

fn today(path: &str, value: &Value, fields: &Fields) -> Value {
    match value.as_str().and_then(|word| contract()["keys"][path]["older"].get(word)) {
        Some(Value::String(key)) if contract()["keys"].get(key).is_some() => {
            json!(format!("{}x", fields.get(key).and_then(Value::as_u64).unwrap_or(2)))
        }
        Some(word) => word.clone(),
        None => value.clone(),
    }
}

fn at_rest(path: &str) -> Value {
    let key = &contract()["keys"][path];
    match key.get("absent") {
        Some(absent) if *absent != key["default"] => key["default"].clone(),
        _ => Value::Null,
    }
}

fn counted(path: &str) -> bool {
    let key = &contract()["keys"][path];
    key["effect"].as_str() != Some("kept") && key.get("companion").is_none() && !graphics_live::RETIRED.contains(&path)
}

fn upscaling(fields: &Fields, pc: &Machine) -> bool {
    effective(fields, "upscaler", pc) != json!("off")
}

fn differences(rows: &[Vec<String>], then: &Fields, now: &Fields, pc: &Machine) -> usize {
    let custom = effective(now, "dlss_mode", pc) == json!("custom") && upscaling(now, pc);
    let differs = |path: &String| {
        counted(path) && (custom || path != "render_scale") && effective(then, path, pc) != effective(now, path, pc)
    };
    rows.iter().filter(|paths| paths.iter().any(differs)).count()
}

fn rank(path: &str, fields: &Fields, pc: &Machine) -> Option<f64> {
    let value = effective(fields, path, pc);
    match path {
        "dlss_mode" => Some(match value.as_str()? {
            "ultra_performance" => 33.,
            "performance" => 50.,
            "balanced" => 58.,
            "quality" => 67.,
            "dlaa" => 100.,
            _ => effective(fields, "render_scale", pc).as_f64()?,
        }),
        "texture_detail" => value.as_f64().map(|levels| -levels),
        _ if value.is_number() => value.as_f64(),
        _ => {
            let option = PLAYER_OPTIONS.iter().find(|o| path.strip_prefix("title_settings.") == Some(o.key))?;
            option.choices.iter().position(|c| Some(c.text) == value.as_str()).map(|at| at as f64)
        }
    }
}

fn overlaid(now: &Fields, written: &Fields) -> Fields {
    let mut after = now.clone();
    for (path, value) in written {
        if value.is_null() {
            after.remove(path);
        } else {
            after.insert(path.clone(), value.clone());
        }
    }
    after
}

fn block(built: Built, now: &Fields, pc: &Machine) -> Fields {
    let mut fields = built.settings(pc);
    let asked: Vec<String> = fields.iter().filter(|(_, v)| v.as_str() == Some("card")).map(|(path, _)| path.clone()).collect();
    for path in asked {
        match pc.value(&path, now) {
            Some(value) => fields.insert(path, value),
            None => fields.remove(&path),
        };
    }
    fields
}

fn same(one: &Value, other: &Value) -> bool {
    one == other || one.as_f64().is_some_and(|n| other.as_f64() == Some(n))
}

fn taken_back(built: Built, now: &Fields, pc: &Machine) -> Fields {
    let left = match recorded(now) {
        Some((Name::Built(id), _)) if id != built.id() => Built::all().find(|one| one.id() == id),
        _ => None,
    };
    let wrote = left.map(|left| block(left, now, pc)).unwrap_or_default();
    let still = |(path, value): &(String, Value)| now.get(path).is_some_and(|theirs| same(theirs, value));
    wrote.into_iter().filter(still).map(|(path, _)| (path.clone(), at_rest(&path))).collect()
}

fn written(built: Built, now: &Fields, pc: &Machine) -> Fields {
    let back = taken_back(built, now, pc);
    let now = &overlaid(now, &back);
    let mut fields = block(built, now, pc);
    for key in words(&built.0["raises"]) {
        let path = [key.to_owned(), format!("title_settings.{key}")].into_iter().find(|path| fields.contains_key(path));
        if let Some(path) = path
            && now.contains_key(&path)
            && (path != "dlss_mode" || upscaling(now, pc))
            && let (Some(theirs), Some(ours)) = (rank(&path, now, pc), rank(&path, &fields, pc))
            && theirs > ours
        {
            fields.remove(&path);
        }
    }
    if built.text("rest") == Some("default") {
        for path in scope(fields.keys(), false).into_iter().flatten() {
            let rest = at_rest(&path);
            fields.entry(path).or_insert(rest);
        }
    }
    for (path, value) in back {
        fields.entry(path).or_insert(value);
    }
    fields
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Own {
    pub name: String,
    settings: Fields,
}

fn portable(path: &str) -> bool {
    !LEFT.contains(&path) && !ELSEWHERE.contains(&path)
}

fn put_back((path, value): (&String, &Value)) -> (String, Value) {
    (path.clone(), if value.is_null() { at_rest(path) } else { value.clone() })
}

fn written_own(own: &Own) -> Fields {
    let mut fields: Fields = own.settings.iter().filter(|(path, _)| portable(path)).map(put_back).collect();
    for path in scope(fields.keys(), true).into_iter().flatten() {
        if portable(&path) {
            let rest = at_rest(&path);
            fields.entry(path).or_insert(rest);
        }
    }
    fields
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Name {
    Built(&'static str),
    Own(String),
}

impl Name {
    fn words(&self) -> String {
        match self {
            Name::Built(id) => Built::all().find(|b| b.id() == *id).and_then(|b| b.text("label")).map(tr).unwrap_or_default(),
            Name::Own(name) => name.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InUse {
    pub from: Name,
    pub changed: usize,
}

fn recorded(now: &Fields) -> Option<(Name, Fields)> {
    let record = now.get(RECORD)?;
    let name = match (record["id"].as_str(), record["name"].as_str()) {
        (Some(id), _) => Name::Built(Built::all().map(Built::id).find(|own| *own == id)?),
        (None, Some(name)) => Name::Own(name.to_owned()),
        _ => return None,
    };
    Some((name, flat(&record["settings"])))
}

fn standing(now: &Fields, pc: &Machine, mine: &[Own]) -> Option<(Name, Fields)> {
    let (name, settings) = recorded(now).filter(|_| now.get(RECORD).is_some_and(|record| record["settings"].is_object()))?;
    let name = match name {
        Name::Built(id) => Built::all().find(|built| built.id() == id && built.known(pc)).map(|built| Name::Built(built.id())),
        Name::Own(name) => mine.iter().find(|own| own.name.to_lowercase() == name.to_lowercase()).map(|own| Name::Own(own.name.clone())),
    }?;
    Some((name, settings))
}

fn scope_of(name: &Name, settings: &Fields, pc: &Machine) -> Vec<Vec<String>> {
    match name {
        Name::Built(id) => {
            let block = Built::all().find(|built| built.id() == *id).map(|built| built.settings(pc)).unwrap_or_default();
            scope(block.keys(), false)
        }
        Name::Own(_) => scope(settings.keys(), true),
    }
}

fn in_use_of(now: &Fields, pc: &Machine, mine: &[Own]) -> InUse {
    if let Some((from, settings)) = standing(now, pc, mine) {
        let changed = differences(&scope_of(&from, &settings, pc), &settings, now, pc);
        return InUse { from, changed };
    }
    let changed = |written: &Fields, own: bool| differences(&scope(written.keys(), own), &overlaid(now, written), now, pc);
    let built = Built::all().filter(|built| built.known(pc)).map(|built| (Name::Built(built.id()), written(built, now, pc)));
    let exact = built
        .chain(mine.iter().map(|own| (Name::Own(own.name.clone()), written_own(own))))
        .find(|(name, written)| changed(written, matches!(name, Name::Own(_))) == 0);
    if let Some((from, _)) = exact {
        return InUse { from, changed: 0 };
    }
    let first = first(pc);
    let start = Built::all().find(|built| built.id() == first);
    let changed = start.map_or(0, |built| changed(&written(built, now, pc), false));
    InUse { from: Name::Built(first), changed }
}

struct Custom {
    settings: Fields,
    record: Option<Value>,
}

fn custom_now(now: &Fields, mine: &[Own]) -> Value {
    let theirs = mine.iter().flat_map(|own| own.settings.keys()).filter(|path| portable(path));
    let mut rows = scope(theirs, true);
    rows.iter_mut().for_each(|paths| paths.retain(|path| portable(path)));
    let built: Vec<String> = Built::all().flat_map(Built::named).collect();
    rows.extend(scope(built.iter(), false));
    let mut settings: Fields = rows.iter().flatten().map(|path| (path.clone(), Value::Null)).collect();
    settings.extend(held(rows, now));
    let mut custom = Map::from_iter([("settings".to_owned(), Value::Object(nested(settings.iter())))]);
    if let Some(record) = now.get(RECORD).filter(|record| record.is_object()) {
        custom.insert(RECORD.into(), record.clone());
    }
    Value::Object(custom)
}

fn custom_left(now: &Fields, pc: &Machine, mine: &[Own]) -> Option<Value> {
    (on(&rules()["custom"]["switch"]) && in_use_of(now, pc, mine).changed > 0).then(|| custom_now(now, mine))
}

fn custom_kept(now: &Fields, pc: &Machine) -> Option<Custom> {
    let kept = now.get(CUSTOM).filter(|_| on(&rules()["custom"]["switch"]))?;
    let settings: Fields = flat(&kept["settings"]).iter().filter(|(path, _)| !LEFT.contains(&path.as_str()) || path.as_str() == "console_request").map(put_back).collect();
    let rows: Vec<Vec<String>> = settings.keys().map(|path| vec![path.clone()]).collect();
    let record = kept.get(RECORD).filter(|record| record.is_object()).cloned();
    (differences(&rows, &overlaid(now, &settings), now, pc) > 0).then_some(Custom { settings, record })
}

enum Listed<'a> {
    Built(Built),
    Custom(Custom),
    Own(&'a Own),
    Elsewhere(Built),
}

fn listed<'a>(now: &Fields, pc: &Machine, mine: &'a [Own]) -> Vec<Listed<'a>> {
    let built = Built::all().filter(|built| built.offered(pc)).map(Listed::Built);
    let after = mine.iter().map(Listed::Own).chain(Built::elsewhere(pc).map(Listed::Elsewhere));
    built.chain(custom_kept(now, pc).map(Listed::Custom)).chain(after).collect()
}

type Marks = Vec<(String, Option<Value>)>;

fn taken(one: Listed, now: &Fields, pc: &Machine, mine: &[Own]) -> (Fields, Marks) {
    let left = custom_left(now, pc, mine);
    let (name, written) = match one {
        Listed::Built(built) | Listed::Elsewhere(built) => (Name::Built(built.id()), written(built, now, pc)),
        Listed::Own(own) => (Name::Own(own.name.clone()), written_own(own)),
        Listed::Custom(custom) => return (custom.settings, vec![(RECORD.into(), custom.record), (CUSTOM.into(), left)]),
    };
    let record = record_of(&name, &written, &overlaid(now, &written), pc);
    let marks = std::iter::once((RECORD.into(), Some(record))).chain(left.map(|left| (CUSTOM.into(), Some(left)))).collect();
    (written, marks)
}

fn known() -> Fields {
    editor::shared().known().cloned().unwrap_or_default()
}

fn fields_now(s: &State) -> Fields {
    let file = known();
    if !s.menu.staged.waiting() {
        return file;
    }
    let mut fields = nested(file.iter());
    for (i, to) in s.menu.staged.pending() {
        let _ = editor::put(&mut fields, s.opts[i].def, to);
    }
    editor::flat(&fields)
}

fn described(fields: &Fields, pc: &Machine) -> String {
    let upscaler = effective(fields, "upscaler", pc);
    let Some(upscaler) = upscaler.as_str().filter(|&word| word != "off") else { return tr("preset.none") };
    let maker = choices::word_of(upscaler);
    let mode = effective(fields, "dlss_mode", pc);
    match mode.as_str().unwrap_or("quality") {
        "dlaa" if upscaler == "dlss" => "DLAA".into(),
        "dlaa" => format!("{maker} {}", tr("choice.native_aa")),
        "custom" => {
            let share = choices::percent(effective(fields, "render_scale", pc).as_f64().unwrap_or(75.));
            let ultra = choices::ultra_quality_offered() && share == choices::percent(choices::ULTRA_QUALITY.trim_end_matches('%'));
            format!("{maker} {}", if ultra { tr("choice.ultra_quality") } else { share })
        }
        mode => format!("{maker} {}", tr(&format!("choice.{mode}"))),
    }
}

fn picture(fields: &Fields, pc: &Machine) -> Vec<String> {
    let output = output_of(fields, pc.screen, pc.console == "series-s");
    let [width, lines] = output.pixels;
    let size = output.chosen.then(|| if width == 3840 && lines >= 2160 { "4K".into() } else { format!("{lines}p") });
    std::iter::once(described(fields, pc)).chain(size).collect()
}

fn told(written: &Fields, now: &Fields, pc: &Machine) -> String {
    let after = overlaid(now, written);
    let mut parts = picture(&after, pc);
    let generation = effective(&after, "frame_generation", pc);
    parts.extend(generation.as_str().filter(|word| !matches!(*word, "off" | "dynamic")).map(choices::word_of));
    parts.join(", ")
}

fn line_of(own: &Own, now: &Fields, pc: &Machine) -> String {
    let line = told(&written_own(own), now, pc);
    if line == own.name { String::new() } else { line }
}

fn line(built: Built, now: &Fields, pc: &Machine) -> String {
    let Some(key) = built.text("line") else { return String::new() };
    let after = overlaid(now, &written(built, now, pc));
    let scaling = described(&after, pc);
    let latency = pc.latency.as_deref().filter(|_| effective(&after, "reflex", pc) != json!("off"));
    match built.text("plain") {
        Some(plain) if !pc.traces || effective(&after, "ray_tracing_mode", pc) == json!("off") => tell(plain, &[&scaling]),
        _ => tell(key, &[&scaling, latency.unwrap_or_default()]),
    }
}

pub(super) fn folder_of(graphics: &Path) -> Option<PathBuf> {
    let beside = graphics.parent()?;
    let games = beside.parent().filter(|games| games.file_name().is_some_and(|name| name == "games"));
    Some(games.and_then(Path::parent).unwrap_or(beside).join("presets"))
}

fn without_kept_back(mut settings: Fields) -> Fields {
    settings.retain(|path, _| !model::kept_back(path));
    settings
}

fn read_own(folder: &Path) -> Vec<Own> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut found: Vec<Own> = files
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")))
        .filter(|path| path.metadata().is_ok_and(|data| data.is_file() && data.len() <= MOST_BYTES))
        .filter_map(|path| {
            let mut file: Value = serde_json::from_str(std::fs::read_to_string(path).ok()?.trim_start_matches('\u{feff}')).ok()?;
            moved::preset_into_place(file.get_mut("settings")?.as_object_mut()?);
            let name = file["name"].as_str().map(str::trim).filter(|name| !name.is_empty())?;
            (file["format"].as_str() == Some(FORMAT))
                .then(|| Own { name: name.to_owned(), settings: without_kept_back(flat(&file["settings"])) })
        })
        .collect();
    found.sort_by_key(|own| own.name.to_lowercase());
    found.truncate(MOST_FILES);
    found
}

#[derive(Default)]
pub(in crate::settings) struct Shelf {
    own: Vec<Own>,
    looked: Option<Instant>,
}

pub(super) fn look(s: &mut State, now: Instant) {
    if s.menu.shelf.looked.is_some_and(|at| now.saturating_duration_since(at) < LOOK_AGAIN) {
        return;
    }
    s.menu.shelf = Shelf { own: folder_of(editor::asked()).map(|folder| read_own(&folder)).unwrap_or_default(), looked: Some(now) };
}

pub(super) struct Undo {
    fields: Vec<(String, Option<Value>)>,
    held: Vec<(usize, Pick)>,
}

#[derive(Clone, Default)]
pub(super) struct Shown {
    pub name: String,
    pub note: String,
    pub line: String,
    pub short: Option<String>,
    pub help: String,
    pub barred: Option<String>,
}

pub(super) struct Picker {
    pub now: Shown,
    pub custom: bool,
    pub at: Option<usize>,
    pub near: usize,
    pub steps: usize,
    pub list: Vec<Shown>,
}

fn shown_of(one: &Listed, now: &Fields, pc: &Machine) -> Shown {
    match one {
        Listed::Built(built) | Listed::Elsewhere(built) => shown(*built, now, pc),
        Listed::Own(own) => Shown { name: own.name.clone(), line: line_of(own, now, pc), ..Shown::default() },
        Listed::Custom(custom) => {
            let text = |key: &str| rules()["custom"][key].as_str().map(tr).unwrap_or_default();
            let line = told(&custom.settings, now, pc);
            Shown { name: text("label"), note: text("note"), line, help: text("help"), ..Shown::default() }
        }
    }
}

fn shown(built: Built, now: &Fields, pc: &Machine) -> Shown {
    Shown {
        name: built.text("label").map(tr).unwrap_or_default(),
        note: rules()["first"]["note"].as_str().filter(|_| built.id() == first(pc)).map(tr).unwrap_or_default(),
        line: line(built, now, pc),
        short: None,
        help: built.text("help").map(tr).unwrap_or_default(),
        barred: built.barred(pc),
    }
}

pub(super) fn picker(s: &State) -> Picker {
    let now = fields_now(s);
    let pc = machine(s, &now);
    let mine = &s.menu.shelf.own;
    let in_use = in_use_of(&now, &pc, mine);
    let listed = listed(&now, &pc, mine);
    let steps = listed.iter().filter(|one| matches!(one, Listed::Built(_))).count();
    let list: Vec<Shown> = listed.iter().map(|one| shown_of(one, &now, &pc)).collect();
    let at = listed.iter().position(|one| match (one, &in_use.from) {
        (Listed::Built(built), Name::Built(id)) => built.id() == *id,
        (Listed::Own(own), Name::Own(name)) => own.name == *name,
        _ => false,
    });
    let custom = in_use.changed > 0;
    let from = in_use.from.words();
    let elsewhere = match &in_use.from {
        Name::Built(id) if at.is_none() => Built::all().find(|one| one.id() == *id).map(|one| shown(one, &now, &pc)),
        _ => None,
    };
    let now = if custom {
        let count = in_use.changed.to_string();
        let (line, short) = if in_use.changed == 1 {
            (tell("preset.changed.one", &[&from]), tr("preset.changed.short.one"))
        } else {
            (tell("preset.changed", &[&from, &count]), tell("preset.changed.short", &[&count]))
        };
        Shown { name: tr("preset.custom"), line, short: Some(short), help: tr("preset.custom.help"), ..Shown::default() }
    } else {
        at.and_then(|at| list.get(at)).cloned().or(elsewhere).unwrap_or_else(|| Shown { name: from, ..Shown::default() })
    };
    Picker { now, custom, at: at.filter(|_| !custom), near: at.unwrap_or(0), steps, list }
}

fn held(rows: Vec<Vec<String>>, fields: &Fields) -> Fields {
    let value = |path: &String| {
        let key = &contract()["keys"][path];
        let absent = key.get("absent").filter(|absent| **absent != key["default"]);
        match fields.get(path) {
            Some(Value::Null) => absent.map(|_| key["default"].clone()),
            Some(value) => Some(value.clone()),
            None => absent.cloned(),
        }
    };
    rows.into_iter().flatten().filter_map(|path| value(&path).map(|value| (path, value))).collect()
}

fn record_of(name: &Name, written: &Fields, after: &Fields, pc: &Machine) -> Value {
    let settings = nested(held(scope_of(name, written, pc), after).iter());
    match name {
        Name::Built(id) => json!({ "id": id, "settings": settings }),
        Name::Own(name) => json!({ "name": name, "settings": settings }),
    }
}

fn give(s: &mut State, written: Fields, marks: Marks, why: &str) -> bool {
    let before = fields_now(s);
    let after = overlaid(&before, &written);
    let wanted = graphics::picks_of(&s.opts, &nested(after.iter()));
    let heavy: Vec<(usize, Pick)> = wanted
        .into_iter()
        .enumerate()
        .filter(|&(i, to)| model::timing::heavy(s, i) && model::wanted(s, i) != to)
        .collect();
    let file = known();
    let waits = |path: &str| {
        let key = match graphics_live::key(path) {
            graphics_live::Key::Layer(key) | graphics_live::Key::Title(key) => key,
            _ => return false,
        };
        model::option(s, key).is_some_and(|i| model::timing::heavy(s, i))
    };
    let mut fields: Vec<(String, Option<Value>)> = written
        .iter()
        .filter(|(path, _)| !waits(path))
        .map(|(path, value)| (path.clone(), Some(value.clone()).filter(|v| !v.is_null())))
        .collect();
    fields.extend(marks);
    let undo = Undo {
        fields: fields.iter().map(|(path, _)| (path.clone(), file.get(path).cloned())).collect(),
        held: s.menu.staged.pending().collect(),
    };
    let live = fields.iter().any(|(path, value)| file.get(path) != value.as_ref() && at_once(path));
    if !pick::write_quietly(s, fields) {
        return false;
    }
    tracing::info!("settings menu: {why}");
    pick::hold(s, heavy);
    s.menu.undo = Some(undo);
    if live {
        pick::measure(s);
    }
    true
}

fn at_once(path: &str) -> bool {
    path.starts_with("title_settings.") || contract()["keys"][path]["effect"].as_str() == Some("live")
}

pub(super) fn choose(s: &mut State, at: usize) -> bool {
    let now = fields_now(s);
    let pc = machine(s, &now);
    let mine = s.menu.shelf.own.clone();
    let Some(one) = listed(&now, &pc, &mine).into_iter().nth(at) else { return false };
    let why = match &one {
        Listed::Built(built) => format!("the {} preset", built.id()),
        Listed::Custom(_) => "the settings of the player, as before a preset".into(),
        Listed::Own(_) => "a preset of the player".into(),
        Listed::Elsewhere(built) => {
            s.menu.note = built.barred(&pc);
            return false;
        }
    };
    let (written, marks) = taken(one, &now, &pc, &mine);
    give(s, written, marks, &why)
}

fn back_of(now: &Fields, pc: &Machine, mine: &[Own]) -> Option<Fields> {
    let (name, settings) = standing(now, pc, mine)?;
    let rows = scope_of(&name, &settings, pc).into_iter().flatten();
    Some(rows.map(|path| (path.clone(), settings.get(&path).cloned().unwrap_or_default())).collect())
}

pub(super) fn revert(s: &mut State) -> bool {
    let now = fields_now(s);
    let pc = machine(s, &now);
    if let Some(back) = back_of(&now, &pc, &s.menu.shelf.own) {
        return give(s, back, Vec::new(), "back to the preset");
    }
    let at = Built::all().filter(|built| built.offered(&pc)).position(|built| built.id() == first(&pc));
    at.is_some_and(|at| choose(s, at))
}

pub(super) fn undo(s: &mut State) -> bool {
    let Some(undo) = s.menu.undo.take() else { return false };
    if !pick::write_quietly(s, undo.fields) {
        return false;
    }
    pick::discard(s);
    pick::hold(s, undo.held);
    s.menu.since.forget();
    tracing::info!("settings menu: the preset undone");
    true
}

fn stem_of(name: &str) -> String {
    let stem: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).collect();
    stem.trim().to_owned()
}

fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let short: String = name.chars().take(MOST_NAME - 3).collect();
    let short = short.trim_end();
    std::iter::once(short.to_owned()).chain((2..100).map(|n| format!("{short} {n}"))).find(|name| !taken(name)).unwrap_or_else(|| short.to_owned())
}

pub(super) fn save(s: &mut State) -> bool {
    let now = fields_now(s);
    let pc = machine(s, &now);
    let Some(folder) = folder_of(editor::asked()) else { return false };
    let taken = |name: &str| {
        let theirs = s.menu.shelf.own.iter().any(|own| own.name.to_lowercase() == name.to_lowercase());
        theirs || folder.join(format!("{}.json", stem_of(name))).exists()
    };
    let name = free_name(&picture(&now, &pc).join(", "), taken);
    let kept = without_kept_back(held(scope(std::iter::empty(), true), &now));
    let file = json!({
        "format": FORMAT,
        "version": 1,
        "name": name,
        "graphics_version": 1,
        "saved_at": editor::now_utc(),
        "settings": nested(kept.iter()),
    });
    let path = folder.join(format!("{}.json", stem_of(&name)));
    let text = format!("{file:#}\n");
    if let Err(e) = std::fs::create_dir_all(&folder).and_then(|()| editor::replace(&path, &text)) {
        s.menu.note = Some(super::refused(&path, &e));
        return false;
    }
    let record = json!({ "name": name, "settings": nested(kept.iter()) });
    let done = pick::write_quietly(s, vec![(RECORD.into(), Some(record))]);
    s.menu.shelf.looked = None;
    s.menu.undo = None;
    look(s, Instant::now());
    s.menu.note = Some(tell("preset.saved", &[&name]));
    tracing::info!("settings menu: the settings saved as a preset of the player");
    done
}

pub(super) fn help(s: &State) -> String {
    picker(s).now.help
}

#[cfg(test)]
fn after_pick(one: Listed, now: &Fields, pc: &Machine, mine: &[Own]) -> Fields {
    let (written, marks) = taken(one, now, pc, mine);
    let mut after = overlaid(now, &written);
    for (path, value) in marks {
        match value {
            Some(value) => after.insert(path, value),
            None => after.remove(&path),
        };
    }
    after
}

#[cfg(test)]
mod custom_tests;

#[cfg(test)]
mod sync_tests;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn pc(card: Tier, gib: f64, lines: u32) -> Machine {
        Machine {
            card: Some(card),
            name: "Card".into(),
            gib,
            screen: None,
            lines,
            generates: true,
            traces: true,
            xess: true,
            console: "series-x",
            latency: Some("NVIDIA Reflex".into()),
            recommended: Map::new(),
        }
    }

    pub(super) fn machines() -> [Machine; 5] {
        [
            pc(Tier::Rtx40, 16., 1440),
            pc(Tier::Rtx20, 8., 1080),
            pc(Tier::Rtx50, 32., 2160),
            pc(Tier::Amd, 8., 1440),
            Machine { generates: false, traces: false, xess: false, ..pc(Tier::Intel, 6., 1080) },
        ]
    }

    fn built(id: &str) -> Built {
        Built::all().find(|built| built.id() == id).unwrap()
    }

    pub(super) fn fields(settings: Value) -> Fields {
        flat(&settings)
    }

    fn picked(id: &str, now: &Fields, pc: &Machine) -> Fields {
        let written = written(built(id), now, pc);
        let mut after = overlaid(now, &written);
        after.insert(RECORD.into(), record_of(&Name::Built(built(id).id()), &written, &after, pc));
        after
    }

    #[test]
    fn a_preset_just_picked_is_the_one_in_use() {
        for pc in machines() {
            for one in Built::all().filter(|one| one.offered(&pc)) {
                let after = picked(one.id(), &fields(json!({ "upscaler": "off", "texture_detail": 2 })), &pc);
                assert_eq!(in_use_of(&after, &pc, &[]), InUse { from: Name::Built(one.id()), changed: 0 });
            }
        }
    }

    #[test]
    fn a_preset_made_for_the_other_console_stays_in_the_list_and_says_why() {
        let ids = |list: &mut dyn Iterator<Item = Built>| list.map(Built::id).collect::<Vec<_>>();
        for pc in machines() {
            assert_eq!(ids(&mut Built::elsewhere(&pc)), Vec::<&str>::new());
            let small = Machine { console: "series-s", ..pc };
            assert_eq!(ids(&mut Built::elsewhere(&small)), vec!["ps5pronative", "ps5pro", "ultrawidemax"]);
            assert!(Built::all().filter(|one| one.offered(&small)).all(|one| one.id() != "ps5pronative" && one.id() != "ps5pro" && one.id() != "ultrawidemax"));
        }
        let xbox = pc(Tier::Rtx40, 16., 1440);
        assert!(Built::all().filter(|one| one.offered(&xbox)).any(|one| one.id() == "ps5pronative"), "PS5 Pro is offered on a Series X PC");
        let small = Machine { console: "series-s", ..pc(Tier::Rtx40, 16., 1440) };
        for id in ["ps5pronative", "ps5pro", "ultrawidemax"] {
            let why = shown(built(id), &Fields::new(), &small).barred.unwrap();
            assert!(why.contains(&tr("panel.consoles.0")) && why.contains(&tr("panel.console")), "{why}");
        }
        assert_eq!(shown(built("quality"), &Fields::new(), &small).barred, None);
    }

    #[test]
    fn the_six_built_in_slots_and_labels_are_the_final_lineup() {
        use crate::settings::lang::Lang;
        use crate::settings::locale;
        let got: Vec<(&str, &str)> = Built::all().map(|b| (b.id(), b.text("label").unwrap())).collect();
        assert_eq!(
            got,
            [
                ("balanced", "preset.seriess"),
                ("console", "preset.seriesx"),
                ("ps5pronative", "preset.ps5pro"),
                ("quality", "preset.ultra"),
                ("ps5pro", "preset.ultrawide"),
                ("ultrawidemax", "preset.ultrawidemax"),
            ]
        );
        for (id, words) in [
            ("balanced", "Series S"),
            ("console", "Series X"),
            ("ps5pronative", "PS5 Pro"),
            ("quality", "Ultra"),
            ("ps5pro", "Ultrawide"),
            ("ultrawidemax", "Ultrawide Max"),
        ] {
            let key = Built::all().find(|b| b.id() == id).unwrap().text("label").unwrap();
            for lang in Lang::ALL {
                assert_eq!(locale::get(lang, key), Some(words), "{id} in {}", lang.code());
            }
        }
        for gone in ["performance", "5090-dlaa", "5090-quality"] {
            assert!(Built::all().all(|built| built.id() != gone), "{gone} is still offered");
        }
        assert!(Built::all().all(|b| !matches!(b.id(), "performance" | "5090-dlaa" | "5090-quality")));
    }

    #[test]
    fn ps5_pro_native_plays_the_upstream_ps5_pro_profile_at_1440p_on_series_x() {
        let machine = pc(Tier::Rtx40, 16., 1440);
        let now = fields(json!({
            "upscaler": "fsr", "dlss_mode": "quality", "frame_generation": "dynamic", "frame_generation_auto": true,
            "render_scale": 75, "sharpen": 0.5, "frame_generator": null, "reflex": "off", "ray_tracing_mode": "off",
            "texture_detail": 2, "draw_distance": 200, "crowd_density": 50, "traffic_density": 50,
            "dlss_rr": false, "rr_reflections": "off", "rt_tuning": "off", "rr_raw_shadows": "off", "full_reflections": "off",
            "anisotropic_filtering": "auto", "display": { "mode": "windowed", "width": 3840, "height": 2160 },
            "title_settings": { "water_simulation_quality": "low", "motion_blur": "on" }
        }));
        let after = picked("ps5pronative", &now, &machine);
        for (key, value) in [
            ("upscaler", json!("dlss")), ("dlss_mode", json!("dlaa")), ("dlss_preset", json!("default")),
            ("render_scale", json!(99)), ("sharpen", json!(0)), ("frame_generation", json!("2x")),
            ("frame_generation_multiplier", json!(2)), ("frame_generation_auto", json!(false)),
            ("frame_rate_cap", json!(30)), ("texture_detail", json!(0)),
            ("draw_distance", json!(100)), ("crowd_density", json!(100)), ("traffic_density", json!(100)),
            ("title_settings.frame_rate", json!("60")), ("title_settings.resolution", json!("2560x1440")),
            ("title_settings.global_illumination_quality", json!("high")), ("title_settings.bvh_quality", json!("ultra")),
            ("title_settings.rt_lod_light_shadows", json!("on")), ("title_settings.rt_dynamic_shadows", json!("on")),
            ("title_settings.reflection_rays", json!("high")), ("title_settings.mirror_quality", json!("high")),
            ("title_settings.shadow_alpha_shadow_quality", json!("high")), ("title_settings.directional_shadow_quality", json!("high")),
            ("title_settings.local_shadow_quality", json!("high")), ("title_settings.shadow_soft_shadows", json!("high")),
            ("title_settings.sun_screen_shadows", json!("high")),
            ("title_settings.motion_blur_scale", json!("1.5")),
            ("title_settings.texture_streaming_quality", json!("high")),
            ("title_settings.people_texture_quality", json!("ultra")), ("title_settings.ped_prop_max_texture_quality", json!("ultra")),
            ("title_settings.weapon_texture_quality", json!("medium")), ("title_settings.max_tex_upgrades_per_frame", json!("20")),
        ] {
            let got = after.get(key).unwrap_or_else(|| panic!("PS5 Pro leaves out {key}"));
            if let Some(number) = value.as_f64() {
                assert_eq!(got.as_f64(), Some(number), "PS5 Pro: {key}");
            } else {
                assert_eq!(got, &value, "PS5 Pro: {key}");
            }
        }
        for key in ["dlss_rr", "rr_reflections", "rt_tuning", "rr_raw_shadows", "full_reflections", "anisotropic_filtering", "title_settings.water_simulation_quality"] {
            assert_eq!(after.get(key), None, "PS5 Pro restores {key} to its default");
        }
        assert_eq!(after.get("display.mode"), Some(&json!("windowed")), "PS5 Pro has no display override");
        assert_eq!(after.get("display.width"), None, "PS5 Pro drops another preset's display width override");
        assert_eq!(after.get("display.height"), None, "PS5 Pro drops another preset's display height override");
        assert_eq!(in_use_of(&after, &machine, &[]), InUse { from: Name::Built("ps5pronative"), changed: 0 });
        let raw = built("ps5pronative");
        assert_eq!(raw.text("label"), Some("preset.ps5pro"));
        assert_eq!(raw.text("line"), Some("preset.ps5pro.line"));
        assert_eq!(raw.text("help"), Some("preset.ps5pro.help"));
        assert_eq!(raw.text("switch"), Some("COROQ_PRESET_PS5PRONATIVE"));
        assert_eq!(raw.text("console"), Some("series-x"));
        assert!(raw.named().all(|key| !key.starts_with("display.") && key != "dlss_rr" && key != "rr_reflections" && key != "rt_tuning" && key != "rr_raw_shadows" && key != "full_reflections" && key != "anisotropic_filtering"), "PS5 Pro names only its profile rows");
        assert!(raw.offered(&machine) && !raw.offered(&Machine { console: "series-s", ..pc(Tier::Rtx40, 16., 1440) }));
        let no_dxr = Machine { traces: false, ..pc(Tier::Rtx40, 16., 1440) };
        let safe = written(raw, &Fields::new(), &no_dxr);
        assert!(safe.get("ray_tracing_mode").is_none_or(Value::is_null), "card placeholder left out without DXR");
    }

    #[test]
    fn the_console_presets_select_their_console_and_leave_its_values_to_the_game() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        for (id, word) in [("console", "series-x"), ("balanced", "series-s")] {
            let written = written(built(id), &Fields::new(), &pc);
            assert_eq!(written.get("console_request"), Some(&json!(word)), "{id}");
            assert_eq!(written.get("upscaler"), Some(&json!("off")), "{id}");
            assert_eq!(written.get("dlss_mode"), Some(&json!("quality")), "{id}");
            assert_eq!(written.get("frame_generation"), Some(&json!("off")), "{id}");
            assert_eq!(written.get("frame_rate_cap"), Some(&json!(30)), "{id}");
            assert_eq!(written.get("texture_detail"), Some(&json!(0)), "{id}");
            assert_eq!(written.get("draw_distance"), Some(&json!(100)), "{id}");
            assert_eq!(written.get("crowd_density"), Some(&json!(100)), "{id}");
            assert_eq!(written.get("traffic_density"), Some(&json!(100)), "{id}");
            assert_eq!(written.get("ray_tracing_mode"), Some(&json!("dxr")), "{id}");
            for (key, value) in &written {
                if key.starts_with("title_settings.") {
                    assert_eq!(value, &Value::Null, "{id}: {key} stays the console's own value");
                }
                assert_ne!(value, &json!("card"), "{id}: {key} still has a card placeholder");
            }
        }
        assert!(built("balanced").0["settings"].get("title_settings").is_none(), "Series S omits title_settings in the contract");
        assert_eq!(built("console").0["settings"]["title_settings"], json!({ "frame_rate": null }), "Console puts only the title rate back");
        assert_ne!(coroq_game::output::console_output(false), coroq_game::output::console_output(true));
        assert_eq!(coroq_game::output::console_output(false), [3840, 2160]);
        assert_eq!(coroq_game::output::console_output(true), [1920, 1080]);
        let no_dxr = Machine { traces: false, ..pc };
        let written = written(built("balanced"), &Fields::new(), &no_dxr);
        assert!(written.get("ray_tracing_mode").is_none_or(Value::is_null), "no DXR: the console preset leaves ray tracing out");
    }

    #[test]
    fn ultra_writes_the_approved_profile_exactly_with_full_textures_and_no_automatic_cuts() {
        let pc = pc(Tier::Rtx40, 8., 1080);
        let now = fields(json!({
            "upscaler": "fsr", "dlss_mode": "dlaa", "render_scale": 80, "frame_generation": "off", "reflex": "off",
            "ray_tracing_mode": "off", "texture_detail": 2, "draw_distance": 200, "crowd_density": 50, "traffic_density": 50,
            "anisotropic_filtering": "auto", "dlss_rr": false, "full_reflections": "off",
            "title_settings": { "directional_shadow_quality": "ultra", "reflection_rays": "low" },
        }));
        let after = picked("quality", &now, &pc);
        for (key, value) in [
            ("upscaler", json!("dlss")), ("dlss_mode", json!("quality")), ("dlss_rr", json!(true)),
            ("frame_generation", json!("2x")), ("frame_generation_multiplier", json!(2)),
            ("frame_rate_cap", json!(30)), ("reflex", json!("boost")),
            ("ray_tracing_mode", json!("dxr")), ("rr_reflections", json!("raw")), ("rt_tuning", json!("raw")),
            ("rr_raw_shadows", json!("both")), ("full_reflections", json!("on")), ("anisotropic_filtering", json!("16")),
            ("texture_detail", json!(0)), ("draw_distance", json!(100)), ("crowd_density", json!(100)), ("traffic_density", json!(100)),
            ("display.mode", json!("borderless")), ("display.width", json!(2560)), ("display.height", json!(1440)),
            ("title_settings.async_compute_enabled", json!("on")), ("title_settings.bvh_quality", json!("high")),
            ("title_settings.desired_fps", json!("60")), ("title_settings.directional_shadow_quality", json!("ultra")),
            ("title_settings.frame_rate", json!("60")), ("title_settings.global_illumination_quality", json!("ultra")),
            ("title_settings.graphics_quality_preset", json!("3")), ("title_settings.grass_distance", json!("100%")),
            ("title_settings.hair_gpu_memory_budget", json!("ultra")), ("title_settings.lighting_quality", json!("medium")),
            ("title_settings.local_shadow_quality", json!("ultra")), ("title_settings.map_msaa", json!("on")),
            ("title_settings.people_texture_quality", json!("ultra")), ("title_settings.ped_prop_max_texture_quality", json!("ultra")),
            ("title_settings.surface_relief", json!("medium")), ("title_settings.reflection_rays", json!("medium")),
            ("title_settings.resolution", json!("2560x1440")), ("title_settings.rt_directional_shadows", json!("medium")),
            ("title_settings.rt_dynamic_shadows", json!("on")), ("title_settings.rt_local_shadows", json!("medium")),
            ("title_settings.rt_lod_light_shadows", json!("on")), ("title_settings.shadow_alpha_shadow_quality", json!("high")),
            ("title_settings.long_shadows", json!("off")), ("title_settings.shadow_soft_shadows", json!("medium")),
            ("title_settings.sharpen_intensity", json!("2")), ("title_settings.screen_occlusion", json!("high")),
            ("title_settings.skin_scattering", json!("high")), ("title_settings.texture_quality", json!("ultra")),
            ("title_settings.texture_streaming_quality", json!("medium")), ("title_settings.timecycle_quality", json!("high")),
            ("title_settings.transfer_queues", json!("on")), ("title_settings.vehicle_texture_quality", json!("ultra")),
            ("title_settings.volumetrics_lighting_quality", json!("ultra")), ("title_settings.volumetrics_raymarch_quality", json!("ultra")),
            ("title_settings.volumetrics_raymarch_resolution_unclamped", json!("on")),
            ("title_settings.water_lighting", json!("medium")), ("title_settings.water_simulation_quality", json!("ultra")),
            ("title_settings.water_surface_wave_sim_quality", json!("ultra")), ("title_settings.water_tessellation_quality", json!("ultra")),
            ("title_settings.water_screen_reflections", json!("on")),
        ] {
            let got = after.get(key).unwrap_or_else(|| panic!("Ultra leaves out {key}"));
            if let Some(number) = value.as_f64() {
                assert_eq!(got.as_f64(), Some(number), "Ultra: {key}");
            } else {
                assert_eq!(got, &value, "Ultra: {key}");
            }
        }
        assert_eq!(after.get("texture_detail"), Some(&json!(0)), "full textures on 8 GB and 1080p too");
        assert_eq!(after.get("dlss_mode"), Some(&json!("quality")), "DLSS Quality even at 1080p");
        assert_eq!(after.get("frame_generator"), None, "frame generator left to its default");
        assert_eq!(effective(&after, "frame_generation_auto", &pc), json!(false), "fixed 2x frame generation");
        assert!(after.get("render_scale").is_none(), "render scale back to default");
        assert_eq!(in_use_of(&after, &pc, &[]), InUse { from: Name::Built("quality"), changed: 0 });
    }

    #[test]
    fn ultrawide_uses_the_ps5_pro_base_with_dlss_quality_fixed_x2_raw_rays_and_5120x1440_at_32_9() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let now = fields(json!({ "frame_generation_auto": true, "frame_generation": "dynamic", "upscaler": "fsr", "dlss_mode": "dlaa", "render_scale": 99 }));
        let wide = picked("ps5pro", &now, &pc);
        for (key, value) in [
            ("upscaler", json!("dlss")), ("dlss_mode", json!("quality")), ("dlss_preset", json!("default")), ("sharpen", json!(0)),
            ("frame_generation", json!("2x")), ("frame_generation_multiplier", json!(2)), ("frame_generation_auto", json!(false)),
            ("frame_rate_cap", json!(30)), ("dlss_rr", json!(true)), ("rr_reflections", json!("raw")), ("rt_tuning", json!("raw")),
            ("rr_raw_shadows", json!("both")), ("full_reflections", json!("on")), ("texture_detail", json!(0)),
            ("draw_distance", json!(100)), ("crowd_density", json!(100)), ("traffic_density", json!(100)),
            ("display.mode", json!("borderless")), ("display.shape", json!("32:9")), ("display.wide_ui", json!("edges")),
            ("display.width", json!(5120)), ("display.height", json!(1440)),
            ("title_settings.frame_rate", json!("60")), ("title_settings.resolution", json!("2560x1440")),
            ("title_settings.global_illumination_quality", json!("high")), ("title_settings.bvh_quality", json!("ultra")),
            ("title_settings.reflection_rays", json!("high")), ("title_settings.mirror_quality", json!("high")),
            ("title_settings.shadow_alpha_shadow_quality", json!("high")), ("title_settings.directional_shadow_quality", json!("high")),
            ("title_settings.local_shadow_quality", json!("high")), ("title_settings.shadow_soft_shadows", json!("high")),
            ("title_settings.sun_screen_shadows", json!("high")), ("title_settings.motion_blur_scale", json!("1.5")),
            ("title_settings.texture_streaming_quality", json!("high")), ("title_settings.people_texture_quality", json!("ultra")),
            ("title_settings.ped_prop_max_texture_quality", json!("ultra")), ("title_settings.weapon_texture_quality", json!("medium")),
            ("title_settings.max_tex_upgrades_per_frame", json!("20")),
        ] {
            let got = wide.get(key).unwrap_or_else(|| panic!("Ultrawide leaves out {key}"));
            if let Some(number) = value.as_f64() {
                assert_eq!(got.as_f64(), Some(number), "Ultrawide: {key}");
            } else {
                assert_eq!(got, &value, "Ultrawide: {key}");
            }
        }
        assert!(wide.get("render_scale").is_none(), "no 99% render scale");
        assert_eq!(in_use_of(&wide, &pc, &[]), InUse { from: Name::Built("ps5pro"), changed: 0 });
        let no_dxr = Machine { traces: false, ..pc };
        let safe = written(built("ps5pro"), &Fields::new(), &no_dxr);
        assert!(safe.get("ray_tracing_mode").is_none_or(Value::is_null), "on a card without DXR the card placeholder is left out");
    }

    #[test]
    fn ultrawidemax_writes_the_corrected_ultra_profile_on_the_32_9_ultrawide_display() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let now = fields(json!({
            "upscaler": "fsr", "dlss_mode": "dlaa", "render_scale": 80, "frame_generation": "off", "reflex": "off",
            "ray_tracing_mode": "off", "texture_detail": 2, "draw_distance": 200, "crowd_density": 50, "traffic_density": 50,
            "title_settings": { "directional_shadow_quality": "ultra", "reflection_rays": "low", "water_simulation_quality": "low" },
        }));
        let after = picked("ultrawidemax", &now, &pc);
        let ultra = picked("quality", &now, &pc);
        for (key, value) in [
            ("upscaler", json!("dlss")), ("dlss_mode", json!("quality")), ("dlss_rr", json!(true)),
            ("frame_generation", json!("2x")), ("frame_generation_multiplier", json!(2)), ("frame_rate_cap", json!(30)),
            ("reflex", json!("boost")), ("ray_tracing_mode", json!("dxr")), ("rr_reflections", json!("raw")),
            ("rt_tuning", json!("raw")), ("rr_raw_shadows", json!("both")), ("full_reflections", json!("on")),
            ("anisotropic_filtering", json!("16")), ("texture_detail", json!(0)), ("draw_distance", json!(100)),
            ("crowd_density", json!(100)), ("traffic_density", json!(100)),
            ("display.mode", json!("borderless")), ("display.shape", json!("32:9")), ("display.wide_ui", json!("edges")),
            ("display.width", json!(5120)), ("display.height", json!(1440)),
            ("title_settings.async_compute_enabled", json!("on")), ("title_settings.bvh_quality", json!("high")),
            ("title_settings.desired_fps", json!("60")), ("title_settings.directional_shadow_quality", json!("ultra")),
            ("title_settings.frame_rate", json!("60")), ("title_settings.global_illumination_quality", json!("ultra")),
            ("title_settings.graphics_quality_preset", json!("3")), ("title_settings.grass_distance", json!("100%")),
            ("title_settings.hair_gpu_memory_budget", json!("ultra")), ("title_settings.lighting_quality", json!("medium")),
            ("title_settings.local_shadow_quality", json!("ultra")), ("title_settings.map_msaa", json!("on")),
            ("title_settings.people_texture_quality", json!("ultra")), ("title_settings.ped_prop_max_texture_quality", json!("ultra")),
            ("title_settings.surface_relief", json!("medium")), ("title_settings.reflection_rays", json!("medium")),
            ("title_settings.resolution", json!("2560x1440")), ("title_settings.rt_directional_shadows", json!("medium")),
            ("title_settings.rt_dynamic_shadows", json!("on")), ("title_settings.rt_local_shadows", json!("medium")),
            ("title_settings.rt_lod_light_shadows", json!("on")), ("title_settings.shadow_alpha_shadow_quality", json!("high")),
            ("title_settings.long_shadows", json!("off")), ("title_settings.shadow_soft_shadows", json!("medium")),
            ("title_settings.sharpen_intensity", json!("2")), ("title_settings.screen_occlusion", json!("high")),
            ("title_settings.skin_scattering", json!("high")), ("title_settings.texture_quality", json!("ultra")),
            ("title_settings.texture_streaming_quality", json!("medium")), ("title_settings.timecycle_quality", json!("high")),
            ("title_settings.transfer_queues", json!("on")), ("title_settings.vehicle_texture_quality", json!("ultra")),
            ("title_settings.volumetrics_lighting_quality", json!("ultra")), ("title_settings.volumetrics_raymarch_quality", json!("ultra")),
            ("title_settings.volumetrics_raymarch_resolution_unclamped", json!("on")),
            ("title_settings.water_lighting", json!("medium")), ("title_settings.water_simulation_quality", json!("ultra")),
            ("title_settings.water_surface_wave_sim_quality", json!("ultra")), ("title_settings.water_tessellation_quality", json!("ultra")),
            ("title_settings.water_screen_reflections", json!("on")),
        ] {
            let got = after.get(key).unwrap_or_else(|| panic!("Ultrawide Max leaves out {key}"));
            if let Some(number) = value.as_f64() {
                assert_eq!(got.as_f64(), Some(number), "Ultrawide Max: {key}");
            } else {
                assert_eq!(got, &value, "Ultrawide Max: {key}");
            }
        }
        for (key, value) in &ultra {
            if key.starts_with("title_settings.") || (!key.starts_with("display.") && key != "preset" && key != "custom") {
                assert_eq!(after.get(key), Some(value), "Ultrawide Max mirrors Ultra: {key}");
            }
        }
        assert_eq!(in_use_of(&after, &pc, &[]), InUse { from: Name::Built("ultrawidemax"), changed: 0 });
    }

    #[test]
    fn all_six_presets_cap_at_30_and_the_title_rate_follows_the_slot() {
        for pc in machines() {
            for id in ["console", "balanced", "ps5pronative", "quality", "ps5pro", "ultrawidemax"] {
                let written = written(built(id), &fields(json!({ "frame_rate_cap": 60, "title_settings": { "frame_rate": "40" } })), &pc);
                assert_eq!(written.get("frame_rate_cap"), Some(&json!(30)), "{id}");
                match id {
                    "console" | "balanced" => assert_eq!(written.get("title_settings.frame_rate"), Some(&Value::Null), "{id}"),
                    _ => assert_eq!(written.get("title_settings.frame_rate"), Some(&json!("60")), "{id}"),
                }
            }
        }
    }

    #[test]
    fn no_preset_writes_the_memory_limit() {
        for pc in machines() {
            for one in Built::all() {
                assert!(!written(one, &Fields::new(), &pc).contains_key("vram_limit_mb"), "{}", one.id());
            }
        }
    }

    #[test]
    fn every_card_keeps_ultra_and_ultrawide_card_placeholders_resolve_without_turning_ultra_into_a_card_preset() {
        for pc in machines() {
            let ultra = picked("quality", &Fields::new(), &pc);
            assert_eq!(ultra.get("upscaler"), Some(&json!("dlss")));
            assert_eq!(ultra.get("texture_detail"), Some(&json!(0)));
            assert_eq!(ultra.get("display.width").and_then(Value::as_u64), Some(2560));
            let wide = picked("ps5pro", &Fields::new(), &pc);
            assert_eq!(wide.get("dlss_mode"), Some(&json!("quality")));
            assert_eq!(wide.get("dlss_rr"), Some(&json!(true)));
            assert!(wide.values().all(|value| value != &json!("card")));
            let max = picked("ultrawidemax", &Fields::new(), &pc);
            assert_eq!(max.get("dlss_mode"), Some(&json!("quality")));
            assert_eq!(max.get("display.shape"), Some(&json!("32:9")));
            assert!(max.values().all(|value| value != &json!("card")));
        }
    }

    #[test]
    fn quality_writes_the_classic_curated_profile_even_on_a_small_card() {
        let pc = pc(Tier::Rtx40, 8., 1440);
        let now = fields(json!({
            "upscaler": "dlss",
            "dlss_mode": "dlaa",
            "texture_detail": 0,
            "draw_distance": 200,
            "title_settings": { "directional_shadow_quality": "ultra", "bvh_quality": "low" },
        }));
        let after = picked("quality", &now, &pc);
        assert_eq!(after.get("upscaler"), Some(&json!("dlss")));
        assert_eq!(after.get("dlss_mode"), Some(&json!("quality")));
        assert_eq!(after.get("texture_detail"), Some(&json!(0)));
        assert_eq!(after.get("draw_distance"), Some(&json!(100)));
        assert_eq!(after.get("title_settings.directional_shadow_quality"), Some(&json!("ultra")));
        assert_eq!(after.get("title_settings.bvh_quality"), Some(&json!("high")));
    }

    #[test]
    fn quality_gives_every_card_the_curated_full_textures() {
        let textures = |gib: f64, now: Value| picked("quality", &fields(now), &pc(Tier::Rtx40, gib, 1080)).get("texture_detail").cloned();
        for gib in [6., 8., 16.] {
            assert_eq!(textures(gib, json!({})), Some(json!(0)), "{gib} GB");
            assert_eq!(textures(gib, json!({ "texture_detail": 2 })), Some(json!(0)), "{gib} GB");
        }
    }

    #[test]
    fn classic_presets_keep_their_curated_values_on_every_card() {
        for card in super::super::cards::that_start() {
            let pc = Machine { name: card.name.clone(), traces: card.rays, ..pc(card.tier, card.gib, 1440) };
            let balanced = picked("balanced", &Fields::new(), &pc);
            assert_eq!(balanced.get("upscaler"), Some(&json!("off")), "{}", card.word);
            assert_eq!(balanced.get("texture_detail"), Some(&json!(0)), "{}", card.word);
            assert_eq!(balanced.get("ray_tracing_mode"), card.rays.then(|| json!("dxr")).as_ref(), "{}", card.word);
            let quality = picked("quality", &Fields::new(), &pc);
            assert_eq!(quality.get("upscaler"), Some(&json!("dlss")), "{}", card.word);
            assert_eq!(quality.get("dlss_mode"), Some(&json!("quality")), "{}", card.word);
            assert_eq!(quality.get("texture_detail"), Some(&json!(0)), "{}", card.word);
        }
    }

    #[test]
    fn the_memory_a_card_reports_counts_as_the_gigabytes_it_is_sold_with() {
        let sold = [(0, 0.), (128, 1.), (421, 1.), (6052, 6.), (7957, 8.), (8151, 8.), (10077, 10.), (12118, 12.), (12242, 12.), (16303, 16.), (32607, 32.)];
        for (mib, gib) in sold {
            assert_eq!(whole_gib(mib), gib, "{mib} MB");
        }
    }

    #[test]
    fn a_new_game_starts_on_ultra_and_a_removed_record_falls_back_safely() {
        let here = pc(Tier::Rtx40, 16., 1440);
        for mib in [4042, 5955, 6052, 7168, 7957, 8151, 12118, 16303] {
            let at = pc(Tier::Rtx20, whole_gib(mib), 1080);
            assert_eq!(first_of(&at, true), "quality", "{mib} MB");
            assert_eq!(first_of(&at, false), "quality", "{mib} MB");
        }
        let mut now = picked("quality", &Fields::new(), &here);
        now.remove(RECORD);
        assert_eq!(in_use_of(&now, &here, &[]), InUse { from: Name::Built("quality"), changed: 0 });
        now.insert("title_settings.reflection_rays".into(), json!("low"));
        assert_eq!(in_use_of(&now, &here, &[]), InUse { from: Name::Built("quality"), changed: 1 });

        let stale = fields(json!({
            "preset": { "id": "performance", "settings": { "dlss_mode": "performance" } },
            "upscaler": "off", "frame_generation": "off", "texture_detail": 2, "draw_distance": 80,
        }));
        assert!(recorded(&stale).is_none(), "a removed performance record is not a built-in preset");
        let state = in_use_of(&stale, &here, &[]);
        assert_eq!(state.from, Name::Built("quality"), "falls back to the first preset");
        assert!(state.changed > 0);
        let repicked = picked("quality", &stale, &here);
        assert_eq!(repicked.get("upscaler"), Some(&json!("dlss")));
        assert_eq!(in_use_of(&repicked, &here, &[]), InUse { from: Name::Built("quality"), changed: 0 });
        let mut no_record = stale.clone();
        no_record.remove(RECORD);
        let state = in_use_of(&no_record, &here, &[]);
        assert_eq!(state.from, Name::Built("quality"), "without a record too");
    }

    #[test]
    fn fps_first_asks_less_of_the_pc_than_performance() {
        if !Built::all().any(|b| b.id() == "fps") {
            return;
        }
        let pc = pc(Tier::Rtx40, 16., 1440);
        let [fps, performance] = ["fps", "performance"].map(|id| picked(id, &Fields::new(), &pc));
        for path in ["draw_distance", "crowd_density", "traffic_density"] {
            let [less, more] = [&fps, &performance].map(|fields| fields.get(path).and_then(Value::as_f64).unwrap());
            assert!(less < more, "{path}: {less}, {more}");
        }
        for (path, value) in performance.iter().filter(|(path, _)| path.starts_with("title_settings.")) {
            assert_eq!(fps.get(path), Some(value), "{path}");
        }
        assert_eq!(fps.get("frame_generation"), Some(&json!("off")));
        assert!(!built("fps").settings(&pc).contains_key("reflex"));
    }

    #[test]
    fn fps_first_turns_ray_tracing_off_but_on_a_card_under_seven_gigabytes() {
        if !Built::all().any(|b| b.id() == "fps") {
            return;
        }
        for card in super::super::cards::that_start() {
            let pc = Machine { name: card.name.clone(), traces: card.rays, ..pc(card.tier, card.gib, 1440) };
            let after = picked("fps", &Fields::new(), &pc);
            assert_eq!(after.get("ray_tracing_mode"), Some(&json!("off")), "{}", card.word);
            let said = if card.rays { "preset.fps.line" } else { "preset.fps.line.plain" };
            let scaling = described(&after, &pc);
            assert!(scaling.ends_with(&tr("choice.performance")), "{}: {scaling}", card.word);
            let line = line(built("fps"), &Fields::new(), &pc);
            assert!(line == tell(said, &[&scaling]) && line.starts_with(&scaling), "{}: {line}", card.word);
        }
    }

    #[test]
    fn ray_tracing_comes_back_when_fps_first_is_left() {
        if !Built::all().any(|b| b.id() == "fps") {
            return;
        }
        let pc = pc(Tier::Rtx40, 16., 1440);
        let start = picked("balanced", &Fields::new(), &pc);
        let fps = picked("fps", &start, &pc);
        assert_eq!(effective(&fps, "ray_tracing_mode", &pc), json!("off"));
        for id in ["balanced", "quality", "performance"] {
            let after = picked(id, &fps, &pc);
            assert_eq!(effective(&after, "ray_tracing_mode", &pc), json!("dxr"), "{id}");
            assert_eq!(in_use_of(&after, &pc, &[]).changed, 0, "{id}");
        }
    }

    #[test]
    fn the_six_preset_lines_name_their_console_or_upscaling_distinctly() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let now = Fields::new();
        let series_x = line(built("console"), &now, &pc);
        let series_s = line(built("balanced"), &now, &pc);
        let ps5pro = line(built("ps5pronative"), &now, &pc);
        let ultra = line(built("quality"), &now, &pc);
        let ultrawide = line(built("ps5pro"), &now, &pc);
        let ultrawidemax = line(built("ultrawidemax"), &now, &pc);
        assert_eq!(series_x, tr("preset.seriesx.line"));
        assert_eq!(series_s, tr("preset.seriess.line"));
        assert_eq!(ps5pro, tr("preset.ps5pro.line"));
        assert_ne!(series_x, series_s);
        assert!(ps5pro.contains("1440p") && ps5pro.contains("×2") && !ps5pro.contains("32:9"), "{ps5pro}");
        assert!(ultra.contains("DLSS Quality") && ultra.contains("×2"), "{ultra}");
        assert!(ultrawide.contains("DLSS Quality") && ultrawide.contains("32:9") && ultrawide.contains("×2"), "{ultrawide}");
        assert!(ultrawidemax.contains("DLSS Quality") && ultrawidemax.contains("32:9") && ultrawidemax.contains("×2"), "{ultrawidemax}");
        assert_ne!(ps5pro, ultra);
        assert_ne!(ultra, ultrawide);
        assert_ne!(ultrawide, ultrawidemax);
        assert_ne!(series_x, ultra);
    }

    #[test]
    fn a_preset_left_takes_back_what_is_still_its_own() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let mut now = fields(json!({ "title_settings": { "gamma": "20" } }));
        now = picked("ps5pro", &now, &pc);
        assert_eq!(now.get("title_settings.reflection_rays"), Some(&json!("high")));
        assert_eq!(now.get("display.shape"), Some(&json!("32:9")));
        assert_eq!(now.get("dlss_rr"), Some(&json!(true)));
        now.insert("title_settings.water_simulation_quality".into(), json!("ultra"));
        let balanced = picked("balanced", &now, &pc);
        assert_eq!(balanced.get("title_settings.reflection_rays"), None);
        assert_eq!(balanced.get("title_settings.water_simulation_quality"), None, "Series S resets the player's other preset rows to the game's own values");
        assert_eq!(balanced.get("title_settings.gamma"), Some(&json!("20")), "brightness is not a preset row and stays");
        assert_eq!(balanced.get("frame_generation"), Some(&json!("off")));
        assert_eq!(balanced.get("upscaler"), Some(&json!("off")));
        assert_eq!(balanced.get("console_request"), Some(&json!("series-s")));
        assert_eq!(balanced.get("display.shape"), None);
        assert_eq!(balanced.get("display.wide_ui"), None);
        assert_eq!(balanced.get("display.width"), None);
        assert_eq!(balanced.get("dlss_rr"), None);
        let own = Own { name: "Mine".into(), settings: fields(json!({ "upscaler": "off" })) };
        let left = overlaid(&now, &written_own(&own));
        assert_eq!((left.get("title_settings.water_simulation_quality"), left.get("draw_distance")), (None, None));
        assert_eq!(left.get("upscaler"), Some(&json!("off")));
    }

    #[test]
    fn a_preset_left_puts_the_latency_and_the_upscaler_back_to_their_defaults_and_not_to_off() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let ultra = picked("quality", &fields(json!({ "reflex": "off" })), &pc);
        assert_eq!(ultra.get("reflex"), Some(&json!("boost")));
        assert_eq!(ultra.get("upscaler"), Some(&json!("dlss")));
        let from_ultra = picked("balanced", &ultra, &pc);
        assert_eq!(from_ultra.get("upscaler"), Some(&json!("off")));
        assert_eq!(from_ultra.get("reflex"), Some(&json!("on")), "Ultra's Reflex goes back to its default, on, not to off");
        let series_s = picked("balanced", &fields(json!({ "reflex": "off" })), &pc);
        assert_eq!(series_s.get("reflex"), Some(&json!("off")), "Series S leaves the player's latency setting alone");
        for settings in [json!({ "dlss_mode": "balanced" }), json!({ "dlss_mode": "balanced", "upscaler": null, "reflex": null })] {
            let after = overlaid(&ultra, &written_own(&Own { name: "Mine".into(), settings: fields(settings) }));
            assert_eq!((after.get("upscaler"), after.get("reflex")), (Some(&json!("auto")), Some(&json!("on"))));
        }
    }

    #[test]
    fn a_preset_of_the_player_is_in_use_until_one_of_its_settings_moves() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let own = Own { name: "Mine".into(), settings: fields(json!({ "upscaler": "fsr", "dlss_mode": "balanced", "language": "fr" })) };
        let written = written_own(&own);
        assert!(!written.contains_key("language"));
        let mut after = overlaid(&fields(json!({ "vram_limit_mb": 8192, "draw_distance": 200 })), &written);
        after.insert(RECORD.into(), record_of(&Name::Own(own.name.clone()), &written, &after, &pc));
        let mine = [own];
        assert_eq!(in_use_of(&after, &pc, &mine), InUse { from: Name::Own("Mine".into()), changed: 0 });
        assert_eq!((after.get("vram_limit_mb"), after.get("draw_distance")), (Some(&json!(8192)), None));
        after.insert("frame_rate_cap".into(), json!(120));
        assert_eq!(in_use_of(&after, &pc, &mine), InUse { from: Name::Own("Mine".into()), changed: 1 });
        assert_eq!(in_use_of(&after, &pc, &[]).from, Name::Built("quality"));
        after.remove(RECORD);
        after.remove("frame_rate_cap");
        assert_eq!(in_use_of(&after, &pc, &mine), InUse { from: Name::Own("Mine".into()), changed: 0 });
        assert_eq!(back_of(&after, &pc, &mine), None);
    }

    #[test]
    fn a_preset_holds_the_rows_that_only_the_launcher_shows() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let start = picked("console", &fields(json!({ "rr_model": "e", "rt_probes": "8", "fg_motion_repair": "off" })), &pc);
        assert!(["rr_model", "rt_probes", "fg_motion_repair"].iter().all(|key| !start.contains_key(*key)));
        let changed = overlaid(&start, &fields(json!({ "rr_model": "e", "rt_probes": "8" })));
        assert_eq!(in_use_of(&changed, &pc, &[]), InUse { from: Name::Built("console"), changed: 2 });
    }

    #[test]
    fn ultra_overrides_a_different_mode_and_keeps_its_own() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let mode = |upscaler: &str| picked("quality", &fields(json!({ "upscaler": upscaler, "dlss_mode": "dlaa" })), &pc).get("dlss_mode").cloned();
        assert_eq!((mode("off"), mode("dlss")), (Some(json!("quality")), Some(json!("quality"))));
    }

    #[test]
    fn a_preset_of_the_player_leaves_this_screen_and_the_opening_films_alone() {
        let own = Own {
            name: "Mine".into(),
            settings: fields(json!({ "dlss_mode": "quality", "skip_intro": "off", "display": { "hdr": "on" }, "title_settings": { "gamma": "20" } })),
        };
        let written = written_own(&own);
        assert!(["skip_intro", "display.hdr", "title_settings.gamma"].iter().all(|path| !written.contains_key(*path)));
    }

    #[test]
    fn a_row_kept_back_does_not_come_with_a_preset() {
        let folder = std::env::temp_dir().join(format!("coroq-presets-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = json!({ "format": FORMAT, "name": "Theirs", "settings": { "upscaler": "dlss", "middle_image": "on" } });
        std::fs::write(folder.join("Theirs.json"), file.to_string()).unwrap();
        let keys = |shown: bool| {
            model::KEPT_BACK.set(Some(if shown { &[] } else { &["middle_image"] }));
            read_own(&folder).into_iter().flat_map(|own| own.settings.into_keys()).collect::<Vec<_>>()
        };
        let (shown, hidden) = (keys(true), keys(false));
        model::KEPT_BACK.set(None);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((shown, hidden), (vec!["middle_image".to_owned(), "upscaler".to_owned()], vec!["upscaler".to_owned()]));
    }

    #[test]
    fn a_preset_saved_without_an_upscaler_says_that_it_is_off() {
        let kept = held(scope(std::iter::empty(), true), &fields(json!({ "dlss_mode": "quality" })));
        assert_eq!((kept.get("upscaler"), kept.get("reflex")), (Some(&json!("off")), Some(&json!("off"))));
    }

    #[test]
    fn a_word_of_an_older_version_counts_as_the_one_of_today() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let read = |path: &str, settings: Value| effective(&fields(settings), path, &pc);
        assert_eq!(read("upscaler", json!({ "upscaler": "native" })), json!("off"));
        assert_eq!(read("texture_detail", json!({ "texture_detail": "1 level down" })), json!(1.));
        assert_eq!(read("ray_tracing_mode", json!({ "ray_tracing_mode": "console" })), json!("dxr"));
        assert_eq!(read("frame_generation", json!({ "frame_generation": "on", "frame_generation_multiplier": 3 })), json!("3x"));
        assert_eq!(read("frame_generation", json!({ "frame_generation": "on" })), json!("2x"));
    }

    #[test]
    fn the_name_of_a_saved_preset_comes_from_what_it_holds() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let name = |settings: Value| described(&fields(settings), &pc);
        assert_eq!(name(json!({ "upscaler": "dlss", "dlss_mode": "dlaa" })), "DLAA");
        assert_eq!(name(json!({ "upscaler": "xess", "dlss_mode": "performance" })), format!("XeSS {}", tr("choice.performance")));
        assert_eq!(name(json!({ "upscaler": "off" })), tr("preset.none"));
        assert_eq!(name(json!({ "upscaler": "fsr", "dlss_mode": "custom", "render_scale": 77 })), format!("FSR {}", tr("choice.ultra_quality")));
        let sized = |file: Value| picture(&fields(file), &pc).pop();
        assert_eq!(sized(json!({ "upscaler": "off", "title_settings": { "resolution": "3840x2160" } })), Some("4K".into()));
        let wide = json!({ "shape": "screen", "width": 3440, "height": 1440 });
        let game = json!({ "resolution": "3840x2160" });
        assert_eq!(sized(json!({ "upscaler": "off", "display": wide, "title_settings": game })), Some("1440p".into()));
        assert_eq!(picture(&fields(json!({ "upscaler": "off" })), &pc), [tr("preset.none")]);
        assert_eq!(free_name("DLSS Quality, 1440p", |name| name == "DLSS Quality, 1440p"), "DLSS Quality, 1440p 2");
        assert_eq!(stem_of("DLSS 67%, 1440p"), "DLSS 67__ 1440p");
    }

    #[test]
    fn the_presets_of_every_game_stand_in_one_folder() {
        let folder = |path: &str| folder_of(Path::new(path));
        assert_eq!(folder("C:/data/games/one/graphics.json"), Some(PathBuf::from("C:/data").join("presets")));
        assert_eq!(folder("C:/data/graphics.json"), Some(PathBuf::from("C:/data").join("presets")));
    }

    #[test]
    fn each_row_changed_counts_once_and_a_value_put_back_no_more() {
        let pc = pc(Tier::Rtx40, 16., 1440);
        let start = picked("quality", &Fields::new(), &pc);
        let changed = |change: Value| in_use_of(&overlaid(&start, &fields(change)), &pc, &[]).changed;
        assert_eq!(changed(json!({ "upscaler": "fsr" })), 1);
        assert_eq!(changed(json!({ "upscaler": "fsr", "title_settings": { "water_simulation_quality": "high" } })), 2);
        assert_eq!(changed(json!({ "frame_generation": "4x", "frame_generation_multiplier": 4 })), 1);
        assert_eq!(changed(json!({ "dlss_mode": "quality" })), 0);
        assert_eq!(changed(json!({ "frame_rate_cap": 60 })), 1);
        assert_eq!(changed(json!({ "vram_limit_mb": 8192, "audio": { "volume": 50 } })), 0);
    }
}
