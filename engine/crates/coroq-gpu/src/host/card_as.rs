// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use windows::core::{Error, HRESULT};

use super::vendor_profile::NVIDIA;

mod adapter;
mod device;
mod program;
mod sheet;
#[cfg(test)]
mod matrix;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use device::{is_program, parts};
use sheet::{Offer, Sheet};
#[cfg(test)]
pub(crate) use sheet::{Feature, SHEETS};

const SWITCH: &str = "COROQ_CARD_AS";

type Asked = Result<Option<&'static Sheet>, String>;

fn asked_in(value: Option<&str>) -> Asked {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
    sheet::named(value).map(Some).ok_or_else(|| {
        format!("{SWITCH}={value} names no card this test's switch knows; it takes one of {}", sheet::words())
    })
}

fn asked() -> &'static Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    ASKED.get_or_init(|| asked_in(std::env::var(SWITCH).ok().as_deref()))
}

pub(crate) fn sheet() -> Option<&'static Sheet> {
    asked().as_ref().ok().copied().flatten()
}

pub(crate) fn lacks_upload_heaps() -> bool {
    sheet().is_some_and(|sheet| !sheet.offer.features.has(sheet::Feature::UploadHeaps))
}

fn wanted() -> windows::core::Result<Option<&'static Sheet>> {
    asked().as_ref().map(|sheet| *sheet).map_err(|why| Error::new(E_INVALIDARG, why.as_str()))
}

pub(crate) fn adapter(chosen: Option<&IDXGIAdapter1>) -> windows::core::Result<()> {
    match wanted()? {
        Some(sheet) => adapter::pose(chosen, sheet),
        None => Ok(()),
    }
}

pub(crate) fn device(device: &ID3D12Device) -> windows::core::Result<()> {
    let Some(sheet) = wanted()? else { return Ok(()) };
    if let Some((real, kept)) = device::pose(device, sheet)? {
        tracing::warn!(target: "coroq_gpu::host", "{}", line(sheet, &real, &kept));
    }
    Ok(())
}

pub(crate) fn architecture() -> Option<[u32; 2]> {
    sheet().map(|sheet| sheet.architecture).filter(|&[architecture, _]| architecture != 0)
}

pub(crate) fn nvidia_tools() -> bool {
    sheet().is_none_or(|sheet| sheet.vendor == NVIDIA && !adapter::software())
}

pub(crate) fn room() -> u64 {
    sheet().filter(|_| !adapter::software()).map_or(0, |sheet| sheet.budget_mb << 20)
}

pub(crate) fn real_memory(dedicated: u64) -> u64 {
    adapter::real_memory().unwrap_or(dedicated)
}

fn tier(value: i32, unit: i32) -> String {
    match value {
        0 => "none".to_owned(),
        _ => format!("tier {}.{}", value / unit, value % unit),
    }
}

fn line(sheet: &Sheet, real: &Offer, kept: &Offer) -> String {
    let list = |features: sheet::Features| features.names().collect::<Vec<_>>().join(", ");
    let or_none = |text: String| if text.is_empty() { "nothing".to_owned() } else { text };
    let mut text = format!(
        "card simulation: SIMULATED, {} answers as a {} [{:04x}:{:04x}] ({SWITCH}, a test's switch, unset by default): \
         shader model {}.{}, ray tracing {}, heaps of tier {}, tiled resources of tier {}, waves of {} to {}, {} MB of \
         its own memory, a budget of {} MB; taken away: {}; requests that card would refuse are refused and said; its \
         speed, its driver and the makers' runtimes stay the real card's",
        adapter::real_name(),
        sheet.name,
        sheet.vendor,
        sheet.device,
        kept.shader_model >> 4,
        kept.shader_model & 15,
        tier(kept.ray_tracing, 10),
        kept.resource_heaps,
        kept.tiled,
        kept.waves[0],
        kept.waves[1],
        sheet.own_mb,
        sheet.budget_mb,
        or_none(list(real.features.less(kept.features))),
    );
    let more = sheet.offer.features.less(kept.features);
    if more != sheet::Features::NONE {
        text += &format!("; the real card has not: {}", list(more));
    }
    if sheet.offer.waves != kept.waves {
        text += &format!("; that card's waves are of {} to {}, the real card has none of them", sheet.offer.waves[0], sheet.offer.waves[1]);
    }
    if !sheet.unsure.is_empty() {
        text += &format!("; not certain: {}", sheet.unsure);
    }
    text
}

static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

const SAID_MOST: usize = 256;

fn refused(what: &str, why: &str) -> HRESULT {
    let text = format!("{what}: {why}");
    let mut said = REFUSED.lock().unwrap_or_else(|e| e.into_inner());
    if said.len() < SAID_MOST && !said.contains(&text) {
        let name = sheet().map_or("", |sheet| sheet.name);
        tracing::warn!(target: "coroq_gpu::host", "card simulation: refused, as a {name} would refuse it: {text}");
        said.push(text);
    }
    E_INVALIDARG
}

#[cfg(test)]
pub(crate) fn refusals() -> Vec<String> {
    REFUSED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
