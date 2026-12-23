// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::unlock::{self, Way};
use super::{Duration, Host, Instant, Map, Once, OnceLock, succeeded};
use crate::presentation::upscale::dlss::{CreateFeature, DestroyParams, EvaluateFeature, Ngx, ReleaseFeature, lock, ngx};
use crate::presentation::upscale::ngx_lock::{lock_to_make, release};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;
use windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_DESC1;
use windows::core::Interface;

const RUNTIME: &str = "nvngx_dlssnr.dll";
const SIGNER: &str = "NVIDIA Corporation";
pub(super) const INVALID: &str = "Invalid NVIDIA signature on nvngx_dlssnr.dll";
pub(super) const MISSING: &str = "NVIDIA's signed nvngx_dlssnr.dll was not found";
const NO_NGX: &str = "NVIDIA NGX is not ready: DLSS itself is not available";
const NOT_LOCAL: &str = "Use absolute local NGX model folders without redirects";
const UNVERIFIED: &str = "Cannot verify all local copies of nvngx_dlssnr.dll";
const NOT_OFFERED: &str = "NGX did not offer DLSS 5. Check driver and runtime";
const NOT_STARTED: &str = "NGX could not start DLSS 5. See the local log";
pub(super) const NOT_ON_CARD: &str = "NGX does not offer DLSS 5 on this card";

pub(super) const UPDATE: &str = "Update the NVIDIA driver to 610.88 or newer";
pub(super) const OUT_OF_DATE: u32 = 0xBAD0_000C;
const NOT_SUPPORTED: u32 = 0xBAD0_0001;
const MIN_DRIVER: u32 = 61088;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    Legacy,
    Blackwell,
}

fn workstation_card(model: &[&str]) -> Option<Card> {
    match model {
        ["PRO", "6000", "BLACKWELL", "WORKSTATION", "EDITION"]
        | [
            "PRO",
            "6000",
            "BLACKWELL",
            "MAX-Q",
            "WORKSTATION",
            "EDITION",
        ]
        | ["PRO", "4000", "BLACKWELL", "SFF", "EDITION"] => return Some(Card::Blackwell),
        _ => {}
    }
    let model = match model {
        [base @ .., "LAPTOP" | "MOBILE", "GPU"] | [base @ .., "LAPTOP" | "MOBILE"] => base,
        _ => model,
    };
    match model {
        [
            "A400" | "A500" | "A1000" | "A2000" | "A3000" | "A4000" | "A4500" | "A5000" | "A5500"
            | "A6000",
        ]
        | ["A1000", "6GB"]
        | ["A2000", "8GB" | "12GB"]
        | ["A3000", "12GB"] => Some(Card::Legacy),
        [
            "500" | "1000" | "2000" | "3000" | "3500" | "4000" | "4500" | "5000" | "5880" | "6000",
            "ADA",
            tail @ ..,
        ]
        | ["4000", "SFF", "ADA", tail @ ..]
            if matches!(tail, [] | ["GENERATION"]) =>
        {
            Some(Card::Legacy)
        }
        ["PRO", "5000", "48GB" | "72GB", "BLACKWELL"] | ["PRO", "5000", "48GB" | "72GB", "BLACKWELL", "GENERATION"] => {
            Some(Card::Blackwell)
        }
        ["PRO", number, "BLACKWELL"] | ["PRO", number, "BLACKWELL", "GENERATION"] => matches!(
            *number,
            "500" | "1000" | "2000" | "3000" | "4000" | "4500" | "5000" | "6000"
        )
        .then_some(Card::Blackwell),
        _ => None,
    }
}

fn card(vendor: u32, wine: bool, name: &str) -> Option<Card> {
    if vendor != 0x10de || wine {
        return None;
    }
    let name = name.to_ascii_uppercase();
    let mut parts = name.trim_end_matches('\0').split_ascii_whitespace();
    let mut workstation = parts.clone();
    let first = workstation.next()?;
    if first == "RTX" || (first == "NVIDIA" && workstation.next() == Some("RTX")) {
        return workstation_card(&workstation.collect::<Vec<_>>());
    }
    if !parts.any(|word| word == "GEFORCE") || parts.next() != Some("RTX") {
        return None;
    }
    let model = parts.next()?;
    let digits = model
        .strip_suffix("TI")
        .or_else(|| model.strip_suffix('D'))
        .unwrap_or(model);
    match digits.as_bytes() {
        [b'2'..=b'4', b'0', b'1'..=b'9', b'0'..=b'9'] => Some(Card::Legacy),
        [b'5', b'0', b'1'..=b'9', b'0'..=b'9'] => Some(Card::Blackwell),
        _ => None,
    }
}

fn on_wine() -> bool {
    unsafe { crate::platform::proc_address("ntdll.dll", c"wine_get_version") }.is_some()
}

fn drive_letter(path: &Path) -> Option<u8> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some(drive),
        _ => None,
    }
}

fn local(path: &Path) -> bool {
    let Some(drive) = drive_letter(path) else {
        return false;
    };
    if !path.has_root()
        || !path.components().skip(2).all(
            |c| matches!(c, Component::Normal(name) if !name.as_encoded_bytes().contains(&b':')),
        )
    {
        return false;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryDosDeviceW(name: *const u16, target: *mut u16, len: u32) -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let name = [u16::from(drive), b':' as u16, 0];
    let mut target = [0u16; 1024];
    let n = unsafe { QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    let first = target[..n as usize]
        .split(|&c| c == 0)
        .next()
        .unwrap_or_default();
    let device = String::from_utf16_lossy(first);
    if !device
        .strip_prefix(r"\Device\")
        .is_some_and(|s| !s.is_empty() && !s.contains('\\'))
    {
        return false;
    }
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

pub(super) struct LocalCopy {
    _parents: Vec<File>,
    model: File,
}

fn check_component(
    attributes: u32,
    is_directory: bool,
    directory: bool,
) -> Result<(), &'static str> {
    const REPARSE_POINT: u32 = 0x400;
    if attributes & REPARSE_POINT != 0 || is_directory != directory {
        return Err(NOT_LOCAL);
    }
    Ok(())
}

fn check_handle(file: &File, directory: bool) -> Result<(), &'static str> {
    let metadata = file.metadata().map_err(|_| UNVERIFIED)?;
    check_component(metadata.file_attributes(), metadata.is_dir(), directory)
}

fn open_component(path: &Path, directory: bool) -> Result<Option<File>, &'static str> {
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const SHARE_READ: u32 = 1;
    const SHARE_WRITE: u32 = 2;
    const LIST_AND_READ_ATTRIBUTES: u32 = 0x81;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(SHARE_READ)
        .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS);
    if directory {
        options.access_mode(LIST_AND_READ_ATTRIBUTES).share_mode(SHARE_READ | SHARE_WRITE);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(UNVERIFIED),
    };
    check_handle(&file, directory)?;
    Ok(Some(file))
}

fn open_model(path: &Path, parents: &[File]) -> Result<Option<File>, &'static str> {
    let model = open_component(path, false)?;
    if model.is_some() {
        parents.iter().try_for_each(|parent| check_handle(parent, true))?;
    }
    Ok(model)
}

fn resolved_path(file: &File) -> Result<PathBuf, &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFinalPathNameByHandleW(file: RawHandle, path: *mut u16, len: u32, flags: u32) -> u32;
    }
    let mut path = vec![0u16; 32768];
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            0,
        )
    } as usize;
    if n == 0 || n >= path.len() {
        return Err(UNVERIFIED);
    }
    Ok(std::ffi::OsString::from_wide(&path[..n]).into())
}

fn file_id(file: &File) -> Result<[u64; 3], &'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: RawHandle,
            class: i32,
            data: *mut u8,
            size: u32,
        ) -> i32;
    }
    let mut id = [0u64; 3];
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            id.as_mut_ptr().cast(),
            size_of_val(&id) as u32,
        )
    };
    (ok != 0).then_some(id).ok_or(UNVERIFIED)
}

fn same_location(path: &Path, resolved: &Path) -> bool {
    let name = |c: Component<'_>| c.as_os_str().to_ascii_lowercase();
    local(resolved)
        && drive_letter(resolved) == drive_letter(path)
        && resolved
            .components()
            .skip(2)
            .map(name)
            .eq(path.components().skip(2).map(name))
}

fn local_copy(dir: &Path) -> Result<Option<LocalCopy>, &'static str> {
    if !local(dir) {
        return Err(NOT_LOCAL);
    }
    let mut parents = Vec::new();
    for parent in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let Some(handle) = open_component(parent, true)? else {
            return Ok(None);
        };
        parents.push(handle);
    }
    let path = dir.join(RUNTIME);
    let Some(model) = open_model(&path, &parents)? else {
        return Ok(None);
    };
    if !same_location(&path, &resolved_path(&model)?) {
        return Err(NOT_LOCAL);
    }
    Ok(Some(LocalCopy {
        _parents: parents,
        model,
    }))
}

fn signed_by_nvidia(path: &Path, held: &File) -> bool {
    let signer = crate::presentation::framegen::streamline::authenticode_signer(path, Some(held.as_raw_handle()));
    matches!(signer, Ok(Some(name)) if name == SIGNER)
}

pub(super) fn verify_copy(dir: &Path) -> Result<Option<LocalCopy>, &'static str> {
    let Some(copy) = local_copy(dir)? else {
        return Ok(None);
    };
    let path = dir.join(RUNTIME);
    if !signed_by_nvidia(&path, &copy.model) {
        return Err(INVALID);
    }
    copy.recheck(&path)?;
    Ok(Some(copy))
}

impl LocalCopy {
    fn recheck(&self, path: &Path) -> Result<(), &'static str> {
        let verified = open_component(path, false)?.ok_or(UNVERIFIED)?;
        if file_id(&verified)? != file_id(&self.model)? {
            return Err(UNVERIFIED);
        }
        Ok(())
    }
}

fn driver_version() -> Option<u32> {
    const INITIALIZE: u32 = 0x0150_E828;
    const DRIVER_AND_BRANCH_VERSION: u32 = 0x2926_AAAD;
    type Query = unsafe extern "C" fn(u32) -> *mut c_void;
    let query: Query = unsafe {
        std::mem::transmute::<*const c_void, Query>(crate::platform::proc_address("nvapi64.dll", c"nvapi_QueryInterface")?)
    };
    let (initialize, version_of) = unsafe { (query(INITIALIZE), query(DRIVER_AND_BRANCH_VERSION)) };
    if initialize.is_null() || version_of.is_null() {
        return None;
    }
    if unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(initialize)() } != 0 {
        return None;
    }
    let mut version = 0;
    let mut branch = [0u8; 64];
    let get = unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u32, *mut u8) -> i32>(version_of) };
    let status = unsafe { get(&mut version, branch.as_mut_ptr()) };
    (status == 0 && version != 0).then_some(version)
}

#[derive(Default, Clone, Copy)]
struct Capabilities {
    available: Option<i32>,
    needs_driver: Option<i32>,
    init_result: Option<u32>,
    callback: Option<usize>,
}

impl Capabilities {
    fn needs_update(self) -> bool {
        self.needs_driver.is_some_and(|v| v != 0) || self.init_result == Some(OUT_OF_DATE)
    }

    fn failed_to_start(self) -> bool {
        self.init_result.is_some_and(|v| v != 0 && v != NOT_SUPPORTED && !succeeded(v))
    }
}

fn select(
    card: Card,
    signed: bool,
    driver: Option<u32>,
    caps: Capabilities,
) -> Result<(), &'static str> {
    if driver.is_some_and(|v| v < MIN_DRIVER) || caps.needs_update() {
        return Err(UPDATE);
    }
    if !signed {
        return Err(MISSING);
    }
    if caps.available == Some(1) {
        return Ok(());
    }
    Err(match card {
        Card::Legacy => NOT_ON_CARD,
        Card::Blackwell if caps.failed_to_start() => NOT_STARTED,
        Card::Blackwell => NOT_OFFERED,
    })
}

struct Parameters {
    map: Map,
    destroy: DestroyParams,
}

unsafe impl Send for Parameters {}
unsafe impl Sync for Parameters {}

impl Parameters {
    fn new(ngx: &Ngx) -> Result<Self, &'static str> {
        let _held = lock();
        let mut params = std::ptr::null_mut();
        let result = unsafe { (ngx.capability)(&mut params) };
        if result == OUT_OF_DATE {
            return Err(UPDATE);
        }
        if !succeeded(result) || params.is_null() {
            return Err("NGX capability query failed");
        }
        Ok(Self {
            map: Map {
                params,
                layout: ngx.layout,
            },
            destroy: ngx.destroy,
        })
    }

    fn probe(&self) -> Capabilities {
        let _held = lock();
        Capabilities {
            available: self.map.get_i32(c"DLSSNR.Available"),
            needs_driver: self.map.get_i32(c"DLSSNR.NeedsUpdatedDriver"),
            init_result: self
                .map
                .get_i32(c"DLSSNR.FeatureInitResult")
                .map(|v| v as u32),
            callback: self.map.get_pointer(c"DLSSNRGetStatsCallback"),
        }
    }
}

impl Drop for Parameters {
    fn drop(&mut self) {
        let (destroy, params) = (self.destroy, self.map.params as usize);
        release(move || unsafe {
            destroy(params as _);
        });
    }
}

struct Selection {
    _signed: Vec<LocalCopy>,
    ngx: &'static Ngx,
}

fn folders<'a>(program: &'a Path, searched: &'a [String]) -> Vec<&'a Path> {
    let mut dirs: Vec<&Path> = vec![program];
    for dir in searched.iter().map(Path::new) {
        let seen = dirs.iter().any(|d| d.as_os_str().eq_ignore_ascii_case(dir.as_os_str()));
        if !seen {
            dirs.push(dir);
        }
    }
    dirs
}

fn signed_copies<T>(
    program: &Path,
    searched: &[String],
    mut verify: impl FnMut(&Path) -> Result<Option<T>, &'static str>,
) -> Result<Vec<T>, &'static str> {
    let mut copies = Vec::new();
    for dir in folders(program, searched) {
        if let Some(copy) = verify(dir)? {
            copies.push(copy);
        }
    }
    Ok(copies)
}

fn discover(adapter: &DXGI_ADAPTER_DESC1) -> Result<Selection, &'static str> {
    look(adapter).inspect_err(|why| unlock::leave(why))
}

fn look(adapter: &DXGI_ADAPTER_DESC1) -> Result<Selection, &'static str> {
    let card = card(
        adapter.VendorId,
        on_wine(),
        &String::from_utf16_lossy(&adapter.Description),
    )
    .ok_or("Requires an eligible NVIDIA RTX GPU on native Windows")?;
    let way = unlock::way();
    if way == Way::Closed {
        return Err(unlock::closed_reason());
    }
    let card = if way == Way::Native { card } else { Card::Legacy };
    let ngx = ngx().ok_or(NO_NGX)?;
    let exe = std::env::current_exe().map_err(|_| "Cannot locate the program folder")?;
    let program = exe.parent().ok_or("Cannot locate the program folder")?;
    let copies = signed_copies(program, &ngx.searched, verify_copy)?;
    let driver = driver_version();
    if driver.is_some_and(|v| v < MIN_DRIVER) {
        return Err(UPDATE);
    }
    let caps = Parameters::new(ngx)?.probe();
    tracing::info!(
        ?card,
        ?driver,
        copies = copies.len(),
        available = ?caps.available,
        needs_driver = ?caps.needs_driver,
        init_result = ?caps.init_result.map(|said| format!("{said:#x}")),
        "DLSS 5 neural rendering: signed copies of NVIDIA's model found and what NGX says of the feature"
    );
    unlock::settle(select(card, !copies.is_empty(), driver, caps), caps.callback)?;
    Ok(Selection {
        _signed: copies,
        ngx,
    })
}

static CHECK: OnceLock<Result<Selection, &'static str>> = OnceLock::new();

#[cfg(test)]
pub(crate) fn offered_for_test(ngx: &'static Ngx) {
    let _ = CHECK.set(Ok(Selection { _signed: Vec::new(), ngx }));
}

pub(super) fn check(host: &Host) -> Option<Result<(), &'static str>> {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let Some(adapter) = host.nr_adapter() else {
            let _ = CHECK.set(Err("Cannot identify the selected GPU"));
            return;
        };
        let look = move || {
            let _ = CHECK.set(discover(&adapter));
        };
        if let Err(e) = std::thread::Builder::new().name("coroq-nr-check".into()).spawn(look) {
            tracing::warn!("DLSS 5 neural rendering: checked on the presenting thread ({e})");
            look();
        }
    });
    CHECK.get().map(|found| found.as_ref().map(|_| ()).map_err(|e| *e))
}

pub(super) fn checked() -> Option<bool> {
    CHECK.get().map(Result::is_ok)
}

#[derive(Clone, Copy)]
struct Calls {
    create: CreateFeature,
    evaluate: EvaluateFeature,
    release: ReleaseFeature,
}

pub(super) struct Feature {
    params: Parameters,
    calls: Calls,
    handle: usize,
}

impl Feature {
    pub(super) fn prepare(configure: impl FnOnce(&Map)) -> Result<Self, &'static str> {
        let ngx = CHECK.get().and_then(|found| found.as_ref().ok()).ok_or(NO_NGX)?.ngx;
        let params = Parameters::new(ngx)?;
        if params.probe().needs_update() {
            return Err(UPDATE);
        }
        let _held = lock();
        configure(&params.map);
        Ok(Self {
            params,
            calls: Calls {
                create: ngx.create,
                evaluate: ngx.evaluate,
                release: ngx.release,
            },
            handle: 0,
        })
    }

    pub(super) fn create(&mut self, list: &ID3D12GraphicsCommandList, settle: impl FnOnce()) -> (u32, Duration) {
        let _making = lock_to_make(settle);
        let began = Instant::now();
        let mut handle = std::ptr::null_mut();
        let result = unsafe {
            (self.calls.create)(
                list.as_raw(),
                super::feature_id(),
                self.params.map.params,
                &mut handle,
            )
        };
        self.handle = handle as usize;
        let took = began.elapsed();
        unlock::created();
        (result, took)
    }

    pub(super) fn created(&self) -> bool {
        self.handle != 0
    }

    pub(super) fn evaluate(
        &self,
        list: &ID3D12GraphicsCommandList,
        configure: impl FnOnce(&Map),
    ) -> u32 {
        let _held = lock();
        configure(&self.params.map);
        unsafe {
            (self.calls.evaluate)(
                list.as_raw(),
                self.handle as *const c_void,
                self.params.map.params,
                std::ptr::null(),
            )
        }
    }
}

impl Drop for Feature {
    fn drop(&mut self) {
        if self.handle == 0 {
            return;
        }
        let (let_go, handle) = (self.calls.release, self.handle);
        release(move || {
            let result = unsafe { let_go(handle as _) };
            if !succeeded(result) {
                tracing::warn!(result, "DLSS 5 neural rendering: feature release failed");
            }
        });
    }
}

#[cfg(test)]
pub(super) mod stand_in {
    use super::*;
    use crate::presentation::upscale::dlss::{LAYOUTS, Params};
    use std::cell::RefCell;

    thread_local! {
        static EVENTS: RefCell<Vec<(&'static str, usize)>> = const { RefCell::new(Vec::new()) };
    }

    fn event(name: &'static str, id: usize) -> u32 {
        EVENTS.with_borrow_mut(|events| events.push((name, id)));
        1
    }

    unsafe extern "C" fn create(_: *mut c_void, _: i32, _: *mut Params, _: *mut *mut c_void) -> u32 {
        1
    }

    unsafe extern "C" fn evaluate(_: *mut c_void, _: *const c_void, _: *const Params, _: *const c_void) -> u32 {
        1
    }

    unsafe extern "C" fn release(handle: *mut c_void) -> u32 {
        event("release", handle as usize)
    }

    unsafe extern "C" fn destroy(map: *mut Params) -> u32 {
        event("destroy", map as usize - 100)
    }

    pub(in super::super) fn feature(id: usize) -> Feature {
        let map = Map { params: (100 + id) as _, layout: LAYOUTS[0] };
        Feature { params: Parameters { map, destroy }, calls: Calls { create, evaluate, release }, handle: id }
    }

    pub(super) fn events() -> Vec<(&'static str, usize)> {
        EVENTS.take()
    }

    pub(in super::super) fn released() -> Vec<usize> {
        events().into_iter().filter(|(name, _)| *name == "release").map(|(_, id)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::stand_in::{events, feature};
    use super::*;

    #[test]
    fn retired_features_release_their_handle_and_then_their_map() {
        let mut retiring = vec![
            (1, feature(1)),
            (2, feature(2)),
            (3, feature(0)),
            (4, feature(4)),
        ];
        assert_eq!(events(), []);
        retiring.retain(|(fence, _)| *fence > 2);
        assert_eq!(events(), [("release", 1), ("destroy", 1), ("release", 2), ("destroy", 2)]);
        drop(retiring);
        assert_eq!(events(), [("destroy", 0), ("release", 4), ("destroy", 4)]);
    }

    #[test]
    fn redirected_directories_and_models_are_rejected() {
        assert_eq!(check_component(0x410, true, true), Err(NOT_LOCAL));
        assert_eq!(check_component(0x420, false, false), Err(NOT_LOCAL));
        assert_eq!(check_component(0x10, true, false), Err(NOT_LOCAL));
        assert_eq!(check_component(0x20, false, true), Err(NOT_LOCAL));
        assert_eq!(check_component(0x10, true, true), Ok(()));
        assert_eq!(check_component(0x20, false, false), Ok(()));
    }

    #[test]
    fn only_native_rtx_candidates_reach_the_ngx_probe() {
        for name in [
            "NVIDIA GeForce RTX 2050 Laptop GPU",
            "GeForce RTX 2080Ti",
            "nvidia geforce rtx 3060",
            "GeForce RTX 3070 Ti Laptop GPU",
            "NVIDIA GeForce RTX 4080 SUPER",
            "NVIDIA GeForce RTX 4090D",
            "NVIDIA GeForce RTX 5090 Laptop GPU",
            "GeForce RTX 5070 Ti",
            "NVIDIA GeForce RTX 5080\0",
        ] {
            assert!(card(0x10de, false, name).is_some());
            assert!(card(0x10de, true, name).is_none());
            assert!(card(0x1002, false, name).is_none());
            assert!(card(0x8086, false, name).is_none());
        }
        for name in [
            "NVIDIA GeForce GTX 1080 Ti",
            "GeForce GTX 1660 SUPER",
            "GeForce GTX 2080",
            "GeForce RTX 1090",
            "GeForce RTX 2000",
            "GeForce RTX 6090",
            "GeForce RTX 4090fake",
            "GeForce RTX 5000",
            "GeForce RTX 50900",
            "RTX 5000",
            "RTX 4000 SFF",
            "GeForce RTX 5000 Ada",
            "NVIDIA Quadro RTX 5000",
            "NVIDIA XRTX A4500",
            "RTX A4500fake",
            "RTX A45000",
            "RTX A9999",
            "RTX A4500 Laptop GPU extra",
            "RTX A4500 Blackwell",
            "RTX 5000 SFF Ada Generation",
            "RTX 5000 AdaFake",
            "RTX 5000 Ada GenerationX",
            "RTX 9000 Ada Generation",
            "RTX PRO 6000",
            "RTX PRO 6000 Ada Generation",
            "RTX PRO 6000 BlackwellFake",
            "RTX PRO 6000 Blackwell Server Edition",
            "RTX PRO 6000 Blackwell Workstation Edition Laptop GPU",
            "RTX PRO 60000 Blackwell",
            "RTX PRO 7000 Blackwell",
            "RTX PRO 5000 72 GB Blackwell",
            "RTX PRO 5000 96GB Blackwell",
            "RTX PRO 4000 72GB Blackwell",
            "RTX 5000 Blackwell",
            "",
        ] {
            assert_eq!(card(0x10de, false, name), None, "{name}");
        }
    }

    #[test]
    fn workstation_models_require_native_nvidia_and_identify_the_architecture() {
        let legacy = [
            "RTX A400",
            "RTX A500 Laptop GPU",
            "RTX A1000 6GB Laptop GPU",
            "RTX A2000",
            "RTX A2000 8GB Laptop GPU",
            "RTX A2000 12GB",
            "RTX A3000 12GB Laptop GPU",
            "RTX A4000 Mobile",
            "NVIDIA RTX A4500",
            "  nViDia  rTx\ta4500 Laptop GPU\0\0",
            "RTX A5000",
            "RTX A5500 Mobile GPU",
            "RTX A6000",
            "RTX 500 Ada Generation Laptop GPU",
            "RTX 1000 Ada Generation Laptop GPU",
            "RTX 2000 Ada Generation",
            "RTX 3000 Ada Generation Laptop GPU",
            "RTX 3500 Ada Laptop GPU",
            "NVIDIA RTX 4000 Ada Generation",
            "RTX 4000 SFF Ada Generation",
            "RTX 4500 Ada Generation",
            "RTX 5000 Ada",
            "RTX 5880 Ada Generation",
            "RTX 6000 ADA GENERATION",
        ];
        let blackwell = [
            "RTX PRO 500 Blackwell Generation Laptop GPU",
            "NVIDIA RTX PRO 5000 48GB Blackwell",
            "NVIDIA RTX PRO 5000 72GB Blackwell",
            "RTX PRO 1000 Blackwell Mobile",
            "RTX PRO 2000 Blackwell",
            "RTX PRO 3000 Blackwell Laptop GPU",
            "RTX PRO 4000 Blackwell SFF Edition",
            "RTX PRO 4500 Blackwell",
            " nvidia RTX pro  5000 Blackwell Generation Laptop GPU ",
            "NVIDIA RTX PRO 6000 Blackwell Workstation Edition",
            "RTX PRO 6000 Blackwell Max-Q Workstation Edition",
        ];
        for (names, expected) in [
            (&legacy[..], Card::Legacy),
            (&blackwell[..], Card::Blackwell),
        ] {
            for name in names {
                assert_eq!(card(0x10de, false, name), Some(expected), "{name}");
                assert_eq!(card(0x10de, true, name), None, "{name}");
                assert_eq!(card(0x1002, false, name), None, "{name}");
                assert_eq!(card(0x8086, false, name), None, "{name}");
            }
        }
    }

    #[test]
    fn signed_discovery_uses_only_ngx_search_paths_and_checks_every_copy() {
        let program = Path::new(r"F:\program");
        let model = r"F:\custom\models";
        let mut searched = Vec::new();
        let copies = signed_copies(program, &[], |dir| {
            searched.push(dir.to_owned());
            Ok((dir == program).then_some(()))
        })
        .unwrap();
        assert_eq!(searched, [program]);
        assert_eq!(copies.len(), 1);
        let ready = Capabilities {
            available: Some(1),
            ..Default::default()
        };
        assert_eq!(
            select(Card::Blackwell, !copies.is_empty(), Some(MIN_DRIVER), ready),
            Ok(())
        );

        let searched = [model.to_owned(), r"f:\PROGRAM".to_owned()];
        let copies = signed_copies(program, &searched, |dir| Ok(Some(dir.to_owned()))).unwrap();
        assert_eq!(copies, [program, Path::new(model)]);
        assert_eq!(
            signed_copies(program, &searched, |dir| {
                if dir == Path::new(model) {
                    Err(INVALID)
                } else {
                    Ok(Some(()))
                }
            }),
            Err(INVALID)
        );
        let none = signed_copies(program, &searched, |_| Ok(None::<()>)).unwrap();
        assert_eq!(
            select(Card::Blackwell, !none.is_empty(), Some(MIN_DRIVER), ready),
            Err(MISSING)
        );
    }

    #[test]
    fn only_the_signed_model_through_ngx_is_ever_selected() {
        let ready = Capabilities {
            available: Some(1),
            ..Default::default()
        };
        for (name, expected) in [
            ("GeForce RTX 2080", Card::Legacy),
            ("GeForce RTX 3070", Card::Legacy),
            ("GeForce RTX 4090", Card::Legacy),
            ("GeForce RTX 5090", Card::Blackwell),
            ("NVIDIA RTX A4500", Card::Legacy),
            ("RTX 5000 Ada Generation", Card::Legacy),
            (
                "RTX PRO 6000 Blackwell Workstation Edition",
                Card::Blackwell,
            ),
            (
                "RTX PRO 5000 Blackwell Generation Laptop GPU",
                Card::Blackwell,
            ),
        ] {
            let adapter = card(0x10de, false, name).unwrap();
            assert_eq!(adapter, expected, "{name}");
            for driver in [Some(MIN_DRIVER), Some(61664), None] {
                assert_eq!(select(adapter, false, driver, ready), Err(MISSING), "{name}");
            }
            assert_eq!(select(adapter, true, Some(61664), ready), Ok(()));
            assert_eq!(
                select(adapter, true, None, ready),
                Ok(()),
                "a driver NVAPI did not number is NGX's to judge"
            );
            let unsupported = Capabilities {
                available: Some(0),
                init_result: Some(NOT_SUPPORTED),
                ..Default::default()
            };
            for caps in [Capabilities::default(), unsupported] {
                assert_eq!(select(adapter, false, Some(61088), caps), Err(MISSING), "{name}");
                assert_eq!(
                    select(adapter, true, Some(61088), caps),
                    Err(match expected {
                        Card::Legacy => NOT_ON_CARD,
                        Card::Blackwell => NOT_OFFERED,
                    }),
                    "{name}: a signed model NGX does not offer is not run another way"
                );
            }
        }
    }

    #[test]
    fn a_feature_ngx_could_not_start_is_told_from_one_it_does_not_offer() {
        let answers = |result| Capabilities { available: Some(0), init_result: Some(result), ..Default::default() };
        for (result, why) in [
            (0xBAD0_000B, NOT_STARTED),
            (0xBAD0_0002, NOT_STARTED),
            (NOT_SUPPORTED, NOT_OFFERED),
            (1, NOT_OFFERED),
            (0, NOT_OFFERED),
            (OUT_OF_DATE, UPDATE),
        ] {
            assert_eq!(select(Card::Blackwell, true, None, answers(result)), Err(why), "{result:#x}");
        }
        assert_eq!(select(Card::Legacy, true, None, answers(0xBAD0_000B)), Err(NOT_ON_CARD));
        assert_eq!(select(Card::Blackwell, false, None, answers(0xBAD0_000B)), Err(MISSING));
    }

    #[test]
    fn old_drivers_are_refused_before_anything_else() {
        for adapter in [Card::Legacy, Card::Blackwell] {
            for signed in [false, true] {
                for available in [Some(1), Some(0), None] {
                    let caps = Capabilities {
                        available,
                        ..Default::default()
                    };
                    for version in [57688, 61087] {
                        assert_eq!(select(adapter, signed, Some(version), caps), Err(UPDATE));
                    }
                    for driver in [None, Some(62147)] {
                        assert_eq!(
                            select(
                                adapter,
                                signed,
                                driver,
                                Capabilities {
                                    needs_driver: Some(1),
                                    ..caps
                                }
                            ),
                            Err(UPDATE)
                        );
                        assert_eq!(
                            select(
                                adapter,
                                signed,
                                driver,
                                Capabilities {
                                    init_result: Some(OUT_OF_DATE),
                                    ..caps
                                }
                            ),
                            Err(UPDATE)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_reason_fits_the_status_row() {
        for why in [
            INVALID,
            MISSING,
            NO_NGX,
            NOT_LOCAL,
            UNVERIFIED,
            NOT_OFFERED,
            NOT_STARTED,
            NOT_ON_CARD,
            UPDATE,
            "Cannot identify the selected GPU",
            "Requires an eligible NVIDIA RTX GPU on native Windows",
            "Cannot locate the program folder",
            "NGX capability query failed",
        ]
        .into_iter()
        .chain(unlock::REASONS)
        {
            let status = super::super::failure_status(why);
            assert!(status.starts_with(why) && status.chars().count() <= 74, "{status}");
        }
    }

    #[test]
    fn reject_nonlocal_folders() {
        assert!(!local(Path::new(r"\\server\share")));
        assert!(!local(Path::new("relative")));
        assert!(!local(Path::new(r"F:\models\..\other")));
    }

    #[test]
    fn model_walk_rejects_redirected_paths() {
        let exe = std::env::current_exe().unwrap();
        let opened = open_component(&exe, false).unwrap().unwrap();
        let resolved = resolved_path(&opened).unwrap();
        assert!(same_location(&exe, &resolved));
        assert!(!same_location(&exe.with_file_name(RUNTIME), &resolved));
        assert!(!same_location(
            &exe,
            Path::new(r"\\?\UNC\server\share\nvngx_dlssnr.dll")
        ));
        if let Some(drive) = std::env::var_os("SystemDrive") {
            let link = PathBuf::from(drive).join(r"\Users\All Users");
            if std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_attributes() & 0x400 != 0) {
                assert!(local_copy(&link.join("missing-nr-child")).is_err());
                assert!(verify_copy(&link).is_err());
            }
        }
    }

    #[test]
    fn a_file_in_the_place_of_a_folder_is_rejected_when_opened_and_when_checked_again() {
        let exe = std::env::current_exe().unwrap();
        assert!(matches!(open_component(&exe, true), Err(NOT_LOCAL)));
        let parent = open_component(exe.parent().unwrap(), true).unwrap().unwrap();
        assert!(matches!(open_model(&exe, std::slice::from_ref(&parent)), Ok(Some(_))));
        let file = File::open(&exe).unwrap();
        assert!(matches!(open_model(&exe, &[parent, file]), Err(NOT_LOCAL)));
    }

    #[test]
    fn a_held_folder_lets_a_neighbour_be_replaced_and_keeps_the_model_as_it_is() {
        let root = std::env::temp_dir().join(format!("coroq-nr-held-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let [model, settings, written] = [RUNTIME, "settings.json", "settings.json.new"].map(|name| root.join(name));
        std::fs::write(&model, b"model").unwrap();
        std::fs::write(&settings, b"old").unwrap();
        let copy = local_copy(&root).unwrap().unwrap();
        std::fs::write(&written, b"new").unwrap();
        std::fs::rename(&written, &settings).unwrap();
        assert_eq!(std::fs::read(&settings).unwrap(), b"new");
        assert!(OpenOptions::new().write(true).open(&model).is_err());
        assert!(std::fs::rename(&model, root.join("moved.dll")).is_err());
        assert!(std::fs::rename(&root, root.with_extension("moved")).is_err());
        drop(copy);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ordinary_local_model_is_pinned_and_still_requires_a_signature() {
        let root = std::env::temp_dir().join(format!("coroq-nr-path-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join(RUNTIME);
        std::fs::write(&path, b"unsigned model").unwrap();
        let direct = local_copy(&root).unwrap().unwrap();
        assert_eq!(
            file_id(&direct.model).unwrap(),
            file_id(&File::open(&path).unwrap()).unwrap()
        );
        let other = root.join("other.dll");
        std::fs::write(&other, b"unsigned model").unwrap();
        assert_eq!(direct.recheck(&other), Err(UNVERIFIED));
        std::fs::remove_file(other).unwrap();
        assert!(std::fs::rename(&root, root.with_extension("moved")).is_err());
        assert!(!signed_by_nvidia(&path, &direct.model));
        assert!(matches!(verify_copy(&root), Err(INVALID)));
        assert!(matches!(
            signed_copies(&root, &[], verify_copy),
            Err(INVALID)
        ));
        drop(direct);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn unsigned_executable_is_rejected_offline() {
        let unsigned = std::env::current_exe().unwrap();
        let held = open_component(&unsigned, false).unwrap().unwrap();
        assert!(!signed_by_nvidia(&unsigned, &held));
    }
}
