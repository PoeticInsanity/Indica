// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::core::{Result, s};

use crate::host::compile;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_COMPILED";

macro_rules! with_the_engine {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/host/middle/compiled/", $name, ".cso"))
    };
}

pub(super) use with_the_engine;

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: its own programs come compiled with the engine, and are no longer compiled at each start \
             ({SWITCH}: on with it, 0 off)"
        );
        on
    })
}

pub(super) fn code(with_the_engine: &[u8], source: &str) -> Result<Vec<u8>> {
    taken(asked(), with_the_engine).map_or_else(|| at_the_start(source), |code| Ok(code.to_vec()))
}

fn taken(asked: bool, with_the_engine: &[u8]) -> Option<&[u8]> {
    Some(with_the_engine).filter(|code| asked && !code.is_empty())
}

#[cfg(not(test))]
fn at_the_start(source: &str) -> Result<Vec<u8>> {
    compile(source, s!("main"), s!("cs_5_1"))
}

#[cfg(test)]
fn at_the_start(source: &str) -> Result<Vec<u8>> {
    static KNOWN: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    if let Some(code) = super::lock(&KNOWN).get(source) {
        return Ok(code.clone());
    }
    let code = compile(source, s!("main"), s!("cs_5_1"))?;
    super::lock(&KNOWN).insert(source.to_owned(), code.clone());
    Ok(code)
}

#[cfg(test)]
mod tests;
