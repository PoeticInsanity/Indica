// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod abi;
mod bare;
mod middle;
mod options;
mod reads;
mod rearm;
mod recovery;
mod steady;

pub(crate) use bare::draw as draw_bare;
pub(crate) use middle::{
    copy_for_the_middle, follows_the_middle, generated_with_the_middle, goes_with_the_middle, hands_over_the_middle,
    may_take_the_middle, presents_the_middle, serves_the_middle, takes_the_middle,
};

use std::any::Any;
use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock};
use std::time::Instant;

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC, ID3D12CommandQueue, ID3D12Device, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory2, IDXGIFactory4, IDXGISwapChain3,
};
use windows::core::{IUnknown, Interface};

use crate::memory::card_budget::features::{Feature, Reported};
use crate::presentation::framegen::dlssfg::{self, Generator};
use crate::presentation::framegen::unlocker::Step as RouteStep;

const INTERPOSER: &str = "sl.interposer.dll";

const VIEWPORT: u32 = 0;

const STRIKES: u32 = 3;
const FORGIVEN_AFTER: u32 = 1800;

fn strikes_forgiven() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAMLINE_FORGIVES").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame generation through Streamline: given up at {STRIKES} faults, {} (COROQ_STREAMLINE_FORGIVES)",
            if on { "which 1,800 frames in a row without one clear" } else { "counted over the whole run" }
        );
        on
    })
}

static MEMORY: Reported = Reported::new();

fn give_up_after() -> Option<u64> {
    static AFTER: OnceLock<Option<u64>> = OnceLock::new();
    *AFTER.get_or_init(|| std::env::var("COROQ_STREAMLINE_GIVE_UP_AFTER").ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|&n| n > 0))
}

fn given_up_for_the_test(handed: u64, after: Option<u64>) -> bool {
    after.is_some_and(|n| handed >= n)
}

pub(super) fn window(buffers: u32) -> usize {
    buffers as usize + 2
}

fn hold<T>(kept: &mut VecDeque<T>, keep: T, window: usize, mut retire: impl FnMut(T)) {
    kept.push_back(keep);
    while kept.len() > window {
        if let Some(old) = kept.pop_front() {
            retire(old);
        }
    }
}

const BUFFERS: u32 = 2;

fn asked() -> bool {
    super::unlocker::route().is_some_and(|r| r.state != super::unlocker::RouteState::Off)
}

struct Sl {
    init: abi::Init,
    is_feature_supported: abi::IsFeatureSupported,
    get_feature_requirements: abi::GetFeatureRequirements,
    get_feature_version: abi::GetFeatureVersion,
    set_tag_for_frame: abi::SetTagForFrame,
    set_constants: abi::SetConstants,
    upgrade_interface: abi::UpgradeInterface,
    get_native_interface: abi::GetNativeInterface,
    get_feature_function: abi::GetFeatureFunction,
    get_new_frame_token: abi::GetNewFrameToken,
    set_d3d_device: abi::SetD3DDevice,
}

struct Features {
    dlssg_set_options: abi::DlssgSetOptions,
    dlssg_get_state: abi::DlssgGetState,
    reflex_set_options: abi::ReflexSetOptions,
    reflex_sleep: abi::ReflexSleep,
    reflex_get_state: abi::ReflexGetState,
    pcl_set_marker: abi::PclSetMarker,
}

struct Proxies {
    #[allow(dead_code)]
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
}

static SL: OnceLock<Sl> = OnceLock::new();
static FEATURES: OnceLock<Features> = OnceLock::new();
static PROXIES: OnceLock<Proxies> = OnceLock::new();

static STARTED: AtomicBool = AtomicBool::new(false);
static HANDED: AtomicBool = AtomicBool::new(false);
static PROXIED: AtomicBool = AtomicBool::new(false);

static ON: AtomicBool = AtomicBool::new(false);

static LET_GO: AtomicBool = AtomicBool::new(false);

static GAVE_UP: AtomicBool = AtomicBool::new(false);

static CHAIN_REFUSED: AtomicBool = AtomicBool::new(false);

static MISSED: AtomicU64 = AtomicU64::new(0);

static WHY_NOT: Mutex<Option<String>> = Mutex::new(None);

struct Prepared {
    taken: Result<dlssfg::Handed, dlssfg::NoFrame>,
    tagged: Option<(i32, i32)>,
}

static PREPARED: Mutex<Option<Prepared>> = Mutex::new(None);

fn tags_on_list() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SL_TAGS_ON_LIST").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame generation through Streamline: a frame's constants and tags {} (COROQ_SL_TAGS_ON_LIST)",
            if on {
                "given on the present's own list as it is recorded, valid only then, so that Streamline copies them \
                 there; frame generation switched just before the present"
            } else {
                "given just before the present, valid until it"
            }
        );
        on
    })
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn live() -> bool {
    HANDED.load(Acquire) && PROXIED.load(Acquire) && !GAVE_UP.load(Acquire)
}

pub(crate) fn handed() -> bool {
    HANDED.load(Acquire) && !LET_GO.load(Acquire) && !CHAIN_REFUSED.load(Acquire)
}

pub(crate) fn bare_wanted() -> bool {
    live() && bare::on() && super::hudless::looking()
}

pub(crate) fn on() -> bool {
    live() && ON.load(Relaxed)
}

pub(crate) fn generates() -> bool {
    live() && super::unlocker::route_taken() && matches!(dlssfg::asked_for_streamline(), (Generator::Dlss, n) if n > 0)
}

struct Refused {
    step: RouteStep,
    why: String,
    code: Option<i32>,
}

impl Refused {
    fn at(step: RouteStep, why: impl Into<String>) -> Refused {
        Refused { step, why: why.into(), code: None }
    }
}

fn refusing(result: i32) -> Option<i32> {
    (!recovery::accepted(result)).then_some(result)
}

fn not_taken(refused: Refused) {
    let Refused { step, why, code } = refused;
    tracing::warn!("frame generation through Streamline: not taken at {}: {why}", step.word());
    super::unlocker::route_refused(step, format!("Streamline: {why}"), code);
    *held(&WHY_NOT) = Some(why);
}

pub(crate) fn let_go(reason_id: &'static str, why: String) {
    if !HANDED.load(Acquire) || PROXIED.load(Acquire) {
        super::unlocker::route_failed(reason_id, why, None);
        return;
    }
    LET_GO.store(true, Release);
    tracing::warn!("frame generation through Streamline: let go before the swap chain is made: {why}");
    super::unlocker::route_failed(reason_id, why.clone(), None);
    *held(&WHY_NOT) = Some(why);
}

pub(crate) fn start() {
    if !super::unlocker::route_taken() {
        return;
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| match started(crate::host::adapter::device_luid()) {
        Ok(line) => {
            tracing::info!("{line}");
            STARTED.store(true, Release);
        }
        Err(why) => not_taken(why),
    });
}

fn started(luid: Option<LUID>) -> Result<String, Refused> {
    let folder = folder().map_err(|why| Refused::at(RouteStep::NoInterposer, why))?;
    let interposer = folder.join(INTERPOSER);
    if !interposer.is_file() {
        return Err(Refused::at(RouteStep::NoInterposer, format!("no {INTERPOSER} in {}", folder.display())));
    }
    let signed = if verify_asked() {
        format!("signed by {}", signed_by_nvidia(&interposer).map_err(|why| Refused::at(RouteStep::Signature, why))?)
    } else {
        "its signature not checked (COROQ_STREAMLINE_VERIFY=0)".to_owned()
    };
    if !crate::platform::compat::active()
        && let Some(cache) = ngx_cache()
    {
        check_ngx_path(&cache, Path::canonicalize).map_err(|why| Refused::at(RouteStep::Load, why))?;
    }
    let sl = load(&interposer).map_err(|why| Refused::at(RouteStep::Load, why))?;
    let paths: &'static [*const u16] = Box::leak(
        plugin_paths(&folder)
            .iter()
            .map(|path| Box::leak(wide(path).into_boxed_slice()).as_ptr())
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    );
    let log_folder = std::env::var_os("COROQ_STREAMLINE_LOG").filter(|v| !v.is_empty()).map(PathBuf::from);
    let log_path = log_folder.as_ref().map(|folder| {
        let _ = std::fs::create_dir_all(folder);
        Box::leak(wide(folder).into_boxed_slice()).as_ptr()
    });
    static LOADED: [u32; 3] = [abi::FEATURE_DLSS_G, abi::FEATURE_REFLEX, abi::FEATURE_PCL];
    let mut preferences = abi::Preferences::new();
    preferences.log_level = if log_path.is_some() { abi::LOG_VERBOSE } else { abi::LOG_DEFAULT };
    preferences.plugin_paths = paths.as_ptr();
    preferences.plugin_path_count = paths.len() as u32;
    preferences.log_path = log_path.unwrap_or(std::ptr::null());
    preferences.log = Some(said as abi::LogCallback);
    preferences.flags = abi::KEEP_NO_LIST_STATE | abi::NO_DEBUG_TEXT | abi::MANUAL_HOOKING | abi::FACTORY_PROXY | abi::TAGS_BY_FRAME;
    preferences.features = LOADED.as_ptr();
    preferences.feature_count = LOADED.len() as u32;
    preferences.engine = abi::ENGINE_CUSTOM;
    preferences.engine_version = c"1.0".as_ptr();
    preferences.project_id = crate::presentation::upscale::dlss::PROJECT_ID.as_ptr();
    preferences.render_api = abi::RENDER_API_D3D12;
    let result = unsafe { (sl.init)(&preferences, abi::SDK_VERSION) };
    if !recovery::accepted(result) {
        return Err(Refused {
            step: RouteStep::SlInit,
            why: format!("slInit refused: {} ({result})", abi::result_name(result)),
            code: Some(result),
        });
    }
    let sl = SL.get_or_init(|| sl);
    let (card, luid) = adapter(luid).ok_or_else(|| Refused::at(RouteStep::Adapter, "no adapter to ask Streamline about"))?;
    let elsewhere = super::unlocker::drives_no_display(&outputs_by_adapter(), luid);
    super::unlocker::set_display_elsewhere(elsewhere);
    let card = if elsewhere {
        format!("{card} (it drives no display: another adapter drives the screen, a hybrid PC)")
    } else {
        card
    };
    let supported = |feature: u32| {
        let adapter = abi::AdapterInfo::new(luid.as_ptr().cast_mut(), luid.len() as u32);
        unsafe { (sl.is_feature_supported)(feature, &adapter) }
    };
    let dlssg = supported(abi::FEATURE_DLSS_G);
    let needs = requirements(sl);
    if !recovery::accepted(dlssg) {
        return Err(Refused {
            step: RouteStep::SupportedDlssg,
            why: format!(
                "DLSS frame generation not supported on {card}: {} ({dlssg}; {needs}){}",
                abi::result_name(dlssg),
                support_remedy(dlssg).map_or_else(String::new, |r| format!(": {r}"))
            ),
            code: Some(dlssg),
        });
    }
    for (feature, name, step) in
        [(abi::FEATURE_REFLEX, "Reflex", RouteStep::SupportedReflex), (abi::FEATURE_PCL, "PC Latency", RouteStep::SupportedPcl)]
    {
        let result = supported(feature);
        if !recovery::accepted(result) {
            return Err(Refused {
                step,
                why: format!(
                    "Streamline's {name} not supported on {card}: {} ({result})",
                    abi::result_name(result)
                ),
                code: Some(result),
            });
        }
    }
    Ok(format!(
        "frame generation through Streamline: started from {}, {signed}; DLSS frame generation, Reflex and PC Latency \
         supported on {card} ({needs}); plug-ins from {}",
        interposer.display(),
        plugin_paths(&folder).iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" and ")
    ))
}

fn ngx_cache() -> Option<PathBuf> {
    crate::presentation::upscale::dlss::registry_text(r"SOFTWARE\NVIDIA Corporation\Global\NGXCore", "OTACachePath")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join("NVIDIA").join("NGX").join("models")))
}

fn check_ngx_path(path: &Path, mut resolve: impl FnMut(&Path) -> std::io::Result<PathBuf>) -> Result<(), String> {
    use std::io::ErrorKind;
    for parent in path.ancestors() {
        match resolve(parent) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                return Err(format!("NVIDIA's model cache {} may not be read ({e})", path.display()));
            }
            _ => break,
        }
    }
    Ok(())
}

fn support_remedy(result: i32) -> Option<&'static str> {
    match result {
        2 => Some("update the NVIDIA driver"),
        3 => Some("update Windows"),
        4 => Some("turn on hardware-accelerated GPU scheduling and restart the PC"),
        6 => Some("no card that runs it was found: check the card used and its driver"),
        7 => Some("the card used does not run it"),
        _ => None,
    }
}

fn folder() -> Result<PathBuf, String> {
    let folder = match std::env::var_os("COROQ_STREAMLINE_DIR").filter(|v| !v.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => {
            let program = std::env::current_exe().map_err(|e| format!("the program's own path is not known ({e})"))?;
            program.parent().map_or_else(|| PathBuf::from("streamline"), |p| p.join("streamline"))
        }
    };
    Ok(std::path::absolute(&folder).unwrap_or(folder))
}

fn plugin_paths(folder: &Path) -> Vec<PathBuf> {
    let mut paths = vec![folder.to_path_buf()];
    if let Some(model) = std::env::var_os("COROQ_DLSS_PATH").filter(|v| !v.is_empty()) {
        let model = PathBuf::from(model);
        let model = std::path::absolute(&model).unwrap_or(model);
        let same = match (std::fs::canonicalize(folder), std::fs::canonicalize(&model)) {
            (Ok(a), Ok(b)) => a == b,
            _ => folder.as_os_str().eq_ignore_ascii_case(model.as_os_str()),
        };
        if !same {
            paths.push(model);
        }
    }
    paths
}

fn verify_asked() -> bool {
    !std::env::var("COROQ_STREAMLINE_VERIFY").is_ok_and(|v| v.trim() == "0")
}

fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn signed_by_nvidia(path: &Path) -> Result<String, String> {
    match authenticode_signer(path, None) {
        Err(code) => Err(format!(
            "{} is not validly signed ({code:#010x}; COROQ_STREAMLINE_VERIFY=0 skips the check)",
            path.display()
        )),
        Ok(Some(name)) if name.starts_with("NVIDIA") => Ok(name),
        Ok(Some(name)) => Err(format!("{} is signed by {name}, not NVIDIA (COROQ_STREAMLINE_VERIFY=0 skips the check)", path.display())),
        Ok(None) => Err(format!("{}'s signer could not be read (COROQ_STREAMLINE_VERIFY=0 skips the check)", path.display())),
    }
}

pub(crate) fn authenticode_signer(path: &Path, held: Option<windows_sys::Win32::Foundation::HANDLE>) -> Result<Option<String>, u32> {
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
        WinVerifyTrust,
    };
    let file = wide(path);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file.as_ptr(),
        hFile: held.unwrap_or(std::ptr::null_mut()),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let code = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    let signer = if code == 0 { unsafe { signer_name(data.hWVTStateData) } } else { None };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    if code != 0 {
        return Err(code as u32);
    }
    Ok(signer)
}

unsafe fn signer_name(state: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
    use windows_sys::Win32::Security::WinTrust::{WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData};
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        if certificate.is_null() || (*certificate).pCert.is_null() {
            return None;
        }
        let mut name = [0u16; 256];
        let length = CertGetNameStringW(
            (*certificate).pCert,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            std::ptr::null(),
            name.as_mut_ptr(),
            name.len() as u32,
        );
        (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
    }
}

fn load(path: &Path) -> Result<Sl, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type Export = unsafe extern "system" fn() -> isize;
    let file = wide(path);
    let module = unsafe { LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(format!("{INTERPOSER} did not load ({})", std::io::Error::last_os_error()));
    }
    let export = |name: &CStr| -> Result<Export, String> {
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }.ok_or_else(|| format!("{INTERPOSER} has no {}", name.to_string_lossy()))
    };
    unsafe {
        Ok(Sl {
            init: std::mem::transmute::<Export, abi::Init>(export(c"slInit")?),
            is_feature_supported: std::mem::transmute::<Export, abi::IsFeatureSupported>(export(c"slIsFeatureSupported")?),
            get_feature_requirements: std::mem::transmute::<Export, abi::GetFeatureRequirements>(export(c"slGetFeatureRequirements")?),
            get_feature_version: std::mem::transmute::<Export, abi::GetFeatureVersion>(export(c"slGetFeatureVersion")?),
            set_tag_for_frame: std::mem::transmute::<Export, abi::SetTagForFrame>(export(c"slSetTagForFrame")?),
            set_constants: std::mem::transmute::<Export, abi::SetConstants>(export(c"slSetConstants")?),
            upgrade_interface: std::mem::transmute::<Export, abi::UpgradeInterface>(export(c"slUpgradeInterface")?),
            get_native_interface: std::mem::transmute::<Export, abi::GetNativeInterface>(export(c"slGetNativeInterface")?),
            get_feature_function: std::mem::transmute::<Export, abi::GetFeatureFunction>(export(c"slGetFeatureFunction")?),
            get_new_frame_token: std::mem::transmute::<Export, abi::GetNewFrameToken>(export(c"slGetNewFrameToken")?),
            set_d3d_device: std::mem::transmute::<Export, abi::SetD3DDevice>(export(c"slSetD3DDevice")?),
        })
    }
}

fn adapter(luid: Option<LUID>) -> Option<(String, [u8; 8])> {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        let adapter: IDXGIAdapter1 = match luid {
            Some(luid) => factory.EnumAdapterByLuid(luid).ok()?,
            None => factory.EnumAdapters1(0).ok()?,
        };
        let desc = adapter.GetDesc1().ok()?;
        let length = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        Some((String::from_utf16_lossy(&desc.Description[..length]), luid_bytes(desc.AdapterLuid)))
    }
}

fn luid_bytes(luid: LUID) -> [u8; 8] {
    let mut bytes = [0u8; 8];
    bytes[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
    bytes[4..].copy_from_slice(&luid.HighPart.to_le_bytes());
    bytes
}

fn outputs_by_adapter() -> Vec<([u8; 8], u32)> {
    let mut found = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return found };
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(desc) = adapter.GetDesc1() else { continue };
            let outputs = (0..).take_while(|&j| adapter.EnumOutputs(j).is_ok()).count() as u32;
            found.push((luid_bytes(desc.AdapterLuid), outputs));
        }
    }
    let wired: Vec<[u8; 8]> = crate::host::adapter::screen::wired_cards().into_iter().map(luid_bytes).collect();
    super::unlocker::count_wired(&mut found, &wired);
    found
}

fn requirements(sl: &Sl) -> String {
    let mut needs = abi::FeatureRequirements::new();
    if unsafe { (sl.get_feature_requirements)(abi::FEATURE_DLSS_G, &mut needs) } != abi::OK {
        return "its requirements not known".to_owned();
    }
    super::unlocker::set_streamline_needs(super::unlocker::Needs {
        driver: versions(needs.driver_required, needs.driver_detected, true),
        windows: versions(needs.os_required, needs.os_detected, false),
    });
    let mut words = vec![
        format!("driver {} or newer, this one {}", needs.driver_required, needs.driver_detected),
        format!("Windows {} or newer, this one {}", needs.os_required, needs.os_detected),
    ];
    if needs.flags & abi::NEEDS_HARDWARE_SCHEDULING != 0 {
        words.push("hardware-accelerated GPU scheduling".to_owned());
    }
    if needs.flags & abi::NEEDS_VSYNC_OFF != 0 {
        words.push("presents without vertical sync".to_owned());
    }
    format!("it needs {}", words.join(", "))
}

fn versions(required: abi::Version, found: abi::Version, driver: bool) -> Option<(String, String)> {
    let words = |v: abi::Version| {
        if driver && v.build == 0 {
            format!("{}.{:02}", v.major, v.minor)
        } else {
            v.to_string()
        }
    };
    (required.major != 0 && found.major != 0).then(|| (words(required), words(found)))
}

unsafe extern "C" fn said(kind: u32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    let text = text.trim_end();
    if text.contains("not requested by the host") {
        return;
    }
    if kind == abi::LOG_ERROR && missed_word(text) {
        MISSED.fetch_add(1, Relaxed);
    }
    static SAID: AtomicU64 = AtomicU64::new(0);
    match kind {
        abi::LOG_ERROR | abi::LOG_WARN => {
            let n = SAID.fetch_add(1, Relaxed);
            if n < 100 || n.is_multiple_of(1000) {
                if kind == abi::LOG_ERROR {
                    tracing::error!(target: "coroq_gpu::streamline", "Streamline: {text}");
                } else {
                    tracing::warn!(target: "coroq_gpu::streamline", "Streamline: {text}");
                }
            }
        }
        _ => tracing::debug!(target: "coroq_gpu::streamline", "Streamline: {text}"),
    }
}

fn missed_word(text: &str) -> bool {
    text.contains("Failed to find global tag") || (text.contains("Unable to find") && text.contains("constants for frame"))
}

unsafe extern "C" fn api_error(error: *const i32) {
    let code = if error.is_null() { 0 } else { unsafe { *error } };
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Relaxed) < 8 {
        tracing::error!(
            hresult = format_args!("{:#010x}", code as u32),
            "frame generation through Streamline: a call of D3D12 or DXGI Streamline made failed (said 8 times at most)"
        );
    }
}

fn factory_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SL_FACTORY_ONLY").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame generation through Streamline: {} (COROQ_SL_FACTORY_ONLY)",
            if on {
                "only the DXGI factory, and through it the swap chain, is Streamline's; the device and its direct queue \
                 stay native"
            } else {
                "the device, its direct queue and the swap chain are Streamline's proxies"
            }
        );
        on
    })
}

fn upgraded<T: Interface>(sl: &Sl, of: &T) -> Result<IUnknown, i32> {
    let mut raw = of.clone().into_raw();
    let result = unsafe { (sl.upgrade_interface)(&mut raw) };
    let back = (!raw.is_null()).then(|| unsafe { IUnknown::from_raw(raw) });
    match back {
        Some(proxy) if recovery::accepted(result) && proxy.as_raw() != of.as_raw() => Ok(proxy),
        _ => Err(result),
    }
}

pub(crate) fn device_made(device: &ID3D12Device) -> Option<ID3D12CommandQueue> {
    if !STARTED.load(Acquire) {
        return None;
    }
    match hand_over(device) {
        Ok((native, line)) => {
            tracing::info!("{line}");
            HANDED.store(true, Release);
            if let Some(state) = FEATURES.get().and_then(state) {
                heard_most(state.most_generated, "with the host device handed over", false);
            }
            native
        }
        Err(refused) => {
            not_taken(refused);
            None
        }
    }
}

fn hand_over(device: &ID3D12Device) -> Result<(Option<ID3D12CommandQueue>, String), Refused> {
    let sl = SL.get().ok_or_else(|| Refused::at(RouteStep::SetDevice, "Streamline is not loaded"))?;
    let result = unsafe { (sl.set_d3d_device)(device.as_raw()) };
    if !recovery::accepted(result) {
        return Err(Refused {
            step: RouteStep::SetDevice,
            why: format!(
                "slSetD3DDevice refused: {} ({result})",
                abi::result_name(result)
            ),
            code: Some(result),
        });
    }
    let function = |feature: u32, name: &CStr| -> Result<*mut c_void, Refused> {
        let mut found = std::ptr::null_mut();
        let result = unsafe { (sl.get_feature_function)(feature, name.as_ptr(), &mut found) };
        if !recovery::accepted(result) || found.is_null() {
            return Err(Refused {
                step: RouteStep::SetDevice,
                why: format!(
                    "Streamline has no {} ({})",
                    name.to_string_lossy(),
                    abi::result_name(result)
                ),
                code: refusing(result),
            });
        }
        Ok(found)
    };
    let features = unsafe {
        Features {
            dlssg_set_options: std::mem::transmute::<*mut c_void, abi::DlssgSetOptions>(function(abi::FEATURE_DLSS_G, c"slDLSSGSetOptions")?),
            dlssg_get_state: std::mem::transmute::<*mut c_void, abi::DlssgGetState>(function(abi::FEATURE_DLSS_G, c"slDLSSGGetState")?),
            reflex_set_options: std::mem::transmute::<*mut c_void, abi::ReflexSetOptions>(function(abi::FEATURE_REFLEX, c"slReflexSetOptions")?),
            reflex_sleep: std::mem::transmute::<*mut c_void, abi::ReflexSleep>(function(abi::FEATURE_REFLEX, c"slReflexSleep")?),
            reflex_get_state: std::mem::transmute::<*mut c_void, abi::ReflexGetState>(function(abi::FEATURE_REFLEX, c"slReflexGetState")?),
            pcl_set_marker: std::mem::transmute::<*mut c_void, abi::PclSetMarker>(function(abi::FEATURE_PCL, c"slPCLSetMarker")?),
        }
    };
    let native = if factory_only() {
        None
    } else {
        let (proxies, native) = queue_through_proxy(sl, device)?;
        let _ = PROXIES.set(proxies);
        Some(native)
    };
    let queues = if native.is_some() {
        "the direct queue made through the device's proxy, the layer's submissions on the native queue behind it"
    } else {
        "the device and its direct queue native, only the DXGI factory to be Streamline's"
    };
    let _ = FEATURES.set(features);
    let version = |feature: u32| {
        let mut version = abi::FeatureVersion::new();
        if unsafe { (sl.get_feature_version)(feature, &mut version) } == abi::OK {
            format!("{} (NGX {})", version.streamline, version.ngx)
        } else {
            "?".to_owned()
        }
    };
    Ok((
        native,
        format!(
            "frame generation through Streamline: the host device handed over; DLSS frame generation {}, Reflex {}; \
             {queues}",
            version(abi::FEATURE_DLSS_G),
            version(abi::FEATURE_REFLEX)
        ),
    ))
}

fn queue_through_proxy(
    sl: &Sl,
    device: &ID3D12Device,
) -> Result<(Proxies, ID3D12CommandQueue), Refused> {
    let proxy = match upgraded(sl, device) {
        Ok(proxy) => proxy,
        Err(result) => return Err(Refused {
            step: RouteStep::DeviceProxy,
            why: format!(
                "Streamline gave no proxy of the device ({})",
                abi::result_name(result)
            ),
            code: refusing(result),
        }),
    };
    let proxy: ID3D12Device =
        proxy.cast().map_err(|e| Refused::at(RouteStep::DeviceProxy, format!("Streamline's proxy of the device is no device ({e})")))?;
    let queue: ID3D12CommandQueue = unsafe {
        proxy.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
    }
    .map_err(|e| Refused::at(RouteStep::NativeQueue, format!("the device's proxy made no direct queue ({e})")))?;
    let mut native = std::ptr::null_mut();
    let result = unsafe { (sl.get_native_interface)(queue.as_raw(), &mut native) };
    if !recovery::accepted(result) || native.is_null() {
        return Err(Refused {
            step: RouteStep::NativeQueue,
            why: format!(
                "Streamline gave no native queue behind its proxy ({})",
                abi::result_name(result)
            ),
            code: refusing(result),
        });
    }
    let native = unsafe { ID3D12CommandQueue::from_raw(native) };
    Ok((Proxies { device: proxy, queue }, native))
}

pub(crate) fn buffers() -> Option<u32> {
    if !handed() && !live() {
        return None;
    }
    static COUNT: OnceLock<u32> = OnceLock::new();
    Some(*COUNT.get_or_init(|| {
        std::env::var("COROQ_STREAMLINE_BUFFERS").ok().and_then(|v| v.trim().parse::<u32>().ok()).map_or(BUFFERS, |n| n.clamp(2, 8))
    }))
}

pub(crate) fn swap_chain_factory(factory: &IDXGIFactory2, native: &ID3D12CommandQueue) -> Option<(IDXGIFactory2, ID3D12CommandQueue)> {
    if !handed() {
        return None;
    }
    let sl = SL.get()?;
    let queue = match PROXIES.get() {
        Some(proxies) => proxies.queue.clone(),
        None if factory_only() => native.clone(),
        None => return None,
    };
    let proxy = match upgraded(sl, factory) {
        Ok(proxy) => proxy,
        Err(result) => {
            swap_chain_refused(Refused {
                step: RouteStep::SwapChain,
                why: format!(
                    "Streamline gave no proxy of the DXGI factory ({})",
                    abi::result_name(result)
                ),
                code: refusing(result),
            });
            return None;
        }
    };
    match proxy.cast::<IDXGIFactory2>() {
        Ok(proxy) => Some((proxy, queue)),
        Err(e) => {
            swap_chain_made(Err(format!("Streamline's proxy of the factory is no IDXGIFactory2 ({e})")));
            None
        }
    }
}

pub(crate) fn swap_chain_made(made: Result<(), String>) {
    match made {
        Ok(()) => {
            let first = !PROXIED.swap(true, Release);
            if first {
                tracing::info!(
                    buffers = buffers().unwrap_or(0),
                    "frame generation through Streamline: the swap chain is Streamline's proxy, on {}",
                    if PROXIES.get().is_some() { "its proxy of the direct queue" } else { "the host's native direct queue" }
                );
            }
        }
        Err(why) => swap_chain_refused(Refused::at(RouteStep::SwapChain, why)),
    }
}

pub(crate) fn pictures_in_the_window(swap_chain: &IDXGISwapChain3) -> Vec<ID3D12Resource> {
    let Some(sl) = SL.get().filter(|_| PROXIED.load(Acquire)) else { return Vec::new() };
    let mut native = std::ptr::null_mut();
    let result = unsafe { (sl.get_native_interface)(swap_chain.as_raw(), &mut native) };
    if !recovery::accepted(result) || native.is_null() {
        return Vec::new();
    }
    let Ok(native) = unsafe { IUnknown::from_raw(native) }.cast::<IDXGISwapChain3>() else { return Vec::new() };
    let Ok(desc) = (unsafe { native.GetDesc1() }) else { return Vec::new() };
    let count = desc.BufferCount.max(1);
    let next = unsafe { native.GetCurrentBackBufferIndex() };
    (1..=count).filter_map(|age| unsafe { native.GetBuffer((next + count - age) % count) }.ok()).collect()
}

fn swap_chain_refused(refused: Refused) {
    PROXIED.store(false, Release);
    ON.store(false, Relaxed);
    CHAIN_REFUSED.store(super::unlocker::route_native(), Release);
    not_taken(Refused {
        step: RouteStep::SwapChain,
        why: format!(
            "the swap chain was not made through Streamline: {}",
            refused.why
        ),
        code: refused.code,
    });
}

fn token(sl: &Sl, frame: u64) -> Option<*const abi::FrameToken> {
    token_at(sl, middle::index_of(frame))
}

fn token_at(sl: &Sl, index: u32) -> Option<*const abi::FrameToken> {
    let mut token = std::ptr::null_mut();
    let result = unsafe { (sl.get_new_frame_token)(&mut token, &index) };
    (recovery::accepted(result) && !token.is_null()).then_some(token.cast_const())
}

fn reflex() -> Option<(&'static Sl, &'static Features)> {
    if !HANDED.load(Acquire) || LET_GO.load(Acquire) {
        return None;
    }
    Some((SL.get()?, FEATURES.get()?))
}

pub(crate) fn reflex_ready() -> bool {
    reflex().is_some()
}

fn markers_to_optimize_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        let v = v.trim();
        v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true")
    })
}

pub(crate) fn markers_to_optimize() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = markers_to_optimize_by(std::env::var("COROQ_SL_REFLEX_MARKERS_OPT").ok().as_deref());
        tracing::info!(
            on,
            "Reflex: Streamline {} the latency markers to optimize its sleep (COROQ_SL_REFLEX_MARKERS_OPT=1 lets it)",
            if on { "uses" } else { "does not use" }
        );
        on
    })
}

pub(crate) fn reflex_mode(mode: u32, frame_limit_us: u32) -> bool {
    let Some((_, features)) = reflex() else { return false };
    let options = abi::ReflexOptions::new(mode, frame_limit_us, markers_to_optimize());
    let result = unsafe { (features.reflex_set_options)(&options) };
    if !recovery::accepted(result) {
        tracing::warn!("Reflex: Streamline refused the low latency mode {mode}: {} ({result})", abi::result_name(result));
    }
    recovery::accepted(result)
}

pub(crate) fn reflex_sleep(frame: u64) -> bool {
    let Some((sl, features)) = reflex() else { return false };
    let Some(token) = token(sl, frame) else { return false };
    recovery::accepted(unsafe { (features.reflex_sleep)(token) })
}

pub(crate) fn latency_marker(frame: u64, marker: u32) -> bool {
    const _: () = assert!(
        abi::MARKER_SIMULATION_START == 0
            && abi::MARKER_SIMULATION_END == 1
            && abi::MARKER_SUBMIT_START == 2
            && abi::MARKER_SUBMIT_END == 3
            && abi::MARKER_PRESENT_START == 4
            && abi::MARKER_PRESENT_END == 5
    );
    let Some((sl, features)) = reflex() else { return false };
    let Some(token) = token(sl, frame) else { return false };
    recovery::accepted(unsafe { (features.pcl_set_marker)(marker, token) })
}

fn heard_most(most: u32, when: &str, made: bool) {
    if most <= 1 && !made {
        return;
    }
    if super::unlocker::set_route_said(most) {
        tracing::info!(
            "frame generation through Streamline: {when}, it makes at most {most} generated to each frame on this card \
             ({}x); the route offers up to {}x (its bound {}x, COROQ_DLSS_ROUTE_MFG)",
            most + 1,
            super::unlocker::route_most() + 1,
            super::unlocker::route_ceiling() + 1
        );
    }
}

pub(crate) fn route_offer() -> u32 {
    if !PROXIED.load(Acquire)
        && let Some(features) = FEATURES.get()
    {
        let _in_step = held(&GENERATION);
        if let Some(state) = state(features) {
            heard_most(state.most_generated, "before the first present", false);
        }
    }
    super::unlocker::route_most()
}

struct Generation {
    on: bool,
    generated: u32,
    most: Option<u32>,
    least_size: u32,
    refused: Option<(u32, u32)>,
    refused_at: Option<Instant>,
    tagged: bool,
    strikes: Strikes,
    kept: VecDeque<reads::Given>,
    status: u32,
    switches: u64,
    frames: u64,
    handed: u64,
    handed_all: u64,
    without_inputs: u64,
    without_camera: u64,
    repaired: u64,
    history_resets: u64,
    read: u64,
    shown: u64,
    owed: u32,
    confirmed: super::confirmed::Tally,
    watch: rearm::Watch,
    rearm_wait: u32,
    rearm_held: u64,
    steady: steady::Steady,
    read_back: u64,
    bare: options::Hints,
    bare_formats: [u32; 2],
    ui_run: u32,
    recompose_refused: bool,
    input_sizes: Option<[[u32; 2]; 3]>,
    input_formats: Option<[i32; 2]>,
    retained: bool,
    rearms_late: bool,
    handed_now: bool,
    history_ok: bool,
    middle: middle::Middle,
    title_came: Option<middle::Came>,
    reads: reads::Reads,
}

impl Generation {
    const fn new() -> Generation {
        Generation {
            on: false,
            generated: 0,
            most: None,
            least_size: 0,
            refused: None,
            refused_at: None,
            tagged: false,
            strikes: Strikes { faults: 0, clean: 0 },
            kept: VecDeque::new(),
            status: 0,
            switches: 0,
            frames: 0,
            handed: 0,
            handed_all: 0,
            without_inputs: 0,
            without_camera: 0,
            repaired: 0,
            history_resets: 0,
            read: 0,
            shown: 0,
            owed: 0,
            confirmed: super::confirmed::Tally::new(),
            watch: rearm::Watch::new(),
            rearm_wait: 0,
            rearm_held: 0,
            steady: steady::Steady::new(),
            read_back: 0,
            bare: options::Hints {
                hudless_format: 0,
                ui_format: 0,
                recompose: false,
                inputs_size: [0; 2],
                vectors_format: 0,
                depth_format: 0,
            },
            bare_formats: [0; 2],
            ui_run: 0,
            recompose_refused: false,
            input_sizes: None,
            input_formats: None,
            retained: false,
            rearms_late: false,
            handed_now: false,
            history_ok: false,
            middle: middle::Middle::NONE,
            title_came: None,
            reads: reads::Reads::NONE,
        }
    }

    fn anew(&self) -> bool {
        !(self.on && self.tagged && self.history_ok)
    }

    fn rearms(&self) -> bool {
        if self.on { rearm::needs_rearm() } else { self.rearms_late && self.retained }
    }
}

fn formats_changed(last: &mut Option<[i32; 2]>, now: [i32; 2]) -> bool {
    last.replace(now).is_some_and(|was| was != now)
}

static GENERATION: Mutex<Generation> = Mutex::new(Generation::new());

fn asked_count() -> u32 {
    if !super::unlocker::route_taken() {
        return 0;
    }
    match dlssfg::asked_for_streamline() {
        (Generator::Dlss, count) => count.min(super::unlocker::route_ceiling()),
        (Generator::Fsr, 0) | (Generator::Xess, _) => 0,
        (Generator::Fsr, _) => {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::warn!(
                    "frame generation: FSR's frame generation is not run on Streamline's swap chain (DLSS frame \
                     generation through Streamline is on): the title's frames are presented as they are"
                );
            }
            0
        }
    }
}

fn set_mode(features: &Features, mode: u32, generated: u32, buffers: [u32; 2], bare: options::Hints) -> i32 {
    let options = options::for_mode(mode, generated, buffers, bare);
    let viewport = abi::Viewport::new(VIEWPORT);
    unsafe { (features.dlssg_set_options)(&viewport, &options) }
}

fn state(features: &Features) -> Option<abi::DlssgState> {
    let mut state = abi::DlssgState::new();
    let viewport = abi::Viewport::new(VIEWPORT);
    let result = unsafe { (features.dlssg_get_state)(&viewport, &mut state, std::ptr::null()) };
    let taken = recovery::accepted(result);
    if taken && result == abi::WARN_OUT_OF_VRAM {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                "frame generation through Streamline: its state comes short of video memory (eWarnOutOfVRAM); read all \
                 the same, frame generation kept on (COROQ_STREAMLINE_VRAM_WARNING, said once)"
            );
        }
    }
    taken.then_some(state)
}

fn say_switch(g: &mut Generation, line: std::fmt::Arguments) {
    g.switches += 1;
    if g.switches <= 32 {
        tracing::info!("frame generation through Streamline: {line}");
    }
}

fn switch_on(features: &Features, g: &mut Generation, asked: u32, buffers: [u32; 2], bare: options::Hints) -> bool {
    if g.most.is_none() {
        let state = state(features);
        let most = state.as_ref().map_or(1, |s| s.most_generated.max(1));
        if let Some(s) = &state {
            heard_most(s.most_generated, "as frame generation goes on", false);
        }
        let most = if most <= 1 { super::unlocker::route_ceiling() } else { most };
        g.most = Some(most);
        g.least_size = state.as_ref().map_or(0, |s| s.least_width_or_height);
        tracing::info!(
            "frame generation through Streamline: at most {most} generated to each frame on this card ({}x); the swap \
             chain's buffers at least {} wide and high",
            most + 1,
            g.least_size
        );
    }
    let count = asked.min(g.most.unwrap_or(1)).max(1);
    let target = recovery::count_to_ask(count, g.refused, g.refused_at, Instant::now(), recovery::retry_on());
    if target == 0 {
        return false;
    }
    if g.active_count(target) && g.bare == bare {
        return true;
    }
    if buffers[0].min(buffers[1]) < g.least_size {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                "frame generation through Streamline: the swap chain's buffers ({}x{}) are smaller than DLSS frame \
                 generation takes ({}): it stays off while they are",
                buffers[0],
                buffers[1],
                g.least_size
            );
        }
        return false;
    }
    let taken = |result: i32| result == abi::OK || result == abi::WARN_OUT_OF_VRAM;
    let mut bare = bare;
    let mut result = set_mode(features, abi::DLSSG_ON, target, buffers, bare);
    if !taken(result) && bare.recompose {
        let without = options::Hints { recompose: false, ..bare };
        let again = set_mode(features, abi::DLSSG_ON, target, buffers, without);
        if taken(again) {
            g.recompose_refused = true;
            tracing::warn!(
                "frame generation through Streamline: laying the interface over the generated frames refused ({}); the \
                 interface is still tagged, without it",
                abi::result_name(result)
            );
            bare = without;
            result = again;
        }
    }
    let mut given = target;
    if !taken(result) && target > 1 {
        tracing::warn!(
            "frame generation through Streamline: {target} generated to each frame refused ({}); 1 asked instead",
            abi::result_name(result)
        );
        given = 1;
        result = set_mode(features, abi::DLSSG_ON, 1, buffers, bare);
    }
    if !taken(result) {
        static AGAIN: AtomicU64 = AtomicU64::new(0);
        if !g.refused.is_some_and(|(refused, _)| refused == count) {
            tracing::warn!(
                "frame generation through Streamline: refused ({}); the title's frames are presented as they are, the \
                 count asked again every {} s (COROQ_STREAMLINE_RETRY) or once another is asked for",
                abi::result_name(result),
                recovery::RETRY_AFTER.as_secs()
            );
        } else if AGAIN.fetch_add(1, Relaxed) < 8 {
            tracing::warn!("frame generation through Streamline: asked again, refused again ({})", abi::result_name(result));
        }
        g.refused = Some((count, 0));
        g.refused_at = Some(Instant::now());
        return false;
    }
    if given == count {
        g.refused = None;
        g.refused_at = None;
    } else if given != target {
        g.refused = Some((count, given));
    }
    let changed = !g.on || g.generated != given;
    g.bare = bare;
    if !changed {
        tracing::debug!(
            hudless_format = bare.hudless_format,
            ui_format = bare.ui_format,
            recompose = bare.recompose,
            "frame generation through Streamline: its options given again for the frame without the interface"
        );
        return true;
    }
    if result == abi::WARN_OUT_OF_VRAM {
        tracing::warn!("frame generation through Streamline: on, short of video memory (Streamline says so)");
    }
    g.confirmed.clear();
    g.on = true;
    g.generated = given;
    middle::goes_on_with(given);
    super::world_first::made("Streamline");
    g.status = 0;
    g.owed = 0;
    ON.store(true, Relaxed);
    dlssfg::through_route(given);
    say_switch(g, format_args!("on, {given} generated to each frame ({}x)", given + 1));
    true
}

fn switch_off(features: &Features, g: &mut Generation, buffers: [u32; 2], why: &str) {
    switch_off_as(features, g, buffers, why, false);
}

fn settle_before_off() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SL_PAUSE_SETTLE").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "frame generation through Streamline: before it goes off, {} (COROQ_SL_PAUSE_SETTLE)",
            if on { "the host's lists still in flight are sent first" } else { "nothing is waited for" }
        );
        on
    })
}

fn switch_off_as(features: &Features, g: &mut Generation, buffers: [u32; 2], why: &str, release: bool) {
    if settle_before_off() {
        crate::host::settle_for_sync();
    }
    let ended = g.reads.end(&g.kept);
    if ended != reads::Ended::NothingRead && g.switches < 32 {
        tracing::info!("frame generation through Streamline: going off, {}", ended.said());
    }
    let release = release && !g.reads.still_go_on();
    switch_off_settled(features, g, buffers, why, release);
}

fn rearms(features: &Features, g: &mut Generation, buffers: [u32; 2]) {
    if g.on || !g.reads.still_go_on() {
        switch_off_as(features, g, buffers, "re-armed after a focus return or a stall, its resources let go", true);
    }
    g.rearms_late = g.retained;
    g.watch.force_reset = true;
}

fn switch_off_settled(features: &Features, g: &mut Generation, buffers: [u32; 2], why: &str, release: bool) {
    let bare = options::Hints { recompose: false, ..g.bare };
    let result = if release {
        let options = options::off_released(g.generated, buffers, bare);
        let viewport = abi::Viewport::new(VIEWPORT);
        unsafe { (features.dlssg_set_options)(&viewport, &options) }
    } else {
        set_mode(features, abi::DLSSG_OFF, g.generated, buffers, bare)
    };
    g.bare = bare;
    g.ui_run = 0;
    g.on = false;
    g.tagged = false;
    g.history_ok = false;
    g.retained = !release;
    g.steady.off();
    if release {
        MEMORY.set(Feature::FrameGeneration, 0);
    }
    g.owed = 0;
    g.confirmed.clear();
    super::confirmed::publish(None);
    ON.store(false, Relaxed);
    dlssfg::through_route(0);
    if recovery::accepted(result) {
        say_switch(g, format_args!("off ({why})"));
    } else {
        say_switch(g, format_args!("off ({why}); Streamline answered {}", abi::result_name(result)));
    }
}

fn constants(f: &dlssfg::Handed) -> abi::Constants {
    let flag = |b: bool| if b { abi::TRUE } else { abi::FALSE };
    let mut c = abi::Constants::new();
    c.view_to_clip = f.view_to_clip;
    c.clip_to_view = f.clip_to_view;
    c.clip_to_earlier_clip = f.clip_to_earlier;
    c.earlier_clip_to_clip = f.earlier_to_clip;
    c.jitter = f.jitter;
    c.vectors_scale = f.vectors_scale;
    let [right, up, forward, position] = f.axes;
    c.right = right;
    c.up = up;
    c.forward = forward;
    c.position = position;
    c.near = f.near;
    c.far = f.far;
    c.fov = f.fov;
    c.aspect = f.aspect;
    c.depth_inverted = flag(f.depth_inverted);
    c.camera_motion_included = abi::TRUE;
    c.vectors_3d = abi::FALSE;
    c.reset = flag(f.reset);
    c.vectors_jittered = flag(f.vectors_jittered);
    c
}

pub(crate) struct Shown {
    pub(crate) rect: [u32; 4],
    pub(crate) own: [u32; 2],
    pub(crate) hudless: Option<Arc<super::hudless::Picture>>,
}

fn hudless_fits(rect: [u32; 4], own: [u32; 2]) -> bool {
    rect[2..] == own[..]
}

fn hudless_given(shown: &Shown) -> Option<&ID3D12Resource> {
    shown.hudless.as_ref().filter(|_| hudless_fits(shown.rect, shown.own)).map(|p| &p.texture)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BareTags {
    Copy(bool),
    Drawn { hudless: bool, ui: bool },
}

fn tags_of(
    depth: [u32; 2],
    vectors: [u32; 2],
    rect: [u32; 4],
    own: [u32; 2],
    bare: BareTags,
) -> super::frame_tags::FrameTags<(u32, [u32; 4], bool)> {
    let whole = |size: [u32; 2]| [0, 0, size[0], size[1]];
    let mut tags = super::frame_tags::FrameTags::from([
        (abi::BUFFER_DEPTH, whole(depth), true),
        (abi::BUFFER_MOTION_VECTORS, whole(vectors), true),
        (abi::BUFFER_BACKBUFFER, rect, false),
    ]);
    match bare {
        BareTags::Copy(hudless) => {
            if hudless && hudless_fits(rect, own) {
                tags.push((abi::BUFFER_HUDLESS, whole(own), true));
            }
        }
        BareTags::Drawn { hudless, ui } => {
            tags.push((abi::BUFFER_HUDLESS, rect, hudless));
            tags.push((abi::BUFFER_UI_COLOR_AND_ALPHA, rect, ui));
        }
    }
    tags
}

fn tag_of(
    &(buffer, [left, top, width, height], given): &(u32, [u32; 4], bool),
    resource: *mut abi::Resource,
) -> abi::ResourceTag {
    let resource = if given { resource } else { std::ptr::null_mut() };
    abi::ResourceTag::new(resource, buffer, abi::Extent { top, left, width, height })
}

fn tag(
    sl: &Sl,
    token: *const abi::FrameToken,
    f: &dlssfg::Handed,
    shown: &Shown,
    drawn: Option<&Option<bare::Drawn>>,
    on_list: Option<&crate::host::HostList>,
) -> i32 {
    let viewport = abi::Viewport::new(VIEWPORT);
    let drawn_bare = drawn.and_then(Option::as_ref);
    let hudless = match drawn {
        Some(_) => drawn_bare.map(|d| &d.hudless.texture),
        None => hudless_given(shown),
    };
    let ui = drawn_bare.and_then(|d| d.ui.as_ref()).map(|t| &t.texture);
    let bare_tags = match drawn {
        Some(_) => BareTags::Drawn { hudless: hudless.is_some(), ui: ui.is_some() },
        None => BareTags::Copy(hudless.is_some()),
    };
    let planned = tags_of(f.depth_size, f.vectors_size, shown.rect, shown.own, bare_tags);
    let rest = super::hudless::REST.0 as u32;
    let of = |texture: Option<&ID3D12Resource>, state: u32| match (texture, on_list) {
        (Some(t), Some(_)) => abi::Resource::described(t, state),
        (t, _) => abi::Resource::texture(t.map_or(std::ptr::null_mut(), |t| t.as_raw()), state),
    };
    let resource_of = |buffer: u32| match buffer {
        abi::BUFFER_DEPTH => of(Some(&f.depth), f.state),
        abi::BUFFER_MOTION_VECTORS => of(Some(&f.vectors), f.state),
        abi::BUFFER_HUDLESS => of(hudless, rest),
        abi::BUFFER_UI_COLOR_AND_ALPHA => of(ui, rest),
        _ => abi::Resource::texture(std::ptr::null_mut(), 0),
    };
    let lifecycle = |tag: abi::ResourceTag| if on_list.is_some() { tag.now() } else { tag };
    let _native = on_list.map(|l| l.list.native_section());
    let list = on_list.map_or(std::ptr::null_mut(), |l| {
        let raw: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList = &l.list;
        raw.as_raw()
    });
    if tags_in_place() {
        let mut resources: [abi::Resource; super::frame_tags::MOST] =
            std::array::from_fn(|k| resource_of(planned.get(k).map_or(u32::MAX, |t| t.0)));
        let at = resources.as_mut_ptr();
        let tags: [abi::ResourceTag; super::frame_tags::MOST] = std::array::from_fn(|k| {
            let resource = unsafe { at.add(k) };
            planned.get(k).map_or_else(
                || abi::ResourceTag::new(std::ptr::null_mut(), u32::MAX, abi::Extent::default()),
                |t| lifecycle(tag_of(t, resource)),
            )
        });
        return unsafe { (sl.set_tag_for_frame)(token, &viewport, tags.as_ptr(), planned.len() as u32, list) };
    }
    let mut resources: Vec<abi::Resource> = planned.iter().map(|t| resource_of(t.0)).collect();
    let tags: Vec<abi::ResourceTag> =
        planned.iter().zip(resources.iter_mut()).map(|(t, r)| lifecycle(tag_of(t, std::ptr::from_mut(r)))).collect();
    unsafe { (sl.set_tag_for_frame)(token, &viewport, tags.as_ptr(), tags.len() as u32, list) }
}

fn tags_in_place() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_FRAME_TAGS_IN_PLACE").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: a frame's tags {} (COROQ_FRAME_TAGS_IN_PLACE)",
            if on { "kept in place" } else { "made into vectors at each present" }
        );
        on
    })
}

const REARM_AFTER_UNTAGGED: u32 = 2;

const fn rearm_wait(wait: u32) -> (bool, u32) {
    if wait == 0 { (false, 0) } else { (true, wait - 1) }
}

const fn extent_fits(width: u64, height: u32, size: [u32; 2]) -> bool {
    size[0] != 0 && size[1] != 0 && size[0] as u64 <= width && size[1] <= height
}

fn inputs_fit(f: &dlssfg::Handed) -> bool {
    let fits = |texture: &ID3D12Resource, size: [u32; 2]| {
        let desc = unsafe { texture.GetDesc() };
        extent_fits(desc.Width, desc.Height, size)
    };
    fits(&f.depth, f.depth_size) && fits(&f.vectors, f.vectors_size)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Generate,
    Off,
    GiveUp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Strikes {
    faults: u32,
    clean: u32,
}

impl Strikes {
    fn frame(&mut self, missed: bool, refused: bool, forgives: bool) -> Step {
        if missed || refused {
            self.faults += u32::from(missed) + u32::from(refused);
            self.clean = 0;
        } else {
            self.clean = self.clean.saturating_add(1);
            if forgives && self.clean >= FORGIVEN_AFTER {
                *self = Strikes::default();
            }
        }
        if self.faults >= STRIKES {
            Step::GiveUp
        } else if refused {
            Step::Off
        } else {
            Step::Generate
        }
    }
}

fn give_up(
    features: &Features,
    g: &mut Generation,
    buffers: [u32; 2],
    why: String,
    code: Option<i32>,
) {
    if g.on {
        switch_off(features, g, buffers, "given up for the run");
    }
    g.tagged = false;
    GAVE_UP.store(true, Release);
    MEMORY.set(Feature::FrameGeneration, 0);
    dlssfg::reserve_nothing();
    tracing::error!(
        "frame generation through Streamline: given up for the run: {why}; DLSS frame generation is off, FSR's takes \
         over where no generator was named"
    );
    super::unlocker::route_failed("streamline_gave_up", format!("Streamline: {why}"), code);
    *held(&WHY_NOT) = Some(why);
}

pub(crate) fn prepare(list: &crate::host::HostList, trace: &super::trace::Frame, buffers: [u32; 2], shown: &Shown) {
    *held(&PREPARED) = None;
    let repair = dlssfg::motion_repair_on();
    if !live() || !(repair || tags_on_list()) {
        return;
    }
    let mut g = held(&GENERATION);
    let count = if rearm::menu_pause_active() || rearm::settings_pause_active() { 0 } else { asked_count() };
    if count == 0 || trace.read_now || g.rearms() {
        return;
    }
    let anew = middle::title_comes(&mut g, trace.around).anew || g.anew();
    drop(g);
    let taken = if repair {
        dlssfg::warm_motion_repair();
        dlssfg::handed_repaired(anew, list)
    } else {
        dlssfg::handed(anew)
    };
    let tagged = match &taken {
        Ok(f) if tags_on_list() => tag_on_list(list, f, buffers, shown),
        _ => None,
    };
    *held(&PREPARED) = Some(Prepared { taken, tagged });
}

fn tag_on_list(list: &crate::host::HostList, f: &dlssfg::Handed, buffers: [u32; 2], shown: &Shown) -> Option<(i32, i32)> {
    let sl = SL.get()?;
    let frame = crate::presentation::reflex::presenting();
    if frame == 0 || !inputs_fit(f) {
        return None;
    }
    let token = token(sl, frame)?;
    let mut g = held(&GENERATION);
    g.watch.absorb_focus_reset();
    let mut constants = constants(f);
    let resized = dlssfg::sizes_changed(&mut g.input_sizes, [f.depth_size, f.vectors_size, buffers]);
    let (depth, vectors) = unsafe { (f.depth.GetDesc(), f.vectors.GetDesc()) };
    let reformatted = formats_changed(&mut g.input_formats, [depth.Format.0, vectors.Format.0]);
    if g.watch.force_reset || g.watch.gap_at(Instant::now()) || resized || reformatted {
        constants.reset = abi::TRUE;
    }
    drop(g);
    let viewport = abi::Viewport::new(VIEWPORT);
    let set = unsafe { (sl.set_constants)(&constants, token, &viewport) };
    let tagged = bare::with_drawn(|drawn| tag(sl, token, f, shown, drawn, Some(list)));
    list.keep(&f.depth);
    list.keep(&f.vectors);
    if let Some(picture) = &shown.hudless {
        list.keep(&picture.texture);
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            constants = abi::result_name(set),
            tags = abi::result_name(tagged),
            "frame generation through Streamline: the first frame's constants and tags given on the present's own list"
        );
    }
    Some((set, tagged))
}

pub(crate) fn before_present(frame: u64, buffers: [u32; 2], trace: &mut super::trace::Frame, shown: Shown) {
    let prepared = held(&PREPARED).take();
    let (prepared, given) = match prepared {
        Some(Prepared { taken, tagged }) => (Some(taken), tagged),
        None => (None, None),
    };
    let drawn = bare::take().map(|d| d.filter(|d| d.size == buffers));
    if !live() {
        return;
    }
    let (Some(sl), Some(features)) = (SL.get(), FEATURES.get()) else { return };
    let _zone = coroq_telemetry::zone!("frame generation through Streamline: the frame handed over");
    let mut g = held(&GENERATION);
    g.frames += 1;
    g.handed_now = false;
    g.watch.presenting(Instant::now());
    g.watch.absorb_focus_reset();
    g.reads.still_go_on();
    let menu_paused = rearm::menu_pause_active();
    let settings_paused = !menu_paused && rearm::settings_pause_active();
    let count = if menu_paused || settings_paused { 0 } else { asked_count() };
    let came = middle::title_comes(&mut g, trace.around);
    g.title_came = None;
    let anew = came.anew || g.anew();
    super::runtime_middle::one_comes_after_the_title(trace.around.one_after);
    let missed = MISSED.swap(0, Relaxed) > 0 && g.on && g.tagged;
    let taken = prepared.unwrap_or_else(|| dlssfg::handed(anew));
    trace.proxy("Streamline", &taken);
    if count == 0 {
        trace.note(|d| {
            d.decision = if menu_paused {
                super::pause_of_the_title().0
            } else if settings_paused {
                "paused_settings"
            } else {
                "bypass"
            }
        });
        let held_off = crate::presentation::framegen::automatic::holding();
        let paused = menu_paused || settings_paused || held_off;
        if g.on || (g.retained && !paused && !g.reads.still_go_on()) {
            let why = if menu_paused {
                super::pause_of_the_title().1
            } else if settings_paused {
                "the settings menu is open"
            } else if held_off {
                "held off by the automatic mode"
            } else {
                "not asked for, its resources let go"
            };
            switch_off_as(features, &mut g, buffers, why, !paused);
        }
        if menu_paused || settings_paused {
            g.watch.force_reset = true;
        } else {
            g.refused = None;
            g.refused_at = None;
            g.rearm_wait = 0;
        }
        if !paused && !g.reads.still_go_on() {
            let_go_idle(&mut g);
        }
        return;
    }
    if g.rearms() {
        trace.note(|d| d.decision = "rearm");
        rearms(features, &mut g, buffers);
        return;
    }
    if missed && came.after_one {
        g.middle.failed();
    } else if missed && g.strikes.frame(true, false, strikes_forgiven()) == Step::GiveUp {
        trace.note(|d| d.decision = "missing_tags");
        give_up(
            features,
            &mut g,
            buffers,
            format!("it found no tag or no constants of a frame handed over, {STRIKES} times"),
            None,
        );
        return;
    }
    let token = if frame == 0 { None } else { token(sl, frame) };
    let Some(token) = token else {
        trace.note(|d| d.decision = "no_token");
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                frame,
                "frame generation through Streamline: a present has no frame number of Reflex's (the low latency mode \
                 refused?): no frame is generated toward it (said once)"
            );
        }
        if g.on {
            switch_off(features, &mut g, buffers, "no frame number of Reflex's");
        }
        return;
    };
    let inputs = match taken {
        Ok(f) if !trace.read_now => Some(f),
        Ok(_) => {
            g.read_back += 1;
            None
        }
        Err(dlssfg::NoFrame::Inputs) => {
            g.without_inputs += 1;
            None
        }
        Err(dlssfg::NoFrame::Camera) => {
            g.without_camera += 1;
            None
        }
    };
    let Some(f) = inputs else {
        if !trace.read_now {
            g.rearm_wait = REARM_AFTER_UNTAGGED;
        }
        if g.on {
            let why = if trace.read_now {
                "a present read back at once: none is generated toward it"
            } else {
                "a present without the frame's inputs: none is generated toward it"
            };
            g.steady.missed(Instant::now());
            switch_off(features, &mut g, buffers, why);
        }
        return;
    };
    if !inputs_fit(&f) {
        trace.note(|d| d.decision = "inputs_outside");
        g.rearm_wait = REARM_AFTER_UNTAGGED;
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(
                depth = format_args!("{}x{}", f.depth_size[0], f.depth_size[1]),
                motion_vectors = format_args!("{}x{}", f.vectors_size[0], f.vectors_size[1]),
                "frame generation through Streamline: a frame's depth or motion vectors are empty or outside their \
                 texture: none is generated toward such frames (said once)"
            );
        }
        if g.on {
            g.steady.missed(Instant::now());
            switch_off(features, &mut g, buffers, "the frame's depth or motion vectors outside their texture");
        }
        return;
    }
    let (wait_off, wait_next) = rearm_wait(g.rearm_wait);
    if (wait_off || g.steady.holds(Instant::now())) && !rearm::needs_rearm() {
        trace.note(|d| d.decision = "rearm_wait");
        g.rearm_wait = wait_next;
        g.rearm_held += 1;
        if g.on {
            switch_off(features, &mut g, buffers, "soon after a present without the frame's inputs");
        }
        return;
    }
    g.rearm_wait = 0;
    let was_on = g.on;
    let drawn_bare = drawn.as_ref().and_then(Option::as_ref);
    if let Some(d) = drawn_bare {
        g.bare_formats[0] = d.format.0 as u32;
        if d.ui.is_some() {
            g.bare_formats[1] = bare::UI_FORMAT.0 as u32;
        }
    }
    let ui_now = drawn_bare.is_some_and(|d| d.ui.is_some());
    let run = if ui_now { g.ui_run.saturating_add(1) } else { 0 };
    g.ui_run = run;
    let mut hints = if drawn.is_some() {
        options::Hints {
            hudless_format: g.bare_formats[0],
            ui_format: g.bare_formats[1],
            recompose: !g.recompose_refused && bare::wants_recomposition(run, g.bare.recompose),
            ..options::Hints::default()
        }
    } else {
        options::Hints::default()
    };
    let (depth, vectors) = unsafe { (f.depth.GetDesc(), f.vectors.GetDesc()) };
    if options::inputs_given() {
        hints.inputs_size = [(depth.Width.max(vectors.Width)) as u32, depth.Height.max(vectors.Height)];
        hints.vectors_format = options::typed_vectors(vectors.Format.0);
        hints.depth_format = options::typed_depth(depth.Format.0);
    }
    if !switch_on(features, &mut g, count, buffers, hints) {
        trace.note(|d| d.decision = "count_refused");
        if rearm::needs_rearm() {
            rearm::drop_rearm();
        }
        if g.on {
            switch_off(features, &mut g, buffers, "the count asked for was refused");
        }
        return;
    }
    g.steady.on(Instant::now());
    if !was_on && rearm::needs_rearm() {
        g.watch.rearmed(Instant::now());
        tracing::info!("frame generation through Streamline: re-armed after a focus return or a stall");
    }
    let (set, tagged) = match given {
        Some(given) => given,
        None => {
            let mut constants = constants(&f);
            let reformatted = formats_changed(&mut g.input_formats, [depth.Format.0, vectors.Format.0]);
            if g.watch.force_reset || reformatted {
                constants.reset = abi::TRUE;
            }
            if dlssfg::sizes_changed(&mut g.input_sizes, [f.depth_size, f.vectors_size, buffers]) {
                constants.reset = abi::TRUE;
            }
            let viewport = abi::Viewport::new(VIEWPORT);
            let set = unsafe { (sl.set_constants)(&constants, token, &viewport) };
            (set, tag(sl, token, &f, &shown, drawn.as_ref(), None))
        }
    };
    trace.note(|d| d.hudless = drawn.as_ref().map_or(hudless_given(&shown).is_some(), |b| b.is_some()));
    let code = recovery::frame_error(set, tagged);
    let refused = code.is_some();
    trace.note(|d| d.decision = if refused { "tags_refused" } else { "handed" });
    if refused {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::warn!(
                frame,
                "frame generation through Streamline: the frame's constants {} and tags {}: off for this present (said 8 \
                 times at most)",
                abi::result_name(set),
                abi::result_name(tagged)
            );
        }
    }
    match g.strikes.frame(false, refused, strikes_forgiven()) {
        Step::GiveUp => {
            let last = code.map_or_else(String::new, |c| {
                format!("; the last {} ({c})", abi::result_name(c))
            });
            give_up(
                features,
                &mut g,
                buffers,
                format!("it refused a frame's constants or tags ({STRIKES} strikes{last})"),
                code,
            );
            return;
        }
        Step::Off => {
            g.rearm_wait = REARM_AFTER_UNTAGGED;
            g.steady.missed(Instant::now());
            switch_off(features, &mut g, buffers, "the frame's constants or tags refused");
            return;
        }
        Step::Generate => {}
    }
    g.tagged = true;
    g.handed_now = true;
    g.watch.force_reset = false;
    g.handed += 1;
    g.handed_all += 1;
    if g.on {
        super::world_first::given("Streamline", g.generated, false);
        crate::host::middle::given_to_the_generator();
    }
    g.repaired += u64::from(f.repaired);
    g.history_resets += u64::from(matches!(
        f.history_reset,
        Some(dlssfg::Reset::InputLayout | dlssfg::Reset::FrameGap | dlssfg::Reset::CameraCut | dlssfg::Reset::FastTurn)
    ));
    if trace.around.one_after {
        middle::goes_on_from(&mut g, frame, f.clone(), drawn.as_ref().and_then(Option::as_ref));
    }
    let keep: Arc<dyn Any + Send + Sync> = Arc::new((f.keep, shown.hudless, drawn.flatten()));
    hold(&mut g.kept, keep, window(self::buffers().unwrap_or(BUFFERS)), crate::host::retire);
    if given_up_for_the_test(g.handed_all, give_up_after()) {
        let why = format!("asked after {} frames handed over (COROQ_STREAMLINE_GIVE_UP_AFTER, a card test)", g.handed_all);
        give_up(features, &mut g, buffers, why, None);
    }
}

pub(crate) fn after_present(shown: bool, trace: &mut super::trace::Frame) {
    if !live() {
        return;
    }
    let Some(features) = FEATURES.get() else { return };
    let mut g = held(&GENERATION);
    g.history_ok = shown && g.on && g.handed_now;
    if !g.on {
        return;
    }
    let Some(state) = state(features) else { return };
    g.reads.go_on_until(&state);
    MEMORY.set(Feature::FrameGeneration, state.estimated_vram);
    {
        static HELD_MB: AtomicU64 = AtomicU64::new(u64::MAX);
        let mb = state.estimated_vram >> 20;
        if HELD_MB.swap(mb, Relaxed).abs_diff(mb) >= 16 {
            tracing::info!(
                estimated_mb = mb,
                inputs = format_args!("{}x{}", g.bare.inputs_size[0], g.bare.inputs_size[1]),
                "frame generation through Streamline: the card memory it holds (said when it moves by 16 MB)"
            );
        }
    }
    trace.note(|d| d.provider = Some((i64::from(state.status), state.presented)));
    g.read += 1;
    g.shown += u64::from(state.presented);
    crate::overlay::presents::provider(state.presented);
    if state.most_generated != 0 && g.most != Some(state.most_generated) {
        g.most = Some(state.most_generated);
        heard_most(state.most_generated, "after a present", true);
    }
    let counts = rearm::focused() && super::unlocker::display_elsewhere() != Some(true);
    if shown {
        let more = shown_more(&mut g.owed, state.presented);
        if more > 0 {
            crate::overlay::presents::generated(more);
        }
        g.confirmed.push(more);
        super::confirmed::publish(Some(&g.confirmed));
        middle::counts(&mut g, more, counts && state.status == 0);
    }
    let now = Instant::now();
    g.watch.absorb_focus_reset();
    let given_on = g.on && g.tagged;
    let w = &mut g.watch;
    let last = w.last_rearm_at;
    if rearm::step_stall_watchdog(given_on, counts, state.presented, state.status, &mut w.stall_frames, &mut w.futile_rearms, last, now) {
        w.force_reset = true;
        w.last_rearm_at = Some(now);
        rearm::arm();
        tracing::warn!(
            shown_each = state.presented,
            status = format_args!("{:#x}", state.status),
            "frame generation through Streamline: at most one picture shown per frame for {} frames while focused; \
             switched off and on again",
            rearm::STALL_WATCHDOG_FRAMES
        );
    }
    if state.status != g.status {
        g.status = state.status;
        if state.status == 0 {
            tracing::info!("frame generation through Streamline: its status is good again");
        } else {
            tracing::warn!(
                status = format_args!("{:#x}", state.status),
                "frame generation through Streamline: no frame is generated: {}",
                abi::dlssg_status_words(state.status)
            );
        }
    }
}

const OWED_MOST: u32 = 8;

pub(super) fn shown_more(owed: &mut u32, presented: u32) -> u32 {
    let counted = 1 + *owed;
    if presented >= counted {
        *owed = 0;
        presented - counted
    } else {
        *owed = (counted - presented).min(OWED_MOST);
        0
    }
}

pub(crate) fn on_focus_changed(active: bool) {
    if rearm::focus_changed(active, live()) {
        tracing::debug!("frame generation through Streamline: focus back, re-arm asked");
    }
}

pub(crate) fn set_menu_fg_pause(open: bool) {
    rearm::set_menu_open(open);
}

pub(crate) fn title_menu_paused() -> bool {
    rearm::menu_pause_active()
}

pub(crate) fn waits_after_loading() -> bool {
    rearm::waits_after_loading()
}

pub(crate) fn settings_paused() -> bool {
    rearm::settings_pause_active()
}

pub(crate) fn menu_fg_pause_asked() -> bool {
    rearm::menu_pause_enabled()
}

pub(crate) fn swap_chain_changing() {
    let_the_chain_go(switch_off_as, "the swap chain's buffers are made again");
}

pub(crate) fn leaving() {
    let_the_chain_go(switch_off_settled, "the game ends");
}

fn let_the_chain_go(off: fn(&Features, &mut Generation, [u32; 2], &str, bool), why: &str) {
    if !live() {
        return;
    }
    let Some(features) = FEATURES.get() else { return };
    let mut g = held(&GENERATION);
    if g.on {
        off(features, &mut g, [0, 0], why, false);
    }
    g.tagged = false;
    g.history_ok = false;
    g.input_formats = None;
    g.rearm_wait = 0;
    g.watch.stall_frames = 0;
    g.watch.force_reset = true;
    g.bare_formats = [0; 2];
    middle::forgets(&mut g);
    bare::forget();
    rearm::drop_rearm();
    for old in g.kept.drain(..) {
        crate::host::retire(old);
    }
}

fn let_go_idle(g: &mut Generation) {
    let kept = g.kept.len();
    for old in g.kept.drain(..) {
        crate::host::retire(old);
    }
    let textures = bare::release_idle();
    super::hudless::release_idle();
    if kept + textures > 0 {
        tracing::info!(
            kept,
            textures,
            "frame generation through Streamline: off, the frames kept for it and its textures without the interface let \
             go once the card is done with them"
        );
    }
}

pub(crate) fn line() {
    if GAVE_UP.load(Acquire) {
        let mut g = held(&GENERATION);
        if !g.reads.still_go_on() {
            let_go_idle(&mut g);
        }
    }
    if !asked() {
        return;
    }
    if !live() {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed).is_multiple_of(12) {
            let why = held(&WHY_NOT).clone().unwrap_or_else(|| "not started yet".to_owned());
            tracing::info!(target: "coroq_gpu::host", "frame generation through Streamline: not taken ({why})");
        }
        return;
    }
    let mut g = held(&GENERATION);
    let mode = if g.on { format!("on, {} generated to each frame ({}x)", g.generated, g.generated + 1) } else { "off".to_owned() };
    let confirmed = g.confirmed.hundredths().map_or_else(|| "none".to_owned(), |n| format!("{:.2}", f64::from(n) / 100.0));
    let per = if g.read > 0 { g.shown as f64 / g.read as f64 } else { 0.0 };
    let status = if g.status == 0 { "good".to_owned() } else { abi::dlssg_status_words(g.status) };
    tracing::info!(
        target: "coroq_gpu::host",
        "frame generation through Streamline: {mode}; of {} title frames, {} handed over, {} without inputs, {} \
         without a camera, {} read back at once; {per:.2} pictures shown per title frame while on ({:.2} generated; \
         {confirmed} confirmed per title frame shown over the last {} shown); {} with their motion vectors repaired, {} camera history \
         resets (cuts, fast turns not repaired, layout changes); Streamline's most {} on this card, the route's {}; \
         status {status}; {} switches on or off, {} strikes, {} re-arms and {} presents held off after one without \
         inputs since the start, {} times for {} s as it had just come on",
        g.frames,
        g.handed,
        g.without_inputs,
        g.without_camera,
        g.read_back,
        (per - 1.0).max(0.0),
        super::confirmed::WINDOW,
        g.repaired,
        g.history_resets,
        super::unlocker::route_said().map_or_else(|| "not said".to_owned(), |n| n.to_string()),
        super::unlocker::route_most(),
        g.switches,
        g.strikes.faults,
        rearm::rearms(),
        g.rearm_held,
        g.steady.times,
        steady::SOON.as_secs(),
    );
    g.frames = 0;
    g.handed = 0;
    g.without_inputs = 0;
    g.without_camera = 0;
    g.read_back = 0;
    g.repaired = 0;
    g.history_resets = 0;
    g.read = 0;
    g.shown = 0;
    drop(g);
    if let Some(told) = super::runtime_middle::line(middle::SWITCH) {
        tracing::info!("frame generation through Streamline, the image in the middle: the last 5 s: {told}");
    }
    latency_line();
}

fn latency_line() {
    let Some((_, features)) = reflex() else { return };
    let mut state = abi::ReflexState::new();
    if unsafe { (features.reflex_get_state)(&mut *state) } != abi::OK || !state.latency_report_available {
        return;
    }
    let frames: Vec<(u64, u32)> = state
        .reports
        .iter()
        .filter(|r| r.frame != 0 && r.simulation_start != 0 && r.gpu_end > r.simulation_start)
        .map(|r| (r.gpu_end - r.simulation_start, r.gpu_active_us))
        .collect();
    if frames.is_empty() {
        return;
    }
    let n = frames.len() as f64;
    let mean = frames.iter().map(|f| f.0 as f64).sum::<f64>() / n / 1e3;
    let worst = frames.iter().map(|f| f.0).max().unwrap_or(0) as f64 / 1e3;
    let active = frames.iter().map(|f| f64::from(f.1)).sum::<f64>() / n / 1e3;
    tracing::info!(
        target: "coroq_gpu::host",
        "frame generation through Streamline: latency over the driver's last {} frames, simulation start to the card's \
         end {mean:.1} ms (worst {worst:.1}); the card active {active:.1} ms a frame",
        frames.len()
    );
}

#[cfg(test)]
mod ngx_cache_tests {
    use super::{check_ngx_path, support_remedy};
    use std::io::ErrorKind::{Interrupted, NotFound, PermissionDenied};
    use std::path::Path;

    #[test]
    fn streamline_is_refused_only_on_a_cache_access_denial() {
        let path = Path::new(r"C:\ProgramData\NVIDIA\NGX\models");
        assert!(check_ngx_path(path, |_| Err(PermissionDenied.into())).unwrap_err().contains("model cache"));
        assert!(check_ngx_path(path, |_| Err(Interrupted.into())).is_ok());
        assert!(check_ngx_path(path, |_| Err(NotFound.into())).is_ok());
        assert!(check_ngx_path(path, |p| Ok(p.to_owned())).is_ok());
    }

    #[test]
    fn a_missing_leaf_still_checks_the_nearest_existing_parent() {
        let path = Path::new(r"C:\ProgramData\NVIDIA\NGX\models");
        let result = check_ngx_path(path, |p| Err(if p == path { NotFound } else { PermissionDenied }.into()));
        assert!(result.is_err());
        assert!(check_ngx_path(path, |p| {
            assert_eq!(p, path);
            Ok(p.to_owned())
        })
        .is_ok());
    }

    #[test]
    fn support_results_carry_a_remedy() {
        for code in [2, 3, 4, 6, 7] {
            assert!(support_remedy(code).is_some(), "{code}");
        }
        assert!(support_remedy(0).is_none());
        assert!(support_remedy(99).is_none());
    }
}

#[cfg(test)]
mod strike_tests {
    use super::*;

    fn frames_before_it_gives_up(between: u32, forgives: bool) -> Option<u32> {
        let mut strikes = Strikes::default();
        (1..=3 * 3600 * 60).find(|frame| strikes.frame(false, frame % between == 0, forgives) == Step::GiveUp)
    }

    #[test]
    fn a_fault_now_and_then_in_a_long_session_never_ends_frame_generation() {
        assert_eq!(frames_before_it_gives_up(30 * 3600, true), None);
        assert_eq!(frames_before_it_gives_up(30 * 3600, false), Some(90 * 3600), "three over the run");
        assert_eq!(frames_before_it_gives_up(100, true), Some(300), "faults that follow each other still do");
    }

    #[test]
    fn a_missed_frame_and_a_refused_one_are_two_faults() {
        let mut strikes = Strikes::default();
        assert_eq!(strikes.frame(true, false, true), Step::Generate);
        assert_eq!(strikes.frame(false, true, true), Step::Off);
        assert_eq!(strikes.frame(false, true, true), Step::GiveUp);
    }
}

#[cfg(test)]
mod untagged_tests {
    use super::{REARM_AFTER_UNTAGGED, extent_fits, rearm_wait};

    #[test]
    fn generation_waits_two_tagged_presents_after_an_untagged_one() {
        let mut wait = REARM_AFTER_UNTAGGED;
        let mut held = 0;
        while let (true, next) = rearm_wait(wait) {
            held += 1;
            wait = next;
        }
        assert_eq!(held, REARM_AFTER_UNTAGGED);
        assert_eq!(rearm_wait(0), (false, 0));
        let (mut on, mut wait, mut toggles) = (false, 0, 0);
        for tagged in (0..60).map(|i| i % 2 == 0) {
            let now_on = if tagged {
                let (off, next) = rearm_wait(wait);
                wait = next;
                !off
            } else {
                wait = REARM_AFTER_UNTAGGED;
                false
            };
            toggles += u32::from(now_on != on);
            on = now_on;
        }
        assert!(toggles <= 2, "{toggles} switches across alternating frames");
    }

    #[test]
    fn inputs_need_a_non_empty_extent_inside_their_texture() {
        assert!(extent_fits(1707, 960, [1707, 960]));
        assert!(extent_fits(1920, 1080, [1707, 960]));
        assert!(!extent_fits(1707, 960, [1920, 1080]));
        assert!(!extent_fits(1707, 960, [0, 960]));
        assert!(!extent_fits(1707, 960, [1707, 0]));
        assert!(extent_fits(u64::from(u32::MAX), u32::MAX, [u32::MAX, u32::MAX]));
    }
}

#[cfg(test)]
mod reflex_option_tests {
    use super::markers_to_optimize_by;

    #[test]
    fn marker_optimization_needs_an_explicit_opt_in() {
        assert!(!markers_to_optimize_by(None));
        for value in ["0", "false", "off", "", "unknown"] {
            assert!(!markers_to_optimize_by(Some(value)), "{value:?}");
        }
        for value in ["1", "on", "ON", "true", "TRUE", " 1 "] {
            assert!(markers_to_optimize_by(Some(value)), "{value:?}");
        }
    }
}

#[cfg(test)]
mod leaving_tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};
    use std::sync::atomic::AtomicU32;
    use std::time::Duration;
    use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

    static MODE: AtomicU32 = AtomicU32::new(u32::MAX);
    static LEFT: AtomicBool = AtomicBool::new(false);
    static READS: OnceLock<Reads> = OnceLock::new();
    static READ_WHEN_OFF: AtomicU64 = AtomicU64::new(u64::MAX);
    const READ_UNTIL: u64 = 5;

    struct Reads(ID3D12Fence);

    unsafe impl Send for Reads {}
    unsafe impl Sync for Reads {}

    unsafe extern "C" fn options(_: *const abi::Viewport, options: *const abi::DlssgOptions) -> i32 {
        MODE.store(unsafe { (*options).mode }, Relaxed);
        if let Some(Reads(fence)) = READS.get() {
            READ_WHEN_OFF.store(unsafe { fence.GetCompletedValue() }, Relaxed);
        }
        abi::OK
    }

    unsafe extern "C" fn state(_: *const abi::Viewport, state: *mut abi::DlssgState, _: *const abi::DlssgOptions) -> i32 {
        if let Some(Reads(fence)) = READS.get() {
            unsafe { ((*state).inputs_fence, (*state).inputs_fence_value) = (fence.as_raw(), READ_UNTIL) };
        }
        abi::OK
    }

    unsafe extern "C" fn reflex(_: *const abi::ReflexOptions) -> i32 {
        abi::OK
    }

    unsafe extern "C" fn sleep(_: *const abi::FrameToken) -> i32 {
        abi::OK
    }

    unsafe extern "C" fn reflex_state(_: *mut abi::ReflexState) -> i32 {
        abi::OK
    }

    unsafe extern "C" fn marker(_: u32, _: *const abi::FrameToken) -> i32 {
        abi::OK
    }

    fn left() -> ! {
        LEFT.store(true, Release);
        loop {
            std::thread::park();
        }
    }

    fn generates() -> &'static crate::host::Host {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let stand_in = Features {
            dlssg_set_options: options,
            dlssg_get_state: state,
            reflex_set_options: reflex,
            reflex_sleep: sleep,
            reflex_get_state: reflex_state,
            pcl_set_marker: marker,
        };
        assert!(FEATURES.set(stand_in).is_ok());
        HANDED.store(true, Release);
        PROXIED.store(true, Release);
        ON.store(true, Release);
        held(&GENERATION).on = true;
        host
    }

    #[test]
    fn what_streamline_still_reads_is_over_before_it_goes_off_and_its_images_are_let_go() {
        let name = "what_streamline_still_reads_is_over_before_it_goes_off_and_its_images_are_let_go";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        let host = generates();
        let fence = unsafe { host.device.CreateFence::<ID3D12Fence>(READ_UNTIL - 1, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        assert!(READS.set(Reads(fence)).is_ok());
        let mut trace = crate::presentation::framegen::trace::Frame::begin(1, [64, 64], 28, 0);
        after_present(true, &mut trace);
        assert_eq!(MODE.load(Relaxed), u32::MAX, "still on");
        let ends = std::thread::spawn(|| {
            std::thread::sleep(reads::AT_MOST / 2);
            unsafe { READS.get().expect("its fence").0.Signal(READ_UNTIL) }.expect("the end of its reads");
        });
        swap_chain_changing();
        assert_eq!((MODE.load(Relaxed), READ_WHEN_OFF.load(Relaxed)), (abi::DLSSG_OFF, READ_UNTIL));
        ends.join().expect("its reads ended");
    }

    #[test]
    fn what_streamline_reads_longer_than_the_wait_lives_until_it_has_ended() {
        let name = "what_streamline_reads_longer_than_the_wait_lives_until_it_has_ended";
        if !is_the_child() {
            return ["1", "0"].into_iter().for_each(|kept| in_a_process_with(module_path!(), name, true, &[(reads::LATE_SWITCH, kept)]));
        }
        let kept = std::env::var(reads::LATE_SWITCH).as_deref() != Ok("0");
        let host = generates();
        let fence = unsafe { host.device.CreateFence::<ID3D12Fence>(READ_UNTIL - 1, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        assert!(READS.set(Reads(fence)).is_ok());
        after_present(true, &mut crate::presentation::framegen::trace::Frame::begin(1, [64, 64], 28, 0));
        let picture: Arc<dyn Any + Send + Sync> = Arc::new([0u8; 64]);
        let read = Arc::downgrade(&picture);
        held(&GENERATION).kept.push_back(picture);
        swap_chain_changing();
        assert_eq!((MODE.load(Relaxed), READ_WHEN_OFF.load(Relaxed)), (abi::DLSSG_OFF, READ_UNTIL - 1), "off while it still reads");
        crate::host::settle_for_sync();
        assert!(held(&GENERATION).kept.is_empty());
        assert_eq!((read.upgrade().is_some(), held(&GENERATION).reads.still_go_on()), (kept, kept), "{}={kept}", reads::LATE_SWITCH);
        unsafe { READS.get().expect("its fence").0.Signal(READ_UNTIL) }.expect("the end of its reads");
        assert!(!held(&GENERATION).reads.still_go_on() && read.upgrade().is_none(), "let go once it has ended");
    }

    fn reads_on() -> std::sync::Weak<dyn Any + Send + Sync> {
        let host = generates();
        let fence = unsafe { host.device.CreateFence::<ID3D12Fence>(READ_UNTIL - 1, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        assert!(READS.set(Reads(fence)).is_ok());
        after_present(true, &mut crate::presentation::framegen::trace::Frame::begin(1, [64, 64], 28, 0));
        let picture: Arc<dyn Any + Send + Sync> = Arc::new([0u8; 64]);
        let read = Arc::downgrade(&picture);
        held(&GENERATION).kept.push_back(picture);
        read
    }

    fn ends() {
        unsafe { READS.get().expect("its fence").0.Signal(READ_UNTIL) }.expect("the end of its reads");
    }

    #[test]
    fn it_starts_again_once_it_reads_nothing_and_has_let_its_memory_go() {
        let name = "it_starts_again_once_it_reads_nothing_and_has_let_its_memory_go";
        if !is_the_child() {
            return ["1", "0"].into_iter().for_each(|kept| in_a_process_with(module_path!(), name, true, &[(reads::LATE_SWITCH, kept)]));
        }
        let waits = std::env::var(reads::LATE_SWITCH).as_deref() != Ok("0");
        let _read = reads_on();
        rearm::arm();
        let mut g = held(&GENERATION);
        let image = |g: &mut Generation| {
            let stays_off = g.rearms();
            if stays_off {
                rearms(FEATURES.get().expect("a stand-in"), g, [64; 2]);
            }
            (stays_off, g.on, g.retained)
        };
        assert_eq!(image(&mut g), (true, false, waits), "off, and its memory with it unless it still reads");
        assert_eq!([image(&mut g), image(&mut g)], [(waits, false, waits); 2], "not on again while it reads");
        ends();
        assert_eq!(image(&mut g), (waits, false, false), "its memory goes once it has ended");
        assert_eq!(image(&mut g), (false, false, false), "then it may start again");
    }

    #[test]
    fn given_up_it_lets_go_of_what_it_read_once_it_has_ended() {
        let name = "given_up_it_lets_go_of_what_it_read_once_it_has_ended";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        let read = reads_on();
        give_up(FEATURES.get().expect("a stand-in"), &mut held(&GENERATION), [64; 2], "a trial".to_owned(), None);
        assert!(!live());
        let kept = || {
            line();
            crate::host::settle_for_sync();
            (read.upgrade().is_some(), held(&GENERATION).kept.len())
        };
        assert_eq!(kept(), (true, 1), "it still reads");
        ends();
        assert_eq!(kept(), (false, 0));
    }

    #[test]
    fn a_list_sent_while_streamline_goes_off_does_not_wait_for_it() {
        static SENDS: AtomicBool = AtomicBool::new(false);
        static ENDED: AtomicU32 = AtomicU32::new(0);
        let name = "a_list_sent_while_streamline_goes_off_does_not_wait_for_it";
        if !is_the_child() {
            return in_a_process_with(module_path!(), name, true, &[("COROQ_MIDDLE_IMAGE", "1"), (middle::SWITCH, "1")]);
        }
        let host = generates();
        dlssfg::ask(1);
        assert!(settle_before_off() && crate::host::late() && follows_the_middle());
        std::thread::spawn(move || {
            host.a_title_list_begins_for_test(|| {
                SENDS.store(true, Release);
                while GENERATION.try_lock().is_ok() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            ENDED.fetch_add(1, Release);
        });
        std::thread::spawn(|| {
            while !SENDS.load(Acquire) {
                std::thread::sleep(Duration::from_millis(1));
            }
            swap_chain_changing();
            ENDED.fetch_add(1, Release);
        });
        let since = Instant::now();
        while ENDED.load(Acquire) < 2 {
            assert!(since.elapsed() < Duration::from_secs(20), "each waits for what the other holds");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(MODE.load(Relaxed), abi::DLSSG_OFF);
        assert!(!follows_the_middle() && generated_with_the_middle() == 0);
    }

    #[test]
    fn a_game_that_ends_while_streamline_generates_does_not_wait_for_itself() {
        let name = "a_game_that_ends_while_streamline_generates_does_not_wait_for_itself";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        generates();
        assert!(live() && settle_before_off() && crate::host::late());
        std::thread::spawn(|| -> () { crate::host::exit_with_gpu_idle(left) });
        let since = Instant::now();
        while !LEFT.load(Acquire) {
            assert!(since.elapsed() < Duration::from_secs(20), "the end of the game waits for itself");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(MODE.load(Relaxed), abi::DLSSG_OFF);
        assert!(!ON.load(Relaxed) && !held(&GENERATION).on);
    }
}
