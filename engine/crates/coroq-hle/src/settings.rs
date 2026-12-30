// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// IndicaFX and CandyBody integration adapted from Candy v1.5.1 source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852 (archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy credits its
// Candy-LARP build, larp-more-better v0.8.1 and Beer by Foxhound via larp-more-better.

pub(crate) mod addons;
mod advised;
mod apart;
pub(crate) mod bindings;
mod applied;
mod block_words;
mod capabilities;
#[cfg(test)]
mod contract_tests;
mod driver_cache;
mod editor;
mod effects;
mod ffx_gi;
mod file;
mod graphics;
mod graphics_live;
mod hdr_refresh;
mod lang;
mod later;
pub mod levels;
mod locale;
mod measured;
mod menu;
mod achievements_view;
mod achievement_notice;
mod moved;
pub(crate) mod notice;
mod offered;
pub(crate) mod padmap;
pub(crate) mod profile;
pub(crate) mod profile_text;
mod quality_change;
mod retail_caps;
pub use retail_caps::{hold_async_compute_off, take_async_compute};
mod stamps;
mod switches;
mod title_menu;
pub mod trees;
mod window_place;
mod world_lod;
mod write_lock;

static MFG_DRIVER: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| std::env::var_os("COROQ_MFG_DRIVER").is_none_or(|v| v != "0"));

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use coroq_game::hooks::GuestSettingsManager;
use coroq_game::settings::{
    Kind, LEGACY_UI_AT, LEGACY_UI_SIZE_AT, PLAYER_OPTIONS, PlayerOption, SETTINGS_BLOCK_LEN,
    TakesEffect, Target, pack_size, unpack_size,
};

pub use editor::path as graphics_file;
pub(crate) use editor::replace as replace_file;
pub(crate) fn read_patiently(path: &std::path::Path) -> std::io::Result<String> {
    editor::patiently(editor::START_RETRIES, || std::fs::read_to_string(path))
}
pub use effects::{arm_camera_vignette, camera_vignette_off, effects_live};
pub use ffx_gi::fixed_ultra_gi;
pub use graphics::{
    DlssFgAtStart, configure_display, dlss_fg_at_start, frame_warp_at_start, more_than_2x_at_start, ray_tracing_ahead,
    read_route_setting, read_start_settings, select_console, try_other_screen, xess_at_start,
};
pub(crate) use menu::{CYCLE, PANEL, dlss5_key, poll, search_typing};
pub use menu::{
    BACK, CHANGES, CLEAR, CLOSE, CONFIRM, DEFAULT, DOWN, FIND, FIRST, LAST, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, SEE, TOGGLE, UP, input,
};
#[cfg(feature = "overlay-shot")]
pub use coroq_gpu::overlay::menu::cut_texts as cut_now;
#[cfg(feature = "overlay-shot")]
pub use menu::{PANEL_KEYS, cut_texts, show_card, show_extra_image, show_own, show_pad, show_row, show_sound, show_truekeys, type_text};
pub use quality_change::quality_reset;
pub use switches::export as export_switches;
pub(crate) use window_place::{find_window_place, keep_window_place};

fn alert_texts() {
    use coroq_gpu::overlay::advisor::{self, Advice};
    use coroq_gpu::overlay::limiter::Limit;
    let texts = |text: &dyn Fn(lang::Lang) -> String| lang::Lang::ALL.iter().map(|&l| (l.code().to_owned(), text(l))).collect();
    for advice in Advice::ALL {
        advisor::set_texts(advice, texts(&|l| advice_text(l, advice.key())));
    }
    for limit in Limit::ALL {
        advisor::set_limit_texts(limit, texts(&|l| locale::text(l, &format!("sign.limit.{}", limit.index())).to_owned()));
    }
}

fn advice_text(lang: lang::Lang, key: &str) -> String {
    let action = locale::format(locale::text(lang, &format!("{key}.do")), &[locale::text(lang, "ui.texture")]);
    format!("{}\n{action}", locale::text(lang, key))
}

pub fn graphics_folder() -> PathBuf {
    editor::asked().parent().map(Path::to_path_buf).unwrap_or_default()
}

#[cfg(test)]
pub(crate) fn text_in_every_language(key: &str) -> bool {
    lang::Lang::ALL.iter().all(|&l| locale::get(l, key).is_some_and(|text| !text.is_empty()))
}

type Pick = Option<usize>;

#[derive(Clone)]
struct Opt {
    def: &'static PlayerOption,
    wanted: Pick,
    running: Pick,
    queued: Option<Pick>,
    title: Option<f64>,
    env: Option<(String, f64)>,
}

impl Opt {
    fn value(&self) -> Option<f64> {
        self.written().or(self.title)
    }

    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
    }

    fn guest_paced_rate(&self) -> Option<u32> {
        if self.def.key != "frame_rate" {
            return None;
        }
        match self.written().or(self.title)? {
            1000.0 if self.env.is_none() => None,
            v if coroq_gpu::submission::frame::held_by_us(v).is_some() => None,
            v if (1.0..1000.0).contains(&v) => Some(v.round() as u32),
            _ => None,
        }
    }

    fn take_queued(&mut self, set_rate: impl FnOnce(Option<f64>, bool)) -> Option<Pick> {
        let pick = self.queued.take()?;
        self.running = pick;
        if self.def.key == "frame_rate" {
            set_rate(self.written(), self.env.is_some());
        }
        Some(pick)
    }

    fn apply_clock_cap(&self) {
        if self.def.key == "frame_rate" {
            coroq_gpu::submission::frame::set_rate(self.written(), self.env.is_some());
        }
    }

    fn when(&self, live: bool) -> TakesEffect {
        match self.def.when {
            TakesEffect::Now | TakesEffect::Reset if !live && self.def.target.writes_guest_block() => {
                TakesEffect::Start("no hook of the condition of the settings manager's update")
            }
            TakesEffect::Now | TakesEffect::Reset if self.def.target.writes_guest_block() && rt_held(self.def.key) => {
                TakesEffect::Start("the title's ray-tracing settings change at a start")
            }
            TakesEffect::Now | TakesEffect::Reset if quality_held(self.def.key) => {
                TakesEffect::Start(
                    "lighting and its dependent resources are created together at startup",
                )
            }
            TakesEffect::Reset
                if (levels::held_here(self.def.key)
                    || matches!(self.def.target, Target::Upscaler | Target::UpscalerScale | Target::RenderScale))
                    && !coroq_gpu::presentation::upscale::dlss::live() =>
            {
                TakesEffect::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            _ if matches!(self.def.target, Target::FrameGeneration | Target::FrameGenerator)
                && coroq_gpu::presentation::upscale::dlss::native_at_start() =>
            {
                TakesEffect::Start("the upscaler was off at the start: frame generation then runs with DLSS Quality, set up at the start")
            }
            _ if self.def.target == Target::FrameGenerator
                && self
                    .wanted
                    .map_or_else(menu::model::auto_takes_xess, |k| self.def.choices[k].text == "xess")
                    != coroq_gpu::presentation::framegen::xefg::asked() =>
            {
                TakesEffect::Start("XeSS frame generation owns the swap chain from the start")
            }
            _ if self.def.target == Target::FrameGenerator
                && self.wanted.is_some_and(|k| self.def.choices[k].text == "dlss")
                && coroq_gpu::presentation::framegen::unlocker::route_on_demand() =>
            {
                TakesEffect::Start("DLSS frame generation on an RTX 20 or 30 is loaded before the device, at the start")
            }
            w => w,
        }
    }

    fn waits_for_launch(&self, live: bool) -> bool {
        use coroq_gpu::presentation::framegen::{dlssfg, swap_maker, unlocker, xefg};
        waits_for_launch_of(self.when(live), self.wanted != self.running, || {
            self.def.target == Target::FrameGenerator
                && dlssfg::requested()
                && match self.wanted.map(|k| self.def.choices[k].text) {
                    Some("xess") => swap_maker::waits_for_xess(),
                    Some("dlss") => unlocker::route_on_demand(),
                    None => menu::model::auto_takes_xess() && !xefg::asked(),
                    _ => false,
                }
        })
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = advised::left_alone(self.def.target) => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    fn number(&self, v: f64) -> String {
        choice_text(self.def, v)
    }
}

fn waits_for_launch_of(when: TakesEffect, changed: bool, generator_waits: impl FnOnce() -> bool) -> bool {
    matches!(when, TakesEffect::Start(_)) && (changed || generator_waits())
}

fn choice_text(def: &PlayerOption, v: f64) -> String {
    if let Some(c) = def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
        return c.text.to_owned();
    }
    if let Target::OutputSize { .. } = def.target {
        let (w, h) = unpack_size(v);
        return format!("{w}x{h}");
    }
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn percent(part: Option<f64>) -> String {
    format!("{}%", (part.unwrap_or(1.0) * 100.0).round() as u32)
}

struct TitleOwn {
    console: &'static str,
    values: Vec<(&'static str, String)>,
}

static TITLE_OWN: std::sync::OnceLock<TitleOwn> = std::sync::OnceLock::new();

fn title_own() -> serde_json::Value {
    title_own_of(TITLE_OWN.get())
}

fn title_own_of(own: Option<&TitleOwn>) -> serde_json::Value {
    let Some(own) = own else { return serde_json::Value::Null };
    let values: serde_json::Map<String, serde_json::Value> =
        own.values.iter().map(|(key, text)| ((*key).to_owned(), serde_json::Value::from(text.as_str()))).collect();
    serde_json::json!({ "console": own.console, "values": values })
}

struct State {
    opts: Vec<Opt>,
    menu: menu::Menu,
    manager: Option<&'static GuestSettingsManager>,
    live: bool,
    applied: bool,
    lod_put: Option<u32>,
    title_menu: title_menu::TitleMenu,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static QUEUED: AtomicBool = AtomicBool::new(false);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn keep_choices_for_next_start() {
    keep_menu_choices();
    later::at_end(write_lock::WAIT);
}

fn keep_menu_choices() {
    use std::sync::TryLockError;
    use std::time::{Duration, Instant};
    const MOST: Duration = Duration::from_millis(500);
    let until = Instant::now() + MOST;
    let mut guard = loop {
        match STATE.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock) => {
                tracing::warn!("settings menu: busy for {} ms as the game ends: a choice held in it may be lost", MOST.as_millis());
                return;
            }
        }
    };
    if let Some(s) = guard.as_mut() {
        menu::keep_for_next_start(s);
    }
}

fn parse(s: &PlayerOption, value: &str) -> Option<Pick> {
    parse_with(s, value, frame_rate_20_offered())
}

fn parse_with(s: &PlayerOption, value: &str, offered: bool) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    let kept = |i: &usize| !withdrawn(s, s.choices[*i].value, offered);
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(value))
        .filter(kept)
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .filter(kept)
        .map(Some)
}

fn upscaler_scale(s: &PlayerOption, text: &str) -> Option<f64> {
    let mode = text.trim().replace('_', " ");
    let named = s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(&mode)).map(|c| c.value);
    named.or_else(|| mode.parse::<f64>().ok().filter(|v| (0.33..=1.0).contains(v)))
}

fn env(s: &PlayerOption) -> Option<(String, f64)> {
    let var = s.env?;
    let text = std::env::var(var).ok()?;
    let value = match s.target {
        Target::UpscalerScale => upscaler_scale(s, &text),
        Target::RenderScale => s.choices.iter().find(|c| c.text == text.trim()).map(|c| c.value),
        Target::Field { kind: Kind::Bool, .. } if s.key == "motion_blur" => {
            effects::motion_blur_value(&text)
        }
        Target::Field { .. } => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|r| (1..=1000).contains(r) && !withdrawn(s, f64::from(*r), frame_rate_20_offered()))
            .map(f64::from),
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        Target::Reflex => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            "5" => Some(4.0),
            "6" => Some(5.0),
            "8" => Some(7.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::OutputSize { .. } => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        Target::TextureDetail => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        Target::DrawDistance | Target::CrowdDensity | Target::TrafficDensity => {
            let t = text.trim();
            let percent = t.strip_suffix('%').unwrap_or(t).trim().parse::<u32>().ok();
            s.choices.iter().find(|c| percent == Some((c.value * 100.0).round() as u32)).map(|c| c.value)
        }
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

fn unchosen_scale() -> f64 {
    let older = std::env::var("COROQ_UPSCALER_DEFAULT").is_ok_and(|v| v.trim() == "0");
    if older { 0.5 } else { advised::scale() }
}

fn ours(target: Target, value: Option<f64>) {
    use coroq_gpu::presentation::{low_latency, reflex::Mode};
    match target {
        Target::Reflex => low_latency::set_level(match value {
            Some(0.0) => Mode::Off,
            Some(2.0) => Mode::Boost,
            _ => Mode::On,
        }),
        Target::FrameGeneration => {
            coroq_gpu::presentation::framegen::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => coroq_gpu::presentation::upscale::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => coroq_gpu::presentation::upscale::dlss::ask_scale(value.unwrap_or_else(unchosen_scale)),
        Target::RenderScale => coroq_gpu::presentation::upscale::dlss::ask_custom(value.unwrap_or(0.75)),
        Target::Sharpening => coroq_gpu::presentation::upscale::sharpen::ask(value.unwrap_or(0.0)),
        Target::FrameGenerator if value == Some(3.0) => coroq_gpu::presentation::framegen::xefg::choose(true),
        Target::FrameGenerator => {
            coroq_gpu::presentation::framegen::xefg::choose(false);
            coroq_gpu::presentation::framegen::dlssfg::ask_generator(value.map(|v| v as u32));
        }
        Target::TextureDetail => coroq_gpu::memory::card_budget::ask_texture_detail(value.map(|v| v as u32)),
        Target::CrowdDensity => crate::population::set(crate::population::Group::Crowd, value),
        Target::TrafficDensity => crate::population::set(crate::population::Group::Traffic, value),
        Target::DrawDistance | Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

fn first(def: &'static PlayerOption) -> Opt {
    Opt {
        def,
        wanted: if def.key == "frame_rate" { parse(def, "unlocked").flatten() } else { None },
        running: None,
        queued: None,
        title: None,
        env: env(def),
    }
}

fn put_in_force(opts: &mut [Opt]) {
    for o in opts {
        o.running = o.wanted;
        o.apply_clock_cap();
        ours(o.def.target, o.written());
        if o.def.key == levels::TRANSFER_QUEUES.key() {
            coroq_gpu::send_by_plain_copies(o.written() == Some(0.0));
        }
        if o.def.target == Target::TextureDetail
            && o.env.is_none()
            && let Some(large_too) = advised::full_textures()
        {
            coroq_gpu::memory::card_budget::full_textures_only_advised(large_too);
        }
    }
}

fn save(path: &Path, text: &str) -> std::io::Result<()> {
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    editor::rename_over(&new, path)
}

pub fn report_switches() {
    apart::log_opened();
    switches::report();
}

pub fn write_capabilities() {
    capabilities::write_now();
}

pub fn capabilities_path() -> PathBuf {
    capabilities::path()
}

pub fn watch_driver_cache(into: Option<PathBuf>, precompile: bool) {
    driver_cache::start(into, precompile);
}

pub fn driver_cache_last_check() {
    driver_cache::finish();
}

pub fn load(path: PathBuf) {
    quality_change::start();
    alert_texts();
    tracing::info!(
        "overlay COROQ_F9_SIMPLE_CLOSE={} COROQ_F9_BAND={}",
        u8::from(profile_text::simple_close_enabled()),
        u8::from(profile_text::band_enabled()),
    );
    let text = match std::fs::read(&path) {
        Ok(bytes) => {
            let (text, replaced) = file::decode(&bytes);
            if replaced {
                tracing::warn!(
                    "settings: {} holds bytes that are not text (a code page's letters): read with them replaced",
                    path.display()
                );
            }
            text
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = PLAYER_OPTIONS
        .iter()
        .map(first)
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        let Some((key, value)) = moved::line(&file, e.key, e.value) else { continue };
        let Some(o) = opts.iter_mut().find(|o| o.def.key == key) else {
            if graphics_live::retired_option(e.key) {
                continue;
            }
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        match parse(o.def, value) {
            Some(pick) => o.wanted = pick,
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    graphics::load(&mut opts);
    crate::body_shape::load();
    crate::candyfx::load();
    put_in_force(&mut opts);
    coroq_gpu::presentation::framegen::swap_maker::decide();
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.len(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        let given = match (&o.env, o.running) {
            (Some((_, v)), _) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            (None, Some(i)) => format!("{} from {}", o.def.choices[i].text, path.display()),
            (None, None) => match screen_fit(o) {
                Some((v, [w, h])) => format!(
                    "none chosen: {} where the title starts with it, the screen's ({w}x{h}), else the title's own",
                    o.number(v)
                ),
                None => "the title's own, its saved setting".to_owned(),
            },
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        opts,
        menu: menu::Menu::new(),
        manager: None,
        live: false,
        applied: false,
        lod_put: None,
        title_menu: title_menu::TitleMenu::default(),
    });
    coroq_gpu::memory::card_budget::observed::observe_settings(editor::path(), vram_choices);
    crate::modules::online::xstore::dlc_at_start();
    coroq_gpu::overlay::set_extra_image(menu::extra_image);
    capabilities::start();
    notice::start();
    achievement_notice::start();
    coroq_gpu::raytracing::structures::when_the_setup_fails(tell_failed_rays);
}

const VRAM_KEYS: [&str; 6] = [
    "upscaler",
    "frame_generation",
    "frame_generator",
    "texture_detail",
    "bvh_quality",
    "vehicle_texture_quality",
];

fn vram_choices() -> Option<Vec<(&'static str, String)>> {
    let lock = STATE.try_lock().ok()?;
    let state = lock.as_ref()?;
    Some(
        state
            .opts
            .iter()
            .filter(|o| VRAM_KEYS.contains(&o.def.key))
            .filter_map(|o| Some((o.def.key, o.number(o.written()?))))
            .collect(),
    )
}

pub fn hooked(manager: &'static GuestSettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        coroq_gpu::on_report(count::report);
    }
}

pub fn asked_each_frame() -> bool {
    state().as_ref().is_some_and(|s| s.manager.is_some() && s.live)
}

pub fn world_lod_at(address: usize) {
    world_lod::at(address);
}

const LOD_SCALE: &str = "lod_scale";

pub fn title_reserves_fill(percent: u32) {
    coroq_gpu::memory::pager::lod_yield::reserves_fill(percent);
}

pub fn world_asked_farther() -> Option<f64> {
    let guard = state();
    let opts = &guard.as_ref()?.opts;
    world_lod::farther(opts.iter().find(|o| o.def.key == LOD_SCALE)?.written(), draw_part(opts))
}

pub fn world_clock_placed() {
    trees::clock_placed();
}

pub fn world_clock(now: i64) {
    if !trees::due(now) {
        return;
    }
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if !s.applied || !trees::given() || !s.live {
        return;
    }
    let mut queued = Vec::new();
    for o in &mut s.opts {
        if !trees::late(o.def.key) || !retail_caps::key_lifted(o.def.key) {
            continue;
        }
        let Some(v) = o.written() else { continue };
        if o.title == Some(v) {
            continue;
        }
        if o.queued.is_none() {
            o.queued = Some(o.running);
        }
        queued.push(format!("{}={}", o.def.key, o.number(v)));
    }
    if queued.is_empty() {
        tracing::info!("trees: the world runs; no tree option of ours differs from the title's");
        return;
    }
    QUEUED.store(true, Ordering::Release);
    tracing::info!(
        "trees: the world runs; given now to the title's settings manager, as a change made in play: {} ({}=0: in the \
         first apply)",
        queued.join(", "),
        trees::AFTER_WORLD_SWITCH
    );
}

fn draw_part(opts: &[Opt]) -> Option<f64> {
    opts.iter().find(|o| o.def.target == Target::DrawDistance)?.written()
}

fn draw_distance_live(s: &State) -> bool {
    s.live && world_lod::known()
}

fn draw_distance_changed(s: &mut State) {
    if !draw_distance_live(s) {
        return;
    }
    if let Some(o) = s.opts.iter_mut().find(|o| o.def.key == LOD_SCALE)
        && o.queued.is_none()
    {
        o.queued = Some(o.running);
        QUEUED.store(true, Ordering::Release);
    }
}

#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use coroq_game::hooks::GuestSettingsManager;

    pub(super) static TABLE: OnceLock<&'static GuestSettingsManager> = OnceLock::new();
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(pack_size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::RenderScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::DrawDistance
            | Target::CrowdDensity
            | Target::TrafficDensity => None,
        }
    }
}

pub(crate) fn held_for_upscaler(def: &PlayerOption, v: f64) -> f64 {
    use coroq_gpu::presentation::upscale::{dlss, reset};
    if def.key == ffx_gi::KEY {
        return ffx_gi::ultra_held(v);
    }
    if def.key != "taa" {
        return v;
    }
    temporal_aa(v, reset::title_aa_guard(), || dlss::answers() || dlss::title_aa_asked_now())
}

fn temporal_aa(value: f64, guarded: bool, required: impl FnOnce() -> bool) -> f64 {
    if (guarded && value == 2.0) || (value == 0.0 && (guarded || required())) {
        1.0
    } else {
        value
    }
}

fn tell_scale(def: &PlayerOption, v: f64) {
    if def.key != "scaling_mode" {
        return;
    }
    if let Some(ratio) = def.choices.iter().find(|c| c.value == v).and_then(|c| ratio_of(c.text)) {
        coroq_gpu::presentation::upscale::dlss::set_title_scale(ratio);
    }
}

fn render_scale(def: &PlayerOption, value: Option<f64>) -> Option<(u32, u32)> {
    let v = value?;
    let text = def.choices.iter().find(|c| (c.value - v).abs() < 1e-4)?.text;
    let (n, d) = text.split_once('/')?;
    Some((n.trim().parse().ok()?, d.trim().parse().ok()?))
}

fn ask_own_scale(o: &Opt) {
    if o.def.key == "scaling_mode" {
        coroq_gpu::presentation::upscale::dlss::ask_own_scale(render_scale(o.def, o.written()));
    }
}

fn ratio_of(text: &str) -> Option<f32> {
    let (a, b) = text.split_once('/')?;
    let (a, b) = (a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?);
    (b > 0.0).then_some(a / b)
}

unsafe fn put(block: *mut u8, target: Target, v: f64) {
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = unpack_size(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
            }
            Target::UpscalerScale
            | Target::RenderScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::DrawDistance
            | Target::CrowdDensity
            | Target::TrafficDensity => {}
        }
    }
}

const RT_SHADOWS: [&str; 4] = ["rt_directional_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows"];

const RT_STRUCTURES: &str = "bvh_quality";

fn rt_shadows_follow_host() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_RT_OFF_TITLE_SHADOWS").is_ok_and(|v| v.trim() == "0"))
}

fn rt_held(key: &str) -> bool {
    static LIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let live = *LIVE.get_or_init(|| std::env::var("COROQ_TITLE_RT_LIVE").is_ok_and(|v| v.trim() == "1"));
    !live && is_rt_setting(key)
}

fn quality_held(key: &str) -> bool {
    static HOLD: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("COROQ_DEFER_QUALITY")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    *HOLD
        && matches!(
            key,
            "ambient_lighting_quality"
                | "global_illumination_quality"
                | "lighting_quality"
                | "mirror_quality"
                | "particle_lighting_quality"
                | "particle_quality"
                | "skin_scattering"
                | "tessellation"
                | "volumetrics_lighting_quality"
                | "volumetrics_raymarch_quality"
                | "water_simulation_quality"
                | "water_surface_wave_sim_quality"
                | "water_tessellation_quality"
        )
}

fn is_rt_setting(key: &str) -> bool {
    key.starts_with("rt_") || key == "bvh_quality"
}

fn unlisted_output(def: &PlayerOption, was: f64) -> Option<f64> {
    if !matches!(def.target, Target::OutputSize { .. }) || def.choices.iter().any(|c| (c.value - was).abs() < 0.5) {
        return None;
    }
    let (w, h) = unpack_size(was);
    if w < 1280 || h < 720 {
        return None;
    }
    let own = console_output();
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        let (ow, oh) = unpack_size(own);
        println!(
            "resolution     the title's saved output size {w}x{h} is none of its modes (left by the display aspect \"screen\"): {ow}x{oh}, the console's own"
        );
    }
    Some(own)
}

fn unheld_output(def: &PlayerOption, was: f64) -> Option<f64> {
    if !matches!(def.target, Target::OutputSize { .. })
        || !def.choices.iter().any(|c| (c.value - was).abs() < 0.5)
        || output_held(was)
    {
        return None;
    }
    let held = pool_output();
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        let ((w, h), (hw, hh)) = (unpack_size(was), unpack_size(held));
        println!(
            "resolution     the title's saved output size {w}x{h} is not the one its UI targets' pool holds this run: \
             {hw}x{hh}, given instead"
        );
    }
    Some(held)
}

fn console_output() -> f64 {
    let [w, h] = coroq_game::output::console_output(series_s());
    pack_size(w, h)
}

fn series_s() -> bool {
    coroq_gpu::device::console::current() == coroq_gpu::device::console::Console::SeriesS
}

fn pool_output() -> f64 {
    match coroq_gpu::presentation::display::title_output() {
        Some([w, h]) => pack_size(w, h),
        None => console_output(),
    }
}

fn output_held(v: f64) -> bool {
    (v - pool_output()).abs() < 0.5
}

static SIZABLE: AtomicBool = AtomicBool::new(false);

pub fn pool_sizable(yes: bool) {
    SIZABLE.store(yes, Ordering::Relaxed);
}

pub(crate) fn toggle_first_person() {
    if !crate::first_person::hooked() {
        return;
    }
    let on = !crate::first_person::on();
    crate::first_person::set(on);
    let saved = match STATE.try_lock() {
        Ok(guard) => guard.as_ref().map(|s| editor::first_person(&s.opts, on)),
        Err(_) => None,
    };
    match saved {
        Some(Ok(())) => tracing::info!(on, "first-person view: switched by its key"),
        Some(Err(e)) => tracing::warn!(on, error = %e, "first-person view: switched by its key, not saved"),
        None => tracing::info!(on, "first-person view: switched by its key for this session"),
    }
}

pub(crate) fn pool_can_be_sized() -> bool {
    SIZABLE.load(Ordering::Relaxed)
}

fn output_starts(v: f64) -> bool {
    let (w, h) = unpack_size(v);
    (v - console_output()).abs() < 0.5
        || (SIZABLE.load(Ordering::Relaxed)
            && coroq_game::output::plan_ui_pool(series_s(), [w, h]).is_some_and(|l| l.starts()))
}

pub fn async_compute_refused() -> bool {
    let guard = state();
    let written = guard.as_ref().and_then(|s| s.opts.iter().find(|o| o.def.key == retail_caps::ASYNC_COMPUTE)?.written());
    written == Some(0.0)
}

pub fn chosen_output() -> Option<[u32; 2]> {
    use coroq_gpu::presentation::display;
    if display::chosen_size().is_some()
        && let display::Output::Listed(bounds) = display::output_for(display::shape())
    {
        let [w, h] = coroq_game::output::listed_inside(bounds);
        return output_starts(pack_size(w, h)).then_some([w, h]);
    }
    let guard = state();
    let o = guard.as_ref()?.opts.iter().find(|o| matches!(o.def.target, Target::OutputSize { .. }))?;
    let (v, fitted) = match o.written() {
        Some(v) => (v, None),
        None => {
            let (v, screen) = screen_fit(o)?;
            (v, Some(screen))
        }
    };
    if (v - console_output()).abs() < 0.5 || !output_starts(v) {
        return None;
    }
    let (w, h) = unpack_size(v);
    if let Some([sw, sh]) = fitted {
        println!(
            "resolution     no resolution chosen: the title's output is {w}x{h}, the largest of its sizes within the \
             screen ({sw}x{sh}){}, not its own {} (COROQ_DEFAULT_LINES=console: up to the console's own lines; \
             COROQ_OUTPUT_FIT=0: the title's own)",
            if coroq_gpu::presentation::display::default_lines_on() {
                format!(" and {} lines", coroq_gpu::presentation::display::DEFAULT_LINES)
            } else {
                String::new()
            },
            choice_text(o.def, console_output())
        );
    }
    Some([w, h])
}

fn offer_frame_20(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn frame_rate_20_offered() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| offer_frame_20(std::env::var("COROQ_FRAME_RATE_20").ok().as_deref()))
}

pub(crate) fn withdrawn(def: &PlayerOption, value: f64, offered: bool) -> bool {
    !offered && def.key == "frame_rate" && (value - 20.0).abs() < 1e-4
}

fn output_fit_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| !matches!(std::env::var("COROQ_OUTPUT_FIT").as_deref().map(str::trim), Ok("0")))
}

fn screen_fit(o: &Opt) -> Option<(f64, [u32; 2])> {
    if o.env.is_some() || o.running.is_some() || !output_fit_on() {
        return None;
    }
    let screen = coroq_gpu::presentation::display::screen_size()?;
    let [w, h] = fit_under_own(series_s(), screen)?;
    Some((pack_size(w, h), screen))
}

fn fit_under_own(series_s: bool, screen: [u32; 2]) -> Option<[u32; 2]> {
    let own = coroq_game::output::console_output(series_s);
    let bounds = coroq_gpu::presentation::display::unchosen_bounds(screen);
    let [w, h] = coroq_game::output::recommended(series_s, bounds);
    (u64::from(w) * u64::from(h) < u64::from(own[0]) * u64::from(own[1])).then_some([w, h])
}

pub(crate) fn output_unchosen(series_s: bool, screen: Option<[u32; 2]>) -> [u32; 2] {
    let fit = screen.filter(|_| output_fit_on()).and_then(|screen| fit_under_own(series_s, screen));
    fit.unwrap_or_else(|| coroq_game::output::console_output(series_s))
}

fn tell_refused_output(asked: f64, given: f64) {
    static TOLD: AtomicBool = AtomicBool::new(false);
    if output_starts(asked) || TOLD.swap(true, Ordering::Relaxed) {
        return;
    }
    let size = |v| {
        let (w, h) = unpack_size(v);
        format!("{w} \u{d7} {h}")
    };
    notice::offer("resolution.refused", "resolution.refused", &[&size(asked), &size(given)]);
}

fn tell_failed_rays() {
    notice::offer("rays.failed", "menu.rt.failed", &[]);
}

fn pool_held(o: &Opt, v: f64) -> f64 {
    let held = pool_output();
    if !matches!(o.def.target, Target::OutputSize { .. }) || output_held(v) {
        return v;
    }
    tell_refused_output(v, held);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        println!(
            "resolution     {} is not an output the title starts with on {}: its UI targets' pool holds two of {} \
             (the title stops at its check when another size leaves more than 2 MiB of it, title+0x247AF2D); \
             {}, given instead, the window scales the picture to the screen",
            o.number(v),
            coroq_gpu::device::console::current().name(),
            o.number(held),
            o.number(held),
        );
    }
    held
}

unsafe fn legacy_ui(block: *mut u8, first: bool) {
    let (w, h) = unpack_size(pool_output());
    let stage = coroq_gpu::presentation::display::title_stage();
    let legacy = stage.is_some() || coroq_game::output::legacy_ui(series_s(), [w, h]);
    let [lw, lh] = stage.unwrap_or(coroq_game::output::LEGACY_UI_SIZE);
    unsafe {
        write(block, LEGACY_UI_AT, Kind::Bool, f64::from(u8::from(legacy)));
        if legacy {
            write(block, LEGACY_UI_SIZE_AT, Kind::U32, f64::from(lw));
            write(block, LEGACY_UI_SIZE_AT + 4, Kind::U32, f64::from(lh));
        }
    }
    if first && legacy && (!series_s() || stage.is_some()) {
        if coroq_gpu::presentation::display::interface_centred() {
            println!(
                "resolution     the title's interface laid out at {lw}x{lh}, the console's, and centred at its shape over \
                 its {w}x{h} output (the legacy UI flag, as Series S's preset has it; COROQ_WIDE_UI=edges: the \
                 screen's edges)"
            );
        } else {
            println!(
                "resolution     the title's interface laid out at {lw}x{lh} and scaled onto its {w}x{h} output (the legacy \
                 UI flag, as Series S's preset has it)"
            );
        }
    }
}

pub unsafe fn applying(block: *mut u8) {
    unsafe { block_words::given(block) };
    unsafe { crate::modules::input::gameinput::pad_feel::applying(block) };
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    let lod_put = s.lod_put;
    let live = s.live;
    let mut ours = Vec::new();
    let mut own = Vec::new();
    if let Some(m) = s.manager {
        s.title_menu.peak(unsafe { block.add(m.hdr_peak_chosen_at).read() } == 0);
        s.title_menu.turn(&s.opts, title_menu::page_open());
    }
    for (i, o) in s.opts.iter_mut().enumerate() {
        ask_own_scale(o);
        let Some(was) = (unsafe { get(block, levels::alone_from(o.def)) }) else {
            continue;
        };
        let was = levels::own(o.def.key, was);
        if first {
            own.push((o.def.key, o.number(was)));
        } else if s.title_menu.takes(i, o, was) {
            continue;
        }
        if levels::held_here(o.def.key) {
            o.title = Some(was);
            levels::given(o.def.key, o.written());
            if o.def.key == levels::REFLECTION_RAYS.key() && coroq_gpu::presentation::upscale::rr::beer::armed() {
                unsafe { put(block, o.def.target, levels::ULTRA) };
                if first {
                    tracing::info!("settings: the quality of the reflections is held at Ultra while beer's reflections are on");
                }
            }
            if first && let Some(v) = o.written() {
                ours.push(format!("{} {} (the title's {})", o.def.key, o.number(v), o.number(was)));
            }
            continue;
        }
        if o.def.key == hdr_refresh::KEY && o.written().is_none() {
            o.title = Some(hdr_refresh::title_value(was));
            continue;
        }
        o.apply_clock_cap();
        levels::given(o.def.key, None);
        if trees::waits(o.def.key, live)
            && let Some(v) = o.written()
        {
            if first {
                o.title = Some(was);
                if v != was {
                    let waiting =
                        format!("{} {} once the world runs (the title's {} until then)", o.def.key, o.number(v), o.number(was));
                    tracing::info!("trees: {waiting}");
                    ours.push(waiting);
                }
            }
            continue;
        }
        let screen = match o.def.target {
            Target::OutputSize { .. } => coroq_gpu::presentation::display::title_output().map(|[w, h]| pack_size(w, h)),
            _ => None,
        };
        match screen
            .or_else(|| o.written())
            .or_else(|| unlisted_output(o.def, was))
            .or_else(|| unheld_output(o.def, was))
        {
            None if o.def.key == LOD_SCALE && lod_put == Some((was as f32).to_bits()) => {
                if let Some(own) = o.title {
                    unsafe { put(block, o.def.target, own) };
                }
            }
            None if effects::blur_is_ours(o.def.key, o.title.is_some(), was) => {}
            None => {
                let was_console = ffx_gi::console_value(o.def, was, o.title);
                o.title = Some(was_console);
                tell_scale(o.def, was_console);
                let held = ffx_gi::settle(o.def, None, held_for_upscaler(o.def, was_console));
                let held = retail_caps::cap(o.def.key, None, Some(was_console)).unwrap_or(held);
                if held != was {
                    if o.def.key == "taa" {
                        tracing::info!(requested = was, effective = held, "settings: title temporal AA");
                    }
                    unsafe { put(block, o.def.target, held) };
                }
            }
            Some(v) => {
                let v = held_for_upscaler(o.def, pool_held(o, v));
                let v = ffx_gi::settle(o.def, Some(v), v);
                let v = retail_caps::cap(o.def.key, Some(v), o.title.or(Some(was))).unwrap_or(v);
                let v = if first { v } else { texture_yielded(o, v) };
                tell_scale(o.def, v);
                levels::given(o.def.key, Some(v));
                if first {
                    o.title = Some(was);
                }
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("COROQ_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (COROQ_FRAME_RATE)"
                    );
                }
            }
        }
    }
    quality_change::applied(&s.opts, first, |target| unsafe { get(block, target) });
    if first {
        let console = if series_s() { "series-s" } else { "series-x" };
        let _ = TITLE_OWN.set(TitleOwn { console, values: own });
    }
    let part = draw_part(&s.opts);
    let mut lod_title = None;
    let mut lod_held = None;
    let given = s.opts.iter().find(|o| o.def.key == LOD_SCALE).and_then(|o| {
        lod_title = o.title;
        lod_held = world_lod::held_at(o.value()?, part, o.title);
        let v = world_lod::scaled(o.value()?, part)?;
        unsafe { put(block, o.def.target, v) };
        if first {
            ours.push(format!("lod_scale {} (draw distance {}, the title's {})", o.number(v), percent(part), o.number(o.value()?)));
        }
        Some(v)
    });
    s.lod_put = given.map(|v| (v as f32).to_bits());
    world_lod::hold_over(lod_held, lod_title);
    tell_farther(&s.opts);
    if let Some(divisor) = unsafe { effects::put_blur(block, &s.opts) }
        && divisor != 1
        && first
    {
        ours.push(format!("motion_blur_scale / {divisor} (frame generation)"));
    }
    unsafe { legacy_ui(block, first) };
    unsafe { hdr_refresh::applying(block) };
    if rt_shadows_follow_host() && coroq_gpu::raytracing::structures::title_shadows_off() {
        let mut off = Vec::new();
        for key in RT_SHADOWS {
            let Some(o) = s.opts.iter().find(|o| o.def.key == key) else { continue };
            if o.written().is_some() {
                continue;
            }
            unsafe { put(block, o.def.target, 0.0) };
            off.push(key);
        }
        if first && !off.is_empty() {
            ours.push(format!("{} 0 (host ray tracing off)", off.join(", ")));
        }
    }
    if coroq_gpu::raytracing::structures::title_structures_unused()
        && let Some(o) = s.opts.iter().find(|o| o.def.key == RT_STRUCTURES)
        && o.written().is_none()
    {
        unsafe { put(block, o.def.target, 0.0) };
        if first {
            ours.push(format!("{RT_STRUCTURES} 0 (host ray tracing off, nothing builds the structures)"));
        }
    }
    unsafe { block_words::put(block) };
    if first {
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    unsafe { count::entered(manager) };
}

const TEXTURE_DISTANCE: &str = "tex_lod_scale_";

fn textures_farther(o: &Opt) -> bool {
    o.def.key.starts_with(TEXTURE_DISTANCE) && matches!((o.written(), o.title), (Some(v), Some(own)) if v > own)
}

fn tell_farther(opts: &[Opt]) {
    coroq_gpu::memory::pager::lod_yield::farther(world_lod::held_farther() || opts.iter().any(textures_farther));
}

fn texture_yielded(o: &Opt, v: f64) -> f64 {
    let level = coroq_gpu::memory::pager::lod_yield::level();
    match o.title {
        Some(own) if level != 0 && o.def.key.starts_with(TEXTURE_DISTANCE) => texture_yield(v, own, level),
        _ => v,
    }
}

fn texture_yield(v: f64, own: f64, level: u8) -> f64 {
    if !own.is_finite() || own <= 0.0 {
        return v;
    }
    f64::from(world_lod::yielded(v as f32, Some(own as f32), level))
}

#[inline(never)]
fn textures_follow_yield() {
    static LAST: AtomicU8 = AtomicU8::new(0);
    let level = coroq_gpu::memory::pager::lod_yield::level();
    if LAST.load(Ordering::Relaxed) == level {
        return;
    }
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if !s.live || s.manager.is_none() {
        return;
    }
    LAST.store(level, Ordering::Relaxed);
    let mut queued = Vec::new();
    for o in s.opts.iter_mut().filter(|o| textures_farther(o)) {
        if o.queued.is_none() {
            o.queued = Some(o.running);
            queued.push(o.def.key);
        }
    }
    drop(guard);
    if queued.is_empty() {
        return;
    }
    QUEUED.store(true, Ordering::Release);
    tracing::info!(
        "draw distance: the texture distances past the title's own given again, {level} of {} thirds past its own given \
         up to make room: {}",
        coroq_gpu::memory::pager::lod_yield::STEPS,
        queued.join(", ")
    );
}

pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    world_lod::keep();
    textures_follow_yield();
    crate::reflections::keep_finite_now();
    crate::rt_tuning::frame();
    crate::body_shape::tick();
    if !hdr_refresh::done() {
        let m = state().as_ref().and_then(|s| s.manager);
        if let Some(m) = m {
            unsafe { hdr_refresh::step(manager, m) };
        }
    }
    let blur_due = effects::blur_due();
    if !QUEUED.load(Ordering::Acquire) && !blur_due {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        quality_change::busy(&s.opts);
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    let mut copy = vec![0u128; SETTINGS_BLOCK_LEN.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, SETTINGS_BLOCK_LEN)
    };
    let mut given = Vec::new();
    let mut held_here = Vec::new();
    let part = draw_part(&s.opts);
    let mut lod_given = None;
    let mut lod_held = None;
    let mut lod_title = None;
    let mut rate_given = None;
    let mut quality = quality_change::Batch::default();
    for o in &mut s.opts {
        let Some(pick) = o.take_queued(coroq_gpu::submission::frame::set_rate) else {
            continue;
        };
        if levels::held_here(o.def.key) {
            levels::given(o.def.key, o.written());
            held_here.push(format!("{}={}", o.def.key, o.text(o.running)));
            continue;
        }
        ask_own_scale(o);
        if o.def.key == "frame_rate" {
            rate_given = Some(o.guest_paced_rate());
        }
        let asked = if trees::late(o.def.key) && retail_caps::key_lifted(o.def.key) {
            o.written()
        } else {
            pick.map(|i| o.def.choices[i].value)
        };
        if o.def.target.writes_guest_block()
            && let Some(v) = asked.or(o.title)
        {
            let v = if o.def.key == LOD_SCALE {
                let scaled = world_lod::scaled(v, part);
                lod_given = Some(scaled);
                lod_held = world_lod::held_at(v, part, o.title);
                lod_title = o.title;
                scaled.unwrap_or(v)
            } else {
                texture_yielded(o, v)
            };
            if o.def.key == "taa" && coroq_gpu::presentation::upscale::reset::title_aa_guard() {
                tracing::info!(
                    requested = v,
                    effective = held_for_upscaler(o.def, v),
                    "settings: title temporal AA"
                );
                continue;
            }
            let v = held_for_upscaler(o.def, v);
            unsafe { put(block, o.def.target, v) };
            quality.include(o);
            tell_scale(o.def, v);
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    if let Some(o) = s.opts.iter().find(|o| o.def.key == "taa" && o.def.target.writes_guest_block())
        && let Some(requested) = o.value()
    {
        let effective = held_for_upscaler(o.def, requested);
        let current = unsafe { get(block, o.def.target) };
        let guarded = coroq_gpu::presentation::upscale::reset::title_aa_guard();
        if (guarded && current != Some(effective)) || (!guarded && requested != effective) {
            unsafe { put(block, o.def.target, effective) };
            given.push(format!("taa={}", o.number(effective)));
        }
    }
    if let Some(o) = s.opts.iter().find(|o| o.def.key == ffx_gi::KEY && o.def.target.writes_guest_block())
        && o.written().is_none()
        && let Some(console) = o.title
    {
        let v = ffx_gi::settle(o.def, None, console);
        if unsafe { get(block, o.def.target) }.is_some_and(|now| now != v) {
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    if let Some(scaled) = lod_given {
        s.lod_put = scaled.map(|v| (v as f32).to_bits());
        world_lod::hold_over(lod_held, lod_title);
    }
    tell_farther(&s.opts);
    if s.applied
        && let Some(divisor) = unsafe { effects::put_blur(block, &s.opts) }
        && blur_due
    {
        given.push(format!("motion_blur_scale / {divisor} (frame generation)"));
    }
    QUEUED.store(false, Ordering::Release);
    drop(guard);
    if !held_here.is_empty() {
        println!("settings       taken at once by the engine ({}): {}", thread(), held_here.join(", "));
    }
    if given.is_empty() {
        return;
    }
    if let Some(rate) = rate_given {
        coroq_gpu::submission::frame::live_rate(rate);
    }
    let changed = unsafe { give(manager, m, block) };
    quality.submitted(changed, |target| unsafe { get(block, target) });
    #[cfg(feature = "diagnostics")]
    count::given(changed);
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

unsafe fn give(manager: usize, m: &GuestSettingsManager, block: *mut u8) -> bool {
    unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 = std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize) & 1 != 0
    }
}

fn thread() -> String {
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[test]
fn xess_picked_in_play_waits_for_the_next_launch() {
    let def = PLAYER_OPTIONS.iter().find(|o| o.target == Target::FrameGenerator).unwrap();
    let xess = def.choices.iter().position(|c| c.text == "xess");
    let mut opt = Opt { def, wanted: xess, running: None, queued: None, title: None, env: None };
    assert!(matches!(opt.when(true), TakesEffect::Start(_)));
    assert!(opt.waits_for_launch(true));
    opt.running = xess;
    assert!(!opt.waits_for_launch(true));
}

#[test]
fn a_generator_this_start_did_not_load_waits_once_generation_is_on() {
    let start = || TakesEffect::Start("");
    for (when, changed, generator, waits) in [
        (start(), true, false, true),
        (start(), false, true, true),
        (start(), false, false, false),
        (TakesEffect::Now, true, true, false),
        (TakesEffect::Reset, true, true, false),
    ] {
        assert_eq!(waits_for_launch_of(when, changed, || generator), waits, "{changed} {generator}");
    }
}

#[test]
fn offer_frame_20_unless_disabled() {
    assert!(offer_frame_20(None));
    assert!(offer_frame_20(Some("1")));
    assert!(!offer_frame_20(Some(" 0 ")));
}

#[test]
fn the_upscaler_scale_is_a_mode_or_a_part_of_the_output() {
    let def = PLAYER_OPTIONS.iter().find(|o| o.target == Target::UpscalerScale).unwrap();
    for choice in def.choices {
        for text in [choice.text.to_owned(), format!(" {} ", choice.text.to_uppercase()), choice.text.replace(' ', "_")] {
            assert_eq!(upscaler_scale(def, &text), Some(choice.value), "{text}");
        }
    }
    for (text, part) in [("0.33", 0.33), (" 0.667 ", 0.667), ("1", 1.0)] {
        assert_eq!(upscaler_scale(def, text), Some(part), "{text}");
    }
    for text in ["", "0", "0.32", "1.01", "-0.5", "50%", "NaN", "inf", "default", "off", "ultra", "ultra-quality"] {
        assert_eq!(upscaler_scale(def, text), None, "{text:?}");
    }
}

#[test]
fn a_notice_says_what_happens_and_what_to_do_in_two_short_lines() {
    use coroq_gpu::overlay::advisor::Advice;
    for lang in lang::Lang::ALL {
        for advice in Advice::ALL {
            let text = advice_text(lang, advice.key());
            let lines: Vec<&str> = text.split('\n').collect();
            assert_eq!(lines.len(), 2, "{}: {text}", lang.code());
            for line in lines {
                plain(lang, line);
            }
        }
    }
}

#[test]
fn every_sign_has_its_words_in_every_language() {
    use coroq_gpu::overlay::limiter::Limit;
    let limits = Limit::ALL.into_iter().filter(|&limit| limit != Limit::Unknown).map(|limit| format!("sign.limit.{}", limit.index()));
    let keys: Vec<String> = ["sign.shaders", "sign.shaders_ready", "sign.world", "sign.loading"].into_iter().map(str::to_owned).chain(limits).collect();
    for lang in lang::Lang::ALL {
        for key in &keys {
            plain(lang, locale::get(lang, key).unwrap_or_else(|| panic!("{} has no {key}", lang.code())));
        }
    }
}

#[cfg(test)]
fn plain(lang: lang::Lang, line: &str) {
    let length = line.chars().count();
    assert!((1..=46).contains(&length), "{}: {length} characters: {line}", lang.code());
    assert!(!line.contains(['{', '\u{b7}', '/']) && !line.ends_with(['.', '。', '…', '!']), "{}: {line}", lang.code());
}
