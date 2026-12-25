// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE, D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE, D3D12_FEATURE_ARCHITECTURE1,
    D3D12_FEATURE_D3D12_OPTIONS16, D3D12_FEATURE_DATA_ARCHITECTURE1, D3D12_FEATURE_DATA_D3D12_OPTIONS16,
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM,
    D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_MEMORY_POOL_L0, D3D12_MEMORY_POOL_L1, ID3D12Device, ID3D12Heap,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter1, IDXGIAdapter3, IDXGIFactory4,
};

use crate::memory::host_pools::Pool;

pub(crate) mod by_driver;

pub(crate) const AUTO_DEDICATED: u64 = 12 << 30;
const EIGHT_GB_CARDS: u64 = 7 << 30;

pub(crate) const FED_HEAP_DIRECT_AUTO: bool = true;

pub(crate) const SCRATCH_IN_CARD_AUTO: bool = true;

pub(crate) const TABLES_IN_CARD_AUTO: bool = true;

pub(crate) const OBJECT_DIRECT_AUTO: bool = true;

pub(crate) const TAKEN_DIRECT_AUTO: bool = false;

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
    pub(crate) shared: bool,
    pub(crate) dedicated: u64,
}

impl Card {
    fn mapped(self) -> bool {
        self.typed || self.shared
    }

    fn reads_what_is_mapped_at_full_speed(self) -> bool {
        self.typed && self.rebar || self.shared
    }

    fn has_eight_gb_behind_rebar(self, by_the_driver: bool) -> bool {
        (self.typed && self.rebar || by_the_driver) && !self.shared && self.dedicated >= EIGHT_GB_CARDS
    }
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
        Setting::On => card.mapped(),
        Setting::Auto => auto_on && card.reads_what_is_mapped_at_full_speed(),
    }
}

pub(crate) fn decide_fed_heap_direct(setting: Setting, card: Card) -> bool {
    decide_mapped(setting, card, FED_HEAP_DIRECT_AUTO)
}

const UPLOAD_SWITCH: &str = "COROQ_GPU_UPLOAD_HEAPS";

const SHARED_SWITCH: &str = "COROQ_SHARED_MEMORY_IN_PLACE";

fn shares(asked: Setting, uma: bool, software: bool) -> bool {
    uma && match asked {
        Setting::Off => false,
        Setting::On => true,
        Setting::Auto => !software,
    }
}

pub(crate) fn uma(device: &ID3D12Device) -> Option<bool> {
    let mut architecture = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_ARCHITECTURE1,
            (&raw mut architecture).cast(),
            size_of_val(&architecture) as u32,
        )
    }
    .ok()?;
    Some(architecture.UMA.as_bool())
}

const SMALL_BAR: &str = "small";

fn plays_a_small_bar(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case(SMALL_BAR))
}

fn small_bar() -> bool {
    static SMALL: OnceLock<bool> = OnceLock::new();
    *SMALL.get_or_init(|| {
        super::card_as::lacks_upload_heaps() || plays_a_small_bar(std::env::var(UPLOAD_SWITCH).ok().as_deref())
    })
}

fn none_as_before_24h2(value: Option<&str>) -> bool {
    plays_a_small_bar(value) || value.is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
}

fn card(device: &ID3D12Device) -> Card {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
    let none = none_as_before_24h2(std::env::var(UPLOAD_SWITCH).ok().as_deref());
    let typed = !none && unsafe {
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
    let desc = unsafe {
        CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid()))
            .and_then(|adapter| adapter.GetDesc1())
    };
    let software = super::card_as::sheet().is_none() && desc.as_ref().is_ok_and(super::adapter::software);
    let asked = Setting::of_auto(std::env::var(SHARED_SWITCH).ok().as_deref());
    Card {
        typed,
        rebar,
        shared: shares(asked, uma(device) == Some(true), software),
        dedicated: desc.map_or(0, |desc| crate::memory::ballast::capped(desc.DedicatedVideoMemory as u64)),
    }
}

static CARD: OnceLock<Card> = OnceLock::new();

fn card_of(device: &ID3D12Device) -> Card {
    *CARD.get_or_init(|| card(device))
}

static CHOSEN: OnceLock<bool> = OnceLock::new();

pub(crate) fn on(device: &ID3D12Device) -> bool {
    *CHOSEN.get_or_init(|| {
        decide(asked(UPLOAD_SWITCH), card_of(device))
    })
}

pub(crate) fn chosen() -> bool {
    CHOSEN.get().copied().unwrap_or(false)
}

pub(crate) fn on_roomy_card(device: &ID3D12Device) -> bool {
    on(device) && card_of(device).dedicated >= AUTO_DEDICATED
}

pub(crate) const PC_SWITCH: &str = "COROQ_UPLOADS_IN_PC";

const TRIED: u64 = 16 << 20;

static ON_CARD_BY_DRIVER: OnceLock<bool> = OnceLock::new();

struct Counts {
    adapter: IDXGIAdapter3,
}

impl Counts {
    fn of(device: &ID3D12Device) -> Option<Counts> {
        let adapter = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
            factory.EnumAdapterByLuid(device.GetAdapterLuid()).ok()?
        };
        Some(Counts { adapter })
    }

    fn now(&self) -> Option<[u64; 2]> {
        let used = |group| {
            let mut own = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            unsafe { self.adapter.QueryVideoMemoryInfo(0, group, &mut own) }.ok()?;
            Some(own.CurrentUsage)
        };
        Some([used(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)?, used(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)?])
    }
}

pub(crate) fn on_card_by_driver(device: &ID3D12Device, beside_gpu_upload: bool) -> Option<bool> {
    if uma(device)? {
        return Some(false);
    }
    let counts = Counts::of(device)?;
    let made = |properties: D3D12_HEAP_PROPERTIES| {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: TRIED,
            Properties: properties,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
            ..Default::default()
        };
        let mut heap: Option<ID3D12Heap> = None;
        unsafe { device.CreateHeap(&desc, &mut heap) }.ok()?;
        heap
    };
    let of_its_own = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() };
    let _beside = beside_gpu_upload.then(|| made(of_its_own)).flatten();
    let [before, _] = counts.now()?;
    let _tried = made(super::buffers::pc_upload_heap(false))?;
    let [after, _] = counts.now()?;
    Some(after.saturating_sub(before) >= TRIED / 2)
}

fn ordinary_heaps_go_on_the_card(device: &ID3D12Device) -> bool {
    !small_bar() && *ON_CARD_BY_DRIVER.get_or_init(|| on_card_by_driver(device, false).unwrap_or(false))
}

fn kept_in_pc(asked: Setting, six_gb: bool, on_card: bool) -> bool {
    on_card
        && match asked {
            Setting::Off => false,
            Setting::On => true,
            Setting::Auto => six_gb,
        }
}

fn pc_asked() -> Setting {
    static ASKED: OnceLock<Setting> = OnceLock::new();
    *ASKED.get_or_init(|| Setting::of_auto(std::env::var(PC_SWITCH).ok().as_deref()))
}

pub(crate) fn in_pc() -> bool {
    let on_card = ON_CARD_BY_DRIVER.get().copied().unwrap_or(false);
    let kept = kept_in_pc(pc_asked(), crate::memory::card_budget::six_gb::on() || small_bar(), on_card);
    static SAID: std::sync::Once = std::sync::Once::new();
    if kept {
        SAID.call_once(|| {
            tracing::info!(
                "upload memory: what the card reads once is asked for as cached memory from now on, which stays in the \
                 PC, out of the card's budget ({PC_SWITCH})"
            );
        });
    }
    kept || has_left()
}

const LEAVE_SWITCH: &str = "COROQ_UPLOADS_LEAVE_FULL_CARD";

const LEAVE_UNDER: u64 = 9 << 30;

static MAY_LEAVE: OnceLock<bool> = OnceLock::new();
static LEFT: AtomicBool = AtomicBool::new(false);

fn leaves_when_full(on: bool, asked: Setting, six_gb: bool, on_card: bool, card: u64) -> bool {
    on && on_card && asked == Setting::Auto && !six_gb && (1..LEAVE_UNDER).contains(&card)
}

pub(crate) fn may_leave() -> bool {
    if let Some(&may) = MAY_LEAVE.get() {
        return may;
    }
    let Some(&on_card) = ON_CARD_BY_DRIVER.get() else { return false };
    let card = crate::memory::ballast::effective_size();
    if card == 0 {
        return false;
    }
    *MAY_LEAVE.get_or_init(|| {
        let on = std::env::var(LEAVE_SWITCH).is_ok_and(|v| v.trim() == "1");
        let may = leaves_when_full(on, pc_asked(), crate::memory::card_budget::six_gb::on(), on_card, card);
        if on {
            let does = if may {
                "it leaves this card once the card is full and the PC has room"
            } else {
                "it stays where it is on this PC"
            };
            tracing::info!(
                may,
                card_mb = card >> 20,
                "upload memory: {does} ({LEAVE_SWITCH}=1, for cards under {} MB whose driver puts it on them)",
                LEAVE_UNDER >> 20
            );
        }
        may
    })
}

#[cfg(test)]
pub(crate) fn may_leave_for_a_test() {
    MAY_LEAVE.set(true).expect("asked for before anything looks");
}

pub(crate) fn has_left() -> bool {
    LEFT.load(Ordering::Acquire)
}

pub(crate) fn turn(left: bool) {
    LEFT.store(left, Ordering::Release);
}

pub(crate) fn made_off_the_card(heap: &D3D12_HEAP_PROPERTIES) -> bool {
    may_leave() && heap.Type == D3D12_HEAP_TYPE_CUSTOM
}

fn stays_with_the_driver(pool: Pool, typed: bool, simulated: bool) -> bool {
    matches!(pool, Pool::Bind | Pool::RayTracing) && !typed && !simulated
}

fn upload_heaps_offered() -> bool {
    CARD.get().is_some_and(|c| c.typed)
}

pub(crate) fn pool_in_pc(pool: Pool) -> bool {
    in_pc() && !stays_with_the_driver(pool, upload_heaps_offered(), small_bar())
}

pub(crate) fn shares_heaps(pool: Pool) -> bool {
    !(in_pc() || may_leave()) || !stays_with_the_driver(pool, upload_heaps_offered(), small_bar())
}

static FED_DIRECT: OnceLock<bool> = OnceLock::new();

pub(crate) fn fed_heap_direct_on(device: &ID3D12Device) -> bool {
    *FED_DIRECT.get_or_init(|| {
        let setting = asked("COROQ_FED_HEAP_DIRECT");
        decide_fed_heap_direct(setting, card_of(device)) || setting != Setting::Off && by_driver::settled(device)
    })
}

pub(crate) fn fed_heap_direct() -> bool {
    FED_DIRECT.get().copied().unwrap_or(false)
}

pub(crate) fn fed_heap_direct_on_eight_gb() -> bool {
    fed_heap_direct() && CARD.get().is_some_and(|card| card.has_eight_gb_behind_rebar(by_driver::chosen()))
}

static SCRATCH: OnceLock<bool> = OnceLock::new();
static TABLES: OnceLock<bool> = OnceLock::new();
static OBJECTS: OnceLock<bool> = OnceLock::new();
static TAKEN: OnceLock<bool> = OnceLock::new();

pub(crate) fn object_direct() -> bool {
    OBJECTS.get().copied().unwrap_or(false)
}

pub(crate) fn taken_direct() -> bool {
    TAKEN.get().copied().unwrap_or(false)
}

fn decided(cell: &OnceLock<bool>, device: &ID3D12Device, switch: &str, auto_on: bool) -> bool {
    decided_or(cell, device, switch, auto_on, |_| false)
}

fn decided_or(
    cell: &OnceLock<bool>,
    device: &ID3D12Device,
    switch: &str,
    auto_on: bool,
    by_the_driver: fn(&ID3D12Device) -> bool,
) -> bool {
    *cell.get_or_init(|| {
        let (setting, card) = (asked(switch), card_of(device));
        decide_mapped(setting, card, auto_on) || setting != Setting::Off && !card.mapped() && by_the_driver(device)
    })
}

pub(crate) fn scratch_in_card() -> bool {
    SCRATCH.get().copied().unwrap_or(false)
}

pub(crate) fn tables_in_card() -> bool {
    TABLES.get().copied().unwrap_or(false)
}

pub(crate) fn card_mapped() -> bool {
    CARD.get().is_some_and(|c| c.mapped())
}

pub(crate) fn shares_memory() -> bool {
    CARD.get().is_some_and(|c| c.shared)
}

pub(crate) fn may_read_in_place(device: &ID3D12Device) -> bool {
    let (found, own) = (shares_memory(), uma(device) == Some(true));
    if found && !own {
        tracing::error!(
            "the card that draws has memory of its own, and another one of this PC, which shares its memory, was found \
             first: everything is copied for it"
        );
    }
    found && own
}

fn written_by_the_cpu() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

fn mapped_heap_of(card: Card) -> D3D12_HEAP_PROPERTIES {
    if card.shared && !card.typed {
        return written_by_the_cpu();
    }
    D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() }
}

pub(crate) fn mapped_heap() -> D3D12_HEAP_PROPERTIES {
    mapped_heap_of(CARD.get().copied().unwrap_or_default())
}

fn heap_way(card: Card, setting: Setting) -> (&'static str, String) {
    if !decide_fed_heap_direct(setting, card) {
        return by_driver::told();
    }
    if card.shared {
        return ("shared", "the processor writes it where this chip reads it, in the PC's memory".to_owned());
    }
    ("offered", "the processor writes it on the card, in a GPU upload heap, which Direct3D offers here".to_owned())
}

fn tables_way(card: Card, on: bool) -> (&'static str, String) {
    if card.shared {
        return ("shared", "this chip reads them where the processor writes them, in the PC's memory".to_owned());
    }
    if on && card.mapped() {
        return ("offered", "the processor writes them on the card, in GPU upload heaps, which Direct3D offers here".to_owned());
    }
    by_driver::tables::told()
}

pub(crate) fn report(device: &ID3D12Device) {
    let card = card_of(device);
    let upload_setting = asked(UPLOAD_SWITCH);
    let direct_setting = asked("COROQ_FED_HEAP_DIRECT");
    let word = |switch: &str| asked(switch).word();
    let upload = on(device);
    let direct = fed_heap_direct_on(device);
    let [blocks_auto, tables_auto] = [SCRATCH_IN_CARD_AUTO, TABLES_IN_CARD_AUTO].map(|auto| auto && !card.shared);
    let scratch = decided_or(&SCRATCH, device, "COROQ_SCRATCH_IN_CARD", blocks_auto, by_driver::tables::take_the_blocks);
    let tables = decided_or(&TABLES, device, "COROQ_TABLES_IN_CARD", tables_auto, by_driver::tables::take_the_tables);
    let objects = decided(&OBJECTS, device, "COROQ_OBJECT_DIRECT", OBJECT_DIRECT_AUTO);
    let taken = decided(&TAKEN, device, "COROQ_TAKEN_DIRECT", TAKEN_DIRECT_AUTO);
    let yes = |on: bool| if on { "on" } else { "off" };
    tracing::info!(
        heap_type = card.typed,
        resizable_bar = card.rebar,
        shared_memory = card.shared,
        dedicated_mb = card.dedicated >> 20,
        asked = master(),
        "Resizable BAR: {}; in card memory the CPU maps: upload memory {} (COROQ_GPU_UPLOAD_HEAPS={}, auto asks \
         for {} MB of the card's own), the fed graphics heap written in place {} (COROQ_FED_HEAP_DIRECT={}), the \
         lists' scratch {} (COROQ_SCRATCH_IN_CARD={}), the memory directory and the view tables {} \
         (COROQ_TABLES_IN_CARD={}), buffer objects written in place at their closes {} \
         (COROQ_OBJECT_DIRECT={}); auto turns these four on with Resizable BAR, and the first and the last on a chip \
         that shares the PC's memory ({SHARED_SWITCH}; 0: filled by copies like a card), which reads the two others \
         there already; the rings of buffers the GPU owns and the title rewrites, written in place too, {} \
         (COROQ_TAKEN_DIRECT=1); without such memory, where it cannot be made or while the card is past its budget, \
         the PC's memory and the copy queue",
        if card.shared {
            "none needed, this chip shares the PC's memory"
        } else if card.rebar {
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
        yes(taken),
    );
    let (way, why) = heap_way(card, direct_setting);
    tracing::info!(way, "the title's graphics heap: {why}");
    let (way, why) = tables_way(card, scratch && tables);
    tracing::info!(way, "the constants and the tables each draw reads: {why}");
    let started = std::time::Instant::now();
    let of_its_own = card.typed && (upload || direct || scratch || tables || objects || taken);
    let on_card = *ON_CARD_BY_DRIVER.get_or_init(|| on_card_by_driver(device, of_its_own).unwrap_or(false));
    tracing::info!(
        on_card,
        beside_gpu_upload = of_its_own,
        "upload memory: this driver puts ordinary upload heaps {} (one of {} MB tried{}, {:.1} ms); where it puts them \
         on the card, cards under 7 GB ask for cached memory instead, which stays in the PC, but for what draws read \
         again and again ({PC_SWITCH}={}: 1 on every card, 0 on none)",
        if on_card { "on the card, in the game's share" } else { "in the PC's memory" },
        TRIED >> 20,
        if of_its_own { " beside a GPU upload heap, as in the game" } else { "" },
        started.elapsed().as_secs_f64() * 1e3,
        pc_asked().word()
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
    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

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

    #[test]
    fn upload_memory_is_kept_in_the_pc_under_7_gb_or_where_it_is_asked() {
        let kept = |value: Option<&str>, six_gb: bool| kept_in_pc(Setting::of_auto(value), six_gb, true);
        assert!(kept(None, true) && !kept(None, false));
        assert!(kept(Some("1"), false) && !kept(Some("0"), true));
        for (value, six_gb) in [(None, true), (Some("1"), true), (Some("1"), false)] {
            assert!(!kept_in_pc(Setting::of_auto(value), six_gb, false), "a driver that leaves it in the PC is left alone");
        }
    }

    #[test]
    fn upload_memory_leaves_a_full_card_of_8_gb_only_where_it_is_on_it() {
        let mb = 1 << 20;
        let may = |on: bool, value: Option<&str>, six_gb: bool, on_card: bool, card_mb: u64| {
            leaves_when_full(on, Setting::of_auto(value), six_gb, on_card, card_mb * mb)
        };
        for card_mb in [7_209, 8_188, 9_215, 0, 9_216, 10_240, 16_384] {
            assert_eq!(may(true, None, false, true, card_mb), (1..9_216).contains(&card_mb), "{card_mb}");
            assert!(!may(false, None, false, true, card_mb), "{card_mb}: off unless asked for");
        }
        assert!(!may(true, None, true, true, 6_144), "a 6 GB card has it in the PC from the start");
        assert!(!may(true, None, false, false, 8_188), "the driver leaves it in the PC already");
        assert!(!may(true, Some("0"), false, true, 8_188) && !may(true, Some("1"), false, true, 8_188), "asked for by hand");
    }

    #[test]
    fn a_windows_before_24h2_is_asked_for_by_name() {
        assert!(["none", " None ", "small"].into_iter().all(|v| none_as_before_24h2(Some(v))));
        assert!(plays_a_small_bar(Some(" Small ")) && !plays_a_small_bar(Some("none")) && !plays_a_small_bar(None));
        assert!(!none_as_before_24h2(None) && !none_as_before_24h2(Some("0")) && !none_as_before_24h2(Some("1")));
        assert_eq!(Setting::of_auto(Some("none")), Setting::Auto);
        let none = Card { typed: false, rebar: false, shared: false, dedicated: 16 << 30 };
        assert!(!decide(Setting::Auto, none) && !decide_mapped(Setting::Auto, none, true));
    }

    #[test]
    fn a_chip_that_shares_the_pcs_memory_is_written_in_place_whatever_its_windows() {
        for typed in [false, true] {
            let chip = Card { typed, rebar: false, shared: true, dedicated: 512 << 20 };
            assert!(chip.mapped() && decide_mapped(Setting::Auto, chip, true) && decide_mapped(Setting::On, chip, false));
            assert!(!decide_mapped(Setting::Off, chip, true) && !decide_mapped(Setting::Auto, chip, false));
            assert!(!decide(Setting::Auto, chip), "its upload memory is there already");
            let heap = mapped_heap_of(chip);
            assert_eq!(heap.Type, if typed { D3D12_HEAP_TYPE_GPU_UPLOAD } else { D3D12_HEAP_TYPE_CUSTOM });
            if !typed {
                assert_eq!(heap.MemoryPoolPreference, D3D12_MEMORY_POOL_L0);
                assert_eq!(heap.CPUPageProperty, D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE);
            }
            let card = Card { shared: false, ..chip };
            assert!(!decide_mapped(Setting::Auto, card, true), "a card of its own memory without a large BAR");
            assert_eq!(decide_mapped(Setting::On, card, true), typed);
            assert_eq!(mapped_heap_of(card).Type, D3D12_HEAP_TYPE_GPU_UPLOAD);
        }
    }

    fn read_after_each_write(host: &crate::host::Host, buffer: &ID3D12Resource, data: *mut u8, bytes: u64) {
        let there = host.read_back_buffer(Pool::ReadBack, bytes).expect("a buffer to read in");
        let mut seen = std::ptr::null_mut();
        unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
        let card = crate::memory::alias_pool::tiles::tests::Card::new(host);
        for word in [0x1234_5678u32, 0x9abc_def0] {
            let words = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), bytes as usize / 4) };
            words.iter_mut().enumerate().for_each(|(at, to)| *to = word ^ at as u32);
            card.run(host, |list| unsafe { list.CopyBufferRegion(&there, 0, buffer, 0, bytes) });
            let seen = unsafe { std::slice::from_raw_parts(seen.cast::<u32>(), bytes as usize / 4) };
            assert!(seen.iter().enumerate().all(|(at, seen)| *seen == word ^ at as u32), "{word:#x}");
        }
    }

    fn reads_where_it_is_written(host: &crate::host::Host) {
        const BYTES: u64 = 256 << 10;
        assert!([card_mapped(), fed_heap_direct(), object_direct()] == [true; 3] && ![chosen(), in_pc()].contains(&true));
        for len in [BYTES, 5_000] {
            let width = crate::memory::heaps::copy_width(len);
            let (own, data) = host.card_mapped_uav_buffer(Pool::Copies, width).expect("a buffer the chip shares");
            read_after_each_write(host, &own, data, width);
        }
        let (placed, heap, data) = host.uav_buffer_in_mapped_heap(Pool::FedHeap, BYTES, 64 << 10).expect("a shared heap");
        read_after_each_write(host, &placed, data, BYTES);
        let (made, asked) = (unsafe { heap.GetDesc() }.Properties, mapped_heap());
        println!("{made:?}");
        assert_eq!((made.Type, made.CPUPageProperty), (asked.Type, asked.CPUPageProperty));
    }

    #[test]
    fn a_chip_reads_what_the_processor_writes_where_it_is_written() {
        use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
        const NAME: &str = "a_chip_reads_what_the_processor_writes_where_it_is_written";
        if !is_the_child() {
            let chips = that_are(|card| card.offer.shared_memory);
            assert_eq!(chips.len(), 2);
            let tight = ("COROQ_TIGHT_COPIES", "1");
            for set in [&[][..], &[tight], &[(UPLOAD_SWITCH, "none"), tight], &[(SHARED_SWITCH, "0")]] {
                of_cards(&chips, module_path!(), NAME, set);
            }
            of_cards(&that_are(|card| ["rtx2060", "rtx4060"].contains(&card.word)), module_path!(), NAME, &[]);
            return;
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a host");
        let card = card_of(&host.device);
        let sheet = crate::host::card_as::sheet().expect("a card");
        let in_place = sheet.offer.shared_memory && std::env::var_os(SHARED_SWITCH).is_none();
        assert_eq!(shares_memory(), in_place, "{}", sheet.word);
        assert_eq!([fed_heap_direct(), object_direct()], [in_place || card.typed && card.rebar; 2], "{}", sheet.word);
        assert_eq!([scratch_in_card(), tables_in_card()], [!in_place && card.typed && card.rebar; 2], "{}", sheet.word);
        if !in_place {
            return;
        }
        reads_where_it_is_written(host);
    }

    #[test]
    fn a_card_never_takes_after_a_chip_of_the_same_pc() {
        use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
        const NAME: &str = "a_card_never_takes_after_a_chip_of_the_same_pc";
        if !is_the_child() {
            let cards = that_are(|card| ["rtx2060", "rtx4060", "rx6600", "b580", "780m", "140v"].contains(&card.word));
            assert_eq!(cards.iter().filter(|card| card.offer.shared_memory).count(), 2);
            of_cards(&cards, module_path!(), NAME, &[]);
            return;
        }
        let chip = Card { typed: true, rebar: true, shared: true, dedicated: 512 << 20 };
        assert!(CARD.set(chip).is_ok(), "the chip of this PC, found first");
        crate::host::install_warp();
        let host = crate::host::host().expect("a host");
        let sheet = crate::host::card_as::sheet().expect("a card");
        assert!(shares_memory(), "what was found first stands");
        assert_eq!(may_read_in_place(&host.device), sheet.offer.shared_memory, "{}", sheet.word);
    }

    #[test]
    #[ignore = "opens a chip of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
    fn a_chip_reads_what_the_processor_writes_on_a_card_of_this_pc() {
        let host = crate::host::host().expect("a card");
        assert!(shares_memory(), "not a chip that shares the PC's memory");
        reads_where_it_is_written(host);
    }

    #[test]
    fn the_software_card_is_filled_by_copies_unless_it_is_asked_for() {
        let auto = Setting::of_auto(None);
        assert!(shares(auto, true, false) && !shares(auto, true, true) && !shares(auto, false, false));
        assert!(shares(Setting::On, true, true) && !shares(Setting::On, false, false));
        assert!(!shares(Setting::Off, true, false));
    }

    #[test]
    fn what_draws_read_again_and_again_stays_where_the_driver_puts_it() {
        for pool in crate::memory::host_pools::POOLS {
            let often = matches!(pool, Pool::Bind | Pool::RayTracing);
            assert_eq!(stays_with_the_driver(pool, false, false), often, "{pool:?}");
            assert!(!stays_with_the_driver(pool, true, false), "{pool:?}: GPU upload heaps hold it while the card has room");
            assert!(!stays_with_the_driver(pool, false, true), "{pool:?}: a simulated card without a large BAR");
        }
    }
}
