// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE, D3D12_FEATURE_D3D12_OPTIONS16,
    D3D12_FEATURE_DATA_D3D12_OPTIONS16, D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_MEMORY_POOL_L1,
    ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4,
};

pub(crate) const AUTO_DEDICATED: u64 = 12 << 30;

pub(crate) const FED_HEAP_DIRECT_AUTO: bool = true;

pub(crate) const SCRATCH_IN_CARD_AUTO: bool = true;

pub(crate) const TABLES_IN_CARD_AUTO: bool = true;

pub(crate) const OBJECT_DIRECT_AUTO: bool = true;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Off,
    On,
    Auto,
}

impl Setting {
    pub(crate) fn of_auto(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(v) if v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true") => Self::On,
            Some(v) if v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false") => Self::Off,
            _ => Self::Auto,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Auto => "auto",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Card {
    pub(crate) typed: bool,
    pub(crate) rebar: bool,
    pub(crate) dedicated: u64,
}

pub(crate) const MASTER_SWITCH: &str = "COROQ_REBAR";

fn master_on(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

pub(crate) fn master() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| master_on(std::env::var(MASTER_SWITCH).ok().as_deref()))
}

fn setting_with(own: Option<&str>, master: bool) -> Setting {
    match own.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => Setting::of_auto(Some(v)),
        None if !master => Setting::Off,
        None => Setting::Auto,
    }
}

pub(crate) fn asked(switch: &str) -> Setting {
    setting_with(std::env::var(switch).ok().as_deref(), master())
}

pub(crate) fn decide(setting: Setting, card: Card) -> bool {
    match setting {
        Setting::Off => false,
        Setting::On => card.typed,
        Setting::Auto => card.typed && card.rebar && card.dedicated >= AUTO_DEDICATED,
    }
}

pub(crate) fn decide_mapped(setting: Setting, card: Card, auto_on: bool) -> bool {
    match setting {
        Setting::Off => false,
        Setting::On => card.typed,
        Setting::Auto => auto_on && card.typed && card.rebar,
    }
}

pub(crate) fn decide_fed_heap_direct(setting: Setting, card: Card) -> bool {
    decide_mapped(setting, card, FED_HEAP_DIRECT_AUTO)
}

fn card(device: &ID3D12Device) -> Card {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
    let typed = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS16,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    }
    .is_ok()
        && options.GPUUploadHeapSupported.as_bool();
    let rebar = typed && {
        let heap = unsafe { device.GetCustomHeapProperties(0, D3D12_HEAP_TYPE_GPU_UPLOAD) };
        heap.MemoryPoolPreference == D3D12_MEMORY_POOL_L1
            && heap.CPUPageProperty != D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE
    };
    let dedicated = unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid()))
            .and_then(|adapter| adapter.GetDesc1())
    }
    .map_or(0, |desc| crate::memory::ballast::capped(desc.DedicatedVideoMemory as u64));
    Card {
        typed,
        rebar,
        dedicated,
    }
}

static CARD: OnceLock<Card> = OnceLock::new();

fn card_of(device: &ID3D12Device) -> Card {
    *CARD.get_or_init(|| card(device))
}

static CHOSEN: OnceLock<bool> = OnceLock::new();

pub(crate) fn on(device: &ID3D12Device) -> bool {
    *CHOSEN.get_or_init(|| {
        decide(asked("COROQ_GPU_UPLOAD_HEAPS"), card_of(device))
    })
}

pub(crate) fn chosen() -> bool {
    CHOSEN.get().copied().unwrap_or(false)
}

static FED_DIRECT: OnceLock<bool> = OnceLock::new();

pub(crate) fn fed_heap_direct_on(device: &ID3D12Device) -> bool {
    *FED_DIRECT.get_or_init(|| {
        decide_fed_heap_direct(asked("COROQ_FED_HEAP_DIRECT"), card_of(device))
    })
}

pub(crate) fn fed_heap_direct() -> bool {
    FED_DIRECT.get().copied().unwrap_or(false)
}

static SCRATCH: OnceLock<bool> = OnceLock::new();
static TABLES: OnceLock<bool> = OnceLock::new();
static OBJECTS: OnceLock<bool> = OnceLock::new();

pub(crate) fn object_direct() -> bool {
    OBJECTS.get().copied().unwrap_or(false)
}

fn decided(cell: &OnceLock<bool>, device: &ID3D12Device, switch: &str, auto_on: bool) -> bool {
    *cell.get_or_init(|| {
        decide_mapped(asked(switch), card_of(device), auto_on)
    })
}

pub(crate) fn scratch_in_card() -> bool {
    SCRATCH.get().copied().unwrap_or(false)
}

pub(crate) fn tables_in_card() -> bool {
    TABLES.get().copied().unwrap_or(false)
}

pub(crate) fn card_mapped() -> bool {
    CARD.get().is_some_and(|c| c.typed)
}

pub(crate) fn report(device: &ID3D12Device) {
    let card = card_of(device);
    let upload_setting = asked("COROQ_GPU_UPLOAD_HEAPS");
    let direct_setting = asked("COROQ_FED_HEAP_DIRECT");
    let word = |switch: &str| asked(switch).word();
    let upload = on(device);
    let direct = fed_heap_direct_on(device);
    let scratch = decided(&SCRATCH, device, "COROQ_SCRATCH_IN_CARD", SCRATCH_IN_CARD_AUTO);
    let tables = decided(&TABLES, device, "COROQ_TABLES_IN_CARD", TABLES_IN_CARD_AUTO);
    let objects = decided(&OBJECTS, device, "COROQ_OBJECT_DIRECT", OBJECT_DIRECT_AUTO);
    let yes = |on: bool| if on { "on" } else { "off" };
    tracing::info!(
        heap_type = card.typed,
        resizable_bar = card.rebar,
        dedicated_mb = card.dedicated >> 20,
        asked = master(),
        "Resizable BAR: {}; in card memory the CPU maps: upload memory {} (COROQ_GPU_UPLOAD_HEAPS={}, auto asks \
         for {} MB of the card's own), the fed graphics heap written in place {} (COROQ_FED_HEAP_DIRECT={}), the \
         lists' scratch {} (COROQ_SCRATCH_IN_CARD={}), the memory directory and the view tables {} \
         (COROQ_TABLES_IN_CARD={}), buffer objects written in place at their closes {} \
         (COROQ_OBJECT_DIRECT={}); auto turns these four on with Resizable BAR; without such memory, where it \
         cannot be made or while the card is past its budget, the PC's memory and the copy queue",
        if card.rebar {
            "yes"
        } else if card.typed {
            "GPU upload heaps without a large BAR"
        } else {
            "no (no GPU upload heaps: no large BAR, or Windows before 11 24H2)"
        },
        yes(upload),
        upload_setting.word(),
        AUTO_DEDICATED >> 20,
        yes(direct),
        direct_setting.word(),
        yes(scratch),
        word("COROQ_SCRATCH_IN_CARD"),
        yes(tables),
        word("COROQ_TABLES_IN_CARD"),
        yes(objects),
        word("COROQ_OBJECT_DIRECT"),
    );
}

pub(crate) fn note() -> Option<Note> {
    let card = *CARD.get()?;
    Some(Note {
        heap_type: card.typed,
        resizable_bar: card.rebar,
        dedicated_mb: card.dedicated >> 20,
        upload_memory: chosen(),
        fed_heap_direct: fed_heap_direct(),
        fed_heap_in_place: crate::memory::fed_heap::in_place(),
        scratch_in_card: scratch_in_card(),
        tables_in_card: tables_in_card(),
        upload_in_pc: FELL_BACK[0].load(Ordering::Relaxed) + FELL_BACK[2].load(Ordering::Relaxed),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub heap_type: bool,
    pub resizable_bar: bool,
    pub dedicated_mb: u64,
    pub upload_memory: bool,
    pub fed_heap_direct: bool,
    pub fed_heap_in_place: bool,
    pub scratch_in_card: bool,
    pub tables_in_card: bool,
    pub upload_in_pc: u64,
}

impl Note {
    pub fn word(&self) -> &'static str {
        if !self.heap_type {
            "off"
        } else if self.upload_memory || self.fed_heap_in_place || self.scratch_in_card || self.tables_in_card {
            "in_use"
        } else {
            "unused"
        }
    }
}

static FELL_BACK: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(crate) fn card_room(bytes: u64) -> bool {
    crate::memory::card_budget::may_map(bytes)
}

pub(crate) fn pressed(bytes: u64) {
    FELL_BACK[1].fetch_add(bytes, Ordering::Relaxed);
    if FELL_BACK[0].fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            kb = bytes >> 10,
            "upload memory: the card is past its budget, new upload memory goes in the PC's memory while it stays \
             there (COROQ_GPU_UPLOAD_HEAPS; said once, counted)"
        );
    }
}

pub(crate) fn fell_back(bytes: u64) {
    FELL_BACK[3].fetch_add(bytes, Ordering::Relaxed);
    if FELL_BACK[2].fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::warn!(
            kb = bytes >> 10,
            "upload memory: none could be made in card memory the CPU maps, made in the PC's memory instead \
             (COROQ_GPU_UPLOAD_HEAPS; said once, counted)"
        );
    }
}

pub(crate) fn fell_back_counts() -> [u64; 4] {
    FELL_BACK.each_ref().map(|c| c.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_master_switch_turns_every_use_off_unless_a_use_asks_for_itself() {
        assert!(master_on(None) && master_on(Some("1")) && master_on(Some("on")));
        assert!(!master_on(Some("0")) && !master_on(Some(" OFF ")) && !master_on(Some("false")));
        assert_eq!(setting_with(None, true), Setting::Auto);
        assert_eq!(setting_with(None, false), Setting::Off);
        assert_eq!(setting_with(Some("  "), false), Setting::Off);
        assert_eq!(setting_with(Some("1"), false), Setting::On);
        assert_eq!(setting_with(Some("auto"), false), Setting::Auto);
        assert_eq!(setting_with(Some("0"), true), Setting::Off);
    }
}
