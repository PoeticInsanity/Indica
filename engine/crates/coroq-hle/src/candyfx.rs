// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! IndicaFX (F10) values, kept in a file of their own beside `graphics.json`.
//!
//! Ported from Candy's CandyFX settings/controls in Candy v1.5.1 source stand
//! `be98f993ba31daf14b76654d35b8aee0ebde0852`, archive SHA-256
//! `82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936`, adapted as
//! IndicaFX. Candy credits its Candy-LARP build, larp-more-better v0.8.1 and Beer by
//! Foxhound through larp-more-better; those upstream credits are preserved.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI16, Ordering::Relaxed};

use coroq_gpu::presentation::upscale::nr::candy as fx;

/// Indices in `fx::DEFAULT` kept here so the row table does not rely on names the
/// GPU module may not export (Candy's `NATURAL`, `SOFT` and `ROAD`).
const NATURAL: usize = 2;
const SOFT: usize = 5;
const ROAD: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Main,
    Detail,
    Light,
    Colour,
    Calm,
    Glass,
    Road,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unit {
    Switch,
    Percent,
    Kelvin,
}

pub(crate) struct Row {
    pub id: &'static str,
    pub part: Part,
    pub unit: Unit,
    /// Its number in [`fx::DEFAULT`].
    index: usize,
    from: i16,
    to: i16,
}

const fn row(id: &'static str, part: Part, index: usize, from: i16, to: i16) -> Row {
    Row { id, part, unit: Unit::Percent, index, from, to }
}

const fn switch(id: &'static str, part: Part, index: usize) -> Row {
    Row { id, part, unit: Unit::Switch, index, from: 0, to: 1 }
}

/// The controls of the original that act with and without DLSS 5's model; `cool` is left out, `warm` below 100 is the same.
/// The old reflection fixes (`water`, `glass`, `paint`, `paint_rough`) are gone: raw reflections come from the
/// engine's own Beer RR path instead, and legacy keys in an existing file are ignored read-only.
pub(crate) const ROWS: [Row; 29] = [
    switch("candyfx.enabled", Part::Main, fx::ENABLED),
    row("candyfx.texture", Part::Detail, 16, 0, 100),
    row("candyfx.micro", Part::Detail, 19, 0, 100),
    row("candyfx.detail_clarity", Part::Detail, 17, -100, 100),
    row("candyfx.clarity", Part::Detail, 11, 80, 120),
    row("candyfx.dehaze", Part::Detail, 18, 0, 100),
    row("candyfx.limit", Part::Detail, 20, 0, 100),
    row("candyfx.halo", Part::Detail, 21, 0, 100),
    switch("candyfx.adaptive", Part::Detail, 22),
    row("candyfx.contrast", Part::Light, 29, 50, 150),
    row("candyfx.local", Part::Light, 10, 80, 120),
    row("candyfx.light", Part::Light, 8, 80, 120),
    row("candyfx.shadow", Part::Light, 9, 80, 120),
    row("candyfx.recovery", Part::Light, 23, 0, 100),
    row("candyfx.shadows", Part::Light, 24, 0, 100),
    row("candyfx.black", Part::Light, 25, 0, 100),
    switch("candyfx.filmic", Part::Light, 30),
    switch("candyfx.hdr_guard", Part::Light, 31),
    switch("candyfx.natural", Part::Colour, NATURAL),
    row("candyfx.saturation", Part::Colour, 26, 50, 150),
    row("candyfx.vibrance", Part::Colour, 27, 0, 100),
    Row { id: "candyfx.temperature", part: Part::Colour, unit: Unit::Kelvin, index: 28, from: 3500, to: 9500 },
    row("candyfx.tint", Part::Colour, 39, -100, 100),
    row("candyfx.warm", Part::Colour, 13, 80, 120),
    row("candyfx.stability", Part::Calm, 32, 0, 100),
    row("candyfx.temporal", Part::Calm, 33, 0, 100),
    switch("candyfx.soft", Part::Calm, SOFT),
    switch("candyfx.sun_map", Part::Glass, fx::SUN_MAP),
    switch("candyfx.road", Part::Road, ROAD),
];

impl Row {
    fn step(&self) -> i16 {
        if self.unit == Unit::Kelvin { 100 } else { 1 }
    }

    fn scale(&self) -> f32 {
        if self.unit == Unit::Percent { 100.0 } else { 1.0 }
    }

    pub fn default(&self) -> i16 {
        (fx::DEFAULT[self.index] * self.scale()).round() as i16
    }

    pub fn steps(&self) -> Vec<i16> {
        (self.from..=self.to).step_by(self.step() as usize).collect()
    }

    /// The step nearest to `value`.
    fn held(&self, value: i16) -> i16 {
        let above = i32::from(value.clamp(self.from, self.to) - self.from);
        let step = i32::from(self.step());
        self.from + ((above + step / 2) / step * step) as i16
    }

    fn name(&self) -> &'static str {
        self.id.strip_prefix("candyfx.").unwrap_or(self.id)
    }
}

type Values = [i16; ROWS.len()];

fn defaults() -> Values {
    std::array::from_fn(|at| ROWS[at].default())
}

static NOW: OnceLock<[AtomicI16; ROWS.len()]> = OnceLock::new();
/// The file is there and could not be read: never written over.
static UNREAD: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn now() -> &'static [AtomicI16; ROWS.len()] {
    NOW.get_or_init(|| defaults().map(AtomicI16::new))
}

pub(crate) fn value(at: usize) -> i16 {
    now()[at].load(Relaxed)
}

fn put(values: &Values) {
    now().iter().zip(values).for_each(|(held, &value)| held.store(value, Relaxed));
    fx::ask(ROWS.iter().zip(values).map(|(row, &value)| (row.index, f32::from(value) / row.scale())));
}

/// The isolated settings file in the active profile's graphics folder; tests use a
/// disposable path under the system temp directory (never a real profile).
pub(crate) fn file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        if cfg!(test) {
            return std::env::temp_dir().join(format!("coroq-indicafx-{}", std::process::id())).join("candyfx.ini");
        }
        crate::settings::graphics_folder().join("candyfx.ini")
    })
}

/// The lines `texture = 22%` of the file; what is not there or not a number is the default.
fn parse(text: &str) -> Values {
    let mut all = defaults();
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default();
        let Some((name, value)) = line.split_once('=') else { continue };
        let Some(at) = ROWS.iter().position(|row| row.name() == name.trim()) else { continue };
        let value = match value.trim() {
            "on" => Some(1),
            "off" => Some(0),
            value => value.trim_end_matches(['%', 'K', ' ']).parse().ok(),
        };
        if let Some(value) = value {
            all[at] = ROWS[at].held(value);
        }
    }
    all
}

fn text(all: &Values) -> String {
    let mut out = String::from("; IndicaFX (F10), ported from CandyFX. A line taken out goes back to its default.\n[candyfx]\n");
    for (row, value) in ROWS.iter().zip(all) {
        let value = match row.unit {
            Unit::Switch => if *value == 0 { "off" } else { "on" }.to_owned(),
            Unit::Percent => format!("{value}%"),
            Unit::Kelvin => format!("{value} K"),
        };
        out.push_str(&format!("{} = {value}\n", row.name()));
    }
    out
}

pub(crate) fn load() {
    let path = file();
    UNREAD.store(false, Relaxed);
    let all = match crate::settings::read_patiently(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => defaults(),
        Err(e) => {
            UNREAD.store(true, Relaxed);
            tracing::warn!("IndicaFX: {} not read ({e}), the defaults are used", path.display());
            defaults()
        }
    };
    put(&all);
    tracing::info!(
        values = ROWS.len(),
        enabled = all[0] != 0,
        "IndicaFX: settings loaded from its isolated file (opt-in default off)"
    );
}

/// Takes the menu's `changes` (row, value) and keeps them in the file.
pub(crate) fn change(changes: &[(usize, i16)]) -> io::Result<()> {
    if UNREAD.load(Relaxed) {
        return Err(io::Error::other("the file could not be read at the start"));
    }
    let mut all: Values = std::array::from_fn(value);
    for &(at, value) in changes {
        let Some(row) = ROWS.get(at) else { return Err(io::Error::other("no such IndicaFX row")) };
        all[at] = row.held(value);
    }
    crate::settings::replace_file(file(), text(&all))?;
    put(&all);
    Ok(())
}

/// The text that says why it does nothing now.
pub(crate) fn status() -> Option<&'static str> {
    match fx::standing() {
        fx::Standing::NoRoom => Some("candyfx.no_room"),
        fx::Standing::Unread => Some("candyfx.unread"),
        fx::Standing::Off | fx::Standing::Active => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn clean_file() {
        if let Some(dir) = file().parent() {
            let _ = fs::remove_dir_all(dir);
        }
        UNREAD.store(false, Relaxed);
    }

    fn reset_state() {
        clean_file();
        put(&defaults());
    }

    fn at(id: &str) -> usize {
        ROWS.iter().position(|row| row.id == id).unwrap_or_else(|| panic!("row {id}"))
    }

    #[test]
    fn rows_are_29_with_road_and_every_part_has_its_rows() {
        assert_eq!(ROWS.len(), 29);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Main).count(), 1);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Detail).count(), 8);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Light).count(), 9);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Colour).count(), 6);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Calm).count(), 3);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Glass).count(), 1);
        assert_eq!(ROWS.iter().filter(|row| row.part == Part::Road).count(), 1);
        assert_eq!(at("candyfx.sun_map"), 27);
        assert_eq!(at("candyfx.road"), ROWS.len() - 1);
        for removed in ["candyfx.water", "candyfx.glass", "candyfx.paint", "candyfx.paint_rough"] {
            assert!(!ROWS.iter().any(|row| row.id == removed), "{removed} must be gone");
        }
        let mut names: Vec<&str> = ROWS.iter().map(Row::name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ROWS.len());
    }

    #[test]
    fn defaults_are_default_off_with_sun_map_and_road_off() {
        let _guard = lock();
        reset_state();
        assert_eq!(value(at("candyfx.enabled")), 0);
        for id in ["candyfx.sun_map", "candyfx.road"] {
            assert_eq!(value(at(id)), 0, "{id}");
        }
        assert_eq!(fx::DEFAULT[fx::ENABLED], 0.0);
        assert_eq!(fx::DEFAULT[ROAD], 0.0);
        for (i, row) in ROWS.iter().enumerate() {
            assert!(row.steps().contains(&row.default()), "{}", row.id);
            assert_eq!(value(i), row.default(), "{}", row.id);
        }
        clean_file();
    }

    #[test]
    fn missing_file_loads_defaults_and_is_not_created() {
        let _guard = lock();
        reset_state();
        load();
        assert!(!file().exists());
        assert_eq!(value(at("candyfx.enabled")), 0);
        clean_file();
    }

    #[test]
    fn file_keeps_every_value_and_broken_lines_use_defaults() {
        let mut all = defaults();
        for (at, row) in ROWS.iter().enumerate() {
            all[at] = row.to;
        }
        assert_eq!(parse(&text(&all)), all);
        assert_eq!(parse(""), defaults());
        let odd = parse("texture = x\nmicro=900\ndetail_clarity = -7%\ntemperature = 6449 K\nenabled = off ; no");
        let of = |id: &str| odd[at(id)];
        assert_eq!([of("candyfx.texture"), of("candyfx.micro"), of("candyfx.detail_clarity")], [22, 100, -7]);
        assert_eq!([of("candyfx.temperature"), of("candyfx.enabled")], [6400, 0]);
        assert_eq!(parse("road = on\nunknown = 2\n[other]\ntexture = 40"), {
            let mut expected = defaults();
            expected[at("candyfx.road")] = 1;
            expected[at("candyfx.texture")] = 40;
            expected
        });
        assert!(text(&all).contains("; IndicaFX"));
    }

    #[test]
    fn every_row_and_part_is_localized_in_all_nine_languages() {
        for key in ["menu.tab.candyfx", "candyfx.heading", "candyfx.no_room", "candyfx.unread"] {
            assert!(crate::settings::text_in_every_language(key), "{key}");
        }
        for part in ["detail", "light", "colour", "calm", "glass", "road"] {
            for key in [format!("candyfx.part.{part}"), format!("candyfx.part.{part}.help")] {
                assert!(crate::settings::text_in_every_language(&key), "{key}");
            }
        }
        for row in &ROWS {
            assert!(crate::settings::text_in_every_language(row.id), "{}", row.id);
            assert!(crate::settings::text_in_every_language(&format!("{}.help", row.id)), "{}", row.id);
        }
        assert!(crate::settings::text_in_every_language("candyfx.part.road"));
        assert!(crate::settings::text_in_every_language("candyfx.part.road.help"));
    }

    #[test]
    fn change_roundtrips_to_temp_file_and_applies_sun_map_and_road() {
        let _guard = lock();
        reset_state();
        let changes = [
            (at("candyfx.enabled"), 1),
            (at("candyfx.sun_map"), 1),
            (at("candyfx.road"), 1),
        ];
        change(&changes).expect("write");
        assert!(file().is_file());
        let written = fs::read_to_string(file()).expect("read");
        assert!(written.contains("enabled = on"));
        assert!(written.contains("sun_map = on"));
        assert!(written.contains("road = on"));
        for removed in ["water =", "glass =", "paint =", "paint_rough ="] {
            assert!(!written.contains(removed), "removed reflection key written: {removed}");
        }
        for (i, expected) in changes {
            assert_eq!(value(i), expected, "{}", ROWS[i].id);
        }
        assert!(fx::keep_sun_map());
        // load reads back the same values from the isolated file
        put(&defaults());
        assert!(!fx::keep_sun_map());
        load();
        assert_eq!(value(at("candyfx.enabled")), 1);
        assert_eq!(value(at("candyfx.sun_map")), 1);
        assert_eq!(value(at("candyfx.road")), 1);
        assert!(fx::keep_sun_map());
        clean_file();
        reset_state();
    }

    #[test]
    fn legacy_reflection_keys_in_an_existing_file_are_ignored_read_only() {
        let _guard = lock();
        reset_state();
        fs::create_dir_all(file().parent().unwrap()).unwrap();
        fs::write(file(), "[candyfx]\nwater = on\nglass = on\npaint = on\npaint_rough = 60%\nsun_map = on\n").unwrap();
        let before = fs::read_to_string(file()).unwrap();
        load();
        assert_eq!(fs::read_to_string(file()).unwrap(), before, "legacy keys are never rewritten by load");
        assert_eq!(value(at("candyfx.sun_map")), 1);
        assert_eq!(value(at("candyfx.enabled")), 0);
        clean_file();
        reset_state();
    }

    #[test]
    fn reset_defaults_writes_every_row_to_its_default() {
        let _guard = lock();
        reset_state();
        let mut changed = Vec::new();
        for (i, row) in ROWS.iter().enumerate() {
            let target = if row.to != row.default() { row.to } else { row.from };
            changed.push((i, target));
        }
        change(&changed).expect("write non-defaults");
        let reset: Vec<(usize, i16)> = ROWS.iter().enumerate().map(|(i, row)| (i, row.default())).collect();
        change(&reset).expect("reset");
        for (i, row) in ROWS.iter().enumerate() {
            assert_eq!(value(i), row.default(), "{}", row.id);
        }
        let parsed = parse(&fs::read_to_string(file()).expect("read"));
        assert_eq!(parsed, defaults());
        assert!(!fx::keep_sun_map());
        clean_file();
        reset_state();
    }

    #[test]
    fn unread_file_refuses_changes_without_overwriting_values() {
        let _guard = lock();
        reset_state();
        let before = defaults();
        // A directory at the settings path is unreadable as a file and must never be overwritten.
        fs::create_dir_all(file()).expect("dir at path");
        load();
        assert!(UNREAD.load(Relaxed));
        assert_eq!(value(at("candyfx.enabled")), 0);
        assert!(change(&[(at("candyfx.enabled"), 1)]).is_err());
        assert_eq!(value(at("candyfx.enabled")), 0);
        assert_eq!(value(at("candyfx.texture")), before[at("candyfx.texture")]);
        assert!(file().is_dir(), "unread file path left untouched");
        clean_file();
        reset_state();
    }

    #[test]
    fn clamping_and_steps_follow_the_rows() {
        let _guard = lock();
        reset_state();
        let index = at("candyfx.temperature");
        change(&[(index, 6449)]).expect("write");
        assert_eq!(value(index), 6400);
        change(&[(index, 9999)]).expect("write");
        assert_eq!(value(index), 9500);
        let clarity = at("candyfx.clarity");
        change(&[(clarity, 5)]).expect("write");
        assert_eq!(value(clarity), 80);
        assert!(change(&[(ROWS.len(), 0)]).is_err());
        clean_file();
        reset_state();
    }
}
