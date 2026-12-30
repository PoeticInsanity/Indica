// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod masked;
mod rules;

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{E_FAIL, E_POINTER};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, Interface};

use crate::host::card_as::{is_program, parts};
use crate::host::compute_queue::beside_present;
use crate::host::compute_queue::first_bind::{self, Shaders};
use crate::tape::stood_in;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) code: u32,
    pub(crate) at: u64,
    pub(crate) access: u64,
    pub(crate) address: u64,
}

unsafe extern "C" {
    fn coroq_guarded_create(
        create: *const c_void,
        this: *mut c_void,
        desc: *const c_void,
        riid: *const GUID,
        out: *mut *mut c_void,
        fault: *mut Fault,
        strict: i32,
        compiler: *const c_void,
    ) -> HRESULT;
}

unsafe extern "system" {
    fn coroq_guard_fault_for_test(
        this: *mut c_void,
        desc: *const c_void,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT;
}

thread_local! {
    static FAULT: Cell<Option<(Fault, bool)>> = const { Cell::new(None) };
    static STOPPED: Cell<bool> = const { Cell::new(false) };
    static FAULTS: Cell<u64> = const { Cell::new(0) };
    static REFUSED: Cell<u64> = const { Cell::new(0) };
}

pub(super) fn faults_on_this_thread() -> u64 {
    FAULTS.get()
}

pub(super) fn refused_on_this_thread() -> u64 {
    REFUSED.get()
}

static SET_ASIDE: AtomicU64 = AtomicU64::new(0);
static PASSED_OVER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn counts() -> (u64, u64) {
    (SET_ASIDE.load(Relaxed), PASSED_OVER.load(Relaxed))
}

unsafe fn codes<'a>(programs: impl IntoIterator<Item = &'a D3D12_SHADER_BYTECODE>) -> impl Iterator<Item = &'a [u8]> {
    let there = |code: &&D3D12_SHADER_BYTECODE| !code.pShaderBytecode.is_null() && code.BytecodeLength != 0;
    programs.into_iter().filter(there).map(|code| unsafe {
        std::slice::from_raw_parts(code.pShaderBytecode.cast::<u8>(), code.BytecodeLength)
    })
}

unsafe fn shaders<'a>(programs: impl IntoIterator<Item = &'a D3D12_SHADER_BYTECODE>) -> Shaders {
    unsafe { codes(programs) }.fold(Shaders::default(), |shaders, code| shaders.with(code))
}

unsafe fn hashes<'a>(programs: impl IntoIterator<Item = &'a D3D12_SHADER_BYTECODE>) -> Vec<[u8; 32]> {
    unsafe { codes(programs) }.map(|code| *blake3::hash(code).as_bytes()).collect()
}

unsafe fn programs_of_stream(desc: &D3D12_PIPELINE_STATE_STREAM_DESC) -> impl Iterator<Item = &D3D12_SHADER_BYTECODE> {
    let programs = unsafe { parts(desc) }.filter(|&(kind, _)| is_program(kind));
    programs.map(|(_, part)| unsafe { &*part.cast::<D3D12_SHADER_BYTECODE>() })
}

unsafe fn shaders_of_stream(desc: &D3D12_PIPELINE_STATE_STREAM_DESC) -> Shaders {
    unsafe { shaders(programs_of_stream(desc)) }
}

pub(crate) unsafe fn compute(
    device: &ID3D12Device,
    desc: &D3D12_COMPUTE_PIPELINE_STATE_DESC,
) -> windows::core::Result<ID3D12PipelineState> {
    let entry = Interface::vtable(device).CreateComputePipelineState as *const c_void;
    let with = stood_in::compute(desc);
    let asked = std::ptr::from_ref(with.as_deref().unwrap_or(desc));
    let made = unsafe { call(entry, device.as_raw(), asked.cast(), true) };
    let pso = made.inspect_err(|_| REFUSED.set(REFUSED.get() + 1))?;
    unsafe { crate::host::compute_queue::note_shader(&pso, &desc.CS) };
    first_bind::made_of(&pso, || unsafe { shaders([&desc.CS]) });
    beside_present::made_of(&pso, || unsafe { hashes([&desc.CS]) });
    Ok(pso)
}

pub(crate) unsafe fn graphics(
    device: &ID3D12Device,
    desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC,
) -> windows::core::Result<ID3D12PipelineState> {
    let entry = Interface::vtable(device).CreateGraphicsPipelineState as *const c_void;
    let with = stood_in::graphics(desc);
    let asked = with.as_deref().unwrap_or(desc);
    let make = |desc: &D3D12_GRAPHICS_PIPELINE_STATE_DESC| unsafe {
        call(entry, device.as_raw(), std::ptr::from_ref(desc).cast(), true)
    };
    let pso = match unsafe { masked::graphics(asked) } {
        Some(kept) => {
            let from_blob = !asked.CachedPSO.pCachedBlob.is_null();
            masked::kept_or_as_asked(from_blob, || make(&kept), || make(asked))
        }
        None => make(asked),
    }?;
    first_bind::made_of(&pso, || unsafe { shaders([&desc.VS, &desc.PS, &desc.DS, &desc.HS, &desc.GS]) });
    beside_present::made_of(&pso, || unsafe { hashes([&desc.VS, &desc.PS, &desc.DS, &desc.HS, &desc.GS]) });
    Ok(pso)
}

pub(crate) unsafe fn stream(
    device: &ID3D12Device2,
    desc: &D3D12_PIPELINE_STATE_STREAM_DESC,
) -> windows::core::Result<ID3D12PipelineState> {
    let entry = Interface::vtable(device).CreatePipelineState as *const c_void;
    let with = stood_in::stream(desc);
    let asked = with.as_ref().map_or(desc, |with| &with.desc);
    let make = |desc: &D3D12_PIPELINE_STATE_STREAM_DESC| unsafe {
        call(entry, device.as_raw(), std::ptr::from_ref(desc).cast(), false)
    };
    let pso = match unsafe { masked::stream(asked) } {
        Some(kept) => masked::kept_or_as_asked(kept.from_blob, || make(&kept.desc), || make(asked)),
        None => make(asked),
    }?;
    first_bind::made_of(&pso, || unsafe { shaders_of_stream(desc) });
    beside_present::made_of(&pso, || unsafe { hashes(programs_of_stream(desc)) });
    Ok(pso)
}

unsafe fn call(
    create: *const c_void,
    this: *mut c_void,
    desc: *const c_void,
    graphics_or_compute: bool,
) -> windows::core::Result<ID3D12PipelineState> {
    let injected = inject();
    let strict = graphics_or_compute && !injected && super::amd::guard()
        && compiler_worker(std::thread::current().name());
    let create = if injected { coroq_guard_fault_for_test as *const c_void } else { create };
    let compiler = if strict { compiler_base() } else { std::ptr::null() };
    let mut fault = Fault::default();
    let mut out = std::ptr::null_mut();
    let result = unsafe {
        coroq_guarded_create(
            create,
            this,
            desc,
            &ID3D12PipelineState::IID,
            &mut out,
            &mut fault,
            i32::from(strict),
            compiler,
        )
    };
    if fault.code != 0 {
        FAULT.set(Some((fault, injected)));
        FAULTS.set(FAULTS.get() + 1);
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("the driver's compiler faulted: {}", described(&fault)),
        ));
    }
    result.ok()?;
    if out.is_null() {
        return Err(E_POINTER.into());
    }
    Ok(first_bind::born(unsafe { ID3D12PipelineState::from_raw(out) }))
}

fn compiler_base() -> *const c_void {
    static BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let known = BASE.load(Relaxed);
    if known != 0 {
        return known as *const c_void;
    }
    let name: Vec<u16> = rules::COMPILER_MODULE.encode_utf16().chain([0]).collect();
    let first = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) };
    if first.is_null() {
        return std::ptr::null();
    }
    let (base, size, path) = rules::largest_compiler(loaded_modules())
        .unwrap_or_else(|| (first as usize, 0, rules::COMPILER_MODULE.to_owned()));
    if BASE.compare_exchange(0, base, Relaxed, Relaxed).is_ok() {
        tracing::info!(
            module = %path,
            base = format_args!("{base:#x}"),
            size_mib = size >> 20,
            "compiler guard: faults are caught inside this AMD compiler image (the largest amdxc64.dll loaded)"
        );
    }
    BASE.load(Relaxed) as *const c_void
}

fn loaded_modules() -> Vec<(String, usize, usize)> {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows_sys::Win32::System::ProcessStatus::{
        K32EnumProcessModulesEx, K32GetModuleInformation, LIST_MODULES_ALL, MODULEINFO,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let process = unsafe { GetCurrentProcess() };
    let mut handles: Vec<HMODULE> = vec![std::ptr::null_mut(); 512];
    let count = loop {
        let mut needed = 0u32;
        let listed = unsafe {
            K32EnumProcessModulesEx(
                process,
                handles.as_mut_ptr(),
                size_of_val(handles.as_slice()) as u32,
                &mut needed,
                LIST_MODULES_ALL,
            )
        } != 0;
        if !listed {
            return Vec::new();
        }
        let count = needed as usize / size_of::<HMODULE>();
        if count <= handles.len() {
            break count;
        }
        handles.resize(count + 64, std::ptr::null_mut());
    };
    let mut path = [0u16; 1024];
    handles[..count]
        .iter()
        .filter(|module| !module.is_null())
        .filter_map(|&module| {
            let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
            if n == 0 || n >= path.len() {
                return None;
            }
            let mut info = MODULEINFO { lpBaseOfDll: std::ptr::null_mut(), SizeOfImage: 0, EntryPoint: std::ptr::null_mut() };
            let known = unsafe { K32GetModuleInformation(process, module, &mut info, size_of::<MODULEINFO>() as u32) } != 0;
            known.then(|| (String::from_utf16_lossy(&path[..n]), info.lpBaseOfDll as usize, info.SizeOfImage as usize))
        })
        .collect()
}

fn described(f: &Fault) -> String {
    rules::fault_words(f.code, &module_offset(f.at), f.access, f.address)
}

fn module_offset(at: u64) -> String {
    let Some((path, base)) = module_of(at) else {
        return format!("{at:#x}");
    };
    let file = path.rsplit(['\\', '/']).next().unwrap_or("?");
    format!("{file}+{:#x}", at.wrapping_sub(base))
}

fn module_of(at: u64) -> Option<(String, u64)> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    let mut module = std::ptr::null_mut();
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            at as usize as *const u16,
            &mut module,
        )
    } != 0;
    if !found {
        return None;
    }
    let mut path = [0u16; 512];
    let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    Some((String::from_utf16_lossy(&path[..n.min(path.len())]), module as usize as u64))
}

#[cfg(not(test))]
const LIST_FILE: &str = "pipelines-set-aside.txt";
#[cfg(test)]
pub(crate) const LIST_FOR_TEST: &str = "COROQ_TEST_SET_ASIDE_LIST";

fn compiler_worker(name: Option<&str>) -> bool {
    name.and_then(|s| s.rsplit_once('-')).is_some_and(|(pool, index)| {
        matches!(pool, "coroq-pipelines" | "precompile" | "precompile-retry")
            && !index.is_empty()
            && index.bytes().all(|c| c.is_ascii_digit())
    })
}

#[cfg(not(test))]
fn compiler_identity(driver: String, strict: bool, translator: &[u8; 32]) -> String {
    if strict {
        format!("{driver}-{}", blake3::Hash::from_bytes(*translator).to_hex())
    } else {
        driver
    }
}

fn list() -> &'static Mutex<rules::List> {
    static LIST: OnceLock<Mutex<rules::List>> = OnceLock::new();
    LIST.get_or_init(|| {
        #[cfg(test)]
        let (driver, path) = ("test".to_owned(), std::env::var_os(LIST_FOR_TEST).map(std::path::PathBuf::from));
        #[cfg(not(test))]
        let (driver, path) = (
            compiler_identity(
                crate::host::adapter_identity().unwrap_or_else(|| "unknown".to_owned()),
                super::amd::guard(),
                super::translator::chosen().identity(),
            ),
            super::blobs::store().map(|dir| dir.join(LIST_FILE)),
        );
        let (driver, before) =
            if masked::on() { (format!("{driver}-masked-targets"), Some(driver)) } else { (driver, None) };
        let list = rules::List::load(path, &driver, before.as_deref(), fault_test().is_some());
        if !list.is_empty() {
            tracing::warn!(
                pipelines = list.len(),
                file = ?list.path(),
                driver = list.driver(),
                "compiler guard: pipelines the driver's compiler faulted on, set aside by earlier runs on this card \
                 and driver, are passed over (their draws or dispatches are dropped)"
            );
        }
        Mutex::new(list)
    })
}

const IN_FLIGHT_FILE: &str = "pipelines-in-flight.txt";
const SUSPECT_FILE: &str = "pipelines-suspect.txt";
const STOPPED_FILE: &str = "pipelines-stopped-alone.txt";

static SUSPECTS: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);
static JOURNAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ALONE: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn beside_blobs(file: &str) -> Option<std::path::PathBuf> {
    super::blobs::store().map(|dir| dir.join(file))
}

static WORKER_SLOT: OnceLock<usize> = OnceLock::new();

pub(crate) fn set_worker_slot(slot: usize) {
    let _ = WORKER_SLOT.set(slot);
}

fn in_flight_file() -> String {
    match WORKER_SLOT.get() {
        Some(slot) => format!("pipelines-in-flight.w{slot}.txt"),
        None => IN_FLIGHT_FILE.to_owned(),
    }
}

fn worker_flights(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(listed) = std::fs::read_dir(dir) else { return Vec::new() };
    listed
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix("pipelines-in-flight.w")
                    .and_then(|rest| rest.strip_suffix(".txt"))
                    .is_some_and(|slot| !slot.is_empty() && slot.bytes().all(|b| b.is_ascii_digit()))
            })
        })
        .collect()
}

fn write_whole(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("txt.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

pub(crate) fn settle_last_end() {
    let (Some(flight), Some(suspect)) = (beside_blobs(IN_FLIGHT_FILE), beside_blobs(SUSPECT_FILE)) else { return };
    let read = |p: &std::path::Path| -> Vec<String> {
        std::fs::read_to_string(p)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| l.len() == 32 && l.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned)
            .collect()
    };
    let before: std::collections::HashSet<String> = read(&suspect).into_iter().collect();
    if WORKER_SLOT.get().is_some() {
        *SUSPECTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(before);
        return;
    }
    let workers = flight.parent().map(worker_flights).unwrap_or_default();
    let mut in_flight = rules::in_flight(&std::fs::read_to_string(&flight).unwrap_or_default());
    for file in &workers {
        for name in rules::in_flight(&std::fs::read_to_string(file).unwrap_or_default()) {
            if !in_flight.contains(&name) {
                in_flight.push(name);
            }
        }
    }
    let (confirmed, after) = rules::settle(&in_flight, &before);
    for name in &in_flight {
        if !confirmed.contains(name) && !before.contains(name) {
            tracing::warn!(pipeline = %name, "compiler guard: pipeline in flight at the last abnormal end: {name} (suspect: made again alone)");
        }
    }
    if !confirmed.is_empty() {
        let mut list = list().lock().unwrap_or_else(|e| e.into_inner());
        for name in &confirmed {
            let entry = rules::Entry {
                name: name.clone(),
                driver: list.driver().to_owned(),
                kind: "in-flight".to_owned(),
                code: 0,
                time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
                injected: false,
                shaders: String::new(),
            };
            let written = list.add(&entry);
            SET_ASIDE.fetch_add(1, Relaxed);
            tracing::warn!(
                pipeline = %name,
                driver = list.driver(),
                not_written = ?written.err(),
                "compiler guard: pipeline in flight at two abnormal ends: {name} set aside for this driver (its draws or \
                 dispatches are dropped; a new driver makes it again)"
            );
        }
    }
    if after != before {
        let mut text: Vec<&String> = after.iter().collect();
        text.sort();
        let text: String = text.into_iter().map(|n| format!("{n}\n")).collect();
        if let Err(e) = write_whole(&suspect, &text) {
            tracing::warn!(error = %e, "compiler guard: the suspects not written");
        }
    }
    let stopped = stopped_alone();
    if stopped.iter().any(|name| !after.contains(name)) {
        note_stopped_alone(&stopped.into_iter().filter(|name| after.contains(name)).collect::<Vec<_>>());
    }
    let _ = std::fs::remove_file(&flight);
    for file in workers {
        let _ = std::fs::remove_file(file);
    }
    *SUSPECTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(after);
}

static JOURNAL_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
static JOURNAL_KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ALONE_NAME: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn journal_start() {
    if JOURNAL.load(Relaxed) {
        return;
    }
    let Some(flight) = beside_blobs(&in_flight_file()) else { return };
    match std::fs::File::create(&flight) {
        Ok(file) => {
            *JOURNAL_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
            JOURNAL_KEPT.store(false, Relaxed);
            JOURNAL.store(true, Relaxed);
        }
        Err(e) => tracing::warn!(error = %e, "compiler guard: no journal of the pipelines in flight"),
    }
}

pub(crate) fn journal_line(name: &str, begin: bool) {
    if !JOURNAL.load(Relaxed) {
        return;
    }
    use std::io::Write;
    if let Some(file) = JOURNAL_FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = file.write_all(format!("{}{name}\n", if begin { '+' } else { '-' }).as_bytes());
    }
}

pub(crate) fn journal_freeze(failed: Option<&str>) {
    if !JOURNAL.load(Relaxed) {
        return;
    }
    if let Some(name) = failed {
        journal_line(name, true);
    }
    JOURNAL_KEPT.store(true, Relaxed);
    let alone = ALONE_NAME.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(name) = alone {
        aside_alone(&name, "removed", "the host device was removed again while a suspect was made alone");
    }
}

fn aside_alone(name: &str, kind: &str, why: &str) {
    drop_suspect(name);
    let mut list = list().lock().unwrap_or_else(|e| e.into_inner());
    let entry = rules::Entry {
        name: name.to_owned(),
        driver: list.driver().to_owned(),
        kind: kind.to_owned(),
        code: 0,
        time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        injected: false,
        shaders: String::new(),
    };
    let written = list.add(&entry);
    SET_ASIDE.fetch_add(1, Relaxed);
    tracing::warn!(
        pipeline = %name,
        driver = list.driver(),
        not_written = ?written.err(),
        "compiler guard: {why}: {name} set aside for this driver"
    );
}

pub(crate) fn journal_stuck(name: &str) {
    if !JOURNAL.load(Relaxed) {
        return;
    }
    if made_alone(name) {
        ALONE_NAME.lock().unwrap_or_else(|e| e.into_inner()).take();
        aside_alone(name, "stuck", "a suspect made alone does not end");
    } else {
        JOURNAL_KEPT.store(true, Relaxed);
    }
}

pub(crate) fn journal_stopped(name: &str) {
    if JOURNAL.load(Relaxed) && made_alone(name) {
        let mut names = stopped_alone();
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
            note_stopped_alone(&names);
            tracing::warn!(
                pipeline = %name,
                "compiler guard: stopped while {name} was made alone, at rest: it stays a suspect, a second such stop sets \
                 it aside"
            );
            return;
        }
    }
    journal_stuck(name);
}

fn made_alone(name: &str) -> bool {
    ALONE_NAME.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(name)
}

fn stopped_alone() -> Vec<String> {
    let text = beside_blobs(STOPPED_FILE).and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    text.lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

fn note_stopped_alone(names: &[String]) {
    let Some(path) = beside_blobs(STOPPED_FILE) else { return };
    let text: String = names.iter().map(|n| format!("{n}\n")).collect();
    let done = if text.is_empty() { std::fs::remove_file(&path) } else { write_whole(&path, &text) };
    if let Err(e) = done {
        tracing::warn!(error = %e, "compiler guard: the suspects stopped while made alone not written");
    }
}

pub(crate) fn journal_stop() {
    if JOURNAL.swap(false, Relaxed) {
        JOURNAL_FILE.lock().unwrap_or_else(|e| e.into_inner()).take();
        if !JOURNAL_KEPT.load(Relaxed)
            && let Some(flight) = beside_blobs(&in_flight_file())
        {
            let _ = std::fs::remove_file(flight);
        }
    }
}

fn drop_suspect(name: &str) {
    let stopped = stopped_alone();
    if stopped.iter().any(|n| n == name) {
        note_stopped_alone(&stopped.into_iter().filter(|n| n != name).collect::<Vec<_>>());
    }
    let mut suspects = SUSPECTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = suspects.as_mut()
        && s.remove(name)
        && let Some(path) = beside_blobs(SUSPECT_FILE)
    {
        let mut left: Vec<&String> = s.iter().collect();
        left.sort();
        let text: String = left.into_iter().map(|n| format!("{n}\n")).collect();
        let _ = write_whole(&path, &text);
    }
}

fn is_suspect(name: &str) -> bool {
    SUSPECTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(name))
}

pub(crate) enum Gate {
    Shared(#[allow(dead_code)] std::sync::RwLockReadGuard<'static, ()>),
    Alone(#[allow(dead_code)] std::sync::RwLockWriteGuard<'static, ()>, String),
    None,
}

pub(crate) fn gate(name: &str) -> Gate {
    if !JOURNAL.load(Relaxed) {
        return Gate::None;
    }
    if is_suspect(name) {
        let alone = ALONE.write().unwrap_or_else(|e| e.into_inner());
        *ALONE_NAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(name.to_owned());
        tracing::info!(pipeline = name, "compiler guard: a suspect made again alone, the other creations waiting");
        return Gate::Alone(alone, name.to_owned());
    }
    Gate::Shared(ALONE.read().unwrap_or_else(|e| e.into_inner()))
}

impl Drop for Gate {
    fn drop(&mut self) {
        if let Gate::Alone(_, name) = self {
            let removed = crate::host::host().is_some_and(|h| unsafe { h.device.GetDeviceRemovedReason() }.is_err());
            if rules::clears_suspect(removed) {
                ALONE_NAME.lock().unwrap_or_else(|e| e.into_inner()).take();
                if !super::pressure::deferred() {
                    drop_suspect(name);
                }
            }
        }
    }
}

pub(crate) fn begin() {
    STOPPED.set(false);
    FAULT.set(None);
}

pub(crate) fn listed(name: &str) -> Option<windows::core::Error> {
    let list = list().lock().unwrap_or_else(|e| e.into_inner());
    if !list.holds(name) {
        return None;
    }
    PASSED_OVER.fetch_add(1, Relaxed);
    STOPPED.set(true);
    static SAID: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);
    if SAID.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert(name.to_owned()) {
        tracing::warn!(
            "pipeline set aside for this driver: {name} (set aside by an earlier run on this card and driver ({}); passed over)",
            list.driver()
        );
    }
    Some(windows::core::Error::new(
        E_FAIL,
        format!(
            "set aside: the driver's compiler faulted on this pipeline on this card and driver ({}; {})",
            list.driver(),
            list.path().map_or_else(|| "this run".to_owned(), |p| p.display().to_string())
        ),
    ))
}

pub(crate) fn faulted(name: &str, kind: &str, shaders: &str) -> Option<windows::core::Error> {
    let (fault, injected) = FAULT.take()?;
    STOPPED.set(true);
    SET_ASIDE.fetch_add(1, Relaxed);
    let said = described(&fault);
    {
        let mut list = list().lock().unwrap_or_else(|e| e.into_inner());
        let entry = rules::Entry {
            name: name.to_owned(),
            driver: list.driver().to_owned(),
            kind: kind.to_owned(),
            code: fault.code,
            time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            injected,
            shaders: shaders.to_owned(),
        };
        let written = list.add(&entry);
        let cap = card_cap();
        tracing::warn!(
            card = %card_words(),
            driver_version = %card().2.map_or_else(|| "not known".to_owned(), |v| rules::DriverVersion(v).dotted()),
            compiles_in_flight = super::make::making_now() + super::offline::busy_now(),
            workers_cap = cap.map_or(0, |c| c.cap),
            workers_cap_reason = cap.map_or("none", |c| c.reason()),
            "compiler fault: the card, its driver, the compiles in flight and the workers' cap when the driver's \
             compiler faulted"
        );
        tracing::warn!(
            pipeline = name,
            kind,
            shaders,
            fault = %said,
            injected,
            driver = list.driver(),
            list = %list.path().map_or_else(|| "none (no cache folder: this run only)".to_owned(), |p| p.display().to_string()),
            not_written = ?written.err(),
            "compiler guard: the driver's compiler faulted making a pipeline; the run goes on without it (its draws \
             or dispatches are dropped), and no run on this card and driver makes it again"
        );
        tracing::warn!(
            "pipeline set aside for this driver: {name} ({kind}; the driver's compiler faulted: {said}; {})",
            list.driver()
        );
    }
    watch();
    Some(windows::core::Error::new(E_FAIL, format!("the driver's compiler faulted ({said}); set aside")))
}

pub(crate) fn stopped() -> bool {
    STOPPED.get()
}

pub(crate) fn stop() {
    STOPPED.set(true);
}

fn watch() {
    #[cfg(not(test))]
    {
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(|| {
            let spawned = std::thread::Builder::new().name("coroq-compiler-guard".into()).spawn(|| {
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    if let Some((us, what)) = super::blobs::longest_call()
                        && rules::stuck(us / 1000)
                    {
                        crate::host::fail(format_args!(
                            "pipelines: {what} has run for {} s since the driver's compiler faulted (compiler guard): \
                             the driver is taken as stuck where the fault left it; the pipeline that faulted is set \
                             aside, the next run passes over it",
                            us / 1_000_000
                        ));
                    }
                }
            });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "compiler guard: no watcher for a driver stuck after a fault");
            }
        });
    }
}

pub(crate) fn workers_for_card(wanted: usize) -> usize {
    let cap = card_cap();
    let workers = rules::capped(wanted, cap.map(|c| c.cap));
    if workers < wanted
        && let Some(cap) = cap
    {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                wanted,
                workers,
                card_vendor = cap.rule.vendor,
                card_arch = cap.arch,
                driver = %cap.driver.map_or_else(|| "not known".to_owned(), |d| d.dotted()),
                reason = cap.reason(),
                "pipeline workers: at most {} with this card's driver: {} ({}=<n>: n at most, for a test; =0: as many \
                 as on other cards)",
                cap.cap,
                cap.rule.why,
                cap.rule.switch
            );
        });
    }
    workers
}

pub(crate) use rules::CardCap;
pub(crate) use rules::{AmdArch, amd_arch};

pub(crate) fn card_cap() -> Option<CardCap> {
    static SWITCHES: OnceLock<[rules::CapSwitch; 2]> = OnceLock::new();
    static TOTAL_MB: OnceLock<u64> = OnceLock::new();
    let [amd, intel] = *SWITCHES.get_or_init(|| {
        [&rules::AMD_RULE, &rules::INTEL_RULE].map(|rule| rules::cap_switch(std::env::var(rule.switch).ok().as_deref()))
    });
    let total_mb = *TOTAL_MB.get_or_init(|| super::make::emulated_mb().unwrap_or_else(super::make::total_mb));
    let (vendor, device, driver) = card();
    rules::card_cap(vendor, device, driver.map(rules::DriverVersion), total_mb, |rule| {
        if *rule == rules::INTEL_RULE { intel } else { amd }
    })
}

fn card() -> (u32, u32, Option<u64>) {
    #[cfg(test)]
    if let Some(vendor) = TEST_VENDOR.get() {
        return (vendor, TEST_DEVICE.get(), None);
    }
    static CARD: OnceLock<(u32, u32, Option<u64>)> = OnceLock::new();
    if let Some(card) = CARD.get() {
        return *card;
    }
    let (vendor, device) = crate::host::profile_card();
    let real = (vendor, device, crate::host::driver_version());
    let card = if real.0 != 0 { posed(real, posed_vendor(real.0)) } else { real };
    if card.0 != 0 {
        let _ = CARD.set(card);
    }
    card
}

fn posed_vendor(real_vendor: u32) -> Option<(u32, Option<u32>)> {
    static POSE: OnceLock<Option<(u32, Option<u32>)>> = OnceLock::new();
    *POSE.get_or_init(|| {
        let value = std::env::var("COROQ_HOST_VENDOR").ok();
        let pose = host_vendor_asked(value.as_deref());
        match pose {
            Some((vendor, device)) => tracing::info!(
                posed_vendor = %format!("{vendor:#06x}"),
                posed_device = %format!("{:#06x}", device.unwrap_or(0)),
                real_vendor = %format!("{real_vendor:#06x}"),
                "host vendor: the layer's own rules by maker take this card for another maker's \
                 (COROQ_HOST_VENDOR, a test's switch, off by default): the pipeline workers' cap by card (the AMD \
                 cards' rules::AMD_CAPS and AMD_WORKERS, the Intel cards' rules::intel_cap, the menu's workers and the \
                 preparation's threads and processes) and the \
                 compiler guard's lines; never what goes to the driver (the translation's forms by maker, the kill \
                 exits, the user data's row, the pipeline caches' family, frame generation's offer keep the real card)"
            ),
            None if value.as_deref().is_some_and(|v| !v.trim().is_empty()) => tracing::warn!(
                value = value.as_deref().unwrap_or(""),
                "host vendor: COROQ_HOST_VENDOR not understood (amd, nvidia, intel, other or a hex PCI id, \
                 then :<device id in hex> if wanted): the real card's rules"
            ),
            None => {}
        }
        pose
    })
}

fn host_vendor_asked(value: Option<&str>) -> Option<(u32, Option<u32>)> {
    let value = value?.trim().to_ascii_lowercase();
    let (maker, device) = match value.split_once(':') {
        Some((maker, device)) => (maker.trim(), Some(device.trim())),
        None => (value.as_str(), None),
    };
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok();
    let vendor = match maker {
        "" => return None,
        "amd" => rules::AMD,
        "nvidia" => 0x10DE,
        "intel" => 0x8086,
        "other" => 0xFFFF,
        id => hex(id).filter(|&v| v != 0)?,
    };
    let device = match device {
        Some(d) => Some(hex(d)?),
        None => None,
    };
    Some((vendor, device))
}

fn posed(real: (u32, u32, Option<u64>), pose: Option<(u32, Option<u32>)>) -> (u32, u32, Option<u64>) {
    match pose {
        None => real,
        Some((vendor, device)) => (vendor, device.unwrap_or(if vendor == real.0 { real.1 } else { 0 }), real.2),
    }
}

fn card_words() -> String {
    let (vendor, device, _) = card();
    let maker = match vendor {
        rules::AMD => "AMD",
        0x10DE => "NVIDIA",
        0x8086 => "Intel",
        0 => "none",
        _ => "other",
    };
    let arch = if vendor == rules::AMD { format!(" ({})", rules::amd_arch(device).name()) } else { String::new() };
    format!("{maker} {device:#06x}{arch}")
}

pub(crate) fn is_rdna3(vendor: u32, device: u32) -> bool {
    vendor == rules::AMD && rules::amd_arch(device) == rules::AmdArch::Rdna3
}

pub(crate) fn is_rdna4(vendor: u32, device: u32) -> bool {
    vendor == rules::AMD && rules::amd_arch(device) == rules::AmdArch::Rdna4
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_VENDOR: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    pub(crate) static TEST_DEVICE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn fault_test() -> Option<u64> {
    #[cfg(feature = "diagnostics")]
    {
        static AT: OnceLock<Option<u64>> = OnceLock::new();
        *AT.get_or_init(|| {
            let at = rules::fault_at(std::env::var("COROQ_COMPILER_FAULT_TEST").ok().as_deref());
            if let Some(n) = at {
                tracing::warn!(
                    n,
                    "compiler guard: creation {n} on a pipeline worker faults, under the guard \
                     (COROQ_COMPILER_FAULT_TEST; its line in the list holds only for runs that inject)"
                );
            }
            at
        })
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        None
    }
}

fn inject() -> bool {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    let Some(at) = fault_test() else { return false };
    let worker = std::thread::current()
        .name()
        .and_then(|n| n.strip_prefix("coroq-pipelines-"))
        .is_some_and(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()));
    worker && SEEN.fetch_add(1, Relaxed) + 1 == at
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::{Interface, s};

    use crate::host::compute_queue::first_bind::{self, Shaders};
    use crate::submission::draw::title_for_test;

    #[test]
    fn a_pipeline_says_which_shaders_it_is_made_of() {
        const NAME: &str = "a_pipeline_says_which_shaders_it_is_made_of";
        if !title_for_test::is_the_child() {
            return title_for_test::in_a_process_with(module_path!(), NAME, true, &[("COROQ_PSO_FIRST_BIND_LOCK", "shaders")]);
        }
        let device = crate::pipeline::sampler_order::tests::warp();
        let root = crate::host::root_signature_from_params(&device, &[]).expect("a root signature");
        let [one, other] = [1, 2].map(|threads| {
            let source = format!("[numthreads({threads}, 1, 1)] void main() {{}}");
            crate::host::compile(&source, s!("main"), s!("cs_5_1")).expect("a shader")
        });
        let compute = |code: &[u8]| {
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            first_bind::shaders_of(&unsafe { super::compute(&device, &desc) }.expect("a pipeline"))
        };
        assert_ne!(compute(&one), Shaders::default(), "it says nothing");
        assert_eq!(compute(&one), compute(&one));
        assert_eq!(compute(&one), Shaders::default().with(&one));
        assert_eq!(compute(&other), Shaders::default().with(&other));

        let vertex = "float4 main(uint id : SV_VertexID) : SV_Position { return id; }";
        let vertex = crate::host::compile(vertex, s!("main"), s!("vs_5_1")).expect("a shader");
        let depth_only = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vertex.as_ptr().cast(), BytecodeLength: vertex.len() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC {
                FillMode: D3D12_FILL_MODE_SOLID,
                CullMode: D3D12_CULL_MODE_NONE,
                ..Default::default()
            },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let made = unsafe { super::graphics(&device, &depth_only) }.expect("a pipeline");
        assert_eq!(first_bind::shaders_of(&made), Shaders::default().with(&vertex), "a stage it lacks counts for nothing");

        #[repr(C, align(8))]
        struct Part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, D3D12_SHADER_BYTECODE);
        let part = |kind, code: &[u8]| {
            Part(kind, D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() })
        };
        let mut stream = [part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, &one), part(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, &other)];
        let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of_val(&stream),
            pPipelineStateSubobjectStream: stream.as_mut_ptr().cast(),
        };
        assert_eq!(unsafe { super::shaders_of_stream(&desc) }, Shaders::default().with(&one).with(&other));
        let hashes = [&one, &other].map(|code| *blake3::hash(code).as_bytes());
        assert_eq!(unsafe { super::hashes(super::programs_of_stream(&desc)) }, hashes);
    }

    #[test]
    fn a_pipeline_is_new_even_where_one_that_was_bound_stood() {
        let device = crate::host::software_device();
        let code = crate::host::compile("[numthreads(1, 1, 1)] void main() {}", s!("main"), s!("cs_5_1")).expect("a shader");
        let root = crate::host::root_signature_from_params(&device, &[]).expect("a root signature");
        let kind = D3D12_COMMAND_LIST_TYPE_COMPUTE;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let mut places = std::collections::HashSet::new();
        let mut again = 0;
        for _ in 0..200 {
            unsafe {
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                let pipeline = super::compute(&device, &desc).expect("a pipeline");
                assert!(!first_bind::bound_for_test(&pipeline), "a pipeline just made counts as bound");
                again += usize::from(!places.insert(pipeline.as_raw() as usize));
                first_bind::set(&list, &pipeline);
                assert!(first_bind::bound_for_test(&pipeline), "a pipeline just bound counts as new");
                list.Close().expect("closed");
                drop(list);
            }
        }
        assert!(again > 0, "no pipeline was made where another one stood: nothing is shown");
    }
}
