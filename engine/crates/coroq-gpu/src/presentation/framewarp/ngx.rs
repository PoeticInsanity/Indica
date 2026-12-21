// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, c_void};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::Interface;

use super::pose::NgxCameras;
use super::warp::{READ, UAV, texture};
use crate::host::transition;
use crate::presentation::upscale::dlss::{self, Map, Params};

const FEATURE_ID: i32 = 15;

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

pub(super) struct Backend {
    handle: *mut c_void,
    params: *mut Params,
    output: ID3D12Resource,
    size: [u32; 2],
    made: bool,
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
            handle: std::ptr::null_mut(),
            params: std::ptr::null_mut(),
            output: texture(size, format, true, UAV)?,
            size,
            made: false,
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

    fn release(&mut self, ngx: &dlss::Ngx) {
        let handle = std::mem::replace(&mut self.handle, std::ptr::null_mut());
        let params = std::mem::replace(&mut self.params, std::ptr::null_mut());
        unsafe {
            if !handle.is_null() {
                (ngx.release)(handle);
            }
            if !params.is_null() {
                (ngx.destroy)(params);
            }
        }
        self.made = false;
    }

    fn make(&mut self, list: &ID3D12GraphicsCommandList, ngx: &dlss::Ngx) -> bool {
        self.release(ngx);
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
        self.handle = handle;
        self.params = params;
        self.made = true;
        if let Ok(runtime) = super::runtime::runtime()
            && let Err(why) = super::runtime::loaded_is_checked(runtime)
        {
            tracing::warn!("frame warp: {why}; the engine's own warp is used");
            self.release(ngx);
            return false;
        }
        true
    }

    fn fill(&mut self, ngx: &dlss::Ngx, source: &ID3D12Resource, depth: &ID3D12Resource, cameras: &NgxCameras, render: [u32; 2], inverted: bool) {
        *self.cameras = *cameras;
        let map = Map { params: self.params, layout: ngx.layout };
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

    pub(super) fn evaluate(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        source: &ID3D12Resource,
        depth: &ID3D12Resource,
        cameras: &NgxCameras,
        render: [u32; 2],
        inverted: bool,
    ) -> bool {
        if self.failed {
            return false;
        }
        let Some((ngx, _held)) = core() else { return false };
        if !self.made && !self.make(list, ngx) {
            self.failed = true;
            return false;
        }
        self.fill(ngx, source, depth, cameras, render, inverted);
        let mut result = unsafe { (ngx.evaluate)(list.as_raw(), self.handle, self.params, std::ptr::null()) };
        if !dlss::succeeded(result) && !self.retried {
            self.retried = true;
            tracing::warn!(code = format_args!("{result:#x}"), "frame warp: NGX's warp failed once, made again");
            if self.make(list, ngx) {
                self.fill(ngx, source, depth, cameras, render, inverted);
                result = unsafe { (ngx.evaluate)(list.as_raw(), self.handle, self.params, std::ptr::null()) };
            }
        }
        if !dlss::succeeded(result) {
            tracing::warn!(code = format_args!("{result:#x}"), "frame warp: NGX's warp failed, the engine's own warp is used from now on");
            self.failed = true;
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
            self.release(ngx);
        }
    }
}
