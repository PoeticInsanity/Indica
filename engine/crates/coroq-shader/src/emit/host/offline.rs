// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

use super::{Host, HostShader, input_layout, output_states};
use crate::native::HwStage;

const FACTORY: GUID = GUID::from_u128(0xc1ee4b59_3f59_47a5_9b4e_a855c858a878);
const SESSION: GUID = GUID::from_u128(0x5704e5e6_054b_4738_b661_7b0d68d8dde2);
const COMPILER: GUID = GUID::from_u128(0x8c403c12_993b_4583_80f1_6824138fa68e);
const SERIALIZED_ROOT_SIGNATURE: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(29);
const OBJECT_CODE: i32 = 0;
const EVERY_VALUE: i32 = 0b1011;

type CreateFactory = unsafe extern "system" fn(*const u16, *const GUID, *mut *mut c_void) -> HRESULT;
type Families = unsafe extern "system" fn(*mut c_void, u32, *mut [u16; 128]) -> HRESULT;
type Versions = unsafe extern "system" fn(*mut c_void, u32, *mut u32, *mut u64) -> HRESULT;
type CreateSession = unsafe extern "system" fn(
    *mut c_void,
    *const DatabasePath,
    u32,
    *const Target,
    *const Application,
    *const GUID,
    *mut *mut c_void,
) -> HRESULT;
type CreateCompiler = unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Compile = unsafe extern "system" fn(*mut c_void, *const Key, u32, *const D3D12_PIPELINE_STATE_STREAM_DESC) -> HRESULT;
type Seen = unsafe extern "system" fn(u32, *const Value, *mut c_void);
type FindValues = unsafe extern "system" fn(*mut c_void, *const Key, *const u32, i32, Seen, *mut c_void) -> HRESULT;

#[repr(C)]
struct Target {
    family: u32,
    abi: u64,
}

#[repr(C)]
struct DatabasePath {
    values: i32,
    path: *const u16,
}

#[repr(C)]
struct Application {
    file: *const u16,
    name: *const u16,
    version: u64,
    engine: *const u16,
    engine_version: u64,
}

#[repr(C)]
struct Key {
    data: *const c_void,
    size: u32,
}

#[repr(C)]
struct Value {
    kind: i32,
    data: *const c_void,
    size: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    pub time: Duration,
    pub code: Vec<u8>,
}

pub struct Offline {
    compiler: IUnknown,
    session: IUnknown,
    family: String,
}

unsafe impl Send for Offline {}
unsafe impl Sync for Offline {}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(process: *mut c_void, made: *mut u64, left: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}

fn processor_time() -> Duration {
    let (mut made, mut left, mut kernel, mut user) = (0, 0, 0, 0);
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut left, &mut kernel, &mut user) };
    Duration::from_nanos((kernel + user) * 100)
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

unsafe fn slot<F: Copy>(object: &IUnknown, index: usize) -> F {
    unsafe {
        let table = *object.as_raw().cast::<*const *const c_void>();
        std::mem::transmute_copy(&*table.add(index))
    }
}

fn made(call: &str, result: HRESULT, object: *mut c_void) -> Result<IUnknown, String> {
    if result.is_err() || object.is_null() {
        return Err(format!("{call}: {:#010x}", result.0));
    }
    Ok(unsafe { IUnknown::from_raw(object) })
}

fn factory(compiler: &Path, plugin: &Path) -> Result<IUnknown, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
    let mut object = std::ptr::null_mut();
    let result = unsafe {
        let library = LoadLibraryExW(wide(compiler.as_os_str()).as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if library.is_null() {
            return Err(format!("{}: {}", compiler.display(), std::io::Error::last_os_error()));
        }
        let entry = GetProcAddress(library, c"D3D12CompilerCreateFactory".as_ptr().cast());
        let entry = entry.ok_or("no D3D12CompilerCreateFactory in this library")?;
        let create: CreateFactory = std::mem::transmute(entry);
        create(wide(plugin.as_os_str()).as_ptr(), &FACTORY, &mut object)
    };
    made("the maker's compiler", result, object)
}

fn families(factory: &IUnknown) -> Vec<String> {
    let mut names = Vec::new();
    let mut name = [0u16; 128];
    let family: Families = unsafe { slot(factory, 3) };
    while unsafe { family(factory.as_raw(), names.len() as u32, &mut name) }.is_ok() {
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        names.push(String::from_utf16_lossy(&name[..end]));
    }
    names
}

unsafe extern "system" fn keep(_: u32, value: *const Value, code: *mut c_void) {
    unsafe {
        let value = &*value;
        if value.kind == OBJECT_CODE && !value.data.is_null() {
            let data = std::slice::from_raw_parts(value.data.cast::<u8>(), value.size as usize);
            (*code.cast::<Vec<u8>>()).extend_from_slice(data);
        }
    }
}

#[repr(C, align(8))]
struct Sub<T>(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, T);

#[repr(C)]
struct Bytes(*const c_void, usize);

#[repr(C)]
struct Compute {
    root: Sub<Bytes>,
    code: Sub<Bytes>,
}

#[repr(C)]
struct Graphics {
    root: Sub<Bytes>,
    first: Sub<Bytes>,
    pixel: Sub<Bytes>,
    blend: Sub<D3D12_BLEND_DESC>,
    mask: Sub<u32>,
    raster: Sub<D3D12_RASTERIZER_DESC>,
    depth: Sub<D3D12_DEPTH_STENCIL_DESC>,
    layout: Sub<D3D12_INPUT_LAYOUT_DESC>,
    topology: Sub<D3D12_PRIMITIVE_TOPOLOGY_TYPE>,
    targets: Sub<D3D12_RT_FORMAT_ARRAY>,
    dsv: Sub<DXGI_FORMAT>,
    samples: Sub<DXGI_SAMPLE_DESC>,
}

fn bytes(kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, data: &[u8]) -> Sub<Bytes> {
    Sub(kind, Bytes(data.as_ptr().cast(), data.len()))
}

impl Offline {
    pub fn families(compiler: &Path, plugin: &Path) -> Result<Vec<String>, String> {
        Ok(families(&factory(compiler, plugin)?))
    }

    pub fn open(compiler: &Path, plugin: &Path, family: &str, database: &Path) -> Result<Offline, String> {
        let factory = factory(compiler, plugin)?;
        let names = families(&factory);
        let index = names.iter().position(|n| n == family);
        let index = index.ok_or_else(|| format!("{family}: not one of {}", names.join(" ")))? as u32;
        let (mut count, mut versions) = (0, Vec::new());
        unsafe {
            let list: Versions = slot(&factory, 4);
            let _ = list(factory.as_raw(), index, &mut count, std::ptr::null_mut());
            versions.resize(count.max(1) as usize, 0);
            let _ = list(factory.as_raw(), index, &mut count, versions.as_mut_ptr());
        }
        let _ = std::fs::remove_file(database);
        let path = wide(database.as_os_str());
        let paths = DatabasePath { values: EVERY_VALUE, path: path.as_ptr() };
        let target = Target { family: index, abi: versions[0] };
        let name = wide("check".as_ref());
        let application =
            Application { file: name.as_ptr(), name: name.as_ptr(), version: 1, engine: name.as_ptr(), engine_version: 1 };
        let mut object = std::ptr::null_mut();
        let result = unsafe {
            let create: CreateSession = slot(&factory, 7);
            create(factory.as_raw(), &paths, 1, &target, &application, &SESSION, &mut object)
        };
        let session = made("the compiler's session", result, object)?;
        let mut object = std::ptr::null_mut();
        let result = unsafe {
            let create: CreateCompiler = slot(&factory, 8);
            create(factory.as_raw(), session.as_raw(), &COMPILER, &mut object)
        };
        let compiler = made("the compiler", result, object)?;
        Ok(Offline { compiler, session, family: family.to_owned() })
    }

    pub fn family(&self) -> &str {
        &self.family
    }

    pub fn compile(&self, name: &str, shader: &HostShader, pixel: &HostShader) -> Result<Made, String> {
        match shader.stage {
            HwStage::Cs => {
                let root = Host::serialized_root(&[(shader, D3D12_SHADER_VISIBILITY_ALL)], true)?;
                let mut stream = Compute {
                    root: bytes(SERIALIZED_ROOT_SIGNATURE, &root),
                    code: bytes(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, &shader.dxil),
                };
                self.run(name, &mut stream)
            }
            HwStage::Ms => self.graphics(name, shader, pixel, true),
            HwStage::Vs => self.graphics(name, shader, pixel, false),
            _ => self.graphics(name, &super::stub_vs(shader)?, shader, false),
        }
    }

    fn graphics(&self, name: &str, first: &HostShader, pixel: &HostShader, mesh: bool) -> Result<Made, String> {
        let visibility = if mesh { D3D12_SHADER_VISIBILITY_MESH } else { D3D12_SHADER_VISIBILITY_VERTEX };
        let root = Host::serialized_root(&[(first, visibility), (pixel, D3D12_SHADER_VISIBILITY_PIXEL)], true)?;
        let (blend, targets, depth, dsv) = output_states(&pixel.dxil)?;
        let (_names, layout) = if mesh { Default::default() } else { input_layout(&first.dxil)? };
        let stage = if mesh { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS } else { D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS };
        let raster = D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let elements = D3D12_INPUT_LAYOUT_DESC { pInputElementDescs: layout.as_ptr(), NumElements: layout.len() as u32 };
        let mut stream = Graphics {
            root: bytes(SERIALIZED_ROOT_SIGNATURE, &root),
            first: bytes(stage, &first.dxil),
            pixel: bytes(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, &pixel.dxil),
            blend: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, blend),
            mask: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, u32::MAX),
            raster: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, raster),
            depth: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL, depth),
            layout: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT, elements),
            topology: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE),
            targets: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, targets),
            dsv: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT, dsv),
            samples: Sub(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC, DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }),
        };
        self.run(name, &mut stream)
    }

    fn run<T>(&self, name: &str, stream: &mut T) -> Result<Made, String> {
        let key = Key { data: name.as_ptr().cast(), size: name.len() as u32 };
        let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of::<T>(),
            pPipelineStateSubobjectStream: std::ptr::from_mut(stream).cast(),
        };
        let began = processor_time();
        let result = unsafe {
            let compile: Compile = slot(&self.compiler, 4);
            compile(self.compiler.as_raw(), &key, 1, &desc)
        };
        let time = processor_time().saturating_sub(began);
        if result.is_err() {
            return Err(format!("refused with {:#010x} after {} ms", result.0, time.as_millis()));
        }
        let mut code: Vec<u8> = Vec::new();
        unsafe {
            let find: FindValues = slot(&self.session, 6);
            let _ = find(self.session.as_raw(), &key, std::ptr::null(), EVERY_VALUE, keep, (&raw mut code).cast());
        }
        Ok(Made { time, code })
    }
}
