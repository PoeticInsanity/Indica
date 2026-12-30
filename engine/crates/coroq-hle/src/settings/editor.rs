// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) use super::effects::SCREEN_EFFECTS;
use super::stamps::Stamp;
use super::{
    Opt, Pick,
    apart::Place,
    graphics_live::{Flat, OBJECTS, Shared},
    later,
};
use coroq_game::settings::PlayerOption;
use coroq_gpu::presentation::upscale::sharpen::Sharpener;
use serde_json::{Map, Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant, SystemTime},
};

pub const FORMAT: &str = "coroq-graphics";

fn place() -> &'static Place {
    static PLACE: OnceLock<Place> = OnceLock::new();
    PLACE.get_or_init(|| {
        let asked = std::env::var_os("COROQ_GRAPHICS_FILE").filter(|p| !p.is_empty()).map_or_else(
            || {
                if cfg!(test) {
                    let own = std::env::temp_dir().join(format!("coroq-tests/{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&own);
                    return own.join("graphics.json");
                }
                std::env::var_os("APPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(std::env::temp_dir)
                    .join("Indica/graphics.json")
            },
            PathBuf::from,
        );
        Place::of(asked, "graphics.json")
    })
}

pub fn path() -> &'static Path {
    &place().used
}

pub(super) fn asked() -> &'static Path {
    &place().asked
}

pub(super) fn refused_file() -> Option<&'static Path> {
    place().refused()
}

pub fn replace(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = path.with_extension(format!("{}.{}.tmp", std::process::id(), id));
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&temp)?;
    let result = f.write_all(text.as_ref()).and_then(|_| f.flush());
    drop(f);
    result
        .and_then(|_| rename_over(&temp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
}

pub(super) const EDIT_RETRIES: u32 = 20;
pub(super) const START_RETRIES: u32 = 60;
const PAUSE: Duration = Duration::from_millis(25);

pub(super) fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    patiently(EDIT_RETRIES, || fs::rename(from, to))
}

pub(super) fn once() -> bool {
    static ONCE: OnceLock<bool> = OnceLock::new();
    *ONCE.get_or_init(|| std::env::var("COROQ_SETTINGS_RETRY").is_ok_and(|v| v.trim() == "0"))
}

pub(super) fn patiently<T>(retries: u32, act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    again(if once() { 0 } else { retries }, act, std::thread::sleep)
}

fn refused(e: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(SHARING_VIOLATION)
}

fn again<T>(retries: u32, mut act: impl FnMut() -> io::Result<T>, mut pause: impl FnMut(Duration)) -> io::Result<T> {
    let mut left = retries;
    loop {
        match act() {
            Err(e) if left > 0 && refused(&e) => {
                left -= 1;
                pause(PAUSE);
            }
            done => return done,
        }
    }
}

fn paired_rate() -> bool {
    std::env::var("COROQ_F10_RATE_PAIR").as_deref() != Ok("0")
}

pub(super) fn put(fields: &mut Map<String, Value>, def: &PlayerOption, pick: Pick) -> io::Result<()> {
    let choice = pick.map(|i| def.choices[i].text);
    let value = |s: Option<&str>| s.map_or(Value::Null, |s| json!(s));
    match def.key {
        "frame_rate" if paired_rate() => {
            let (cap, delegated) = match choice {
                None => (30, None),
                Some(rate @ ("30" | "40" | "60")) => (30, Some(rate)),
                Some("unlocked") => (0, None),
                _ => (
                    def.choices[pick.expect("selected frame rate")].value as u32,
                    None,
                ),
            };
            let title = block(fields, "title_settings")?;
            if let Some(rate) = delegated {
                title.insert("frame_rate".into(), json!(rate));
            } else {
                title.remove("frame_rate");
            }
            fields.insert("frame_rate_cap".into(), json!(cap));
        }
        "frame_rate" => {
            fields.insert(
                "frame_rate_cap".into(),
                pick.map_or(Value::Null, |i| {
                    json!(if choice == Some("unlocked") {
                        0
                    } else {
                        def.choices[i].value as u32
                    })
                }),
            );
        }
        "upscaler_mode" => {
            fields.insert("dlss_mode".into(), choice.map_or(Value::Null, |s| json!(s.replace(' ', "_"))));
        }
        "render_scale" => {
            fields.insert(
                "render_scale".into(),
                pick.map_or(Value::Null, |i| json!((def.choices[i].value * 100.0).round() as u32)),
            );
        }
        "upscaler_sharpening" => {
            let strength = pick.map_or(Value::Null, |i| json!(def.choices[i].value));
            let upscaler = fields.get("upscaler").and_then(Value::as_str).map(str::to_owned);
            if let Some(upscaler) = upscaler.filter(|u| SHARPENED.contains(&u.as_str())) {
                fields.insert(kept_sharpen_key(&upscaler), strength.clone());
            }
            fields.insert("sharpen".into(), strength);
        }
        "texture_detail" => {
            let levels = pick.map_or(Value::Null, |i| json!(def.choices[i].value as u32));
            fields.insert(def.key.into(), levels);
        }
        "draw_distance" | "crowd_density" | "traffic_density" => {
            let percent = pick.map_or(Value::Null, |i| json!((def.choices[i].value * 100.0).round() as u32));
            fields.insert(def.key.into(), percent);
        }
        "frame_generation" => {
            fields.insert("frame_generation".into(), value(choice));
            match choice.and_then(|s| s.strip_suffix('x')).and_then(|s| s.parse::<u32>().ok()) {
                Some(n) => {
                    fields.insert("frame_generation_multiplier".into(), json!(n));
                }
                None if choice == Some("dynamic") => {
                    fields.remove("frame_generation_multiplier");
                }
                None => {}
            }
        }
        "upscaler" | "reflex" | "frame_generator" => {
            fields.insert(def.key.into(), value(choice));
        }
        key => {
            block(fields, "title_settings")?.insert(key.into(), json!(choice.unwrap_or("default")));
        }
    }
    Ok(())
}

pub(super) const SHARPENED: [&str; 3] = ["dlss", "fsr", "xess"];

pub(super) fn kept_sharpen_key(upscaler: &str) -> String {
    format!("sharpen_{upscaler}")
}

pub(super) fn remembered_sharpen(fields: &Map<String, Value>, upscaler: &str) -> Option<Option<f64>> {
    let kept = fields.get(&kept_sharpen_key(upscaler))?;
    if kept.is_null() { Some(None) } else { kept.as_f64().map(Some) }
}

static SHARED: Mutex<Shared<Value>> = Mutex::new(Shared::new());

pub(super) fn shared() -> MutexGuard<'static, Shared<Value>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

static DATE: Stamp = Stamp::of(|| fs::metadata(path()).and_then(|m| m.modified()).ok());

pub(super) fn stamp() -> Option<SystemTime> {
    DATE.now()
}

pub(super) fn last_stamp() -> Option<SystemTime> {
    DATE.last()
}

pub(super) fn flat(fields: &Map<String, Value>) -> Flat<Value> {
    let mut flat = Flat::new();
    for (key, value) in fields {
        match value {
            Value::Object(object) if OBJECTS.contains(&key.as_str()) => {
                for (field, v) in object {
                    flat.insert(format!("{key}.{field}"), v.clone());
                }
            }
            _ => {
                flat.insert(key.clone(), value.clone());
            }
        }
    }
    flat
}

pub(super) fn initial_fields(opts: &[Opt]) -> io::Result<Map<String, Value>> {
    let mut fields = Map::new();
    fields.insert("format".into(), json!(FORMAT));
    fields.insert("version".into(), json!(1));
    for o in opts.iter().filter(|o| {
        !o.def.target.writes_guest_block() || o.def.key == "frame_rate" || o.wanted.is_some()
    }) {
        if o.def.key == "frame_rate" && o.wanted.is_none() && paired_rate() {
            fields.insert("frame_rate_cap".into(), json!(0));
        } else {
            put(&mut fields, o.def, o.wanted)?;
        }
    }
    Ok(fields)
}

pub fn edit(opts: &[Opt], change: impl FnOnce(&mut Map<String, Value>) -> io::Result<()>) -> io::Result<()> {
    let lock = super::write_lock::for_a_choice(path());
    let fields = edit_as(lock.is_some(), || initial_fields(opts), change)?;
    super::switches::adopt(&fields);
    Ok(())
}

pub(super) fn write_waiting(start: Option<Map<String, Value>>) -> io::Result<()> {
    edit_as(true, || start.map_or_else(|| initial_fields(&[]), Ok), |_| Ok(())).map(drop)
}

fn edit_as(
    held: bool,
    start: impl FnOnce() -> io::Result<Map<String, Value>>,
    change: impl FnOnce(&mut Map<String, Value>) -> io::Result<()>,
) -> io::Result<Map<String, Value>> {
    let path = path();
    let mut seen = stamp();
    let mut started = None;
    let mut fields = match patiently(EDIT_RETRIES, || fs::read_to_string(path)) {
        Ok(t) => {
            let mut fields = serde_json::from_str::<Map<String, Value>>(t.trim_start_matches('\u{feff}'))?;
            if !fields.get("format").and_then(Value::as_str).is_some_and(|f| f == FORMAT)
                || fields.get("version").is_some_and(|v| v.as_u64() != Some(1))
            {
                return Err(io::Error::other("Unsupported graphics.json format or version"));
            }
            super::moved::into_place(&mut fields);
            fields
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => started.insert(start()?).clone(),
        Err(e) => return Err(e),
    };
    let waiting = later::graphics_over(&mut fields)?;
    let before = flat(&fields);
    change(&mut fields)?;
    super::moved::box_written(&mut fields);
    let read = started.is_none().then_some(&before);
    if held {
        fields.insert("updated_by".into(), json!("overlay"));
        fields.insert("updated_at".into(), json!(now_utc()));
        replace(path, &(serde_json::to_string_pretty(&fields)? + "\n"))?;
        later::graphics_written(&waiting);
        seen = stamp();
        shared().edited(Instant::now(), seen, read, &flat(&fields));
    } else {
        shared().edited(Instant::now(), seen, read, &flat(&fields));
        later::keep_graphics(&before, &flat(&fields), started);
    }
    Ok(fields)
}

pub(super) fn block<'a>(fields: &'a mut Map<String, Value>, name: &str) -> io::Result<&'a mut Map<String, Value>> {
    let block = fields.entry(name).or_insert_with(|| json!({}));
    if block.is_null() {
        *block = json!({});
    }
    block.as_object_mut().ok_or_else(|| io::Error::other(format!("Invalid {name} object")))
}

pub(super) fn display_field(opts: &[Opt], key: &str, value: Value) -> io::Result<()> {
    edit(opts, |f| put_display(f, key, value))
}

pub(super) fn put_display(fields: &mut Map<String, Value>, key: &str, value: Value) -> io::Result<()> {
    block(fields, "display")?.insert(key.into(), value);
    Ok(())
}

pub(super) fn hdr_field(mode: coroq_gpu::presentation::hdr::Mode) -> (&'static str, Value) {
    ("hdr", json!(mode.word()))
}

pub(super) fn hdr_peak_field(nits: u32) -> (&'static str, Value) {
    ("hdr_peak", json!(nits))
}

pub(super) fn hdr_paper_white_field(nits: u32) -> (&'static str, Value) {
    ("hdr_paper_white", json!(nits))
}

pub(super) fn hdr_black_field(units: u32) -> (&'static str, Value) {
    ("hdr_black", json!(units))
}

pub(super) fn color_filter_field(percent: u32) -> (&'static str, Value) {
    ("color_filter", json!(percent))
}

pub(super) fn hdr_look_field(look: coroq_gpu::presentation::hdr::Look) -> (&'static str, Value) {
    ("hdr_look", json!(look.word()))
}

pub(super) const ANTI_LAG: &str = "anti_lag";

pub(super) const VENDOR_LATENCY: &str = "vendor_latency";

pub(super) const CAP_FRAMES: &str = "frame_rate_cap_frames";

pub(super) const CAP_FRAMES_WORDS: [&str; 2] = ["displayed", "rendered"];

pub(super) const BACKGROUND_CAP: &str = "background_frame_cap";

pub(super) const BACKGROUND_CAPS: [u32; 3] = [0, 30, 60];

pub(super) fn background_cap_of(v: &Value) -> Option<u32> {
    match v {
        Value::Null => Some(0),
        v => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| BACKGROUND_CAPS.contains(n)),
    }
}

pub(super) const FIRST_PERSON: &str = "first_person";
pub(super) const FIRST_PERSON_FOV: &str = "first_person_fov";

pub(super) fn first_person(opts: &[Opt], on: bool) -> io::Result<()> {
    switch(opts, FIRST_PERSON, if on { json!(true) } else { Value::Null })
}

pub(super) const RAIN_FIX: &str = "rain_fix";

pub(super) const FRAME_PACING: &str = "frame_pacing";

pub(super) fn first_person_fov_of(v: &Value) -> Option<u32> {
    match v {
        Value::Null => Some(0),
        v => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| crate::first_person::FIELDS_OF_VIEW.contains(n)),
    }
}

pub(super) const FOV_ON_FOOT: &str = "fov_on_foot";
pub(super) const FOV_VEHICLE: &str = "fov_vehicle";

pub(super) fn camera_fov_of(v: &Value) -> Option<u32> {
    match v {
        Value::Null => Some(0),
        v => v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| crate::camera_fov::FIELDS_OF_VIEW.contains(n)),
    }
}

pub(super) const FRAME_RATE_VRR: &str = "frame_rate_vrr";

pub(super) const FG_AUTO: &str = "frame_generation_auto";

pub(super) const DLSS_RR: &str = "dlss_rr";

pub(super) const FSR_RR: &str = "fsr_rr";

pub(super) const FRAME_WARP: &str = "frame_warp";
pub(super) const FRAME_WARP_REACH: &str = "frame_warp_reach";
pub(super) const FRAME_WARP_EDGES: &str = "frame_warp_edges";

pub(super) fn frame_warp_field(on: bool) -> (&'static str, Value) {
    (FRAME_WARP, json!(on))
}

pub(super) fn frame_warp_reach_field(tenths: u32) -> (&'static str, Value) {
    (FRAME_WARP_REACH, json!(tenths))
}

pub(super) fn frame_warp_edges_field(edges: crate::framewarp::Edges) -> (&'static str, Value) {
    (FRAME_WARP_EDGES, json!(edges.word()))
}

pub(super) const ANISOTROPY: &str = "anisotropic_filtering";

pub(super) const TEXTURE_SHARPNESS: &str = "texture_sharpness";

pub(super) const DLSS_SHARPENER: &str = "dlss_sharpener";

pub(super) fn dlss_sharpener_field(sharpener: Sharpener) -> (&'static str, Value) {
    (DLSS_SHARPENER, json!(sharpener.word()))
}

pub fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    iso8601(secs)
}

pub fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

pub(super) const PRESETS: [&str; 6] = ["default", "recommended", "j", "k", "l", "m"];

pub(super) fn limit_mib(v: &Value) -> Option<u64> {
    use coroq_gpu::memory::card_budget::limits;
    v.as_u64().filter(|&n| limits::accepts(n, *limits::WIDE))
}

pub(super) const ALIAS_SHARES: [&str; 3] = ["auto", "on", "off"];
pub(super) const RT_OFF_LIGHTS: [&str; 2] = ["uniform", "off"];

pub(super) const PRIORITIES: [&str; 2] = crate::modules::system::priority::WORDS;
pub(super) const PLACEMENTS: [&str; 5] = crate::modules::system::placement::WORDS;
pub(super) const ECORES: [&str; 3] = coroq_gpu::platform::processors::BACKGROUND_WORDS;
pub(super) const WORKERS: [u64; 4] = [0, 1, 2, 4];

fn word_at(fields: &Map<String, Value>, key: &str, list: &[&str]) -> usize {
    fields
        .get(key)
        .and_then(Value::as_str)
        .and_then(|w| list.iter().position(|p| w.trim().eq_ignore_ascii_case(p)))
        .unwrap_or(0)
}

pub(super) fn priority_of(fields: &Map<String, Value>) -> usize {
    word_at(fields, "process_priority", &PRIORITIES)
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Launch {
    pub preset: usize,
    pub limit: u64,
    pub console: usize,
    pub alias_share: usize,
    pub texture_budget: coroq_gpu::memory::pager::texture_budget::Mode,
    pub fg_route: bool,
    pub xefg_mfg: bool,
    pub rt_off: bool,
    pub light_off: bool,
    pub effects_off: [bool; SCREEN_EFFECTS.len()],
    pub mfg_unlocker: bool,
    pub placement: usize,
    pub ecores: usize,
    pub workers: usize,
    pub keep_awake_off: bool,
    pub vendor_latency: bool,
    pub switches: super::switches::Picks,
}
pub(super) const CONSOLES: [Option<&str>; 3] = [None, Some("series-x"), Some("series-s")];
impl Launch {
    pub fn series_s(&self) -> bool {
        use coroq_gpu::device::console::{self, Console};
        let asked = CONSOLES[self.console].filter(|_| !CONSOLE_FIXED.load(std::sync::atomic::Ordering::Relaxed));
        asked.map_or_else(|| console::current() == Console::SeriesS, |asked| asked == "series-s")
    }
}
pub(super) static CONSOLE_FIXED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static START: OnceLock<Launch> = OnceLock::new();
pub(super) fn startup() -> Launch {
    let start = START.get().copied().unwrap_or_else(|| launch_of(&Map::new()));
    Launch { console: 0, switches: super::switches::in_force(start.switches), ..start }
}
pub(super) fn observe(fields: &Map<String, Value>) {
    let _ = START.set(launch_of(fields));
}

pub(super) fn launch_of(fields: &Map<String, Value>) -> Launch {
    Launch {
        console: CONSOLES
            .iter()
            .position(|v| *v == fields.get("console_request").and_then(Value::as_str))
            .unwrap_or(0),
        preset: fields
            .get("dlss_preset")
            .and_then(Value::as_str)
            .and_then(|s| PRESETS.iter().position(|p| s.eq_ignore_ascii_case(p)))
            .unwrap_or(0),
        limit: fields
            .get("vram_limit_mb")
            .and_then(limit_mib)
            .unwrap_or_default(),
        texture_budget: fields.get("texture_budget").and_then(Value::as_str)
            .map(coroq_gpu::memory::pager::texture_budget::Mode::parse).unwrap_or_default(),
        alias_share: fields
            .get("alias_share")
            .and_then(Value::as_str)
            .and_then(|s| ALIAS_SHARES.iter().position(|p| s.trim().eq_ignore_ascii_case(p)))
            .unwrap_or(0),
        fg_route: fields
            .get("dlss_fg_rtx2030")
            .and_then(Value::as_bool)
            .unwrap_or_else(coroq_gpu::presentation::framegen::unlocker::route_default),
        xefg_mfg: fields.get("xefg_mfg").and_then(Value::as_bool) == Some(true),
        rt_off: fields
            .get("ray_tracing_mode")
            .and_then(Value::as_str)
            .is_some_and(|w| w.trim().eq_ignore_ascii_case("off")),
        light_off: fields
            .get("rt_off_light")
            .and_then(Value::as_str)
            .is_some_and(|w| w.trim().eq_ignore_ascii_case("off")),
        effects_off: SCREEN_EFFECTS
            .map(|(key, _)| fields.get(key).and_then(Value::as_bool) == Some(false)),
        mfg_unlocker: fields.get("mfg_unlocker").and_then(Value::as_bool) == Some(true),
        placement: word_at(fields, "cpu_placement", &PLACEMENTS),
        ecores: word_at(fields, "efficient_cores", &ECORES),
        workers: fields
            .get("pipeline_workers")
            .and_then(Value::as_u64)
            .and_then(|n| WORKERS.iter().position(|w| *w == n))
            .unwrap_or(0),
        keep_awake_off: fields.get("keep_awake").and_then(Value::as_bool) == Some(false),
        vendor_latency: fields.get(VENDOR_LATENCY).and_then(Value::as_bool) == Some(true),
        switches: super::switches::in_effect(fields),
    }
}

pub(super) fn switch(opts: &[Opt], key: &str, value: Value) -> io::Result<()> {
    edit(opts, |f| {
        if value.is_null() {
            f.remove(key);
        } else {
            f.insert(key.into(), value);
        }
        Ok(())
    })
}
