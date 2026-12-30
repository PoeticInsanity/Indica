// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::settings::{PLAYER_OPTIONS, PlayerOption, Target};
use coroq_gpu::presentation::display::Config;
use coroq_gpu::presentation::upscale::dlss;
use serde_json::{Map, Value, json};

use super::super::{editor, first, graphics};
use super::model::sizes::{Screen, Sizes, Way, output_of, sizes_on};
use super::pick;

const OUT: &str = "COROQ_TEST_OUTPUT_SIZES";
const KNOWN: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-output-sizes.json");

const SCREENS: [(&str, &str); 12] = [
    ("1280x720", ""),
    ("1366x768", "1280x720"),
    ("1920x1080", "1920x1080 1680x1050 1600x900 1280x720"),
    ("1920x1200", "1920x1200 1920x1080"),
    ("2560x1080", "2560x1080 1920x1080"),
    ("2560x1440", "2560x1440 1920x1080"),
    ("2560x1600", "2560x1600 2560x1440 1920x1200"),
    ("2880x1800", "2880x1800 1920x1200 1920x1080"),
    ("3440x1440", "3440x1440 2560x1080 1920x1080"),
    ("3840x2160", "3840x2160 2560x1440 1920x1080"),
    ("5120x1440", "5120x1440 3840x1080 2560x1440"),
    ("7680x2160", "7680x2160 5120x1440 3840x2160"),
];

const OUTPUTS: [&str; 20] = [
    "1280x720", "1366x768", "1664x936", "1680x720", "1920x1080", "1920x1200", "2520x1080", "2560x1080", "2560x1440", "2560x1600", "2880x1800", "3360x1440",
    "3440x1440", "3456x2160", "3840x1080", "3840x1600", "3840x2160", "5040x2160", "5120x1440", "7680x2160",
];

fn files() -> Vec<Value> {
    vec![
        json!({}),
        json!({ "display": { "mode": "windowed" } }),
        json!({ "display": { "shape": "screen" } }),
        json!({ "display": { "shape": "21:9" } }),
        json!({ "display": { "shape": "32:9", "lines": 1080 } }),
        json!({ "display": { "shape": "16:9", "width": 2560, "height": 1080 }, "title_settings": { "resolution": "1920x1080" } }),
        json!({ "display": { "width": 2560, "height": 1440 }, "title_settings": { "resolution": "2560x1440" } }),
        json!({ "display": { "shape": "16:9", "aspect": "stretch" }, "title_settings": { "resolution": "3840x2160" } }),
        json!({ "display": { "width": 1000, "height": 700, "lines": 700 }, "title_settings": { "resolution": "default" } }),
        json!({ "title_settings": { "resolution": "1920x1080" } }),
        json!({ "display": { "width": 3440, "height": 1440 } }),
        json!({ "display": { "shape": "16:10" } }),
        json!({ "display": { "shape": "16:10", "width": 2560, "height": 1440 }, "title_settings": { "resolution": "2560x1440" } }),
    ]
}

fn pixels(text: &str) -> [u32; 2] {
    let (width, height) = text.split_once('x').unwrap();
    [width.parse().unwrap(), height.parse().unwrap()]
}

fn ratio(text: &str) -> (u32, u32) {
    let (part, whole) = text.split_once('/').unwrap();
    (part.parse().unwrap(), whole.parse().unwrap())
}

fn text([width, height]: [u32; 2]) -> String {
    format!("{width}x{height}")
}

fn display(file: &Map<String, Value>) -> Config {
    let resolution = file.get("title_settings").and_then(|title| title.get("resolution"));
    graphics::display_quietly(file.get("display").and_then(Value::as_object).cloned().unwrap_or_default(), resolution)
}

fn wrote(file: &Map<String, Value>) -> String {
    let config = display(file);
    let game = file.get("title_settings").and_then(|t| t.get("resolution")).and_then(Value::as_str).filter(|&word| word != "default");
    let or = |value: Option<String>| value.unwrap_or_else(|| "-".to_owned());
    format!("{} {} {}", game.unwrap_or("-"), or(config.size.map(text)), or(config.lines.map(|n| n.to_string())))
}

fn sizes(file: &Map<String, Value>, screen: &Screen) -> Sizes {
    let opt = option();
    let wanted = editor::flat(file).get("title_settings.resolution").and_then(Value::as_str).and_then(|word| {
        opt.def.choices.iter().position(|choice| choice.text == word)
    });
    sizes_on(opt.def, wanted, &display(file), screen)
}

fn option() -> super::super::Opt {
    first(PLAYER_OPTIONS.iter().find(|def| matches!(def.target, Target::OutputSize { .. })).unwrap())
}

fn row(name: &str, modes: &str, console: &str, file: &Value) -> Value {
    let screen =
        Screen { size: Some(pixels(name)), modes: modes.split_ascii_whitespace().map(pixels).collect(), series_s: console == "series-s" };
    let file = file.as_object().unwrap();
    let opt = option();
    let shown = sizes(file, &screen);
    let output = output_of(&editor::flat(file), screen.size, screen.series_s);
    assert_eq!(output.pixels, shown.now.pixels, "{name} {file:?}: the presets count another output than the row shows");
    let mut writes = Vec::new();
    for &size in &shown.all {
        let mut after = file.clone();
        let change = pick::of_size(0, size);
        for &(_, to) in &change.picks {
            editor::put(&mut after, opt.def, to).unwrap();
        }
        for (path, value) in change.fields {
            pick::put_field(&mut after, &path, value).unwrap();
        }
        let again = sizes(&after, &screen);
        assert_eq!(again.now.pixels, size.pixels, "{name} {file:?}: {size:?} picked");
        writes.push(json!(if size.way == Way::Kept { "kept".to_owned() } else { wrote(&after) }));
    }
    json!({
        "screen": name, "modes": modes, "console": console, "file": file,
        "sizes": shown.all.iter().map(|size| text(size.pixels)).collect::<Vec<_>>().join(" "),
        "now": shown.all.iter().position(|size| *size == shown.now), "chosen": output.chosen, "writes": writes,
    })
}

fn drawn(name: &str) -> Value {
    let output = pixels(name);
    let [w, h] = output.map(|side| side as i32);
    let part = |upscaler: u32, share: f64| {
        let (w, h) = dlss::render_size_by(upscaler, w, h, share as f32);
        json!(text([w as u32, h as u32]))
    };
    let choices = |found: &dyn Fn(&&PlayerOption) -> bool| PLAYER_OPTIONS.iter().find(found).unwrap().choices.iter();
    let modes = choices(&|o| o.target == Target::UpscalerScale).filter(|mode| mode.value > 0.);
    let percents = |by: u32| {
        let shares = choices(&|o| o.target == Target::RenderScale).filter(|share| share.value > 0.);
        shares.map(|share| (share.text.replace('%', ""), part(by, share.value))).collect::<Map<_, _>>()
    };
    let scales: Vec<(&str, (u32, u32))> = choices(&|o| o.key == "scaling_mode").map(|scale| (scale.text, ratio(scale.text))).collect();
    let stood_in = |(a, b): (u32, u32)| part(dlss::DLSS, f64::from(a) / f64::from(b));
    let ultra = [("ultra_quality".to_owned(), part(dlss::DLSS, 0.77))];
    json!({
        "output": name,
        "modes": modes.map(|mode| (mode.text.replace(' ', "_"), part(dlss::DLSS, mode.value))).chain(ultra).collect::<Map<_, _>>(),
        "percents": percents(dlss::DLSS),
        "xess": percents(dlss::XESS),
        "own": scales.iter().map(|&(name, ratio)| (name.to_owned(), json!(text(dlss::own_render_of(output, ratio))))).collect::<Map<_, _>>(),
        "stood_in": scales.iter().map(|&(name, ratio)| (name.to_owned(), stood_in(ratio))).collect::<Map<_, _>>(),
    })
}

#[test]
fn a_screen_offers_the_same_sizes_in_both_programs() {
    let mut rows: Vec<String> = OUTPUTS.iter().map(|name| drawn(name).to_string()).collect();
    for (name, modes) in SCREENS {
        for (at, file) in files().iter().enumerate() {
            for console in if at < 2 { &["series-x", "series-s"][..] } else { &["series-x"] } {
                rows.push(row(name, modes, console, file).to_string());
            }
        }
    }
    let now = format!("[\n{}\n]\n", rows.join(",\n"));
    if let Some(out) = std::env::var_os(OUT) {
        std::fs::write(out, &now).unwrap();
    }
    let known = KNOWN.replace('\r', "");
    let differs = now.lines().zip(known.lines()).find(|(now, known)| now != known);
    assert!(
        now == known,
        "the sizes offered are no longer the ones the launcher's tests know.\nNow:   {}\nKnown: {}\nWith {OUT} set to the path of \
         launcher/src/launcher/testdata/case-output-sizes.json this test writes them again; then run the launcher's settingsSync suite.",
        differs.map_or("", |(now, _)| now),
        differs.map_or("", |(_, known)| known),
    );
}
