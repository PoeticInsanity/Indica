// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::ffi::{CStr, OsString, c_void};
use std::fmt;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::SystemTime;

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS9, D3D12_FEATURE_DATA_D3D12_OPTIONS9, D3D12CreateDevice, ID3D12Device,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};
use windows::core::{HRESULT, Interface};
use windows_sys::Win32::Foundation::{GetLastError, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
};
use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::vendor_profile::INTEL;

const LIBRARY: &str = "igdext64.dll";

const DRIVER_MODULES: [&str; 4] = ["igd12", "igd10", "igc", "igdgmm"];

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    feature_level: u32,
    api: u32,
    revision: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.feature_level, self.api, self.revision)
    }
}

const CARD_WORDS_1: usize = 38;
const CARD_WORDS_2: usize = 40;

#[repr(C)]
#[allow(dead_code)]
struct Info<const CARD_WORDS: usize> {
    asked: Version,
    card: [u32; CARD_WORDS],
    driver_description: *const u16,
    driver_version: *const u16,
    driver_build: u32,
}

impl<const CARD_WORDS: usize> Info<CARD_WORDS> {
    fn asking(asked: Version) -> Self {
        Self {
            asked,
            card: [0; CARD_WORDS],
            driver_description: null(),
            driver_version: null(),
            driver_build: 0,
        }
    }

    fn driver(&self) -> String {
        let version = unsafe { wide_text(self.driver_version) };
        format!("driver {} build {}", version.as_deref().unwrap_or("unknown"), self.driver_build)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct AppVersion {
    major: u32,
    minor: u32,
    patch: u32,
    reserved: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct AppInfo {
    application: *const u16,
    application_version: AppVersion,
    engine: *const u16,
    engine_version: AppVersion,
}

#[repr(C)]
#[allow(dead_code)]
struct Feature {
    emulated_typed_atomics64: i32,
}

const _: () = assert!(size_of::<Version>() == 12);
const _: () = assert!(size_of::<Info<CARD_WORDS_1>>() == 192);
const _: () = assert!(std::mem::offset_of!(Info<CARD_WORDS_1>, driver_description) == 168);
const _: () = assert!(size_of::<Info<CARD_WORDS_2>>() == 200);
const _: () = assert!(std::mem::offset_of!(Info<CARD_WORDS_2>, driver_description) == 176);
const _: () = assert!(size_of::<AppInfo>() == 48);
const _: () = assert!(size_of::<Feature>() == 4);

type Export = unsafe extern "system" fn() -> isize;
type SupportedVersions =
    unsafe extern "system" fn(device: *const c_void, versions: *mut Version, count: *mut u32) -> HRESULT;
type CreateContext<const CARD_WORDS: usize> = unsafe extern "system" fn(
    device: *const c_void,
    context: *mut *mut c_void,
    info: *mut Info<CARD_WORDS>,
    app: *mut AppInfo,
) -> HRESULT;
type DestroyContext = unsafe extern "system" fn(context: *mut *mut c_void) -> HRESULT;
type SetFeatureSupport = unsafe extern "system" fn(context: *mut c_void, feature: *mut Feature) -> HRESULT;

struct Library {
    path: PathBuf,
    supported_versions: SupportedVersions,
    create_context_2: Option<CreateContext<CARD_WORDS_2>>,
    create_context_1: Option<CreateContext<CARD_WORDS_1>>,
    destroy_context: DestroyContext,
    set_feature_support: Option<SetFeatureSupport>,
}

struct Context {
    library: &'static Library,
    raw: *mut c_void,
    driver: String,
}

impl Drop for Context {
    fn drop(&mut self) {
        let _ = unsafe { (self.library.destroy_context)(&mut self.raw) };
    }
}

fn asked_of(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "1" | "on" | "true"))
}

pub(super) fn asked() -> bool {
    asked_of(std::env::var("COROQ_TYPED_ATOMIC64").ok().as_deref())
}

pub(crate) fn before_host_device(adapter: Option<&IDXGIAdapter1>) {
    if !asked() {
        return;
    }
    match emulate(adapter) {
        Ok(line) => tracing::info!(
            target: "coroq_gpu::host",
            "typed 64-bit atomics: {line} (COROQ_TYPED_ATOMIC64: off unless 1)"
        ),
        Err(why) => tracing::warn!(
            target: "coroq_gpu::host",
            "typed 64-bit atomics: Intel's emulation not asked for: {why} (COROQ_TYPED_ATOMIC64: off unless 1)"
        ),
    }
}

fn emulate(adapter: Option<&IDXGIAdapter1>) -> Result<String, String> {
    let default;
    let adapter = match adapter {
        Some(adapter) => adapter,
        None => {
            default = windows_default()?;
            &default
        }
    };
    let desc = unsafe { adapter.GetDesc1() }.map_err(|e| format!("the adapter gave no description ({e})"))?;
    if desc.VendorId != INTEL {
        return Ok(format!("not an Intel card ({:#06x}), nothing asked", desc.VendorId));
    }
    let mut device: Option<ID3D12Device> = None;
    unsafe { D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }
        .map_err(|e| format!("no device of its own on the card ({e})"))?;
    let device = device.ok_or("no device of its own on the card")?;
    if typed_atomics64(&device) {
        return Ok("the card has its own, nothing asked".to_owned());
    }
    let library = library()?;
    let set = library
        .set_feature_support
        .ok_or_else(|| format!("{} has no SetFeatureSupport", library.path.display()))?;
    let version = newest_version(library, &device)?;
    let context = Context::open(library, &device, version)?;
    let mut feature = Feature { emulated_typed_atomics64: 1 };
    let answer = unsafe { set(context.raw, &mut feature) };
    let made = format!("extension {version}, {}, {}", context.driver, library.path.display());
    drop(context);
    drop(device);
    if answer.is_err() {
        return Err(format!("the driver refused it ({answer}; {made})"));
    }
    Ok(format!("Intel's emulation asked for, for the devices made from now on ({answer}; {made})"))
}

fn windows_default() -> Result<IDXGIAdapter1, String> {
    unsafe { CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0)).and_then(|f| f.EnumAdapters1(0)) }
        .map_err(|e| format!("Windows' default adapter not found ({e})"))
}

pub(super) fn typed_atomics64(device: &ID3D12Device) -> bool {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS9::default();
    unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS9,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    }
    .is_ok_and(|()| options.AtomicInt64OnTypedResourceSupported.as_bool())
}

fn newest(versions: &[Version]) -> Option<Version> {
    versions.iter().copied().max()
}

fn newest_version(library: &Library, device: &ID3D12Device) -> Result<Version, String> {
    let mut count = 0u32;
    let answer = unsafe { (library.supported_versions)(device.as_raw(), null_mut(), &mut count) };
    if answer.is_err() || count == 0 {
        return Err(format!("the library lists no extension version ({answer})"));
    }
    let mut versions = vec![Version::default(); count as usize];
    let answer = unsafe { (library.supported_versions)(device.as_raw(), versions.as_mut_ptr(), &mut count) };
    if answer.is_err() {
        return Err(format!("the library lists no extension version ({answer})"));
    }
    versions.truncate(count as usize);
    newest(&versions).ok_or_else(|| "the library lists no extension version".to_owned())
}

impl Context {
    fn open(library: &'static Library, device: &ID3D12Device, version: Version) -> Result<Self, String> {
        let name = wide("Indica");
        let own = own_version();
        let mut app = AppInfo {
            application: name.as_ptr(),
            application_version: own,
            engine: name.as_ptr(),
            engine_version: own,
        };
        let mut refused = Vec::new();
        if let Some(create) = library.create_context_2 {
            let mut raw: *mut c_void = null_mut();
            let mut info = Info::<CARD_WORDS_2>::asking(version);
            let answer = unsafe { create(device.as_raw(), &mut raw, &mut info, &mut app) };
            if answer.is_ok() && !raw.is_null() {
                return Ok(Self { library, raw, driver: info.driver() });
            }
            refused.push(format!("second form {answer}"));
        }
        if let Some(create) = library.create_context_1 {
            let mut raw: *mut c_void = null_mut();
            let mut info = Info::<CARD_WORDS_1>::asking(version);
            let answer = unsafe { create(device.as_raw(), &mut raw, &mut info, &mut app) };
            if answer.is_ok() && !raw.is_null() {
                return Ok(Self { library, raw, driver: info.driver() });
            }
            refused.push(format!("first form {answer}"));
        }
        Err(format!("no extension context for version {version} ({})", refused.join(", ")))
    }
}

fn own_version() -> AppVersion {
    let part = |text: &str| -> u32 { text.parse().unwrap_or(0) };
    AppVersion {
        major: part(env!("CARGO_PKG_VERSION_MAJOR")),
        minor: part(env!("CARGO_PKG_VERSION_MINOR")),
        patch: part(env!("CARGO_PKG_VERSION_PATCH")),
        reserved: 0,
    }
}

fn library() -> Result<&'static Library, String> {
    static LOADED: OnceLock<Result<Library, String>> = OnceLock::new();
    LOADED.get_or_init(load_library).as_ref().map_err(String::clone)
}

fn load_library() -> Result<Library, String> {
    let candidates = candidates();
    let found = candidates.iter().find_map(|path| {
        let module = load_from(path);
        (!module.is_null()).then(|| (module, path.clone()))
    });
    let (module, path) = match found {
        Some(found) => found,
        None => {
            let module = unsafe {
                LoadLibraryExW(windows_sys::core::w!("igdext64.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32)
            };
            if module.is_null() {
                let error = unsafe { GetLastError() };
                return Err(format!(
                    "{LIBRARY} not found beside Intel's driver ({} places tried, then System32: Win32 error {error})",
                    candidates.len()
                ));
            }
            (module, module_path(module).unwrap_or_else(|| PathBuf::from(LIBRARY)))
        }
    };
    let library = unsafe {
        let missing = |name: &str| format!("{} has no {name}", path.display());
        Library {
            supported_versions: export(module, c"_INTC_D3D12_GetSupportedVersions")
                .ok_or_else(|| missing("GetSupportedVersions"))?,
            create_context_2: export(module, c"_INTC_D3D12_CreateDeviceExtensionContext2"),
            create_context_1: export(module, c"_INTC_D3D12_CreateDeviceExtensionContext1"),
            destroy_context: export(module, c"_INTC_DestroyDeviceExtensionContext")
                .ok_or_else(|| missing("DestroyDeviceExtensionContext"))?,
            set_feature_support: export(module, c"_INTC_D3D12_SetFeatureSupport"),
            path,
        }
    };
    if library.create_context_2.is_none() && library.create_context_1.is_none() {
        return Err(format!("{} has no CreateDeviceExtensionContext", library.path.display()));
    }
    Ok(library)
}

unsafe fn export<F: Copy>(module: HMODULE, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<Export>()) };
    let address: Export = unsafe { GetProcAddress(module, name.as_ptr().cast()) }?;
    Some(unsafe { std::mem::transmute_copy::<Export, F>(&address) })
}

fn load_from(path: &Path) -> HMODULE {
    let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe { LoadLibraryExW(wide_path.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) }
}

fn candidates() -> Vec<PathBuf> {
    let beside_driver = loaded_driver_folders()
        .into_iter()
        .map(|folder| folder.join(LIBRARY))
        .filter(|path| path.is_file());
    let mut out: Vec<PathBuf> = Vec::new();
    for path in beside_driver.chain(driver_store()) {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

fn driver_rank(file_name: &str) -> Option<usize> {
    let name = file_name.to_ascii_lowercase();
    DRIVER_MODULES.iter().position(|prefix| name.starts_with(prefix))
}

fn loaded_driver_folders() -> Vec<PathBuf> {
    let mut modules: Vec<HMODULE> = vec![null_mut(); 1024];
    let mut needed = 0u32;
    let listed = unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            size_of_val(modules.as_slice()) as u32,
            &mut needed,
        )
    } != 0;
    if !listed {
        return Vec::new();
    }
    modules.truncate(needed as usize / size_of::<HMODULE>());
    let mut found: Vec<(usize, PathBuf)> = modules
        .iter()
        .filter_map(|&module| {
            let path = module_path(module)?;
            let rank = driver_rank(path.file_name()?.to_str()?)?;
            Some((rank, path.parent()?.to_path_buf()))
        })
        .collect();
    found.sort_by_key(|&(rank, _)| rank);
    let mut folders: Vec<PathBuf> = Vec::new();
    for (_, folder) in found {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

fn driver_store() -> Vec<PathBuf> {
    let Some(root) = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("WINDIR")) else {
        return Vec::new();
    };
    let repository = Path::new(&root).join(r"System32\DriverStore\FileRepository");
    let Ok(entries) = std::fs::read_dir(&repository) else {
        return Vec::new();
    };
    let mut found: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase().starts_with("iigd"))
        .filter_map(|entry| {
            let path = entry.path().join(LIBRARY);
            let meta = std::fs::metadata(&path).ok().filter(std::fs::Metadata::is_file)?;
            Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), path))
        })
        .collect();
    found.sort_by_key(|&(modified, _)| Reverse(modified));
    found.into_iter().map(|(_, path)| path).collect()
}

fn module_path(module: HMODULE) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    (len > 0 && len < buffer.len()).then(|| PathBuf::from(OsString::from_wide(&buffer[..len])))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

unsafe fn wide_text(text: *const u16) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let len = (0..256).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_is_off_unless_asked() {
        assert!(asked_of(Some("1")));
        assert!(asked_of(Some(" on ")));
        assert!(asked_of(Some("true")));
        assert!(!asked_of(Some("0")));
        assert!(!asked_of(Some("")));
        assert!(!asked_of(None));
    }

    #[test]
    fn newest_version_is_taken() {
        let v = |feature_level, api, revision| Version { feature_level, api, revision };
        assert_eq!(newest(&[v(1, 0, 0), v(1, 2, 0), v(1, 1, 9)]), Some(v(1, 2, 0)));
        assert_eq!(newest(&[v(1, 2, 0), v(1, 2, 3)]), Some(v(1, 2, 3)));
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn driver_modules_rank_d3d12_first() {
        assert_eq!(driver_rank("igd12umd64.dll"), Some(0));
        assert_eq!(driver_rank("IGD12UM64XEL.DLL"), Some(0));
        assert_eq!(driver_rank("igd10iumd64.dll"), Some(1));
        assert_eq!(driver_rank("igc64.dll"), Some(2));
        assert_eq!(driver_rank("igdgmm64.dll"), Some(3));
        assert_eq!(driver_rank("kernel32.dll"), None);
    }
}
