use std::sync::{Mutex, Once, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Memory::WIN32_MEMORY_REGION_INFORMATION;

pub(crate) mod places;

const LOOKS: u32 = 5;
const PIECE: usize = 64 << 20;
const PAGE: usize = 4096;

static PRESSURE_CHECK: AtomicBool = AtomicBool::new(false);

static WORKER: OnceLock<std::thread::Thread> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);
static RETRIM: AtomicBool = AtomicBool::new(false);
static CRITICAL: AtomicBool = AtomicBool::new(false);
static OWED: AtomicBool = AtomicBool::new(false);
static PROBING: AtomicBool = AtomicBool::new(false);
static WARM_MAPPED: AtomicBool = AtomicBool::new(false);
static LAST_MAPPED_MB: AtomicU64 = AtomicU64::new(0);

pub(crate) fn adaptive() -> bool {
    WORKER.get().is_some()
}

pub(crate) fn warm_mapped() -> bool {
    WARM_MAPPED.load(Ordering::Acquire) && !is_probing()
}

pub(crate) fn is_probing() -> bool {
    PROBING.load(Ordering::Acquire)
}

pub(crate) fn last_mapped_mb() -> u64 {
    LAST_MAPPED_MB.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WarmStep {
    Due,
    Running,
    Over,
}

pub(crate) fn may_open_slowly() -> bool {
    static LARGE: OnceLock<bool> = OnceLock::new();
    adaptive()
        && *LARGE.get_or_init(|| {
            WarmMode::parse(std::env::var(WARM_SWITCH).ok().as_deref()) != WarmMode::Off
                && cache_dir().is_some_and(|dir| !large_files(&dir).is_empty())
        })
}

pub(crate) fn long_wait() {
    if let Some(worker) = WORKER.get()
        && request_retrim(super::make::recovering_preloads())
    {
        worker.unpark();
    }
}

pub(super) fn pressure_now() -> bool {
    let Some(worker) = WORKER.get() else { return false };
    request_critical(&CRITICAL, &PENDING);
    worker.unpark();
    true
}

fn request_critical(critical: &AtomicBool, pending: &AtomicBool) {
    critical.store(true, Ordering::Relaxed);
    pending.store(true, Ordering::Release);
}

struct RamTrims {
    ready: bool,
    last: Option<Instant>,
    asked_at: Option<u64>,
}

static RAM_TRIMS: Mutex<RamTrims> = Mutex::new(RamTrims::new());

impl RamTrims {
    const APART: Duration = Duration::from_secs(600);

    const fn new() -> Self {
        Self { ready: true, last: None, asked_at: None }
    }

    fn asks(&mut self, now: Instant, free: u64, (under, again): (u64, u64), accepted: impl FnOnce() -> bool) -> bool {
        self.ready |= free >= again;
        let early = self.last.is_some_and(|last| now.saturating_duration_since(last) < Self::APART);
        if !self.ready || early || free >= under || !accepted() {
            return false;
        }
        *self = Self { ready: false, last: Some(now), asked_at: Some(free) };
        true
    }
}

fn ram_trims() -> std::sync::MutexGuard<'static, RamTrims> {
    RAM_TRIMS.lock().unwrap_or_else(|e| e.into_inner())
}

fn ram_lines() -> (u64, u64) {
    crate::memory::commit::low_ram::ram_lines(crate::memory::commit::judge())
}

fn pressure_retrim_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DRIVER_CACHE_PRESSURE_RETRIM").ok().is_none_or(|v| v.trim() != "0");
        let (under, again) = ram_lines();
        tracing::info!(
            on,
            "driver shader cache: once the game runs, its views are trimmed again when free RAM falls under {} MB; the \
             next such trim comes after {} MB have been free and {} minutes later at the earliest, since the driver \
             faults the views back in at each later compile (COROQ_DRIVER_CACHE_PRESSURE_RETRIM: on unless 0)",
            under >> 20,
            again >> 20,
            RamTrims::APART.as_secs() / 60,
        );
        on
    })
}

pub(crate) fn second() {
    let Some(worker) = WORKER.get() else { return };
    if !pressure_retrim_on() {
        return;
    }
    let Some((_, free)) = avail_memory_headroom() else { return };
    let accepted = || !is_probing() && request_retrim(super::make::recovering_preloads());
    if ram_trims().asks(Instant::now(), free, ram_lines(), accepted) {
        worker.unpark();
    }
}

fn request_retrim(preloading: bool) -> bool {
    if preloading {
        return false;
    }
    RETRIM.store(true, Ordering::Relaxed);
    PENDING.store(true, Ordering::Release);
    true
}

fn take_retrim(look: Option<u32>) -> bool {
    look.is_none() && RETRIM.swap(false, Ordering::Relaxed)
}

fn take_critical(critical: &AtomicBool, look: Option<u32>, still_short: impl FnOnce() -> bool) -> bool {
    look.is_none() && critical.swap(false, Ordering::Relaxed) && still_short()
}

fn take_owed(owed: &AtomicBool, look: Option<u32>) -> bool {
    look.is_some() && owed.swap(false, Ordering::Relaxed)
}

fn request_check(pending: &AtomicBool, preloading: bool) -> bool {
    !preloading && !pending.swap(true, Ordering::Relaxed)
}

pub(crate) fn uncached_pipeline_created() {
    if let Some(worker) = WORKER.get()
        && request_check(&PENDING, super::make::recovering_preloads())
    {
        worker.unpark();
    }
}

#[derive(Default)]
struct BurstTimer {
    due: Option<Instant>,
    allowed: Option<Instant>,
}

impl BurstTimer {
    const DEBOUNCE: Duration = Duration::from_millis(150);
    const COOLDOWN: Duration = Duration::from_secs(5);

    fn delay(&mut self, now: Instant, pending: bool) -> Option<Duration> {
        if !pending {
            return None;
        }
        let due = *self.due.get_or_insert_with(|| {
            let first = now + Self::DEBOUNCE;
            self.allowed.map_or(first, |allowed| allowed.max(first))
        });
        Some(due.saturating_duration_since(now))
    }

    fn completed(&mut self, now: Instant) {
        self.due = None;
        self.cool_down(now);
    }

    fn cool_down(&mut self, now: Instant) {
        let allowed = now + Self::COOLDOWN;
        self.allowed = Some(allowed);
        self.due = self.due.map(|due| due.max(allowed));
    }

    fn looked(&mut self, now: Instant, trimmed: bool, early: bool, critical: &AtomicBool, pending: &AtomicBool) {
        if trimmed {
            self.cool_down(now);
        }
        if early {
            request_critical(critical, pending);
        }
    }

    fn wait(&mut self, until: Option<Instant>, mut inspect: impl FnMut()) {
        loop {
            let now = Instant::now();
            if until.is_some_and(|end| now >= end) {
                return;
            }
            let delay = self.delay(now, PENDING.load(Ordering::Acquire));
            if delay == Some(Duration::ZERO) {
                PENDING.store(false, Ordering::Relaxed);
                inspect();
                self.completed(Instant::now());
                continue;
            }
            match (delay, until.map(|end| end - now)) {
                (Some(a), Some(b)) => std::thread::park_timeout(a.min(b)),
                (Some(dt), None) | (None, Some(dt)) => std::thread::park_timeout(dt),
                (None, None) => std::thread::park(),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Schedule {
    Automatic,
    Pressure,
    Report,
    Seconds(u64),
}

impl Schedule {
    fn parse(value: Option<&str>) -> Option<Self> {
        match value.unwrap_or("1").trim() {
            "report" => Some(Self::Report),
            "pressure" => Some(Self::Pressure),
            "1" => Some(Self::Automatic),
            s => s.parse::<u64>().ok().filter(|&n| n >= 2).map(Self::Seconds),
        }
    }

    fn interval(self) -> Duration {
        Duration::from_secs(match self {
            Self::Automatic | Self::Pressure | Self::Report => 60,
            Self::Seconds(n) => n,
        })
    }

    fn adaptive(self, allowed: bool) -> bool {
        allowed && matches!(self, Self::Automatic | Self::Pressure)
    }

    fn keep_waiting(self, look: u32, accelerated: bool) -> bool {
        self == Self::Pressure && !accelerated && look < LOOKS
    }
}

fn physical_pressure(sample: Option<(u64, u64)>, floor: Option<u64>) -> bool {
    matches!((sample, floor), (Some((commit, ram)), Some(limit)) if ram < limit && commit >= limit)
}

fn wait_for_pressure(
    mut remaining: Duration,
    step: Duration,
    mut sleep: impl FnMut(Duration),
    mut sample: impl FnMut() -> bool,
) -> bool {
    let mut low = false;
    while remaining > step {
        sleep(step);
        remaining -= step;
        let now = sample();
        if low && now {
            return true;
        }
        low = now;
    }
    sleep(remaining);
    false
}

fn is_driver_cache(path: &str) -> bool {
    in_driver_cache(path, resolved_cache_dir())
}

fn in_driver_cache(path: &str, resolved: Option<&str>) -> bool {
    let path = path.to_ascii_lowercase();
    path.contains("\\nvidia\\dxcache\\") || resolved.is_some_and(|dir| path.starts_with(dir))
}

fn cache_dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("NVIDIA").join("DXCache"))
}

fn cache_bytes(dir: &std::path::Path) -> Option<u64> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    let mut bytes = 0u64;
    for (i, entry) in entries.enumerate() {
        if i >= 65_536 {
            return None;
        }
        let metadata = entry.ok()?.metadata().ok()?;
        if metadata.is_file() {
            bytes = bytes.checked_add(metadata.len())?;
        }
    }
    Some(bytes)
}

const LARGE_FILE: u64 = 1 << 30;

fn large_files(dir: &std::path::Path) -> Vec<(String, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .take(65_536)
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            (metadata.is_file() && metadata.len() >= LARGE_FILE)
                .then(|| (entry.file_name().to_string_lossy().into_owned(), metadata.len()))
        })
        .collect()
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn largest_unopened(files: &[(String, u64)], views: &[CacheView]) -> Option<u64> {
    let extension = |name: &str| name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let open = || views.iter().map(|view| file_name(&view.path));
    files
        .iter()
        .filter(|(name, _)| !open().any(|o| o.eq_ignore_ascii_case(name)))
        .filter(|(name, _)| open().any(|o| extension(o) == extension(name)))
        .map(|&(_, bytes)| bytes)
        .max()
}

fn second_file_waits(views: &[CacheView]) -> bool {
    let files = cache_dir().map(|dir| large_files(&dir)).unwrap_or_default();
    let Some(bytes) = largest_unopened(&files, views) else { return false };
    let available = avail_memory_headroom().map(|(_, physical)| physical);
    let fits = fits_in_ram(available, Some(bytes));
    tracing::info!(
        "driver shader cache: a file of {} MB is not open yet, RAM {} MB free: {}",
        bytes >> 20,
        available.map_or(0, |n| n >> 20),
        if fits {
            "one compile opens it now, before the game (up to a minute more)"
        } else {
            "too little to open it now, the first new shader may stop the game"
        }
    );
    fits
}

const WARM_SWITCH: &str = "COROQ_DRIVER_CACHE_WARM";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WarmMode {
    Off,
    On,
    Auto,
}

impl WarmMode {
    fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" => Self::Off,
            "1" | "on" | "true" => Self::On,
            _ => Self::Auto,
        }
    }
}

const RAM_MARGIN: u64 = 512 << 20;

fn fits_in_ram(available: Option<u64>, cache: Option<u64>) -> bool {
    let required = cache.and_then(|n| n.checked_add(RAM_MARGIN));
    matches!((available, required), (Some(avail), Some(needed)) if avail >= needed)
}

fn resolved_cache_dir() -> Option<&'static str> {
    static DIR: OnceLock<Option<String>> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = cache_dir()?;
        let resolved = final_nt_path(&dir)?;
        tracing::debug!(dir = %dir.display(), %resolved, "driver cache trim: the driver's shader cache folder");
        Some(resolved)
    })
    .as_deref()
}

fn final_nt_path(dir: &std::path::Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_NT,
    };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut name = [0u16; 1024];
    let n = unsafe { GetFinalPathNameByHandleW(handle, name.as_mut_ptr(), name.len() as u32, VOLUME_NAME_NT) };
    unsafe { CloseHandle(handle) };
    let n = n as usize;
    (n > 0 && n < name.len()).then(|| cache_prefix(&String::from_utf16_lossy(&name[..n])))?
}

fn cache_prefix(nt: &str) -> Option<String> {
    let trimmed = nt.trim_end_matches('\\');
    let rest = trimmed.strip_prefix("\\Device\\")?;
    (rest.matches('\\').count() >= 1).then(|| format!("{}\\", trimmed.to_ascii_lowercase()))
}

pub(crate) fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let value = std::env::var("COROQ_DRIVER_CACHE_TRIM").ok();
        let Some(schedule) = Schedule::parse(value.as_deref()) else {
            return;
        };
        let adaptive = schedule.adaptive(adaptive_driver_cache());
        PRESSURE_CHECK.store(adaptive, Ordering::Relaxed);
        match std::thread::Builder::new()
            .name("coroq-driver-cache".into())
            .spawn(move || run(schedule, adaptive))
        {
            Ok(handle) if adaptive => {
                let _ = WORKER.set(handle.thread().clone());
            }
            Ok(_) => {}
            Err(error) => {
                PRESSURE_CHECK.store(false, Ordering::Relaxed);
                tracing::warn!(%error, "could not start the driver cache trimmer");
            }
        }
    });
}

#[derive(Clone, PartialEq, Eq)]
struct CacheView {
    base: usize,
    len: usize,
    path: String,
}

struct TrimState {
    done: Vec<CacheView>,
    allow_inline: bool,
}

static STATE: Mutex<TrimState> = Mutex::new(TrimState { done: Vec::new(), allow_inline: false });

#[derive(Debug, PartialEq, Eq)]
enum WarmAction {
    Skip,
    Probe,
    Clamp,
    Trim,
}

impl TrimState {
    fn begin_warm(
        &mut self,
        mode: WarmMode,
        views: &[CacheView],
        has_headroom: impl FnOnce() -> bool,
        second_file: impl FnOnce(&[CacheView]) -> bool,
    ) -> WarmAction {
        self.allow_inline = false;
        match mode {
            WarmMode::On => WarmAction::Probe,
            WarmMode::Off if !needs_probe(views) => WarmAction::Trim,
            WarmMode::Auto if !needs_probe(views) && second_file(views) => WarmAction::Probe,
            WarmMode::Auto if !needs_probe(views) => WarmAction::Clamp,
            WarmMode::Auto if has_headroom() => WarmAction::Probe,
            _ => WarmAction::Skip,
        }
    }

    fn publish_warm(&self) -> bool {
        let mapped = self.allow_inline && !is_probing() && !needs_probe(&self.done);
        WARM_MAPPED.store(mapped, Ordering::Release);
        mapped
    }
}

fn lock_for_trim() -> Option<std::sync::MutexGuard<'static, TrimState>> {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    (!is_probing()).then_some(state)
}

struct ProbeGuard<'a>(&'a AtomicBool);

impl<'a> ProbeGuard<'a> {
    fn begin(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn needs_probe(views: &[CacheView]) -> bool {
    !views.iter().any(|v| v.len >= 1 << 30)
}

fn trim_views(
    done: &mut Vec<CacheView>,
    fresh: &[&CacheView],
    retrim: bool,
    mut trim: impl FnMut(&CacheView) -> u64,
) -> u64 {
    let earlier = done.len();
    let mut skipped = 0;
    for &view in fresh {
        let missed = trim(view);
        skipped += missed;
        if missed == 0 {
            done.push(view.clone());
        }
    }
    if retrim {
        for view in &done[..earlier] {
            skipped += trim(view);
        }
    }
    skipped
}

fn compile_probe() -> windows::core::Result<()> {
    use crate::host;
    use std::mem::ManuallyDrop;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_ROOT_PARAMETER_TYPE_UAV,
        D3D12_SHADER_BYTECODE, ID3D12PipelineState,
    };
    use windows::core::s;

    let device = &crate::host::host().ok_or_else(windows::core::Error::empty)?.device;
    let literal = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as u32;
    let source = format!(
        "RWByteAddressBuffer u : register(u0); [numthreads(1,1,1)] void main() {{ u.Store(0, {literal}u); }}"
    );
    let code = host::compile(&source, s!("main"), s!("cs_5_1"))?;
    let params = [host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0)];
    let root = host::root_signature_from_params(device, &params)?;
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root)),
        CS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: code.as_ptr().cast(),
            BytecodeLength: code.len(),
        },
        ..Default::default()
    };
    let result = unsafe { device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) };
    drop(ManuallyDrop::into_inner(desc.pRootSignature));
    result.map(drop)
}

const PROBE_TOLD_EVERY: Duration = Duration::from_secs(15);
const PROBE_MOST: Duration = Duration::from_secs(600);

fn wait_for_probe(
    recv: &std::sync::mpsc::Receiver<bool>,
    interval: Duration,
    limit: Duration,
    mut progress: impl FnMut(Duration),
) -> Result<bool, std::sync::mpsc::RecvTimeoutError> {
    use std::sync::mpsc::RecvTimeoutError;
    let start = Instant::now();
    loop {
        let remaining = limit.saturating_sub(start.elapsed());
        match recv.recv_timeout(interval.min(remaining)) {
            Err(RecvTimeoutError::Timeout) if start.elapsed() < limit => progress(start.elapsed()),
            result => return result,
        }
    }
}

fn probe(
    guard: ProbeGuard<'static>,
    forced: bool,
    warm_clamp: impl FnOnce() -> bool + Send + 'static,
) -> Result<(), &'static str> {
    use std::sync::mpsc::RecvTimeoutError;
    let (send, recv) = std::sync::mpsc::channel();
    let worker = std::thread::Builder::new().name("coroq-cache-probe".into()).spawn(move || {
        let probe_ok = !forced || compile_probe().is_ok();
        let clamp_ok = warm_clamp();
        drop(guard);
        let _ = send.send(probe_ok && clamp_ok);
    });
    let worker = worker.map_err(|_| "spawn failed")?;
    let result = wait_for_probe(&recv, PROBE_TOLD_EVERY, PROBE_MOST, |elapsed| {
        tracing::info!(elapsed_s = elapsed.as_secs(), "driver shader cache: the startup probe is still running, the world waits for it");
    });
    if result == Err(RecvTimeoutError::Timeout) {
        tracing::warn!(
            most_s = PROBE_MOST.as_secs(),
            "driver shader cache: the driver has not answered the startup probe; the game goes on, its first scenes may \
             stop while the driver reads its cache (DRIVER_CACHE_PROBE_LATE; {WARM_SWITCH}=0 skips the probe)"
        );
        eprintln!(
            "Indica: the NVIDIA driver has not finished reading its shader cache after {} s; the game goes on and may pause \
             until it does ({WARM_SWITCH}=0 skips this probe)",
            PROBE_MOST.as_secs()
        );
        return Err("timed out");
    }
    worker.join().map_err(|_| "thread exited")?;
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err("compile failed"),
        Err(_) => Err("thread exited"),
    }
}

const STARTUP_RETRIM_FLOOR: u64 = 3 << 30;

fn startup_retrim_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DRIVER_CACHE_STARTUP_RETRIM").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "driver shader cache: at the startup warm-map, views an earlier look already trimmed are trimmed again \
             while free RAM is under 3 GB, so the pages the cached pipelines' loads brought back do not stay \
             (COROQ_DRIVER_CACHE_STARTUP_RETRIM: on unless 0)"
        );
        on
    })
}

fn retrims_at_startup(done: &[CacheView], headroom: Option<(u64, u64)>, on: bool) -> bool {
    on && !done.is_empty() && physical_pressure(headroom, Some(STARTUP_RETRIM_FLOOR))
}

fn trim_startup_views(
    done: &mut Vec<CacheView>,
    views: &[CacheView],
    retrim: impl FnOnce(&[CacheView]) -> bool,
    trim: impl FnMut(&CacheView) -> u64,
) -> (u64, bool, bool) {
    done.retain(|view| views.contains(view));
    let fresh: Vec<_> = views.iter().filter(|v| !done.contains(v)).collect();
    let retrim = retrim(done.as_slice());
    let skipped = trim_views(done, &fresh, retrim, trim);
    (skipped, !needs_probe(done), retrim)
}

pub(crate) fn warm_at_startup(warm_clamp: impl FnOnce() -> bool + Send + 'static) {
    let mode = WarmMode::parse(std::env::var(WARM_SWITCH).ok().as_deref());
    let trimmed = warm_views(
        mode,
        find,
        startup_headroom,
        second_file_waits,
        warm_clamp,
        |done| {
            OWED.swap(false, Ordering::Relaxed)
                | retrims_at_startup(done, avail_memory_headroom(), startup_retrim_on())
        },
        |view| take_out(view, || {}),
    );
    if trimmed {
        super::make::memory_freed();
    }
}

fn startup_headroom() -> bool {
    let cache = cache_dir().and_then(|dir| cache_bytes(&dir));
    let available = avail_memory_headroom().map(|(_, physical)| physical);
    if fits_in_ram(available, cache) {
        return true;
    }
    let mb = |n: Option<u64>| n.map_or_else(|| "unknown".to_owned(), |n| (n >> 20).to_string());
    tracing::info!(
        status = "skipped_low_ram", avail_phys_mb = %mb(available), cache_mb = %mb(cache), margin_mb = RAM_MARGIN >> 20,
        "driver shader cache: too little free RAM for the startup probe, or unknown; pipelines stay on the workers"
    );
    false
}

fn warm_views(
    mode: WarmMode,
    mut scan: impl FnMut() -> Vec<CacheView>,
    has_headroom: impl FnOnce() -> bool,
    second_file: impl FnOnce(&[CacheView]) -> bool,
    warm_clamp: impl FnOnce() -> bool + Send + 'static,
    retrim: impl FnOnce(&[CacheView]) -> bool,
    trim: impl FnMut(&CacheView) -> u64,
) -> bool {
    let started = Instant::now();
    if mode == WarmMode::Off {
        tracing::info!(status = "disabled", "driver shader cache: no startup probe ({WARM_SWITCH}=0)");
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mut views = scan();
    let action = state.begin_warm(mode, &views, has_headroom, second_file);
    if action == WarmAction::Skip {
        return false;
    }
    let forced = action == WarmAction::Probe;
    let status = if matches!(action, WarmAction::Probe | WarmAction::Clamp) {
        let guard = ProbeGuard::begin(&PROBING);
        drop(state);
        let result = probe(guard, forced, warm_clamp);
        state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        views = scan();
        state.allow_inline = result.is_ok();
        result.err().unwrap_or(if forced { "compiled" } else { "clamp warmed" })
    } else {
        "already mapped"
    };
    let fresh = views.iter().any(|view| !state.done.contains(view));
    let (skipped, _, retrimmed) = trim_startup_views(&mut state.done, &views, retrim, trim);
    let mapped = state.publish_warm();
    tracing::info!(
        ?mode, forced, status, views = views.len(), mapped_mb = last_mapped_mb(), warm_mapped = mapped,
        retrim = retrimmed, skipped, elapsed_ms = started.elapsed().as_millis(),
        "driver shader cache: startup warm-map ({WARM_SWITCH}: auto unless 0 or 1)"
    );
    fresh || retrimmed
}

fn set_pass_priority(first: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_NORMAL,
    };
    let priority = if first { THREAD_PRIORITY_NORMAL } else { THREAD_PRIORITY_IDLE };
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), priority);
    }
}

struct Pass {
    first: std::cell::Cell<bool>,
}

impl Pass {
    fn begin(first: bool) -> Self {
        let pass = Self { first: std::cell::Cell::new(false) };
        pass.follow(first);
        pass
    }

    fn follow(&self, first: bool) {
        if self.first.replace(first) != first {
            set_pass_priority(first);
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.follow(false);
    }
}

fn trims_at_start(on: bool, scan: impl FnOnce() -> Vec<CacheView>) -> bool {
    on && !needs_probe(&scan())
}

fn run(schedule: Schedule, mut adaptive: bool) {
    use super::make::trims_go_first;
    set_pass_priority(false);
    let recovery = super::make::recovery_on();
    let trim = schedule != Schedule::Report;
    let every = schedule.interval();
    let trial = adaptive && schedule == Schedule::Pressure;
    let step = Duration::from_millis(if trial { 500 } else { 1000 });
    let inspect = |look: Option<u32>, early: bool| {
        let pass = Pass::begin(trims_go_first());
        let take_out = |view: &CacheView| take_out(view, || pass.follow(trims_go_first()));
        let t0 = Instant::now();
        let Some(mut state) = lock_for_trim() else {
            tracing::debug!(look, "driver shader cache: no trim while the startup probe runs");
            return false;
        };
        let asked = take_retrim(look);
        let short_at = if asked { ram_trims().asked_at.take() } else { None };
        let retrim = asked | take_critical(&CRITICAL, look, super::make::ram_short) | take_owed(&OWED, look);
        let done = &mut state.done;
        let views = find();
        done.retain(|view| views.contains(view));
        let for_ram = short_at.map(|free| (free, views.iter().map(|v| resident(v.base, v.len)).sum::<u64>()));
        let headroom = || avail_memory_headroom().map(|(c, p)| (c >> 20, p >> 20));
        let before_trim = (trial && early).then(headroom).flatten();
        let mapped_mb = last_mapped_mb();
        let fresh: Vec<_> = views.iter().filter(|v| !done.contains(v)).collect();
        let back: u64 = if !trim {
            done.iter().map(|v| resident(v.base, v.len)).sum()
        } else {
            0
        };
        let before: u64 = if !trim {
            fresh.iter().map(|v| resident(v.base, v.len)).sum()
        } else {
            0
        };
        let earlier = done.len();
        let mut skipped = if trim { trim_views(done, &fresh, retrim, &take_out) } else { 0 };
        let trimmed = trim && (!fresh.is_empty() || retrim && earlier != 0);
        if trial && early {
            let mut retried = 0;
            for view in &done[..earlier] {
                if recovery
                    || !super::make::recovering_preloads()
                    || !physical_pressure(
                        avail_memory_headroom(),
                        drawn_preload_floor(),
                    )
                {
                    break;
                }
                retried += 1;
                skipped += take_out(view);
            }
            tracing::info!(
                look, retried, before_commit_physical_mb = ?before_trim,
                after_commit_physical_mb = ?headroom(), elapsed_ms = t0.elapsed().as_millis(),
                "driver shader cache: startup RAM pressure check finished"
            );
        }
        let free_after = for_ram.and_then(|_| headroom());
        state.publish_warm();
        drop(state);
        if trimmed {
            super::make::memory_freed();
        }
        crate::diag::hitch::note_us(crate::diag::hitch::Activity::DriverCacheLooks, t0.elapsed().as_micros() as u64);
        if trial && (early || !fresh.is_empty()) {
            resample_drawn_preloads();
        }
        let mb = |b: u64| b >> 20;
        let Some(look) = look else {
            if let Some((free, in_ram)) = for_ram {
                tracing::info!(
                    "driver shader cache: trimmed because free RAM was at {} MB, under {} MB: {} MB of its {} MB of views \
                     were in RAM, free RAM is now {} MB; pieces skipped {} (must be 0); {} ms \
                     (COROQ_DRIVER_CACHE_PRESSURE_RETRIM)",
                    mb(free),
                    mb(ram_lines().0),
                    mb(in_ram),
                    mapped_mb,
                    free_after.map_or(0, |(_, ram)| ram),
                    skipped,
                    t0.elapsed().as_millis(),
                );
            } else if retrim || !fresh.is_empty() {
                tracing::info!(
                    mapped_mb, new_views = fresh.len(), retrim, skipped, elapsed_ms = t0.elapsed().as_millis(),
                    "driver shader cache: checked views during pipeline creation"
                );
            }
            return trimmed;
        };
        tracing::info!(
            "driver shader cache (COROQ_DRIVER_CACHE_TRIM), look {look} of {LOOKS}: {} views of {} MB mapped; new views {} \
             {}; pieces skipped as the range was no longer that view {} (must be 0); {} ms",
            views.len(),
            mapped_mb,
            fresh.len(),
            if trim {
                if !trimmed {
                    "already trimmed".to_owned()
                } else {
                    "trimmed from working set".to_owned()
                }
            } else {
                format!(
                    "with {} MB in the working set (report: left in); earlier views {} MB resident",
                    mb(before),
                    mb(back),
                )
            },
            skipped,
            t0.elapsed().as_millis(),
        );
        trimmed
    };
    let proactive = adaptive;
    let mut bursts = BurstTimer::default();
    let mapped = {
        let _pass = Pass::begin(trims_go_first());
        trims_at_start(recovery && proactive, find)
    };
    if mapped {
        tracing::info!(
            mapped_mb = last_mapped_mb(),
            "driver shader cache: mapped already as the pipeline workers start, trimmed now (COROQ_PIPELINE_RECOVERY)"
        );
        OWED.store(inspect(None, false), Ordering::Relaxed);
        bursts.completed(Instant::now());
    }
    for look in 1..=LOOKS {
        let mut sleep = |dt| {
            if proactive {
                bursts.wait(Some(Instant::now() + dt), || {
                    inspect(None, false);
                });
            } else {
                std::thread::sleep(dt);
            }
        };
        let early = if adaptive {
            wait_for_pressure(every, step, &mut sleep, || {
                if !super::make::recovering_preloads() {
                    return false;
                }
                if trial {
                    physical_pressure(
                        avail_memory_headroom(),
                        drawn_preload_floor(),
                    )
                } else {
                    super::make::under_memory_floor()
                }
            })
        } else {
            sleep(every);
            false
        };
        if early {
            tracing::info!(look, "driver shader cache: advancing check under sustained startup RAM pressure");
        }
        let trimmed = inspect(Some(look), early);
        if recovery && proactive {
            bursts.looked(Instant::now(), trimmed, early, &CRITICAL, &PENDING);
        }
        adaptive &= schedule.keep_waiting(look, early);
        PRESSURE_CHECK.store(adaptive, Ordering::Relaxed);
    }
    if proactive {
        bursts.wait(None, || {
            inspect(None, false);
        });
    }
}

fn query(at: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

fn mapped_path(at: usize) -> Option<String> {
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut name = [0u16; 1024];
    let n = unsafe {
        K32GetMappedFileNameW(
            GetCurrentProcess(),
            at as *const _,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    (n > 0 && (n as usize) < name.len()).then(|| String::from_utf16_lossy(&name[..n as usize]))
}

fn allocation_info(at: usize) -> Option<WIN32_MEMORY_REGION_INFORMATION> {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Memory::MemoryRegionInfo;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    type Query = unsafe extern "system" fn(*mut c_void, *const c_void, i32, *mut c_void, usize, *mut usize) -> i32;
    static API: std::sync::OnceLock<Option<Query>> = std::sync::OnceLock::new();
    let query = API.get_or_init(|| {
        if on_wine() {
            return None;
        }
        unsafe {
            let module = GetModuleHandleA(c"api-ms-win-core-memory-l1-1-4.dll".as_ptr().cast());
            if module.is_null() {
                return None;
            }
            let proc = GetProcAddress(module, c"QueryVirtualMemoryInformation".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(proc))
        }
    });
    let query = query.as_ref()?;

    let mut info = WIN32_MEMORY_REGION_INFORMATION::default();
    let ok = unsafe {
        query(
            GetCurrentProcess(),
            at as *const _,
            MemoryRegionInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of_val(&info),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(info)
}

fn allocation_end(base: usize, from: usize) -> Option<usize> {
    let info = allocation_info(base)?;
    let end = base.checked_add(info.RegionSize)?;
    (info.AllocationBase as usize == base && end >= from && end.is_multiple_of(PAGE)).then_some(end)
}

fn skip_allocation(alloc_base: usize, from: usize) -> usize {
    allocation_end(alloc_base, from).unwrap_or_else(|| walk_allocation(alloc_base, from))
}

fn walk_allocation(alloc_base: usize, from: usize) -> usize {
    let mut lo = from;
    let mut step = 64usize << 10;
    let mut hi: Option<usize> = None;
    while let Some(probe) = lo.checked_add(step) {
        if let Some(m) = query(probe)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            step = step.saturating_mul(2).min(1usize << 30);
        } else {
            hi = Some(probe);
            break;
        }
    }
    let Some(mut hi) = hi else {
        return lo;
    };
    while lo < hi {
        let mid = lo + ((hi - lo) / 2);
        let aligned = mid & !(PAGE - 1);
        if aligned <= lo {
            if let Some(m) = query(lo)
                && m.AllocationBase as usize == alloc_base
            {
                lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            }
            break;
        }
        if let Some(m) = query(aligned)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        } else {
            hi = aligned;
        }
    }
    lo
}

const MAPPED_DATA_FILE: u32 = 1 << 1;

fn allocation_span(at: usize, info: &WIN32_MEMORY_REGION_INFORMATION) -> Option<(usize, bool)> {
    let end = at.checked_add(info.RegionSize)?;
    if at == 0 || info.AllocationBase as usize != at || end <= at || !end.is_multiple_of(PAGE) {
        return None;
    }
    let flags = unsafe { info.Anonymous.Flags };
    Some((end, flags & MAPPED_DATA_FILE != 0))
}

fn scan_region(at: usize) -> Option<(usize, bool)> {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    if let Some(span) = allocation_info(at).and_then(|info| allocation_span(at, &info)) {
        return Some(span);
    }
    let m = query(at)?;
    let base = m.BaseAddress as usize;
    let alloc = m.AllocationBase as usize;
    let next = base.checked_add(m.RegionSize)?;
    if alloc == 0 {
        return Some((next, false));
    }
    if m.Type == MEM_MAPPED && alloc == base && base == at {
        let len = view_len(base);
        return if len == 0 { Some((next, false)) } else { Some((base.checked_add(len)?, true)) };
    }
    Some((skip_allocation(alloc, next), false))
}

fn find() -> Vec<CacheView> {
    const MIN_CACHE_REGION: usize = 4 << 20;
    let mut views = Vec::new();
    let mut at = 0usize;
    let mut steps = 0u32;
    while let Some((end, file)) = scan_region(at) {
        if end <= at {
            break;
        }
        let len = end - at;
        if file && len >= MIN_CACHE_REGION
            && let Some(path) = mapped_path(at).filter(|p| is_driver_cache(p))
        {
            views.push(CacheView { base: at, len, path });
        }
        at = end;
        steps = steps.wrapping_add(1);
        if steps.is_multiple_of(128) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let mapped: u64 = views.iter().map(|v| v.len as u64).sum();
    LAST_MAPPED_MB.store(mapped >> 20, Ordering::Relaxed);
    views
}

pub(super) fn mapped_files() -> Vec<String> {
    let mut files = Vec::new();
    let mut at = 0usize;
    while let Some((end, file)) = scan_region(at) {
        if end <= at {
            break;
        }
        if file && let Some(path) = mapped_path(at) {
            files.push(path);
        }
        at = end;
    }
    files
}

fn view_len(base: usize) -> usize {
    let Some(m) = query(base) else {
        return 0;
    };
    if m.AllocationBase as usize != base {
        return 0;
    }
    let end = skip_allocation(base, (m.BaseAddress as usize).saturating_add(m.RegionSize));
    end.saturating_sub(base)
}

fn covers_piece(
    view: &CacheView,
    at: usize,
    last: usize,
    info: &WIN32_MEMORY_REGION_INFORMATION,
) -> bool {
    let flags = unsafe { info.Anonymous.Flags };
    flags & MAPPED_DATA_FILE != 0
        && info.AllocationBase as usize == view.base
        && info.RegionSize == view.len
        && view.base <= at
        && at <= last
        && view
            .base
            .checked_add(info.RegionSize)
            .is_some_and(|end| last < end)
}

fn still_view(view: &CacheView, at: usize, last: usize) -> bool {
    if let Some(info) = allocation_info(at) {
        return covers_piece(view, at, last, &info);
    }
    [at, last].into_iter().all(|addr| {
        query(addr).is_some_and(|m| {
            m.Type == windows_sys::Win32::System::Memory::MEM_MAPPED
                && m.AllocationBase as usize == view.base
        })
    })
}

fn resident(base: usize, len: usize) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut q: Vec<[usize; 2]> = Vec::with_capacity(PIECE / PAGE);
    let mut pages = 0u64;
    let mut at = base;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        q.clear();
        q.extend((0..n / PAGE).map(|i| [at + i * PAGE, 0]));
        if unsafe {
            K32QueryWorkingSetEx(
                GetCurrentProcess(),
                q.as_mut_ptr().cast(),
                size_of_val(&q[..]) as u32,
            )
        } != 0
        {
            pages += q.iter().filter(|e| e[1] & 1 != 0).count() as u64;
        }
        at += n;
        std::thread::sleep(Duration::from_millis(1));
    }
    pages * PAGE as u64
}

fn take_out(view: &CacheView, before_piece: impl Fn()) -> u64 {
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    let mut at = view.base;
    let Some(end) = view.base.checked_add(view.len) else {
        return view.len.div_ceil(PIECE) as u64;
    };
    let mut skipped = 0;
    while at < end {
        before_piece();
        let n = PIECE.min(end - at);
        if !still_view(view, at, at + n - 1)
            || mapped_path(at).as_deref() != Some(view.path.as_str())
        {
            skipped += (end - at).div_ceil(PIECE) as u64;
            break;
        }
        unsafe { VirtualUnlock(at as *const _, n) };
        at += n;
        std::thread::sleep(Duration::from_millis(2));
    }
    skipped
}

fn adaptive_driver_cache() -> bool {
    crate::host::vendor_profile::vendor() == 0x10DE
}

fn on_wine() -> bool {
    false
}

fn avail_memory_headroom() -> Option<(u64, u64)> {
    crate::platform::ram::headroom()
}

fn drawn_preload_floor() -> Option<u64> {
    Some(crate::memory::commit::room().margin_mb << 20)
}

fn resample_drawn_preloads() {}

#[cfg(test)]
mod tests {
    use super::*;

    static STARTUP_TEST: Mutex<()> = Mutex::new(());

    fn cache_view(len: usize) -> CacheView {
        CacheView { base: PAGE, len, path: String::new() }
    }

    fn no_retrim(_: &[CacheView]) -> bool {
        false
    }

    fn one_file(_: &[CacheView]) -> bool {
        false
    }

    fn view_of(name: &str, len: usize) -> CacheView {
        let path = format!("\\Device\\HarddiskVolume3\\Users\\P\\AppData\\Local\\NVIDIA\\DXCache\\{name}");
        CacheView { base: PAGE, len, path }
    }

    #[test]
    fn a_second_large_file_is_opened_before_the_game() {
        let mut state = TrimState { done: Vec::new(), allow_inline: false };
        let views = [view_of("0002a91c1760e388.nvph", 1 << 30)];
        let no_check = || panic!("unexpected RAM check");
        let waits = |files: &[(String, u64)]| largest_unopened(files, &views).is_some();
        let first = ("0002A91C1760E388.nvph".to_owned(), 1 << 30);
        let second = ("0002a91c1760e389.nvph".to_owned(), 1 << 30);
        let one = [first.clone()];
        let two = [first, second];
        assert_eq!(state.begin_warm(WarmMode::Auto, &views, no_check, |_| waits(&two)), WarmAction::Probe);
        assert_eq!(state.begin_warm(WarmMode::Auto, &views, no_check, |_| waits(&one)), WarmAction::Clamp);
        assert_eq!(state.begin_warm(WarmMode::Off, &views, no_check, |_| panic!("asked for nothing")), WarmAction::Trim);
        assert!(!state.allow_inline);
    }

    #[test]
    fn only_a_file_of_the_driver_that_is_not_open_counts() {
        let gib = 1u64 << 30;
        let file = |name: &str, bytes: u64| (name.to_owned(), bytes);
        let first = view_of("a.nvph", 1 << 30);
        let second = view_of("b.nvph", 1 << 30);
        let files = [file("a.nvph", gib), file("b.nvph", gib), file("c.nvph", 2 * gib), file("a.nvph.bak", 4 * gib)];
        assert_eq!(largest_unopened(&files, std::slice::from_ref(&first)), Some(2 * gib));
        assert_eq!(largest_unopened(&files[..2], std::slice::from_ref(&first)), Some(gib));
        assert_eq!(largest_unopened(&files[..2], &[first.clone(), second]), None);
        assert_eq!(largest_unopened(&files[..1], &[first]), None);
        assert_eq!(largest_unopened(&files, &[]), None);
    }

    #[test]
    fn only_files_of_one_gib_or_more_are_large() {
        let dir = std::env::temp_dir().join(format!("coroq-cache-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("small.nvph"), [0; 64]).unwrap();
        assert!(large_files(&dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(large_files(&dir).is_empty(), "no folder");
    }

    #[test]
    fn startup_warm_modes_default_to_auto() {
        for value in ["0", " off ", "FALSE"] {
            assert_eq!(WarmMode::parse(Some(value)), WarmMode::Off);
        }
        for value in ["1", "ON", " true "] {
            assert_eq!(WarmMode::parse(Some(value)), WarmMode::On);
        }
        for value in [None, Some("auto"), Some(""), Some("2"), Some("invalid")] {
            assert_eq!(WarmMode::parse(value), WarmMode::Auto);
        }
    }

    #[test]
    fn auto_asks_for_known_free_ram_with_the_margin() {
        let cache = 12u64 << 30;
        let needed = cache + RAM_MARGIN;
        assert!(!fits_in_ram(Some(4 << 30), Some(cache)));
        assert!(!fits_in_ram(Some(needed - 1), Some(cache)));
        assert!(fits_in_ram(Some(needed), Some(cache)));
        assert!(fits_in_ram(Some(16 << 30), Some(cache)));
        assert!(!fits_in_ram(None, Some(0)));
        assert!(!fits_in_ram(Some(u64::MAX), None));
        assert!(!fits_in_ram(Some(u64::MAX), Some(u64::MAX)));
    }

    #[test]
    fn a_mapped_cache_warms_only_the_clamp() {
        let mut state = TrimState { done: Vec::new(), allow_inline: false };
        let views = [cache_view(1 << 30)];
        let no_check = || panic!("unexpected RAM check");
        assert_eq!(state.begin_warm(WarmMode::Auto, &views, no_check, one_file), WarmAction::Clamp);
        assert!(!state.allow_inline);
        assert_eq!(state.begin_warm(WarmMode::Off, &views, no_check, one_file), WarmAction::Trim);
        assert!(!state.allow_inline);
        assert_eq!(state.begin_warm(WarmMode::Off, &[], no_check, one_file), WarmAction::Skip);
        assert_eq!(state.begin_warm(WarmMode::On, &views, no_check, one_file), WarmAction::Probe);
        assert_eq!(state.begin_warm(WarmMode::Auto, &[], || false, one_file), WarmAction::Skip);
        assert!(!state.allow_inline);
        assert_eq!(state.begin_warm(WarmMode::Auto, &[], || true, one_file), WarmAction::Probe);
    }

    #[test]
    fn the_probe_flag_clears_on_error_and_unwind() {
        let flag = AtomicBool::new(false);
        let failure = || -> Result<(), ()> {
            let _guard = ProbeGuard::begin(&flag);
            assert!(flag.load(Ordering::Acquire));
            Err(())
        };
        assert_eq!(failure(), Err(()));
        assert!(!flag.load(Ordering::Acquire));
        assert!(
            std::panic::catch_unwind(|| {
                let _guard = ProbeGuard::begin(&flag);
                panic!("synthetic probe failure");
            })
            .is_err()
        );
        assert!(!flag.load(Ordering::Acquire));
    }

    #[test]
    fn a_running_probe_stops_trims_and_a_skipped_one_keeps_the_workers() {
        let _serial = STARTUP_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let guard = ProbeGuard::begin(&PROBING);
        state.done.push(cache_view(1 << 30));
        state.allow_inline = true;
        assert!(!state.publish_warm());
        assert!(!warm_mapped());
        drop(state);
        assert!(lock_for_trim().is_none());
        drop(guard);
        let mut state = lock_for_trim().unwrap();
        assert!(state.publish_warm());
        assert!(warm_mapped());
        state.allow_inline = false;
        assert!(!state.publish_warm());
        assert!(!warm_mapped());
        state.done.clear();
    }

    #[test]
    fn off_and_low_ram_starts_skip_the_clamp() {
        let _serial = STARTUP_TEST.lock().unwrap_or_else(|e| e.into_inner());
        static CALLED: AtomicBool = AtomicBool::new(false);
        let clamp = || CALLED.swap(true, Ordering::Relaxed);
        let no_trim = |_: &CacheView| -> u64 { panic!("unexpected trim") };
        assert!(!warm_views(WarmMode::Off, Vec::new, || panic!(), one_file, clamp, no_retrim, no_trim));
        assert!(!warm_views(WarmMode::Auto, Vec::new, || false, one_file, clamp, no_retrim, no_trim));
        assert!(warm_views(WarmMode::Off, || vec![cache_view(1 << 30)], || panic!(), one_file, clamp, no_retrim, |_| 0));
        assert!(!CALLED.load(Ordering::Relaxed));
        assert!(!warm_mapped());
        lock_for_trim().unwrap().done.clear();
    }

    #[test]
    fn a_mapped_auto_start_holds_trims_on_the_probe_thread_and_looks_again_after_the_clamp() {
        let _serial = STARTUP_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let caller = std::thread::current().id();
        let second = std::sync::Arc::new(AtomicBool::new(false));
        let mapped = second.clone();
        let mut scans = 0;
        let mut trimmed = Vec::new();
        let first = cache_view(8 << 30);
        lock_for_trim().unwrap().done.push(first.clone());
        let changed = warm_views(
            WarmMode::Auto,
            || {
                scans += 1;
                if second.load(Ordering::Acquire) {
                    assert!(!is_probing());
                    vec![first.clone(), cache_view(16 << 30)]
                } else {
                    vec![first.clone()]
                }
            },
            || panic!("already mapped"),
            one_file,
            move || {
                assert_ne!(std::thread::current().id(), caller);
                assert!(STATE.try_lock().is_ok());
                assert!(lock_for_trim().is_none());
                assert!(!warm_mapped());
                mapped.store(true, Ordering::Release);
                true
            },
            no_retrim,
            |view| {
                trimmed.push(view.len);
                0
            },
        );
        assert!(changed);
        assert_eq!(scans, 2);
        assert_eq!(trimmed, [16 << 30]);
        assert!(warm_mapped());
        let mut state = lock_for_trim().unwrap();
        state.done.clear();
        state.allow_inline = false;
        assert!(!state.publish_warm());
    }

    #[test]
    fn a_failed_clamp_keeps_inline_compiles_off() {
        let _serial = STARTUP_TEST.lock().unwrap_or_else(|e| e.into_inner());
        assert!(warm_views(WarmMode::Auto, || vec![cache_view(1 << 30)], || panic!(), one_file, || false, no_retrim, |_| 0));
        let mut state = lock_for_trim().unwrap();
        assert!(!state.publish_warm());
        state.done.clear();
    }

    #[test]
    fn the_wait_goes_on_through_progress_ticks_and_ends_at_its_limit() {
        use std::sync::mpsc::{RecvTimeoutError, channel};
        let (send, recv) = channel();
        let mut ticks = 0;
        let result = wait_for_probe(&recv, Duration::ZERO, Duration::from_secs(60), |_| {
            ticks += 1;
            if ticks == 3 {
                send.send(true).unwrap();
            }
        });
        assert_eq!(result, Ok(true));
        assert_eq!(ticks, 3);
        let expired = wait_for_probe(&recv, Duration::from_secs(15), Duration::ZERO, |_| panic!());
        assert_eq!(expired, Err(RecvTimeoutError::Timeout));
        drop(send);
        assert_eq!(wait_for_probe(&recv, Duration::ZERO, Duration::ZERO, |_| panic!()), Err(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn cache_bytes_counts_top_level_files_only() {
        let nonce = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("coroq-dxcache-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        std::fs::write(dir.join("first.nvph"), [0u8; 17]).unwrap();
        std::fs::write(dir.join("second.bin"), [0u8; 31]).unwrap();
        std::fs::write(dir.join("nested").join("ignored"), [0u8; 10]).unwrap();
        assert_eq!(cache_bytes(&dir), Some(48));
        assert_eq!(cache_bytes(&dir.join("missing")), Some(0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn lines_in_use() -> (u64, u64) {
        crate::memory::commit::low_ram::ram_lines(crate::memory::commit::Judge::Commit)
    }

    #[test]
    fn a_trim_for_ram_that_is_refused_keeps_its_chance() {
        let now = Instant::now();
        let mut trims = RamTrims::new();
        for _ in 0..3 {
            assert!(!trims.asks(now, 400 << 20, lines_in_use(), || false), "refused while the game loads");
        }
        assert_eq!(trims.asked_at, None);
        assert!(!trims.asks(now, 512 << 20, lines_in_use(), || panic!("enough RAM is free")));
        assert!(trims.asks(now, 511 << 20, lines_in_use(), || true));
        assert_eq!(trims.asked_at, Some(511 << 20));
    }

    #[test]
    fn trims_for_ram_wait_until_ram_was_free_and_for_ten_minutes() {
        let start = Instant::now();
        let mut trims = RamTrims::new();
        let mut asks = |minute: u64, free_mb: u64| {
            trims.asks(start + Duration::from_secs(60 * minute), free_mb << 20, lines_in_use(), || true)
        };
        assert!(asks(0, 300));
        for minute in 1..=60 {
            assert!(!asks(minute, 300 + 467 * (minute % 2)), "the same shortage goes on");
        }
        assert!(!asks(61, 768), "enough RAM is free");
        assert!(asks(62, 300));
        assert!(!asks(63, 9_000), "enough RAM is free");
        for minute in 64..72 {
            assert!(!asks(minute, 300), "too soon after the last one");
        }
        assert!(asks(72, 300), "the shortage that came too soon is not forgotten");
    }

    #[test]
    fn only_a_pc_whose_ram_is_used_up_is_trimmed_for_it() {
        use crate::memory::commit::pcs::CASES;
        let asks = |mb: u64| RamTrims::new().asks(Instant::now(), mb << 20, lines_in_use(), || true);
        let trimmed: Vec<_> = CASES.iter().filter(|pc| asks(pc.room.available_mb)).map(|pc| pc.name).collect();
        assert_eq!(trimmed, ["16 GB, RAM used up with commit left"]);
    }

    #[test]
    fn startup_retrim_gates_on_physical_ram_pressure() {
        let existing = cache_view(16 << 30);
        let fresh = CacheView { base: 2 * PAGE, len: 2 << 30, path: String::new() };
        let gate = |headroom: Option<(u64, u64)>| move |done: &[CacheView]| retrims_at_startup(done, headroom, true);
        for headroom in [Some((12715 << 20, 2142 << 20)), Some((12715 << 20, 2500 << 20))] {
            let mut done = vec![existing.clone()];
            let mut trimmed = Vec::new();
            let (skipped, mapped, retrim) =
                trim_startup_views(&mut done, std::slice::from_ref(&existing), gate(headroom), |v| {
                    trimmed.push(v.len);
                    0
                });
            assert_eq!((skipped, mapped, retrim), (0, true, true), "{headroom:?}");
            assert_eq!(trimmed, [16 << 30]);
        }
        for headroom in [Some((24 << 30, 12 << 30)), Some((12 << 30, STARTUP_RETRIM_FLOOR)), Some((2 << 30, 2 << 30)), None] {
            let mut done = vec![existing.clone()];
            let mut trimmed = Vec::new();
            let (_, _, retrim) = trim_startup_views(&mut done, std::slice::from_ref(&existing), gate(headroom), |v| {
                trimmed.push(v.len);
                0
            });
            assert!(!retrim, "{headroom:?}");
            assert!(trimmed.is_empty(), "{headroom:?}");
        }
        let mut done = vec![existing.clone()];
        let mut trimmed = Vec::new();
        let views = [existing.clone(), fresh];
        let (_, _, retrim) = trim_startup_views(&mut done, &views, gate(Some((24 << 30, 12 << 30))), |v| {
            trimmed.push(v.len);
            0
        });
        assert!(!retrim);
        assert_eq!(trimmed, [2 << 30]);
        assert_eq!(done.len(), 2);
        let mut done = vec![existing.clone()];
        let (_, _, retrim) = trim_startup_views(&mut done, std::slice::from_ref(&existing), |d: &[CacheView]| {
            retrims_at_startup(d, Some((12715 << 20, 2142 << 20)), false)
        }, |_| 0);
        assert!(!retrim);
    }

    #[test]
    fn needs_probe() {
        let small = cache_view(16 << 20);
        assert!(super::needs_probe(&[]));
        assert!(super::needs_probe(std::slice::from_ref(&small)));
        assert!(super::needs_probe(&[small.clone(), cache_view((1 << 30) - PAGE)]));
        assert!(!super::needs_probe(&[small, cache_view(1 << 30)]));
        assert!(!super::needs_probe(&[cache_view((1 << 30) + PAGE)]));
    }

    #[test]
    fn burst_timer_retrims_on_long_wait() {
        let mut timer = BurstTimer::default();
        let start = Instant::now();
        let mut done = vec![cache_view(1 << 30)];
        let fresh = cache_view(16 << 20);
        let mut seen = Vec::new();
        assert!(!request_retrim(true));
        assert!(!PENDING.load(Ordering::Acquire));
        assert!(!RETRIM.load(Ordering::Relaxed));
        assert!(request_retrim(false));
        assert_eq!(timer.delay(start, PENDING.load(Ordering::Acquire)), Some(BurstTimer::DEBOUNCE));
        assert!(!take_retrim(Some(1)), "a scheduled look must leave the request pending");
        let first = start + BurstTimer::DEBOUNCE;
        assert_eq!(timer.delay(first, PENDING.swap(false, Ordering::Acquire)), Some(Duration::ZERO));
        trim_views(&mut done, &[&fresh], take_retrim(None), |v| {
            seen.push(v.len);
            0
        });
        assert_eq!(seen, [16 << 20, 1 << 30]);
        assert_eq!(done.len(), 2);
        timer.completed(first);
        assert!(request_check(&PENDING, false));
        assert_eq!(timer.delay(first, PENDING.load(Ordering::Acquire)), Some(BurstTimer::COOLDOWN));
        let next = first + BurstTimer::COOLDOWN;
        assert_eq!(timer.delay(next, PENDING.swap(false, Ordering::Acquire)), Some(Duration::ZERO));
        trim_views(&mut done, &[], take_retrim(None), |_| panic!("ordinary pass"));
    }

    #[test]
    fn uncached_completions_wake_once_per_gameplay_burst() {
        let pending = AtomicBool::new(false);
        assert!(!request_check(&pending, true));
        assert!(!pending.load(Ordering::Relaxed));
        assert!(request_check(&pending, false));
        for _ in 0..100 {
            assert!(!request_check(&pending, false));
        }
        pending.store(false, Ordering::Relaxed);
        assert!(request_check(&pending, false));
    }

    #[test]
    fn uncached_bursts_have_a_fixed_deadline_and_a_trailing_check() {
        let mut timer = BurstTimer::default();
        let start = Instant::now();
        let first = start + BurstTimer::DEBOUNCE;
        assert_eq!(timer.delay(start, false), None);
        assert_eq!(timer.delay(start, true), Some(BurstTimer::DEBOUNCE));
        let midway = start + BurstTimer::DEBOUNCE / 2;
        assert_eq!(timer.delay(midway, true), Some(first - midway));
        assert_eq!(timer.delay(first, true), Some(Duration::ZERO));
        let finish = first + Duration::from_secs(1);
        timer.completed(finish);
        assert_eq!(timer.delay(finish, true), Some(BurstTimer::COOLDOWN));
        let next = finish + BurstTimer::COOLDOWN;
        assert_eq!(timer.delay(next, true), Some(Duration::ZERO));
        timer.completed(next);
        assert_eq!(timer.delay(next, false), None);
        assert_eq!(timer.delay(next + Duration::from_secs(600), true), Some(BurstTimer::DEBOUNCE));
    }

    #[test]
    fn early_check_preserves_explicit_schedules_and_non_native_paths() {
        assert_eq!(Schedule::parse(None), Some(Schedule::Automatic));
        assert_eq!(Schedule::parse(Some(" 1 ")), Some(Schedule::Automatic));
        for schedule in [Schedule::Automatic, Schedule::Pressure] {
            assert!(schedule.adaptive(true));
            assert!(!schedule.adaptive(false));
        }
        assert!(!Schedule::Automatic.keep_waiting(1, false));
        for (value, secs) in [("report", 60), ("60", 60), ("8", 8), ("2", 2)] {
            let schedule = Schedule::parse(Some(value)).unwrap();
            assert!(!schedule.adaptive(true));
            assert_eq!(schedule.interval(), Duration::from_secs(secs));
            assert_eq!(schedule == Schedule::Report, value == "report");
        }
        for value in ["0", "off", "", "invalid"] {
            assert_eq!(Schedule::parse(Some(value)), None);
        }
    }

    #[test]
    fn pressure_trial_can_accelerate_the_third_look_once_after_a_late_mapping() {
        let schedule = Schedule::parse(Some("pressure")).unwrap();
        assert_eq!(schedule, Schedule::Pressure);
        assert!(schedule.keep_waiting(1, false));
        assert!(schedule.keep_waiting(2, false));
        let floor = Some(2048);
        let mut elapsed = Duration::ZERO;
        let mut samples = [(30945, 10069), (33002, 1646), (32897, 1554)].into_iter();
        assert!(wait_for_pressure(
            schedule.interval(),
            Duration::from_millis(500),
            |dt| elapsed += dt,
            || physical_pressure(samples.next(), floor),
        ));
        assert_eq!(elapsed, Duration::from_millis(1500));
        assert!(!schedule.keep_waiting(3, true));
        assert!(!schedule.keep_waiting(LOOKS, false));
        assert!(!physical_pressure(None, floor));
        assert!(!physical_pressure(Some((4096, 1024)), None));
        assert!(!physical_pressure(Some((1024, 4096)), floor));
        assert!(!physical_pressure(Some((1800, 1500)), floor));
        assert!(!physical_pressure(Some((2048, 2048)), floor));
        assert!(physical_pressure(Some((2048, 2047)), floor));
    }

    #[test]
    fn first_check_advances_only_on_consecutive_physical_pressure() {
        #[derive(Clone, Copy, PartialEq)]
        enum MemoryLimit {
            Commit,
            Ram,
        }
        use MemoryLimit::{Commit, Ram};
        let run = |samples: &[Option<MemoryLimit>]| {
            let mut samples = samples.iter().copied();
            let mut elapsed = Duration::ZERO;
            let early = wait_for_pressure(
                Schedule::Automatic.interval(),
                Duration::from_secs(1),
                |dt| elapsed += dt,
                || samples.next().flatten() == Some(Ram),
            );
            (early, elapsed.as_secs())
        };
        assert_eq!(run(&[]), (false, 60));
        assert_eq!(run(&[Some(Ram), None, Some(Ram)]), (false, 60));
        assert_eq!(run(&[Some(Commit), Some(Commit), Some(Ram)]), (false, 60));
        assert_eq!(run(&[None, Some(Ram), Some(Ram)]), (true, 3));
        assert_eq!(run(&[Some(Ram), Some(Commit), Some(Ram), Some(Ram)]), (true, 4));
    }

    #[test]
    fn only_a_large_view_is_trimmed_as_the_workers_start() {
        assert!(trims_at_start(true, || vec![cache_view(16 << 20), cache_view(16 << 30)]));
        assert!(!trims_at_start(true, || vec![cache_view(16 << 20)]));
        assert!(!trims_at_start(true, Vec::new));
        assert!(!trims_at_start(false, || panic!("nothing is looked for without the recovery")));
    }

    #[test]
    fn a_view_trimmed_at_the_start_is_trimmed_once_more_by_the_first_look() {
        let owed = AtomicBool::new(true);
        assert!(!take_owed(&owed, None), "a pass between two looks leaves it owed");
        assert!(take_owed(&owed, Some(1)));
        assert!(!take_owed(&owed, Some(2)));
    }

    #[test]
    fn a_pass_leaves_the_idle_priority_only_while_the_title_waits() {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_IDLE, THREAD_PRIORITY_NORMAL,
        };
        std::thread::spawn(|| {
            let priority = || unsafe { GetThreadPriority(GetCurrentThread()) };
            set_pass_priority(false);
            let pass = Pass::begin(false);
            assert_eq!(priority(), THREAD_PRIORITY_IDLE);
            for first in [true, true, false, true] {
                pass.follow(first);
                assert_eq!(priority(), if first { THREAD_PRIORITY_NORMAL } else { THREAD_PRIORITY_IDLE });
            }
            drop(pass);
            assert_eq!(priority(), THREAD_PRIORITY_IDLE);
            drop(Pass::begin(true));
            assert_eq!(priority(), THREAD_PRIORITY_IDLE);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn every_pass_shares_one_cooldown() {
        let asked = || (AtomicBool::new(false), AtomicBool::new(false));
        let second = Duration::from_secs(1);
        let start = Instant::now();
        let (critical, pending) = asked();
        let mut timer = BurstTimer::default();
        timer.completed(start);
        timer.looked(start + second, false, false, &critical, &pending);
        assert!(!critical.load(Ordering::Relaxed) && !pending.load(Ordering::Acquire));
        timer.looked(start + second, false, true, &critical, &pending);
        assert_eq!(timer.delay(start + second, pending.load(Ordering::Acquire)), Some(BurstTimer::COOLDOWN - second));
        request_critical(&critical, &pending);
        assert_eq!(timer.delay(start + second, pending.load(Ordering::Acquire)), Some(BurstTimer::COOLDOWN - second));
        timer.looked(start + second, true, true, &critical, &pending);
        assert_eq!(timer.delay(start + second, pending.load(Ordering::Acquire)), Some(BurstTimer::COOLDOWN));
        let due = start + second + BurstTimer::COOLDOWN;
        assert_eq!(timer.delay(due, pending.swap(false, Ordering::Acquire)), Some(Duration::ZERO));
        assert!(take_critical(&critical, None, || true));
        timer.completed(due);
        assert_eq!(timer.delay(due, pending.load(Ordering::Acquire)), None, "lasting pressure asks for nothing more");
        request_critical(&critical, &pending);
        assert_eq!(timer.delay(due, pending.load(Ordering::Acquire)), Some(BurstTimer::COOLDOWN));
    }

    #[test]
    fn a_critical_request_trims_again_only_while_ram_is_still_short() {
        let critical = AtomicBool::new(false);
        assert!(!take_critical(&critical, None, || panic!("nothing asked")));
        critical.store(true, Ordering::Relaxed);
        assert!(!take_critical(&critical, Some(1), || panic!("a scheduled look leaves it pending")));
        assert!(take_critical(&critical, None, || true));
        assert!(!take_critical(&critical, None, || panic!("one pass for each request")));
        critical.store(true, Ordering::Relaxed);
        assert!(!take_critical(&critical, None, || false), "the pass it waited for gave the RAM back");
        assert!(!critical.load(Ordering::Relaxed));
        assert!(!pressure_now(), "no trimmer runs here");
        assert!(!CRITICAL.load(Ordering::Relaxed));
    }

    #[test]
    fn a_startup_trim_of_earlier_views_counts_as_memory_given_back() {
        let _serial = STARTUP_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let view = cache_view(8 << 30);
        lock_for_trim().unwrap().done.push(view.clone());
        let warm = |retrim: bool| {
            warm_views(WarmMode::Off, || vec![view.clone()], || panic!(), one_file, || true, move |_| retrim, |_| 0)
        };
        assert!(!warm(false));
        assert!(warm(true));
        lock_for_trim().unwrap().done.clear();
    }

    #[test]
    fn skips_a_partly_committed_reservation_without_crossing_its_end() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        };

        let size = 32 * PAGE;
        let ptr = unsafe { VirtualAlloc(std::ptr::null_mut(), size, MEM_RESERVE, PAGE_READWRITE) };
        assert!(!ptr.is_null());
        let base = ptr as usize;
        let committed = unsafe { VirtualAlloc(ptr, PAGE, MEM_COMMIT, PAGE_READWRITE) };
        let from = base + PAGE;
        let direct = allocation_end(base, from);
        let walked = walk_allocation(base, from);
        let skipped = skip_allocation(base, from);
        let scanned = scan_region(base);
        let interior = allocation_end(from, from + PAGE);
        let too_short = allocation_end(base, base + size + PAGE);
        let private = CacheView {
            base,
            len: size,
            path: String::new(),
        };
        let mistaken_for_file = still_view(&private, from, base + size - 1);
        unsafe { VirtualFree(ptr, 0, MEM_RELEASE) };
        assert_eq!(committed, ptr);
        assert_eq!(walked, base + size);
        assert_eq!(skipped, walked);
        assert_eq!(scanned, Some((walked, false)));
        assert!(direct.is_none_or(|end| end == walked));
        assert_eq!(interior, None);
        assert_eq!(too_short, None);
        assert!(!mistaken_for_file);
    }

    #[cfg(windows)]
    #[test]
    fn interior_query_recognizes_a_real_read_only_data_view() {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Memory::{
            CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
        };

        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let len = PAGE * 4;
        let mapped = unsafe {
            let handle = CreateFileMappingW(
                file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null(),
            );
            assert!(!handle.is_null());
            let mapped = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, len);
            CloseHandle(handle);
            mapped
        };
        let base = mapped.Value as usize;
        assert_ne!(base, 0);
        let view = CacheView { base, len, path: String::new() };
        let at = base + PAGE;
        let last = base + len - 1;
        let info = allocation_info(at);
        let span = scan_region(base);
        let valid = still_view(&view, at, last);
        unsafe { UnmapViewOfFile(mapped) };
        assert!(valid);
        assert_eq!(span, Some((base + len, true)));
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        let supported = unsafe {
            let module = GetModuleHandleA(c"api-ms-win-core-memory-l1-1-4.dll".as_ptr().cast());
            !module.is_null()
                && GetProcAddress(module, c"QueryVirtualMemoryInformation".as_ptr().cast()).is_some()
        };
        if supported && !on_wine() {
            assert!(info.is_some(), "native query rejected the test file mapping");
        }
        if let Some(info) = info {
            assert!(covers_piece(&view, at, last, &info));
        }
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn checks_both_endpoints_and_identity_of_large_file_views() {
        let base = 1usize << 36;
        let len = 16usize << 30;
        let end = base + len;
        let view = CacheView {
            base,
            len,
            path: String::new(),
        };
        let mut info = WIN32_MEMORY_REGION_INFORMATION {
            AllocationBase: base as *mut _,
            RegionSize: len,
            ..Default::default()
        };
        info.Anonymous.Flags = 0b10;
        assert!(covers_piece(&view, base, end - 1, &info));
        info.Anonymous.Flags = 0b10000010;
        assert_eq!(allocation_span(base, &info), Some((end, true)));
        assert_eq!(allocation_span(base + PAGE, &info), None);
        let mut fake = info;
        fake.RegionSize = 0;
        assert_eq!(allocation_span(base, &fake), None);
        fake.RegionSize = usize::MAX;
        assert_eq!(allocation_span(base, &fake), None);
        fake.RegionSize = len;
        fake.Anonymous.Flags = 1;
        assert_eq!(allocation_span(base, &fake), Some((end, false)));
        assert_eq!(len / PIECE, 256);
        for at in (base..end).step_by(PIECE) {
            assert!(covers_piece(&view, at, at + PIECE - 1, &info));
        }
        assert!(covers_piece(&view, end - PAGE, end - 1, &info));
        assert!(!covers_piece(&view, base - PAGE, base, &info));
        assert!(!covers_piece(&view, end - PAGE, end, &info));
        assert!(!covers_piece(&view, end, end - 1, &info));

        let at = base + PIECE;
        let last = at + PIECE - 1;
        info.AllocationBase = (base + PAGE) as *mut _;
        assert!(!covers_piece(&view, at, last, &info));
        info.AllocationBase = base as *mut _;
        for size in [len - PAGE, len + PAGE] {
            info.RegionSize = size;
            assert!(!covers_piece(&view, at, last, &info));
        }
        info.RegionSize = len;
        for flags in [0, 1, 4, 8, 16] {
            info.Anonymous.Flags = flags;
            assert!(!covers_piece(&view, at, last, &info));
        }
    }

    #[test]
    fn skips_all_pieces_if_the_view_end_overflows() {
        let view = CacheView {
            base: usize::MAX - PAGE + 1,
            len: PIECE + PAGE,
            path: String::new(),
        };
        assert_eq!(take_out(&view, || panic!("no piece to take out")), 2);
    }

    #[test]
    fn names_the_driver_cache() {
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DXCache\408da91c99a368bd.nvph"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DxCache\0002a91c.nvph"
        ));
        assert!(!is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\D3DSCache\31ef\a.dxcache-shm"
        ));
    }
}
