// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::process::ExitCode;

use coroq_hle::overlay_shot::{self, Film, Output, Panel, Shot, Sign, Stage, State, View};
use coroq_hle::settings;

const USAGE: &str = "coroq-engine overlay-shot --background <picture> --out <png> [--size 1920x1080] [--title-size 2560x1440] [--theme dark|light] \
[--reduce-transparency] [--menu <page>] [--row <key>] [--keys down,right,...] [--type <text>] [--sound [<output that plays>][;<output that refuses>]] [--truekeys running|silent|aside] [--flow start|next|lost|screen|queue|rays|shared|card|fed|limit|none|later|vsync|menu] [--pad xbox|playstation|nintendo] [--card <family>] [--settings <graphics.json>] [--own <capabilities.json>] \
[--panel simple|band|advanced|rate] [--state generation|limit|processor|shaders|suspended|paused|full|unknown|wide|turned-off|extra|extra-kept|extra-generated|extra-wide|extra-aside|traced] [--corner 0-3] [--opened] [--dpi <n>] \
[--bench loading|warm-up|asked|measure|ended|generated|incomplete] [--place <name>] [--notice <text>] [--sign <name>[,<name>...]] [--at <seconds>] \
[--overlay <line;line>] [--output sdr|scrgb|hdr10] [--repeat <n>] [--language <code>] [--warp]
       coroq-engine overlay-shot --cut [--size 1920x1080] [--card <family>] [--settings <graphics.json>] [--own <capabilities.json>] [--sound [<output that plays>][;<output that refuses>]] [--truekeys running|silent|aside] [--flow <what stops it>] [--language <code>]
       coroq-engine overlay-shot --background <picture> --film wait,f9,f9,f10,next,down,right,see,f10,... [--frames <n>] [--without-panel] [--late <frames>@<from frame>,...] [--keep <frame>,...] [--out <folder>] [--size 1920x1080] [--corner 0-3] [--dpi <n>] [--overlay <line;line>] [--warp]
       coroq-engine overlay-shot --splash --out <png> [--stage <name>] [--theme dark|light] [--language <code>] [--scale <factor>] [--at <seconds>] [--background <picture>]";

const SPLASH_AT: f32 = 1.6;

struct Asked {
    background: PathBuf,
    out: PathBuf,
    size: [u32; 2],
    title_size: Option<[u32; 2]>,
    light: Option<bool>,
    reduced: bool,
    menu: Option<usize>,
    row: Option<String>,
    keys: Vec<u32>,
    typed: String,
    sound: Option<String>,
    truekeys: Option<String>,
    flow: Option<String>,
    pad: Option<String>,
    card: Option<String>,
    settings: Option<PathBuf>,
    own: Option<PathBuf>,
    panel: Option<View>,
    state: State,
    corner: Option<usize>,
    opened: bool,
    dpi: u32,
    bench: Option<Stage>,
    place: String,
    notice: Option<String>,
    signs: Vec<Sign>,
    overlay: String,
    output: Output,
    repeat: u32,
    language: String,
    warp: bool,
    cut: bool,
    film: Vec<u32>,
    frames: u32,
    keep: Vec<u32>,
    without_panel: bool,
    late: Vec<[u32; 2]>,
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
        "default" => settings::DEFAULT,
        "clear" => settings::CLEAR,
        "first" => settings::FIRST,
        "last" => settings::LAST,
        "find" => settings::FIND,
        "changes" => settings::CHANGES,
        "see" => settings::SEE,
        "f10" => settings::TOGGLE,
        "f9" => settings::PANEL_KEYS[0],
        "insert" => settings::PANEL_KEYS[1],
        "wait" => 0,
        other => return Err(format!("unknown key `{other}`")),
    })
}

fn size(v: &str) -> Result<[u32; 2], String> {
    let (w, h) = v.split_once('x').ok_or("a size is WIDTHxHEIGHT")?;
    Ok([w.parse().map_err(|_| "a size has a width")?, h.parse().map_err(|_| "a size has a height")?])
}

fn parse() -> Result<Asked, String> {
    let mut args = std::env::args().skip(2);
    let mut asked = Asked {
        background: PathBuf::new(),
        out: PathBuf::new(),
        size: [1920, 1080],
        title_size: None,
        light: None,
        reduced: false,
        menu: None,
        row: None,
        keys: Vec::new(),
        typed: String::new(),
        sound: None,
        truekeys: None,
        flow: None,
        pad: None,
        card: None,
        settings: None,
        own: None,
        panel: None,
        state: State::Generation,
        corner: None,
        opened: false,
        dpi: 96,
        bench: None,
        place: "Downtown".to_owned(),
        notice: None,
        signs: Vec::new(),
        overlay: String::new(),
        output: Output::Sdr,
        repeat: 60,
        language: "en".to_owned(),
        warp: false,
        cut: false,
        film: Vec::new(),
        frames: 14,
        keep: Vec::new(),
        without_panel: false,
        late: Vec::new(),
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
            "--size" => asked.size = size(&value()?)?,
            "--title-size" => asked.title_size = Some(size(&value()?)?),
            "--theme" => {
                asked.light = match value()?.as_str() {
                    "light" => Some(true),
                    "dark" => Some(false),
                    _ => return Err("--theme is dark or light".into()),
                }
            }
            "--reduce-transparency" => asked.reduced = true,
            "--menu" => asked.menu = Some(value()?.parse().map_err(|_| "--menu takes a page number")?),
            "--row" => asked.row = Some(value()?),
            "--card" => asked.card = Some(value()?),
            "--settings" => asked.settings = Some(PathBuf::from(value()?)),
            "--own" => asked.own = Some(PathBuf::from(value()?)),
            "--keys" => asked.keys = value()?.split(',').filter(|k| !k.trim().is_empty()).map(key).collect::<Result<_, _>>()?,
            "--film" => asked.film = value()?.split(',').map(key).collect::<Result<_, _>>()?,
            "--frames" => asked.frames = value()?.parse().ok().filter(|&n| n > 0).ok_or("--frames takes a count")?,
            "--keep" => {
                let number = |text: &str| text.trim().parse().map_err(|_| "--keep takes frame numbers");
                asked.keep = value()?.split(',').map(number).collect::<Result<_, _>>()?;
            }
            "--type" => asked.typed = value()?,
            "--sound" => asked.sound = Some(value()?),
            "--truekeys" => asked.truekeys = Some(value()?),
            "--flow" => asked.flow = Some(value()?),
            "--pad" => asked.pad = Some(value()?),
            "--panel" => {
                asked.panel = match value()?.as_str() {
                    "simple" => Some(View::Simple),
                    "band" => Some(View::Band),
                    "advanced" => Some(View::Advanced),
                    "rate" => Some(View::Rate),
                    _ => return Err("--panel is simple, band, advanced or rate".into()),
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
            "--place" => asked.place = value()?,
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
            "--without-panel" => asked.without_panel = true,
            "--late" => {
                let pair = |text: &str| text.trim().split_once('@').and_then(|(late, from)| Some([late.parse().ok()?, from.parse().ok()?]));
                asked.late = value()?.split(',').map(|text| pair(text).ok_or("--late takes <frames>@<from frame>,...")).collect::<Result<_, _>>()?;
            }
            "--warp" => asked.warp = true,
            "--cut" => asked.cut = true,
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
    } else if !asked.cut {
        let writes = asked.film.is_empty() || !asked.keep.is_empty();
        if asked.background.as_os_str().is_empty() || writes && asked.out.as_os_str().is_empty() {
            return Err("--background and --out are needed".into());
        }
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
    if bits != settings::SEE {
        settings::input(0, false);
    }
}

fn film(asked: &Asked, shot: &Shot) -> ExitCode {
    let corners = |r: Option<[i32; 4]>| r.map_or_else(|| "-".to_owned(), |r| r.map(|side| side.to_string()).join(","));
    let mut lost = false;
    let played = overlay_shot::film(
        shot,
        &asked.background,
        &Film { steps: asked.film.len(), frames: asked.frames, keep: &asked.keep, panel: !asked.without_panel, late: &asked.late },
        |n| press(asked.film[n]),
        |n, f| {
            println!(
                "frame {n} step {} ms {} sheet {} strip {} sample {} panel {} menu {:016x} zones {:016x} glass {} held {}",
                n / asked.frames,
                f.ms,
                corners(f.sheet),
                corners(f.strip),
                corners(f.sample),
                corners(f.panel),
                f.menu,
                f.zones,
                f.glasses.iter().map(|[at, bytes, stride]| format!("{at:x}:{bytes}:{stride}")).collect::<Vec<_>>().join(","),
                f.held,
            );
            if let Some(png) = f.png {
                lost |= std::fs::write(asked.out.join(format!("{n:04}.png")), png).is_err();
            }
        },
    );
    match played {
        Ok(()) if !lost => ExitCode::SUCCESS,
        Ok(()) => ExitCode::from(1),
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(1)
        }
    }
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
    let profile = roaming.join("Indica");
    let given = |from: &PathBuf| std::fs::copy(from, profile.join("graphics.json")).map(|_| ());
    let made = std::fs::create_dir_all(&profile)
        .and_then(|()| std::fs::create_dir_all(&local))
        .and_then(|()| asked.settings.as_ref().map_or(Ok(()), given));
    if let Err(e) = made {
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
    settings::configure_display();
    settings::load(profile.join("settings.toml"));
    if let Some(card) = asked.card.as_deref().filter(|&card| !settings::show_card(card)) {
        eprintln!("Error: no card family `{card}`");
        return ExitCode::from(1);
    }
    if let Some(own) = asked.own.as_deref().filter(|own| !std::fs::read_to_string(own).is_ok_and(|text| settings::show_own(&text))) {
        eprintln!("Error: {} holds no value of the title", own.display());
        return ExitCode::from(1);
    }
    if let Some(pad) = asked.pad.as_deref().filter(|&pad| !settings::show_pad(pad)) {
        eprintln!("Error: no controller family `{pad}`");
        return ExitCode::from(1);
    }
    if let Some(sound) = asked.sound.as_deref() {
        let (plays, refused) = sound.split_once(';').unwrap_or((sound, ""));
        settings::show_sound(plays, refused);
    }
    if let Some(state) = asked.truekeys.as_deref().filter(|&state| !settings::show_truekeys(state)) {
        eprintln!("Error: no state `{state}` of TrueKeys");
        return ExitCode::from(1);
    }
    if let Some(stopped) = asked.flow.as_deref().filter(|&stopped| !settings::show_extra_image(stopped)) {
        eprintln!("Error: nothing called `{stopped}` stops Indica Flow");
        return ExitCode::from(1);
    }
    overlay_shot::set_output(asked.title_size.unwrap_or(asked.size));
    if asked.cut {
        for line in settings::cut_texts(asked.size) {
            println!("cut {line}");
        }
        let _ = std::fs::remove_dir_all(&home);
        return ExitCode::SUCCESS;
    }
    match asked.menu {
        Some(page) => {
            press(settings::TOGGLE);
            for _ in 1..page.max(1) {
                press(settings::NEXT_PAGE);
            }
            if let Some(row) = asked.row.as_deref().filter(|&row| !settings::show_row(row)) {
                eprintln!("Error: no row `{row}`");
                return ExitCode::from(1);
            }
            for &k in &asked.keys {
                press(k);
            }
            settings::type_text(&asked.typed);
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
        place: asked.place.clone(),
        signs: asked.signs.clone(),
        notice: asked.notice.clone(),
        at: asked.at,
        dpi: asked.dpi,
        repeat: asked.repeat,
    };
    if !asked.film.is_empty() {
        let done = film(&asked, &shot);
        for line in overlay_shot::messages() {
            eprintln!("d3d12 {line}");
        }
        let _ = std::fs::remove_dir_all(&home);
        return done;
    }
    let taken = overlay_shot::take(&shot, &asked.background);
    for line in overlay_shot::messages() {
        eprintln!("d3d12 {line}");
    }
    for text in settings::cut_now() {
        println!("cut {text}");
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
