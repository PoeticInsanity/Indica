// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;

use super::program;
use super::sheet::{Feature, SHEETS, Sheet};
use super::tests::{is_the_child, of_each_card};
use crate::host::{capabilities, vendor_profile};
use crate::memory::{ballast, card_budget};
use crate::platform;
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::low_latency::Row;
use crate::presentation::middle_image::{self, Start, Stopped};
use crate::presentation::upscale::dlss;
use crate::raytracing::structures::{self, Standing};

const KEPT: &str = include_str!("cards.json");
const LAUNCHERS: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-1222-cards.json");
const WRITE: &str = "COROQ_TEST_WRITE_CARDS";
const DECIDED: &str = "card= ";
const SAID: &str = "card| ";

fn folder() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), PathBuf::from)
}

fn quoted(text: &str) -> String {
    assert!(!text.contains(['"', '\\']) && !text.contains(char::is_control), "{text}");
    format!("\"{text}\"")
}

fn object(fields: &[(&str, String)]) -> String {
    let fields: Vec<String> = fields.iter().map(|(name, value)| format!("\"{name}\": {value}")).collect();
    format!("{{{}}}", fields.join(", "))
}

fn probed(sheet: &Sheet) -> String {
    let offer = &sheet.offer;
    let has = |feature| offer.features.has(feature).to_string();
    object(&[
        ("name", quoted(sheet.name)),
        ("vendor", sheet.vendor.to_string()),
        ("device", sheet.device.to_string()),
        ("vram", (sheet.own_mb << 20).to_string()),
        ("budget", (sheet.budget_mb << 20).to_string()),
        ("probed", true.to_string()),
        ("fl12", true.to_string()),
        ("uma", offer.shared_memory.to_string()),
        ("sm66", (offer.shader_model >= 0x66).to_string()),
        ("mesh", has(Feature::Mesh)),
        ("barycentrics", has(Feature::Barycentrics)),
        ("bindless", true.to_string()),
        ("root11", true.to_string()),
        ("barriers", has(Feature::Barriers)),
        ("upload_heap", has(Feature::UploadHeaps)),
        ("dxr", offer.ray_tracing.to_string()),
        ("wave_min", offer.waves[0].to_string()),
        ("wave_max", offer.waves[1].to_string()),
    ])
}

fn tier_word(tier: i32) -> String {
    if tier == 0 { "none".to_owned() } else { format!("{}.{}", tier / 10, tier % 10) }
}

fn decided(sheet: &Sheet) -> String {
    crate::host::install_warp_or_say_why();
    let extra_frames = (middle_image::word(), middle_image::kept_out());
    let refusal = platform::graphics_on(true).err().map(|why| why.summary);
    let mut fields = vec![
        ("starts", refusal.is_none().to_string()),
        ("refusal", refusal.as_deref().map_or("null".to_owned(), quoted)),
    ];
    let Some(host) = crate::host::made() else { return object(&fields) };

    let tier = offer::tier();
    let rtx = matches!(tier, Tier::Rtx20 | Tier::Rtx30 | Tier::Rtx40 | Tier::Rtx50);
    let standing = structures::standing();
    let vendor = crate::host::made_vendor().expect("the device's card");
    let latency = match Row::of_vendor(vendor).expect("a maker the layer knows") {
        Row::Reflex => "reflex",
        Row::AntiLag => "anti_lag",
        Row::Xell => "xell",
    };
    let held = ballast::effective_size() >> 20;

    assert_eq!(vendor_profile::card(), (sheet.vendor, sheet.device), "{}", sheet.word);
    assert_eq!(host.mesh_shaders(), sheet.offer.features.has(Feature::Mesh), "{}", sheet.word);
    assert_eq!(standing == Standing::On, sheet.offer.ray_tracing >= 11, "{}: {standing:?}", sheet.word);
    assert_eq!(structures::queries(), standing == Standing::On, "{}", sheet.word);
    let compacts = vendor == vendor_profile::NVIDIA && tier != Tier::Rtx50;
    assert_eq!(structures::compacts_prebuilt(), compacts, "{}", sheet.word);
    assert_eq!(offer::video_memory_mb(), Some(sheet.own_mb), "{}", sheet.word);
    let figures = card_budget::figures_now().expect("the card's budget");
    let budget = figures.budget >> 20;
    assert!((sheet.budget_mb / 2..=sheet.budget_mb).contains(&budget), "{}: a budget of {budget} MB", sheet.word);
    assert!(held >= sheet.budget_mb, "{}: {held} MB held, {} MB of budget", sheet.word, sheet.budget_mb);

    let said = capabilities::said(host);
    let shared = card_budget::share_pool();
    assert_eq!(said.contains("host copies SHARED"), shared, "{}: {said}", sheet.word);
    assert!(!shared, "{}: {said}", sheet.word);
    let rays = standing == Standing::On;
    let kept_out = match sheet.budget_mb {
        6_656..8_192 | 10_752..12_288 if sheet.budget_mb <= sheet.own_mb => Some(Stopped::SettingsFillTheCard),
        ..12288 if rays && vendor == vendor_profile::INTEL => Some(Stopped::RaysNeedMemory),
        ..12288 if rays => Some(Stopped::RaysNotTried),
        ..8192 => Some(Stopped::CardShort),
        _ => None,
    };
    let chosen = (if kept_out.is_none() { "auto" } else { "0" }, kept_out);
    assert_eq!(extra_frames, chosen, "{}: chosen before anything looked at the card's memory, in 4K as nothing says otherwise", sheet.word);
    let left_to_the_card = Start { upscaler_by_card: true, ..Start::default() };
    let (own, automatic) = (middle_image::upscaler_of_the_card(), dlss::automatic(rtx).to_ascii_lowercase());
    assert_eq!(own.trim_end_matches("-4"), automatic, "{}: the upscaler it takes by itself", sheet.word);
    assert_eq!(middle_image::upscales_apart(left_to_the_card), middle_image::unsupported(own), "{}: {own}", sheet.word);
    let rebuilt = middle_image::regenerates(Start { regenerates: true, ..Start::default() });
    assert_eq!(rebuilt, crate::pipeline::is_rdna4(sheet.vendor, sheet.device), "{}: Ray Regeneration", sheet.word);
    assert_eq!(middle_image::fsr4_by_itself(), rebuilt, "{}: FSR 4 with FSR left to Auto", sheet.word);

    println!("\n{SAID}{said}");
    println!("{SAID}{}", vendor_profile::line(vendor_profile::card(), |_| None));
    println!(
        "{SAID}memory: {held} MB held, budget {budget} MB, alias pool {}, limit steps {:?}",
        if shared { "shared" } else { "one copy each" },
        card_budget::limits::menu_steps()
    );
    fields.extend([
        ("tier", quoted(tier.word())),
        ("memory_mb", sheet.own_mb.to_string()),
        ("held_mb", held.to_string()),
        ("dxr", quoted(&tier_word(sheet.offer.ray_tracing))),
        ("rays", (standing == Standing::On).to_string()),
        ("mesh", host.mesh_shaders().to_string()),
        ("upscaler", quoted(&dlss::automatic(rtx).to_ascii_lowercase())),
        ("latency", quoted(latency)),
    ]);
    object(&fields)
}

#[test]
fn every_card_starts_or_says_why_and_decides_as_kept() {
    if is_the_child() {
        println!("\n{DECIDED}{}", decided(super::sheet().expect("the card asked for")));
        return;
    }
    let mut now = String::from("[\n");
    let cards = of_each_card(module_path!(), "every_card_starts_or_says_why_and_decides_as_kept");
    for (at, (sheet, said)) in cards.iter().enumerate() {
        let decided = said.lines().find_map(|line| line.strip_prefix(DECIDED)).expect("what the card decides");
        for line in said.lines().filter_map(|line| line.strip_prefix(SAID)) {
            println!("{}: {line}", sheet.word);
        }
        let end = if at + 1 == cards.len() { "" } else { "," };
        now += &format!(
            "  {{\n    \"card\": {},\n    \"gpu\": {},\n    \"engine\": {decided}\n  }}{end}\n",
            quoted(sheet.word),
            probed(sheet)
        );
    }
    now += "]\n";
    if std::env::var(WRITE).as_deref() == Ok("1") {
        let here = folder();
        for path in ["src/host/card_as/cards.json", "../../../launcher/src/launcher/testdata/case-1222-cards.json"] {
            std::fs::write(here.join(path), &now).expect("the table of cards");
        }
        return;
    }
    assert!(now == KEPT.replace('\r', ""), "the cards decide otherwise than cards.json; {WRITE}=1 writes this:\n{now}");
    assert!(KEPT == LAUNCHERS, "copy cards.json over the launcher's case-1222-cards.json");
}

#[test]
fn every_program_the_engine_ships_runs_on_every_card_that_starts() {
    fn programs(folder: PathBuf, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
            let path = entry.expect("a file").path();
            if path.is_dir() {
                programs(path, found);
            } else if path.extension().is_some_and(|ext| ext == "dxil") {
                found.push(path);
            }
        }
    }
    let here = folder();
    let mut found = Vec::new();
    for kept in ["../../shaders/replace-dxil", "build/kernels", "src/pipeline/host"] {
        programs(here.join(kept), &mut found);
    }
    assert!(found.len() > 200, "{} programs", found.len());
    let mut refused = Vec::new();
    for path in found {
        let code = std::fs::read(&path).expect("a program");
        assert!(program::read(&code).is_some(), "{}", path.display());
        let intels = path.components().any(|part| part.as_os_str() == "intel");
        for sheet in SHEETS.iter().filter(|sheet| sheet.offer.features.has(Feature::Barriers)) {
            if intels && sheet.vendor != vendor_profile::INTEL {
                continue;
            }
            match program::missing(&sheet.offer, &code) {
                Some(why) if sheet.offer.ray_tracing < 11 && why == "a program with ray queries" => {}
                Some(why) => refused.push(format!("{}: {}: {why}", sheet.word, path.display())),
                None => {}
            }
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}
