// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use super::super::perf::{self, Timing};
use super::super::upscaling::Upscaling;
use super::extra::{self, Extra};
use super::pacing::{self, Summary};
use super::words::Words;
use crate::device::console::Console;
use crate::host::vendor_profile as vendor;
use crate::memory::card_budget::{self, Source};
use crate::memory::host_pools::{Place, Pool};
use crate::presentation::framegen::{automatic, dlssfg};
use crate::presentation::low_latency::{self, InUse};
use crate::presentation::upscale::{dlss, fsr, nr};
use crate::raytracing::structures;

mod cpu;
mod gpu_load;

pub(crate) fn log_settings() {
    tracing::info!("overlay COROQ_CPU_LOAD_FIX={}", u8::from(cpu::enabled()));
}

#[derive(Debug, Default)]
pub(crate) struct Info {
    pub cpu: String,
    pub gpu: String,
    pub driver: String,
    pub os: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Sample {
    pub words: Arc<Words>,
    pub timing: Timing,
    pub extra: Option<Extra>,
    pub pacing: Option<Summary>,
    pub limit: Option<super::super::limiter::Limit>,
    pub cap: Option<u32>,
    pub interval_ms: Option<f32>,
    pub vram: Option<(u64, u64)>,
    pub vram_source: Option<Source>,
    pub vram_capacity: u64,
    pub vram_cache: u64,
    pub pools: Vec<(Option<Pool>, u64)>,
    pub ram: Option<(u64, u64)>,
    pub own_ram: Option<u64>,
    pub cpu_total: Option<f32>,
    pub cpu_busiest: Option<f32>,
    pub gpu_busy: Option<u32>,
    pub gpu_temp: Option<u32>,
    pub gpu_clock: Option<u32>,
    pub gpu_power: Option<f32>,
    pub upscaling: Upscaling,
    pub fsr: Option<String>,
    pub custom: Option<u32>,
    pub render: Option<([u32; 4], bool)>,
    pub scaling: Option<dlss::chain::Chain>,
    pub dlss5: Option<f32>,
    pub output: Option<[u32; 2]>,
    pub generating: Option<(dlssfg::Generator, u32)>,
    pub fewer: Option<[u32; 2]>,
    pub fg_suspended: Option<automatic::Reason>,
    pub fg_waits: bool,
    pub flow_costs: bool,
    pub slower: Option<crate::host::Slower>,
    pub refresh_hz: Option<u32>,
    pub hdr10: bool,
    pub low_latency: Option<InUse>,
    pub ray_tracing: bool,
    pub rt_unavailable: bool,
    pub rt_failed: bool,
    pub warning: Option<card_budget::pressure::Warning>,
    pub warning_dismissed: bool,
    pub arc_limited: bool,
    pub making: Option<u64>,
    pub scene: bool,
    pub console: Console,
    pub played: Duration,
    pub dpi: Option<(u32, u32)>,
}

impl Sample {
    pub(super) fn without_flow(&self) -> Sample {
        Sample { extra: None, flow_costs: false, slower: self.slower.map(crate::host::Slower::without_flow), ..self.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Upscaler {
    Dlss,
    Fsr,
    Xess,
}

static WANTED: AtomicU8 = AtomicU8::new(0);
static PANEL: AtomicU8 = AtomicU8::new(0);
static WATCHED: AtomicBool = AtomicBool::new(false);
static PARKED: Mutex<Rounds> = Mutex::new(Rounds { changed: false });
static WAKE: Condvar = Condvar::new();
static LATEST: Mutex<Option<Arc<Sample>>> = Mutex::new(None);
static INFO: OnceLock<Info> = OnceLock::new();
static START: Once = Once::new();

static COUNTED: AtomicBool = AtomicBool::new(false);

const LONGEST: Duration = Duration::from_millis(750);

#[derive(Default)]
struct Rounds {
    changed: bool,
}

impl Rounds {
    fn select(&mut self, level: u8, fix: bool, latest: &mut Option<Arc<Sample>>) {
        self.changed = fix;
        if level == 0 {
            *latest = None;
        } else if fix
            && level == 1
            && let Some(s) = latest
        {
            let s = Arc::make_mut(s);
            (s.cpu_total, s.cpu_busiest) = (None, None);
        }
    }

    fn begin(&mut self, sampler: &mut Sampler, slept: bool) {
        if std::mem::take(&mut self.changed) || slept {
            sampler.cpu.forget();
            sampler.gpu_load.pause();
        }
    }

    fn accepts(&self, level: u8) -> bool {
        !self.changed && level != 0
    }
}

pub(crate) fn want(level: u8) {
    PANEL.store(level, Ordering::Relaxed);
    select(if WATCHED.load(Ordering::Relaxed) { level.max(2) } else { level });
}

pub(crate) fn watched(on: bool) {
    if WATCHED.swap(on, Ordering::Relaxed) != on {
        select(if on { 2 } else { PANEL.load(Ordering::Relaxed) });
    }
}

fn select(level: u8) {
    if WANTED.load(Ordering::Relaxed) == level {
        return;
    }
    let mut parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
    if WANTED.load(Ordering::Relaxed) == level {
        return;
    }
    WANTED.store(level, Ordering::Release);
    let fix = cpu::enabled();
    if fix || level == 0 {
        let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        parked.select(level, fix, &mut latest);
        super::super::limiter::load::sensor(None);
    }
    if level == 0 {
        return;
    }
    START.call_once(|| {
        let started = std::thread::Builder::new().name("coroq-panel".into()).spawn(run);
        if let Err(e) = started {
            tracing::warn!(error = %e, "no thread for the performance panel's figures");
        }
    });
    WAKE.notify_all();
}

pub(crate) fn counted() {
    if WANTED.load(Ordering::Relaxed) == 0 {
        return;
    }
    let parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
    COUNTED.store(true, Ordering::Release);
    drop(parked);
    WAKE.notify_all();
}

#[cfg(any(feature = "menu-captures", feature = "overlay-shot"))]
pub(in crate::overlay) fn capture_sample(sample: Sample, info: Info) {
    let _ = INFO.set(info);
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(sample));
}

pub(crate) fn latest() -> Option<Arc<Sample>> {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn info() -> Option<&'static Info> {
    INFO.get()
}

static READ: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn read(took: Duration) {
    let ns = took.as_nanos() as u64;
    READ[0].fetch_add(1, Ordering::Relaxed);
    READ[1].fetch_add(ns, Ordering::Relaxed);
    READ[2].fetch_max(ns, Ordering::Relaxed);
}

pub(in crate::overlay) fn read_since() -> [u64; 3] {
    [0, 1, 2].map(|i| READ[i].swap(0, Ordering::Relaxed))
}

fn run() {
    let mut sampler = Sampler::default();
    loop {
        let level = {
            let mut parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
            let slept = WANTED.load(Ordering::Acquire) == 0;
            while WANTED.load(Ordering::Acquire) == 0 {
                parked = WAKE.wait(parked).unwrap_or_else(|e| e.into_inner());
            }
            parked.begin(&mut sampler, slept);
            COUNTED.store(false, Ordering::Release);
            WANTED.load(Ordering::Acquire)
        };
        if level >= 2 && INFO.get().is_none() {
            let _ = INFO.set(sampler.info());
        }
        let began = Instant::now();
        let sample = sampler.sample(level >= 2);
        read(began.elapsed());
        {
            let parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
            if parked.accepts(WANTED.load(Ordering::Acquire)) {
                super::super::limiter::load::sensor(sample.gpu_busy);
                *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(sample));
            }
        }
        let parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
        let _ = WAKE
            .wait_timeout_while(parked, LONGEST, |p| {
                !p.changed && !COUNTED.load(Ordering::Acquire) && WANTED.load(Ordering::Acquire) == level
            })
            .unwrap_or_else(|e| e.into_inner());
    }
}

#[derive(Default)]
struct Making {
    said: bool,
    against: u32,
    count: u64,
}

impl Making {
    const TWICE: u32 = 2;

    fn next(&mut self, waiting: u64) -> Option<u64> {
        self.against = if (waiting > 0) == self.said { 0 } else { self.against + 1 };
        if self.against == Self::TWICE {
            (self.said, self.against) = (!self.said, 0);
        }
        if waiting > 0 {
            self.count = waiting;
        }
        self.said.then_some(self.count)
    }
}

#[derive(Default)]
struct Sampler {
    cpu: cpu::Meter,
    nvml: Option<Nvml>,
    gpu_load: gpu_load::Meter,
    evaluated: [u64; 3],
    window: Vec<f32>,
    hitches: crate::diag::hitch_window::Sampler,
    words: Arc<Words>,
    making: Making,
}

pub(crate) struct CardLoad {
    nvml: Option<Nvml>,
    windows: gpu_load::Meter,
}

impl CardLoad {
    pub(crate) fn open() -> Option<CardLoad> {
        let (desc, _) = adapter()?;
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        let name = clean_name(&String::from_utf16_lossy(&desc.Description[..len]));
        let nvml = (desc.VendorId == vendor::NVIDIA).then(|| Nvml::open(&name)).flatten();
        Some(CardLoad { nvml, windows: gpu_load::Meter::new(&desc) })
    }

    pub(crate) fn busy(&mut self) -> Option<u32> {
        let mut sample = Sample::default();
        if let Some(nvml) = &self.nvml {
            nvml.read(&mut sample);
        }
        self.windows.sample(&mut sample);
        sample.gpu_busy
    }
}

impl Sampler {
    fn info(&mut self) -> Info {
        let mut info = Info { cpu: short_name(&clean_cpu_name(&cpu_brand())), os: windows_build(), ..Info::default() };
        if let Some((desc, driver)) = adapter() {
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let raw = String::from_utf16_lossy(&desc.Description[..len]);
            let name = clean_name(&raw);
            info.driver = driver.map_or_else(String::new, |v| driver_release(v, desc.VendorId, &raw));
            info.gpu = short_name(&name);
            self.gpu_load = gpu_load::Meter::new(&desc);
            if desc.VendorId == vendor::NVIDIA {
                self.nvml = Nvml::open(&name);
            }
        }
        info
    }

    fn sample(&mut self, advanced: bool) -> Sample {
        let words = Words::load();
        if *self.words != words {
            self.words = Arc::new(words);
        }
        let cap = super::super::limiter::cap();
        let (vram, vram_source) = card_budget::panel_figures().map(|(f, source)| (f.shown(), source)).unzip();
        let waits = dlssfg::waits_for_the_settings_menu();
        let generated = if waits { 0 } else { dlssfg::generated_each() };
        let end = perf::window(&mut self.window);
        let captured = advanced.then(|| self.hitches.capture(&self.window, end)).flatten();
        let warning = super::warning::current();
        let timing = perf::timing();
        let mut s = Sample {
            words: self.words.clone(),
            timing,
            extra: extra::now(timing.extra, &self.words),
            pacing: pacing::summary(&mut self.window, perf::unified_metrics()),
            limit: super::super::limiter::shown(),
            cap: cap.map(|c| c.shown),
            interval_ms: cap.map(|c| 1000.0 / c.rendered / perf::pictures_of_a_step()),
            vram,
            vram_source,
            vram_capacity: vram_capacity(),
            vram_cache: card_budget::pressure::cache_bytes(),
            upscaling: Upscaling::sample(&mut self.evaluated),
            output: crate::presentation::display::title_output(),
            generating: dlssfg::running().filter(|_| generated > 0).map(|g| (g, generated)),
            fewer: dlssfg::fewer_than_chosen().filter(|_| generated > 0),
            fg_suspended: automatic::suspension(),
            fg_waits: waits,
            flow_costs: crate::host::middle_image_costs_steps(),
            slower: crate::host::slower(),
            rt_unavailable: structures::requested_but_off(),
            rt_failed: structures::setup_failed(),
            warning,
            warning_dismissed: warning.is_some_and(super::super::advisor::dismissed),
            arc_limited: crate::host::arc::load::visible(),
            making: self.making.next(crate::pipeline::waited_for()),
            scene: crate::diag::capture::scene_shown(),
            console: crate::device::console::current(),
            dpi: crate::host::shown_dpi(),
            ..Sample::default()
        };
        if let (Some(window), Some(summary)) = (captured, s.pacing) {
            window.report(summary);
        }
        if !advanced {
            self.gpu_load.pause();
            return s;
        }
        self.cpu.sample(&mut s);
        memory(&mut s);
        layer_memory(&mut s);
        if let Some(nvml) = &self.nvml {
            nvml.read(&mut s);
        }
        self.gpu_load.sample(&mut s);
        s.render = s.upscaling.render();
        s.fsr = (s.upscaling.running() == Some(Upscaler::Fsr)).then(fsr::version).flatten();
        s.custom = s.upscaling.running().and_then(|_| dlss::chosen_custom());
        s.scaling = s.scene.then(dlss::chain::now);
        let neural = nr::report();
        s.dlss5 = neural.active.then_some(neural.scale);
        s.refresh_hz = refresh_rate();
        s.hdr10 = crate::presentation::hdr::output_pq();
        s.low_latency = low_latency::in_use();
        s.ray_tracing = !s.rt_unavailable && structures::rays_run();
        s.played = played();
        s
    }
}

fn vram_capacity() -> u64 {
    use crate::memory::ballast;
    match (ballast::effective_size(), card_budget::requested()) {
        (size, 0) => size,
        (size, asked) => size.min(asked),
    }
}

fn played() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    let [mut created, mut exited, mut kernel, mut user, mut now] = [FILETIME::default(); 5];
    let known = unsafe {
        GetSystemTimeAsFileTime(&mut now);
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user)
    } != 0;
    if known { Duration::from_nanos(ticks(now).saturating_sub(ticks(created)).saturating_mul(100)) } else { Duration::ZERO }
}

fn memory(s: &mut Sample) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        s.ram = Some((m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys));
    }
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0 {
        s.own_ram = Some(c.WorkingSetSize as u64);
    }
}

fn layer_memory(s: &mut Sample) {
    let account = crate::memory::host_pools::now();
    s.pools = account.largest(Place::Card).into_iter().map(|(pool, bytes)| (Some(pool), bytes)).collect();
    if let Some((used, _)) = s.vram {
        s.pools.push((None, used.saturating_sub(account.total(Place::Card))));
    }
}

fn cpu_brand() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        let highest = __cpuid(0x8000_0000).eax;
        if highest >= 0x8000_0004 {
            let mut bytes = Vec::with_capacity(48);
            for leaf in 0x8000_0002u32..=0x8000_0004 {
                let r = __cpuid(leaf);
                for word in [r.eax, r.ebx, r.ecx, r.edx] {
                    bytes.extend_from_slice(&word.to_le_bytes());
                }
            }
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            return String::from_utf8_lossy(&bytes[..end]).into_owned();
        }
    }
    String::new()
}

fn clean_cpu_name(raw: &str) -> String {
    let raw = raw.split(" CPU @").next().unwrap_or(raw);
    let raw = raw.trim_end().strip_suffix(" Processor").unwrap_or(raw.trim_end());
    clean_name(raw)
}

fn clean_name(raw: &str) -> String {
    let mut text = raw.to_owned();
    for mark in ["(R)", "(r)", "(TM)", "(tm)", "\u{AE}", "\u{2122}"] {
        text = text.replace(mark, "");
    }
    let kept: String = text
        .chars()
        .map(|c| if (' '..='~').contains(&c) || ('\u{A0}'..='\u{FF}').contains(&c) { c } else { ' ' })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short_name(name: &str) -> String {
    let alone = name.split_once(" with ").or_else(|| name.split_once(" w/ ")).map_or(name, |(alone, _)| alone);
    let mut words: Vec<&str> = alone.split(' ').collect();
    if let Some(at) = words.iter().position(|&w| w == "Gen") {
        words.drain(..=at);
    }
    words.retain(|w| !matches!(*w, "AMD" | "Intel" | "NVIDIA" | "GPU") && !w.ends_with("-Core"));
    if words.first() == Some(&"Arc") && words.last() == Some(&"Graphics") {
        words.pop();
    }
    words.join(" ")
}

fn windows_build() -> String {
    let windows = crate::platform::windows();
    if windows.known { format!("{} {}", windows.name(), windows.build) } else { String::new() }
}

fn refresh_rate() -> Option<u32> {
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromWindow,
    };
    let hwnd = crate::host::shown_window()?;
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() },
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, (&raw mut info).cast()).as_bool() {
            return None;
        }
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !EnumDisplaySettingsW(windows::core::PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
            return None;
        }
        Some(mode.dmDisplayFrequency).filter(|&hz| hz > 1)
    }
}

fn adapter() -> Option<(windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1, Option<u64>)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIDevice, IDXGIFactory4};
    use windows::core::Interface;
    let host = crate::host::host()?;
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(host.device.GetAdapterLuid()).ok()?;
        Some((adapter.GetDesc1().ok()?, adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok().map(|v| v as u64)))
    }
}

fn driver_release(v: u64, vendor: u32, name: &str) -> String {
    let system = driver_version(v, vendor);
    let release = (vendor == vendor::AMD).then(|| radeon_software(name, &system)).flatten();
    release.unwrap_or_else(|| system.split(' ').next().unwrap_or_default().to_owned())
}

fn radeon_software(name: &str, driver: &str) -> Option<String> {
    const CARDS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    (0..32).find_map(|card| {
        let key = format!(r"{CARDS}\{card:04}");
        let text = |value| crate::platform::registry_text(&key, value);
        let this = text("DriverDesc")? == name && text("DriverVersion")? == driver;
        if this { text("RadeonSoftwareVersion") } else { None }
    })
}

pub(crate) fn driver_version(v: u64, vendor: u32) -> String {
    let part = |shift: u32| (v >> shift) & 0xffff;
    let system = format!("{}.{}.{}.{}", part(48), part(32), part(16), part(0));
    if vendor == 0x10DE && part(48) != 0 && part(16) % 10 != 0 && part(0) <= 9999 {
        format!("{} ({system})", crate::overlay::adapter::nvidia_release(v))
    } else {
        system
    }
}

struct Nvml {
    device: *mut c_void,
    temperature: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    clock: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    power: unsafe extern "C" fn(*mut c_void, *mut u32) -> i32,
    utilization: unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32,
}

unsafe impl Send for Nvml {}

impl Nvml {
    fn open(name: &str) -> Option<Nvml> {
        type Init = unsafe extern "C" fn() -> i32;
        type Count = unsafe extern "C" fn(*mut u32) -> i32;
        type ByIndex = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
        type Name = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
        type Read2 = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
        type Read1 = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
        type Rates = unsafe extern "C" fn(*mut c_void, *mut [u32; 2]) -> i32;
        unsafe {
            let f = |n: &std::ffi::CStr| proc_address_only_system("nvml.dll", n);
            let init = std::mem::transmute::<*const c_void, Init>(f(c"nvmlInit_v2")?);
            let count = std::mem::transmute::<*const c_void, Count>(f(c"nvmlDeviceGetCount_v2")?);
            let by_index = std::mem::transmute::<*const c_void, ByIndex>(f(c"nvmlDeviceGetHandleByIndex_v2")?);
            let get_name = std::mem::transmute::<*const c_void, Name>(f(c"nvmlDeviceGetName")?);
            let nvml = |device| -> Option<Nvml> {
                Some(Nvml {
                    device,
                    temperature: std::mem::transmute::<*const c_void, Read2>(f(c"nvmlDeviceGetTemperature")?),
                    clock: std::mem::transmute::<*const c_void, Read2>(f(c"nvmlDeviceGetClockInfo")?),
                    power: std::mem::transmute::<*const c_void, Read1>(f(c"nvmlDeviceGetPowerUsage")?),
                    utilization: std::mem::transmute::<*const c_void, Rates>(f(c"nvmlDeviceGetUtilizationRates")?),
                })
            };
            if init() != 0 {
                tracing::info!("NVML did not start: the panel takes the card's temperature and clock from Windows, and has no power");
                return None;
            }
            let mut n = 0u32;
            if count(&mut n) != 0 || n == 0 {
                return None;
            }
            let mut devices = Vec::new();
            for i in 0..n.min(16) {
                let mut device = std::ptr::null_mut();
                if by_index(i, &mut device) != 0 {
                    continue;
                }
                let mut buffer = [0u8; 96];
                let named = get_name(device, buffer.as_mut_ptr(), buffer.len() as u32) == 0;
                let len = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                devices.push((device, named.then(|| clean_name(&String::from_utf8_lossy(&buffer[..len])))));
            }
            let chosen = devices
                .iter()
                .find(|(_, n)| n.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                .or_else(|| (devices.len() == 1).then(|| &devices[0]))
                .map(|&(d, _)| d)?;
            let out = nvml(chosen);
            tracing::info!(found = out.is_some(), devices = devices.len(), "NVML for the panel's card sensors");
            out
        }
    }

    fn read(&self, s: &mut Sample) {
        let (mut temp, mut clock, mut power, mut busy) = (0u32, 0u32, 0u32, [0u32; 2]);
        unsafe {
            if (self.temperature)(self.device, 0, &mut temp) == 0 {
                s.gpu_temp = Some(temp);
            }
            if (self.clock)(self.device, 0, &mut clock) == 0 {
                s.gpu_clock = Some(clock);
            }
            if (self.power)(self.device, &mut power) == 0 {
                s.gpu_power = Some(power as f32 / 1000.0);
            }
            if (self.utilization)(self.device, &mut busy) == 0 {
                s.gpu_busy = Some(busy[0].min(100));
            }
        }
    }
}

unsafe fn proc_address_only_system(library: &str, name: &std::ffi::CStr) -> Option<*const c_void> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    static MODULES: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
    let mut modules = MODULES.lock().unwrap_or_else(|e| e.into_inner());
    let module = match modules.iter().find(|(n, _)| n == library) {
        Some(&(_, m)) => m,
        None => {
            let wide: Vec<u16> = library.encode_utf16().chain([0]).collect();
            let m = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) } as usize;
            modules.push((library.to_owned(), m));
            m
        }
    };
    if module == 0 {
        return None;
    }
    unsafe { GetProcAddress(module as _, name.as_ptr().cast()).map(|f| f as *const c_void) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_are_said_after_two_rounds_and_kept_for_two_more() {
        let mut making = Making::default();
        let said: Vec<Option<u64>> = [3, 0, 12, 9, 0, 4, 0, 0, 0].into_iter().map(|waiting| making.next(waiting)).collect();
        assert_eq!(said, [None, None, None, Some(9), Some(9), Some(4), Some(4), None, None]);
    }

    #[test]
    fn memory_only_set_aside_is_not_ram_in_use() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        const SET_ASIDE: usize = 1 << 30;
        let in_use = || {
            let mut sample = Sample::default();
            memory(&mut sample);
            sample.own_ram.unwrap()
        };
        let before = in_use();
        let block = unsafe { VirtualAlloc(std::ptr::null(), SET_ASIDE, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        let after = in_use();
        assert!(!block.is_null());
        unsafe { VirtualFree(block, 0, MEM_RELEASE) };
        assert!(after.saturating_sub(before) < SET_ASIDE as u64 / 2, "{before} then {after}");
    }

    #[test]
    fn a_part_is_named_without_its_maker_or_its_core_count() {
        for (raw, name) in [
            ("AMD Ryzen 9 9950X3D 16-Core Processor", "Ryzen 9 9950X3D"),
            ("AMD Ryzen 7 8845HS w/ Radeon 780M Graphics", "Ryzen 7 8845HS"),
            ("AMD Ryzen 5 5600G with Radeon Graphics", "Ryzen 5 5600G"),
            ("13th Gen Intel(R) Core(TM) i7-13700K", "Core i7-13700K"),
            ("Intel(R) Core(TM) Ultra 9 285K", "Core Ultra 9 285K"),
            ("Intel(R) Core(TM) i5-10400F CPU @ 2.90GHz", "Core i5-10400F"),
        ] {
            assert_eq!(short_name(&clean_cpu_name(raw)), name);
        }
        for (raw, name) in [
            ("NVIDIA GeForce RTX 5080", "GeForce RTX 5080"),
            ("NVIDIA GeForce RTX 5070 Ti Laptop GPU", "GeForce RTX 5070 Ti Laptop"),
            ("AMD Radeon RX 9070 XT", "Radeon RX 9070 XT"),
            ("Intel(R) Arc(TM) B580 Graphics", "Arc B580"),
        ] {
            assert_eq!(short_name(&clean_name(raw)), name);
        }
    }
}
