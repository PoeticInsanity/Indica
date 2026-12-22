// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::process::ExitCode;

use coroq_hle::overlay_shot::{self, Output, Panel, Shot, Sign, Stage, State, View};
use coroq_hle::settings;

const USAGE: &str = "coroq-engine overlay-shot --background <picture> --out <png> [--size 1920x1080] [--theme dark|light] \
[--reduce-transparency] [--menu <page>] [--keys down,right,...] [--panel simple|band|advanced] \
[--state generation|limit|processor|shaders|suspended|full|unknown|wide] [--corner 0-3] [--opened] [--dpi <n>] \
[--bench loading|warm-up|asked|measure|ended|generated|incomplete] [--notice <text>] [--sign <name>[,<name>...]] [--at <seconds>] \
[--overlay <line;line>] [--output sdr|scrgb|hdr10] [--repeat <n>] [--language <code>] [--warp]
       coroq-engine overlay-shot --splash --out <png> [--stage <name>] [--theme dark|light] [--language <code>] [--scale <factor>] [--at <seconds>] [--background <picture>]";

const SPLASH_AT: f32 = 1.6;

struct Asked {
    background: PathBuf,
    out: PathBuf,
    size: [u32; 2],
    light: Option<bool>,
    reduced: bool,
    menu: Option<usize>,
    keys: Vec<u32>,
    panel: Option<View>,
    state: State,
    corner: Option<usize>,
    opened: bool,
    dpi: u32,
    bench: Option<Stage>,
    notice: Option<String>,
    signs: Vec<Sign>,
    overlay: String,
    output: Output,
    repeat: u32,
    language: String,
    warp: bool,
    splash: bool,
    stage: String,
    scale: f32,
    at: Option<f32>,
}

fn key(name: &str) -> Result<u32, String> {
    Ok(match name.trim() {
        "up" => settings::UP,
        "down" => settings::DOWN,
        "left" => settings::LEFT,
        "right" => settings::RIGHT,
        "confirm" => settings::CONFIRM,
        "back" => settings::BACK,
        "next" => settings::NEXT_PAGE,
        "prev" => settings::PREV_PAGE,
        other => return Err(format!("unknown key `{other}`")),
    })
}

fn parse() -> Result<Asked, String> {
    let mut args = std::env::args().skip(2);
    let mut asked = Asked {
        background: PathBuf::new(),
        out: PathBuf::new(),
        size: [1920, 1080],
        light: None,
        reduced: false,
        menu: None,
        keys: Vec::new(),
        panel: None,
        state: State::Generation,
        corner: None,
        opened: false,
        dpi: 96,
        bench: None,
        notice: None,
        signs: Vec::new(),
        overlay: String::new(),
        output: Output::Sdr,
        repeat: 60,
        language: "en".to_owned(),
        warp: false,
        splash: false,
        stage: "shaders".to_owned(),
        scale: 1.0,
        at: None,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--background" => asked.background = PathBuf::from(value()?),
            "--out" => asked.out = PathBuf::from(value()?),
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size is WIDTHxHEIGHT")?;
                asked.size = [w.parse().map_err(|_| "--size width")?, h.parse().map_err(|_| "--size height")?];
            }
            "--theme" => {
                asked.light = match value()?.as_str() {
                    "light" => Some(true),
                    "dark" => Some(false),
                    _ => return Err("--theme is dark or light".into()),
                }
            }
            "--reduce-transparency" => asked.reduced = true,
            "--menu" => asked.menu = Some(value()?.parse().map_err(|_| "--menu takes a page number")?),
            "--keys" => asked.keys = value()?.split(',').filter(|k| !k.trim().is_empty()).map(key).collect::<Result<_, _>>()?,
            "--panel" => {
                asked.panel = match value()?.as_str() {
                    "simple" => Some(View::Simple),
                    "band" => Some(View::Band),
                    "advanced" => Some(View::Advanced),
                    _ => return Err("--panel is simple, band or advanced".into()),
                }
            }
            "--state" => {
                let word = value()?;
                asked.state = State::of_word(&word).ok_or_else(|| format!("unknown state `{word}`"))?;
            }
            "--corner" => asked.corner = Some(value()?.parse().map_err(|_| "--corner takes 0 to 3")?),
            "--opened" => asked.opened = true,
            "--dpi" => asked.dpi = value()?.parse().map_err(|_| "--dpi takes a number, 96 for 100 %")?,
            "--bench" => {
                let word = value()?;
                asked.bench = Some(Stage::of_word(&word).ok_or_else(|| format!("unknown stage `{word}`"))?);
            }
            "--notice" => asked.notice = Some(value()?.replace("\\n", "\n")),
            "--sign" => {
                let sign = |word: &str| Sign::of_word(word).ok_or_else(|| format!("unknown sign `{word}`; the signs are {}", Sign::words()));
                asked.signs = value()?.split(',').map(sign).collect::<Result<_, _>>()?;
            }
            "--overlay" => asked.overlay = value()?.replace(';', "\n"),
            "--output" => {
                asked.output = match value()?.as_str() {
                    "sdr" => Output::Sdr,
                    "scrgb" => Output::ScRgb,
                    "hdr10" => Output::Hdr10,
                    _ => return Err("--output is sdr, scrgb or hdr10".into()),
                }
            }
            "--repeat" => asked.repeat = value()?.parse().map_err(|_| "--repeat takes a count")?,
            "--language" => asked.language = value()?,
            "--warp" => asked.warp = true,
            "--splash" => asked.splash = true,
            "--stage" => asked.stage = value()?,
            "--scale" => asked.scale = value()?.parse().ok().filter(|s: &f32| (0.5..=4.0).contains(s)).ok_or("--scale takes 0.5 to 4")?,
            "--at" => {
                let at = value()?.parse().ok().filter(|s: &f32| (0.0..=60.0).contains(s));
                asked.at = Some(at.ok_or("--at takes 0 to 60 seconds")?);
            }
            _ => return Err(format!("unknown argument `{arg}`")),
        }
    }
    if asked.splash {
        if asked.out.as_os_str().is_empty() {
            return Err("--out is needed".into());
        }
    } else if asked.background.as_os_str().is_empty() || asked.out.as_os_str().is_empty() {
        return Err("--background and --out are needed".into());
    }
    Ok(asked)
}

fn splash(asked: &Asked) -> ExitCode {
    let background = (!asked.background.as_os_str().is_empty()).then_some(asked.background.as_path());
    let at = asked.at.unwrap_or(SPLASH_AT);
    match overlay_shot::splash(asked.light, &asked.stage, &asked.language, asked.scale, at, background) {
        Ok(taken) => {
            if let Err(e) = std::fs::write(&asked.out, &taken.png) {
                eprintln!("Error: {}: {e}", asked.out.display());
                return ExitCode::from(1);
            }
            println!("overlay-shot splash {} {}x{} {} on {}", asked.out.display(), taken.size[0], taken.size[1], asked.language, taken.adapter);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(1)
        }
    }
}

fn press(bits: u32) {
    settings::input(bits, true);
    settings::input(0, false);
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

pub(crate) fn main() -> ExitCode {
    let asked = match parse() {
        Ok(asked) => asked,
        Err(e) => {
            eprintln!("Error: {e}\n{USAGE}");
            return ExitCode::from(1);
        }
    };
    if asked.splash {
        return splash(&asked);
    }
    let home = std::env::temp_dir().join(format!("coroq-overlay-shot-{}", std::process::id()));
    let (roaming, local) = (home.join("roaming"), home.join("local"));
    let profile = roaming.join("Coroq");
    if let Err(e) = std::fs::create_dir_all(&profile).and_then(|()| std::fs::create_dir_all(&local)) {
        eprintln!("Error: {}: {e}", home.display());
        return ExitCode::from(1);
    }
    unsafe {
        std::env::set_var("APPDATA", &roaming);
        std::env::set_var("LOCALAPPDATA", &local);
        std::env::set_var("COROQ_GRAPHICS_FILE", profile.join("graphics.json"));
        std::env::set_var("COROQ_SETTINGS", profile.join("overlay.toml"));
        std::env::set_var("COROQ_LANGUAGE", &asked.language);
        if asked.warp {
            std::env::set_var("COROQ_D3D12_WARP", "1");
        }
        if asked.bench.is_some() {
            std::env::set_var("BENCHMARK_RUN_DIR", &home);
        }
    }
    if let Err(e) = std::fs::write(profile.join("overlay.toml"), format!("[overlay]\n{}\n", asked.overlay)) {
        eprintln!("Error: {}: {e}", profile.display());
        return ExitCode::from(1);
    }
    if asked.warp {
        overlay_shot::use_warp();
    }
    settings::select_console(None);
    settings::load(profile.join("settings.toml"));
    match asked.menu {
        Some(page) => {
            press(settings::TOGGLE);
            for _ in 1..page.max(1) {
                press(settings::NEXT_PAGE);
            }
            for &k in &asked.keys {
                press(k);
            }
        }
        None => overlay_shot::hide_menu(),
    }
    let shot = Shot {
        size: asked.size,
        output: asked.output,
        light: asked.light,
        reduced: asked.reduced,
        panel: asked.panel.map(|view| Panel { view, state: asked.state, corner: asked.corner, opened: asked.opened }),
        bench: asked.bench,
        signs: asked.signs.clone(),
        notice: asked.notice.clone(),
        at: asked.at,
        dpi: asked.dpi,
        repeat: asked.repeat,
    };
    let taken = overlay_shot::take(&shot, &asked.background);
    for line in overlay_shot::messages() {
        eprintln!("d3d12 {line}");
    }
    let _ = std::fs::remove_dir_all(&home);
    match taken {
        Ok(taken) => {
            if let Err(e) = std::fs::write(&asked.out, &taken.png) {
                eprintln!("Error: {}: {e}", asked.out.display());
                return ExitCode::from(1);
            }
            println!(
                "overlay-shot {} {}x{} {:?} on {}: overlay {:.3} ms (median of {}), without glass {:.3} ms, glass {:.3} ms",
                asked.out.display(),
                asked.size[0],
                asked.size[1],
                asked.output,
                taken.adapter,
                median(&taken.glass_ms),
                taken.glass_ms.len(),
                median(&taken.flat_ms),
                median(&taken.glass_ms) - median(&taken.flat_ms),
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(1)
        }
    }
}
