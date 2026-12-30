// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::sync_tests::spoken;
use super::*;

const OUT: &str = "COROQ_TEST_SETTINGS_PRESETS";
const KNOWN: &str = include_str!("../../../../../../../launcher/src/launcher/testdata/case-settings-presets.json");

struct Pc {
    card: Tier,
    name: &'static str,
    vendor: u32,
    mib: u64,
    ram_gib: u64,
    screen: [u32; 2],
    traces: bool,
    latency: Option<&'static str>,
    gets: Value,
}

impl Pc {
    fn machine(&self, now: &Fields) -> Machine {
        Machine {
            card: Some(self.card),
            name: self.name.into(),
            gib: whole_gib(self.mib),
            screen: Some(self.screen),
            lines: output_of(now, Some(self.screen), false).pixels[1],
            generates: true,
            traces: self.traces,
            xess: true,
            console: "series-x",
            latency: self.latency.map(Into::into),
            recommended: recommended(now),
        }
    }

    fn head(&self) -> Value {
        json!({
            "name": self.name, "vendor": self.vendor, "mib": self.mib, "ram_gib": self.ram_gib, "screen": self.screen,
            "traces": self.traces, "gets": self.gets,
        })
    }
}

fn pc(card: Tier, name: &'static str, mib: u64, screen: [u32; 2], gets: [&str; 3], texture_detail: u32) -> Pc {
    let (vendor, latency) = match card {
        Tier::Amd => (0x1002, None),
        Tier::Intel => (0x8086, None),
        _ => (0x10de, Some("NVIDIA Reflex")),
    };
    let [upscaler, dlss_mode, ray_tracing_mode] = gets;
    let reflex = if vendor == 0x10de { "on" } else { "off" };
    let gets = json!({
        "upscaler": upscaler, "dlss_mode": dlss_mode, "reflex": reflex, "frame_generation": "off",
        "texture_detail": texture_detail, "ray_tracing_mode": ray_tracing_mode,
    });
    let traces = card != Tier::OtherNvidia;
    Pc { card, name, vendor, mib, ram_gib: if mib < 9000 { 16 } else { 32 }, screen, traces, latency, gets }
}

fn pcs() -> [Pc; 7] {
    [
        pc(Tier::Rtx50, "NVIDIA GeForce RTX 5080", 16303, [3840, 2160], ["dlss", "quality", "dxr"], 0),
        pc(Tier::Rtx30, "NVIDIA GeForce RTX 3080", 10053, [2560, 1440], ["dlss", "quality", "dxr"], 0),
        pc(Tier::Amd, "AMD Radeon RX 6600", 8176, [2560, 1440], ["fsr", "performance", "dxr"], 1),
        pc(Tier::Rtx40, "NVIDIA GeForce RTX 4060", 8188, [1920, 1080], ["dlss", "quality", "dxr"], 1),
        pc(Tier::Intel, "Intel(R) Arc(TM) A770 Graphics", 16288, [2560, 1440], ["xess", "performance", "off"], 0),
        pc(Tier::OtherNvidia, "NVIDIA GeForce GTX 1660 Ti", 5991, [1920, 1080], ["fsr", "performance", "off"], 2),
        pc(Tier::Rtx50, "NVIDIA GeForce RTX 5090", 32607, [3840, 2160], ["dlss", "quality", "dxr"], 0),
    ]
}

fn mine() -> Vec<Own> {
    let own = |name: &str, settings: Value| Own { name: name.into(), settings: flat(&settings) };
    vec![
        own("Bare", json!({ "dlss_mode": "custom", "render_scale": 77, "frame_generation": "3x", "frame_generation_multiplier": 3 })),
        own(
            "Evening",
            json!({
                "upscaler": "fsr", "dlss_mode": "balanced", "crowd_density": 50, "frame_rate_cap": 60, "skip_intro": "off",
                "language": "fr", "vram_limit_mb": 6144, "rr_model": "d", "display": { "hdr": "on", "monitor": "MONITOR" },
                "title_settings": { "resolution": "3840x2160", "water_simulation_quality": "ultra", "gamma": "20" },
            }),
        ),
    ]
}

fn walks(at: usize, pc: &Pc) -> Vec<(Value, Vec<Value>)> {
    let pick = |id: &str| json!({ "pick": id });
    let put = |settings: Value| json!({ "put": settings });
    let revert = || json!({ "revert": true });
    let still = || put(json!({}));
    let back = || json!({ "back": true });
    let raised = json!({
        "upscaler": "off", "dlss_mode": "dlaa", "sharpen": 0.3, "frame_generation": "4x", "frame_generation_multiplier": 4, "mfg_unlocker": false,
        "texture_detail": 2, "draw_distance": 200, "crowd_density": 40, "vram_limit_mb": 8192, "skip_intro": "off", "rr_model": "f",
        "rt_experimental": "on", "async_compute_queue": "on", "fg_motion_repair": "off", "first_person": true,
        "title_settings": { "gamma": "20", "water_simulation_quality": "ultra", "directional_shadow_quality": "ultra", "resolution": "1920x1080" },
    });
    let older = json!({
        "upscaler": "auto", "dlss_mode": "custom", "render_scale": 67, "reflex": null, "texture_detail": "1 level down",
        "frame_generation": "on", "frame_generation_multiplier": 3, "ray_tracing_mode": "console", "dlss_fg_rtx2030": false,
        "mfg_unlocker": false,
        "preset": { "name": "Gone", "settings": { "upscaler": "fsr" } },
    });
    let from_another_pc = json!({
        "upscaler": "dlss", "dlss_mode": "dlaa", "draw_distance": 200, "frame_generation": "2x", "frame_generation_multiplier": 2,
        "reflex": "on", "preset": { "id": "5090-dlaa", "settings": { "dlss_mode": "dlaa", "draw_distance": 200 } },
    });
    let mut all = vec![
        (raised, vec![still(), pick("quality"), pick("console")]),
        (older, vec![still(), pick("quality"), put(json!({ "texture_detail": 2 })), pick("ps5pro")]),
        (from_another_pc, vec![still(), pick("quality"), pick("balanced")]),
    ];
    if at < 3 {
        let world = json!({ "crowd_density": 50, "rr_model": "e", "reflex": "boost", "title_settings": { "water_simulation_quality": "high" } });
        all.push((
            json!({ "mfg_unlocker": false }),
            vec![
                still(),
                pick("balanced"),
                put(json!({ "upscaler": "auto" })),
                pick("quality"),
                put(world.clone()),
                revert(),
                put(world),
                pick("console"),
                put(json!({ "dlss_mode": "custom", "render_scale": 75 })),
                put(json!({ "render_scale": 60 })),
                put(json!({ "dlss_mode": "performance" })),
                pick("console"),
                put(json!({ "reflex": "boost", "frame_rate_cap": 60 })),
                pick("ps5pro"),
                put(json!({ "title_settings": { "texture_streaming_quality": "ultra" } })),
                pick("Evening"),
                put(json!({ "dlss_mode": "dlaa", "title_settings": { "gamma": "12" } })),
                pick("Bare"),
                put(json!({ "dlss_mode": "quality" })),
                revert(),
                pick("balanced"),
                back(),
                pick("ps5pro"),
                put(json!({ "crowd_density": 100, "display": { "mode": "windowed" } })),
                back(),
                back(),
            ],
        ));
    }
    if pc.name.ends_with("5090") {
        all.push((json!({}), vec![pick("ps5pro"), put(json!({ "dlss_rr": false })), pick("quality"), pick("balanced"), back()]));
    }
    all
}

fn next(step: &Value, now: &Fields, pc: &Machine, mine: &[Own]) -> Fields {
    if step["revert"] == json!(true) {
        return overlaid(now, &back_of(now, pc, mine).expect("a preset to go back to"));
    }
    if let Some(settings) = step.get("put") {
        return overlaid(now, &flat(settings));
    }
    let asked = |one: &Listed| match one {
        Listed::Built(built) => step["pick"] == json!(built.id()),
        Listed::Own(own) => step["pick"] == json!(own.name),
        Listed::Custom(_) => step["back"] == json!(true),
        Listed::Elsewhere(_) => false,
    };
    let one = listed(now, pc, mine).into_iter().find(asked).unwrap_or_else(|| panic!("{step} is not in the list"));
    after_pick(one, now, pc, mine)
}

fn said(custom: &Value) -> Value {
    let settings: Fields = flat(&custom["settings"]).into_iter().filter(|(_, value)| !value.is_null()).collect();
    let mut said = custom.clone();
    said["settings"] = Value::Object(nested(settings.iter()));
    said
}

fn wrote(before: &Fields, after: &Fields) -> Value {
    let put = |(path, value): (&String, &Value)| (path.clone(), if path == CUSTOM { said(value) } else { value.clone() });
    let mut put: Map<String, Value> = after.iter().filter(|(path, value)| before.get(*path) != Some(value)).map(put).collect();
    let gone: Vec<&String> = before.keys().filter(|path| !after.contains_key(*path)).collect();
    if !gone.is_empty() {
        put.insert("-".into(), json!(gone));
    }
    Value::Object(put)
}

fn lines_now(now: &Fields, pc: &Machine, mine: &[Own]) -> Vec<String> {
    let there = listed(now, pc, mine).into_iter().filter(|one| !matches!(one, Listed::Elsewhere(_)));
    there.map(|one| shown_of(&one, now, pc).line).collect()
}

fn walked(pc: &Pc, start: Value, steps: Vec<Value>, mine: &[Own]) -> String {
    let mut file = start.as_object().unwrap().clone();
    file.insert("recommended".into(), pc.gets.clone());
    let mut now = editor::flat(&file);
    let mut told = Vec::new();
    let mut text = format!("{{\"file\":{},\"steps\":[", json!(start));
    for (at, step) in steps.into_iter().enumerate() {
        let after = next(&step, &now, &pc.machine(&now), mine);
        let machine = pc.machine(&after);
        let in_use = in_use_of(&after, &machine, mine);
        let mut row = json!({
            "do": step,
            "wrote": wrote(&now, &after),
            "changed": in_use.changed,
            "in_use": match in_use.from { Name::Built(id) => id.to_owned(), Name::Own(name) => name },
            "texts": spoken(|| lines_now(&after, &machine, mine).join("\n")),
        });
        let lines = lines_now(&after, &machine, mine);
        if lines != told {
            row["lines"] = json!(lines);
            told = lines;
        }
        text += &format!("{}\n{row}", if at == 0 { "" } else { "," });
        now = after;
    }
    text + "\n]}"
}

#[test]
fn every_preset_does_the_same_in_both_programs() {
    let mine = mine();
    let own: Vec<Value> = mine.iter().map(|own| json!({ "name": own.name, "settings": nested(own.settings.iter()) })).collect();
    let kept: Vec<String> = flat(&custom_now(&Fields::new(), &mine)["settings"]).into_keys().collect();
    let mut text = format!("{{\"own\":{},\n\"custom\":{},\n\"pcs\":[", json!(own), json!(kept));
    for (at, pc) in pcs().iter().enumerate() {
        let machine = pc.machine(&Fields::new());
        let mut head = pc.head();
        head["list"] = Built::all().filter(|built| built.offered(&machine)).map(Built::id).collect();
        let head = head.to_string();
        let walks: Vec<String> = walks(at, pc).into_iter().map(|(start, steps)| walked(pc, start, steps, &mine)).collect();
        let comma = if at == 0 { "" } else { "," };
        text += &format!("{comma}\n{},\"walks\":[\n{}\n]}}", head.strip_suffix('}').unwrap(), walks.join(",\n"));
    }
    text += "\n]}\n";
    let read: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(read["pcs"].as_array().map(Vec::len), Some(7));
    if let Some(out) = std::env::var_os(OUT) {
        std::fs::write(out, &text).unwrap();
    }
    let known = KNOWN.replace('\r', "");
    let differs = text.lines().zip(known.lines()).find(|(now, known)| now != known);
    assert!(
        text == known,
        "the presets no longer do what the launcher's tests know.\nNow:   {}\nKnown: {}\nWith {OUT} set to the path of \
         launcher/src/launcher/testdata/case-settings-presets.json this test writes them again; then run the launcher's settingsSync suite.",
        differs.map_or("", |(now, _)| now),
        differs.map_or("", |(_, known)| known),
    );
}
