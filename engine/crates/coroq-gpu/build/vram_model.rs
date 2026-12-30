// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::design::{self, Json};

const WHOLE: [&str; 29] = [
    "reserve_percent",
    "reserve_min",
    "reserve_max",
    "split",
    "rays_s",
    "rays_x",
    "output_min",
    "output_max",
    "internal_min",
    "internal_max",
    "int8_discount",
    "alternate_generator",
    "neural_base",
    "warp",
    "warp_with_fg",
    "stream_divisor",
    "stream_cap_mib",
    "stream_wine_divisor",
    "stream_wine_cap_mib",
    "stream_x",
    "stream_s",
    "stream_min",
    "stream_max",
    "kept_divisor",
    "kept_min",
    "kept_max",
    "margin_divisor",
    "margin_min",
    "over",
];

const RATES: [&str; 9] = [
    "output_pixels",
    "internal_pixels",
    "output_rate",
    "internal_rate",
    "feature_rate",
    "neural_rate",
    "warp_rate",
    "stream_percent",
    "kept_percent",
];

const TIERS: [(&str, usize); 8] = [
    ("series_s", 2),
    ("series_x", 2),
    ("pro", 2),
    ("amd", 2),
    ("texture_one", 2),
    ("texture_two", 2),
    ("rr", 2),
    ("fg", 3),
];

fn whole(name: &str, v: &Json) -> Result<i64, String> {
    match v {
        Json::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => Ok(*n as i64),
        _ => Err(format!("{name}: a whole number expected")),
    }
}

fn rate(name: &str, v: &Json) -> Result<f64, String> {
    match v {
        Json::Num(n) if n.is_finite() => Ok(*n),
        _ => Err(format!("{name}: a number expected")),
    }
}

fn rust(root: &Json) -> Result<String, String> {
    let Json::Obj(fields) = root else { return Err("an object expected".into()) };
    let known = WHOLE.len() + RATES.len() + TIERS.len() + 1;
    if fields.len() != known {
        return Err(format!("{} fields, {known} expected", fields.len()));
    }
    let field = |name: &str| root.get(name).ok_or_else(|| format!("{name}: missing"));
    let mut code = String::from("pub(crate) const MODEL: Model = Model {\n");
    for name in WHOLE {
        writeln!(code, "    {name}: {},", whole(name, field(name)?)?).map_err(|e| e.to_string())?;
    }
    for name in RATES {
        writeln!(code, "    {name}: {:?},", rate(name, field(name)?)?).map_err(|e| e.to_string())?;
    }
    for (name, len) in TIERS {
        let Json::Arr(items) = field(name)? else { return Err(format!("{name}: a list expected")) };
        if items.len() != len {
            return Err(format!("{name}: {len} numbers expected"));
        }
        let values = items.iter().map(|v| whole(name, v).map(|n| n.to_string())).collect::<Result<Vec<_>, _>>()?;
        writeln!(code, "    {name}: [{}],", values.join(", ")).map_err(|e| e.to_string())?;
    }
    let Json::Obj(scales) = field("scales")? else { return Err("scales: an object expected".into()) };
    code += "    scales: &[\n";
    for (mode, ratio) in scales {
        let Json::Arr(parts) = ratio else { return Err(format!("scales.{mode}: a list expected")) };
        let [a, b] = parts.as_slice() else { return Err(format!("scales.{mode}: two numbers expected")) };
        let (a, b) = (rate(mode, a)?, rate(mode, b)?);
        if !(a > 0.0 && b >= a) {
            return Err(format!("scales.{mode}: a part of the output expected"));
        }
        writeln!(code, "        ({mode:?}, [{a:?}, {b:?}]),").map_err(|e| e.to_string())?;
    }
    code += "    ],\n};\n";
    Ok(code)
}

pub fn generate() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let path = root.join("../../assets/vram-model.json");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rerun-if-changed={}", root.join("build/vram_model.rs").display());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let json = design::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let code = rust(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("vram_model.rs");
    std::fs::write(&out, code).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}
