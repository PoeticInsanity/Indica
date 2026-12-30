// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, c_void};
use std::sync::LazyLock;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::Interface;

use super::frame::RETIRE_AFTER;
use super::pose::NgxCameras;
use super::warp::{READ, UAV, texture};
use crate::host::transition;
use crate::presentation::upscale::dlss::{self, Map, Params};

const FEATURE_ID: i32 = 15;
const NOT_MADE: u32 = 0xBAD0_0001;
const MOST_FORMER: usize = 3;
const FORMER: &str = "COROQ_FRAME_WARP_NGX_FORMER";

const RECT_OWNERS: [&str; 4] = ["HudlessColor", "Backbuffer", "Depth", "Output"];
const RECT_FIELDS: [&str; 4] = ["Base.X", "Base.Y", "Width", "Height"];

fn rectangles() -> &'static [[std::ffi::CString; 4]; 4] {
    static NAMES: std::sync::OnceLock<[[std::ffi::CString; 4]; 4]> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        RECT_OWNERS.map(|owner| {
            RECT_FIELDS.map(|field| std::ffi::CString::new(format!("Latewarp.{owner}.Subrect.{field}")).unwrap_or_default())
        })
    })
}

const NOT_GIVEN: [&CStr; 4] = [c"Latewarp.MatrixBuffer", c"Latewarp.UIColorAlpha", c"MotionVectors", c"Latewarp.NoWarpMask"];

const CAMERAS: [&CStr; 4] = [
    c"Latewarp.WorldToViewMatrix",
    c"Latewarp.ViewToClipMatrix",
    c"Latewarp.PrevRenderedWorldToViewMatrix",
    c"Latewarp.PrevRenderedViewToClipMatrix",
];

struct Function {
    handle: *mut c_void,
    params: *mut Params,
}

impl Function {
    fn release(self, ngx: &dlss::Ngx) {
        unsafe {
            (ngx.release)(self.handle);
            (ngx.destroy)(self.params);
        }
    }
}

fn former_waits() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var(FORMER).ok().is_none_or(|value| value.trim() != "0");
        tracing::info!(
            on,
            "frame warp: when NGX's warp is made again, the one before is let go {} ({FORMER})",
            if on { "3 s later, once no image uses it" } else { "at once" }
        );
        on
    });
    *ON
}

pub(super) struct Backend {
    function: Option<Function>,
    former: Vec<(Instant, Function)>,
    output: ID3D12Resource,
    size: [u32; 2],
    retried: bool,
    failed: bool,
    frame: u32,
    cameras: Box<NgxCameras>,
}

unsafe impl Send for Backend {}

fn core() -> Option<(&'static dlss::Ngx, std::sync::MutexGuard<'static, ()>)> {
    let ngx = dlss::ngx()?;
    Some((ngx, dlss::lock()))
}

impl Backend {
    pub(super) fn new(size: [u32; 2], format: DXGI_FORMAT) -> Option<Backend> {
        let runtime = match super::runtime::runtime() {
            Ok(runtime) => runtime,
            Err((why, words)) => {
                tracing::warn!(reason = why.word(), "frame warp: NGX's warp is not available, the engine's own warp is used: {words}");
                return None;
            }
        };
        if dlss::ngx().is_none() {
            tracing::warn!("frame warp: NGX is not ready on this card, the engine's own warp is used");
            return None;
        }
        tracing::info!(version = runtime.version, runtime = %runtime.path.display(), "frame warp: NGX's warp asked for (COROQ_FRAME_WARP_BACKEND=ngx)");
        Some(Backend {
            function: None,
            former: Vec::new(),
            output: texture(size, format, true, UAV)?,
            size,
            retried: false,
            failed: false,
            frame: 0,
            cameras: Box::new([super::pose::IDENTITY; 4]),
        })
    }

    pub(super) fn usable(&self) -> bool {
        !self.failed
    }

    pub(super) fn output(&self) -> &ID3D12Resource {
        &self.output
    }

    fn give_up_function(&mut self, ngx: &dlss::Ngx) {
        let Some(function) = self.function.take() else { return };
        if former_waits() {
            self.former.push((Instant::now(), function));
        } else {
            function.release(ngx);
        }
    }

    fn let_go_of_former(&mut self, ngx: &dlss::Ngx) {
        self.former.extract_if(.., |(since, _)| since.elapsed() >= RETIRE_AFTER).for_each(|(_, function)| function.release(ngx));
    }

    fn make(&mut self, list: &ID3D12GraphicsCommandList, ngx: &dlss::Ngx) -> bool {
        self.give_up_function(ngx);
        let mut params = std::ptr::null_mut();
        if !dlss::succeeded(unsafe { (ngx.allocate)(&mut params) }) || params.is_null() {
            return false;
        }
        let map = Map { params, layout: ngx.layout };
        map.set_u32(c"Latewarp.Output.Width", self.size[0]);
        map.set_u32(c"Latewarp.Output.Height", self.size[1]);
        let mut handle = std::ptr::null_mut();
        let code = unsafe { (ngx.create)(list.as_raw(), FEATURE_ID, params, &mut handle) };
        if !dlss::succeeded(code) || handle.is_null() {
            tracing::warn!(code = format_args!("{code:#x}"), "frame warp: NGX did not make its warp, the engine's own warp is used");
            unsafe { (ngx.destroy)(params) };
            return false;
        }
        self.function = Some(Function { handle, params });
        if let Ok(runtime) = super::runtime::runtime()
            && let Err(why) = super::runtime::loaded_is_checked(runtime)
        {
            tracing::warn!("frame warp: {why}; the engine's own warp is used");
            self.give_up_function(ngx);
            return false;
        }
        true
    }

    fn fill(&mut self, ngx: &dlss::Ngx, source: &ID3D12Resource, depth: &ID3D12Resource, cameras: &NgxCameras, render: [u32; 2], inverted: bool) {
        *self.cameras = *cameras;
        let Some(function) = &self.function else { return };
        let map = Map { params: function.params, layout: ngx.layout };
        map.set_resource(c"Latewarp.HudlessColor", source.as_raw());
        map.set_resource(c"Latewarp.Backbuffer", source.as_raw());
        map.set_resource(c"Depth", depth.as_raw());
        map.set_resource(c"Output", self.output.as_raw());
        for name in NOT_GIVEN {
            map.set_resource(name, std::ptr::null_mut());
        }
        for (name, camera) in CAMERAS.iter().zip(self.cameras.iter()) {
            map.set_pointer(name, camera.as_ptr().cast());
        }
        let full = [0, 0, self.size[0], self.size[1]];
        let rects = [full, full, [0, 0, render[0], render[1]], full];
        for (names, rect) in rectangles().iter().zip(rects) {
            for (name, value) in names.iter().zip(rect) {
                map.set_u32(name, value);
            }
        }
        map.set_i32(c"Latewarp.DepthInverted", i32::from(inverted));
        map.set_i32(c"Latewarp.IsRenderedFrame", 0);
        map.set_u32(c"Latewarp.EvalFlags", 0);
        map.set_u32(c"Latewarp.UsePremultiplyUIAlpha", 0);
        self.frame = self.frame.wrapping_add(1);
        map.set_u32(c"Latewarp.FrameID", self.frame);
    }

    fn run(&self, list: &ID3D12GraphicsCommandList, ngx: &dlss::Ngx) -> u32 {
        let Some(function) = &self.function else { return NOT_MADE };
        unsafe { (ngx.evaluate)(list.as_raw(), function.handle, function.params, std::ptr::null()) }
    }

    pub(super) fn evaluate(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        source: &ID3D12Resource,
        depth: &ID3D12Resource,
        cameras: &NgxCameras,
        render: [u32; 2],
        inverted: bool,
    ) -> bool {
        if self.failed && self.former.is_empty() {
            return false;
        }
        let Some((ngx, _held)) = core() else { return false };
        self.let_go_of_former(ngx);
        if self.failed {
            return false;
        }
        if self.function.is_none() && !self.make(list, ngx) {
            self.failed = true;
            return false;
        }
        self.fill(ngx, source, depth, cameras, render, inverted);
        let mut result = self.run(list, ngx);
        if !dlss::succeeded(result) && !self.retried && self.former.len() < MOST_FORMER {
            self.retried = true;
            tracing::warn!(code = format_args!("{result:#x}"), "frame warp: NGX's warp failed once, made again");
            if self.make(list, ngx) {
                self.fill(ngx, source, depth, cameras, render, inverted);
                result = self.run(list, ngx);
            }
        }
        if !dlss::succeeded(result) {
            tracing::warn!(code = format_args!("{result:#x}"), "frame warp: NGX's warp failed, the engine's own warp is used from now on");
            self.failed = true;
            if former_waits() {
                self.give_up_function(ngx);
            }
            return false;
        }
        self.retried = false;
        unsafe { list.ResourceBarrier(&[transition(&self.output, UAV, READ)]) };
        true
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Some((ngx, _held)) = core() {
            let functions = self.function.take().into_iter().chain(self.former.drain(..).map(|(_, function)| function));
            functions.for_each(|function| function.release(ngx));
        }
    }
}

#[cfg(test)]
mod former_tests {
    use super::*;
    use crate::presentation::upscale::ngx_for_test;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_DIRECT, ID3D12CommandAllocator};
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

    const SIZE: [u32; 2] = [64, 64];
    static MADE: AtomicU32 = AtomicU32::new(0);
    static ASKED: AtomicU32 = AtomicU32::new(0);
    static FAILS_OFTEN: AtomicBool = AtomicBool::new(false);
    static GONE: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    unsafe extern "C" fn create(_: *mut c_void, _: i32, _: *mut Params, handle: *mut *mut c_void) -> u32 {
        unsafe { handle.write((MADE.fetch_add(1, Relaxed) as usize + 1) as *mut c_void) };
        1
    }

    unsafe extern "C" fn evaluate(_: *mut c_void, _: *const c_void, _: *const Params, _: *const c_void) -> u32 {
        let asked = ASKED.fetch_add(1, Relaxed);
        if asked == 1 || FAILS_OFTEN.load(Relaxed) && asked.is_multiple_of(2) { NOT_MADE } else { 1 }
    }

    unsafe extern "C" fn release(handle: *mut c_void) -> u32 {
        GONE.lock().expect("what went").push(handle as usize);
        1
    }

    fn gone() -> Vec<usize> {
        GONE.lock().expect("what went").clone()
    }

    #[test]
    fn a_warp_made_again_lets_the_images_before_end_with_theirs() {
        let name = "a_warp_made_again_lets_the_images_before_end_with_theirs";
        if !is_the_child() {
            return ["1", "0"].into_iter().for_each(|waits| in_a_process_with(module_path!(), name, true, &[(FORMER, waits)]));
        }
        let waits = std::env::var(FORMER).as_deref() != Ok("0");
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        dlss::Ngx::for_test([ngx_for_test::allocate; 2], ngx_for_test::destroy, create, evaluate, release);
        let list: ID3D12GraphicsCommandList = unsafe {
            let from: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &from, None).expect("a list")
        };
        let [source, depth] = [(); 2].map(|_| texture(SIZE, DXGI_FORMAT_R8G8B8A8_UNORM, false, READ).expect("a picture"));
        let mut warp = Backend {
            function: None,
            former: Vec::new(),
            output: texture(SIZE, DXGI_FORMAT_R8G8B8A8_UNORM, true, UAV).expect("its output"),
            size: SIZE,
            retried: false,
            failed: false,
            frame: 0,
            cameras: Box::new([super::super::pose::IDENTITY; 4]),
        };
        let image = |warp: &mut Backend| warp.evaluate(&list, &source, &depth, &[super::super::pose::IDENTITY; 4], SIZE, false);
        assert!(image(&mut warp) && gone().is_empty());
        assert!(image(&mut warp), "it fails once and is made again");
        let (once, all) = if waits { (vec![], vec![1]) } else { (vec![1], vec![1]) };
        assert_eq!((MADE.load(Relaxed), gone()), (2, once), "the image before may still use the first one");
        warp.former.iter_mut().for_each(|(since, _)| *since -= RETIRE_AFTER);
        assert!(image(&mut warp));
        assert_eq!(gone(), all, "no image uses it any more");
        if !waits {
            drop(warp);
            return assert_eq!(gone(), [1, 2]);
        }
        ASKED.store(2, Relaxed);
        FAILS_OFTEN.store(true, Relaxed);
        let answered: Vec<bool> = (0..5).map(|_| image(&mut warp)).collect();
        assert_eq!(answered, [true, true, true, false, false], "made again at each image, it is given up");
        assert_eq!((MADE.load(Relaxed), warp.former.len(), gone()), (5, MOST_FORMER + 1, vec![1]));
        warp.former.iter_mut().for_each(|(since, _)| *since -= RETIRE_AFTER);
        assert!(!image(&mut warp) && warp.former.is_empty(), "given up, it still lets go of them");
        assert_eq!(gone(), [1, 2, 3, 4, 5]);
    }
}
