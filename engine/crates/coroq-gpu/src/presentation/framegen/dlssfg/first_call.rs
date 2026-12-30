// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT};

use super::{
    AHEAD, AHEAD_WAIT, Ahead, Camera, Evaluation, Feature, INPUT_REST, InputCopies, Inputs, Made, NgxFeature, Of, Pictures, Uses, View,
    camera, evaluate_in_turn, held, planes, succeeded, texture,
};
use crate::host::Host;
use crate::presentation::framegen::automatic;
use crate::presentation::upscale::{goes_on_in_play, ngx_lock, rr};

pub(super) const SWITCH: &str = "COROQ_FG_FIRST_CALL_AHEAD";

fn asked_for(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let (asked, goes_on) = (asked_for(std::env::var(SWITCH).ok().as_deref()), goes_on_in_play());
        tracing::info!(
            asked,
            on = asked && goes_on,
            "DLSS frame generation: NVIDIA's part of it is called for the first time {} ({SWITCH}: off unless 1, and only with \
             COROQ_UPSCALER_GOES_ON, or the upscaler would wait for that call)",
            if asked && goes_on { "as soon as it is made, off the presenting thread" } else { "by the first picture that needs it" }
        );
        asked && goes_on
    })
}

struct Blank {
    pictures: Pictures,
    inputs: Inputs,
    view: View,
}

fn megabytes(made: Made) -> u64 {
    let [picture, render] = [[made.picture.0, made.picture.1], made.render].map(|[width, height]| u64::from(width) * u64::from(height));
    (picture * 16 + render * 8).div_ceil(1 << 20)
}

impl Blank {
    fn of(made: Made) -> Option<Blank> {
        let of_size = |[width, height]: [u32; 2], format: DXGI_FORMAT| D3D12_RESOURCE_DESC {
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..planes::scene_desc((width, height, format.0))
        };
        let (width, height, format) = made.picture;
        let kept = texture(&of_size([width, height], DXGI_FORMAT(format)), INPUT_REST)?;
        let generated = vec![texture(&planes::scene_desc(made.picture), D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?];
        let formats = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
        let [depth, vectors] = formats.map(|format| texture(&of_size(made.render, format), INPUT_REST));
        let copies = Arc::new(InputCopies {
            id: 0,
            depth: depth?,
            vectors: vectors?,
            made_for: formats.map(|format| (u64::from(made.render[0]), made.render[1], format.0)),
            repair: OnceLock::new(),
            before: OnceLock::new(),
            read_by: Mutex::new(None),
        });
        let camera = Camera { matrix: camera::IDENTITY, near: 0.1, far: 1000.0, fov_degrees: 60.0, aspect: width as f32 / height.max(1) as f32 };
        let inputs = Inputs {
            copies,
            render: made.render,
            vectors_size: made.render,
            vectors_scale: [1.0; 2],
            jitter: [0.0; 2],
            reset: true,
            planes: [camera.near, camera.far],
            fov: camera.fov_degrees.to_radians(),
            depth_inverted: true,
            vectors_jittered: false,
            vectors_at_output: false,
            camera: Some(camera),
            warp_input: None,
            serial: 0,
            nr_epoch: 0,
        };
        let view = View::of(&camera, &inputs)?;
        let pictures = Pictures {
            kept,
            small: OnceLock::new(),
            generated,
            uses: Arc::new(Uses::default()),
            over: Vec::new(),
            made_for: made.picture,
            over_for: Vec::new(),
        };
        Some(Blank { pictures, inputs, view })
    }

    fn records(&self, list: &ID3D12GraphicsCommandList, feature: &NgxFeature) -> (u32, Duration) {
        let evaluation = Evaluation {
            feature,
            pictures: &self.pictures,
            inputs: &self.inputs,
            depth: &self.inputs.copies.depth,
            vectors: &self.inputs.copies.vectors,
            view: &self.view,
            clip_to_earlier: camera::IDENTITY,
            earlier_to_clip: camera::IDENTITY,
            reset: true,
            count: 1,
            hudless: Some(&self.pictures.kept),
            input: &self.pictures.kept,
            tried: None,
        };
        let told = ngx_lock::announce();
        let _held = told.lock();
        let began = Instant::now();
        (evaluate_in_turn(list, &evaluation, 1), began.elapsed())
    }
}

pub(super) fn called(feature: Feature) -> Option<Feature> {
    let Of::Ngx(ngx) = &feature.of else { return Some(feature) };
    if !on() {
        return Some(feature);
    }
    let made = feature.made_for;
    let still_wanted = || matches!(&*held(&AHEAD), Some(Ahead::Making(making)) if *making == made);
    let needs = megabytes(made);
    let room = automatic::room_now();
    let waited_for = rr::relied_on();
    if waited_for || !still_wanted() || room.is_some_and(|room| !room.holds(needs)) {
        tracing::info!(needs_mb = needs, ?room, ray_reconstruction = waited_for, "DLSS frame generation: its first call is left to the first picture");
        return Some(feature);
    }
    let Some(_inside) = ngx_lock::enter() else { return Some(feature) };
    let Some(host) = crate::host::host() else { return Some(feature) };
    let began = Instant::now();
    match first(host, ngx, made) {
        Ok((result, call)) => {
            tracing::info!(
                result = format_args!("{result:#x}"),
                well = succeeded(result),
                call_ms = format_args!("{:.1}", call.as_secs_f64() * 1e3),
                in_all_ms = format_args!("{:.1}", began.elapsed().as_secs_f64() * 1e3),
                "DLSS frame generation: its first call made ahead, off the presenting thread, on a black picture nobody sees"
            );
            Some(feature)
        }
        Err(Fault::NotCalled(why)) => {
            tracing::warn!("DLSS frame generation: its first call is left to the first picture: {why}");
            Some(feature)
        }
        Err(Fault::NotRun(why)) => {
            tracing::warn!("DLSS frame generation: its first call did not run, the part is let go: {why}");
            None
        }
        Err(Fault::StillRead) => {
            tracing::warn!("DLSS frame generation: the card did not finish its first call in {AHEAD_WAIT:?}: the part is left alone and refused");
            std::mem::forget(feature);
            None
        }
    }
}

enum Fault {
    NotCalled(String),
    NotRun(String),
    StillRead,
}

fn first(host: &Host, feature: &NgxFeature, made: Made) -> Result<(u32, Duration), Fault> {
    let blank = Blank::of(made).ok_or_else(|| Fault::NotCalled("no textures for it".to_owned()))?;
    let not_called = |e: windows::core::Error| Fault::NotCalled(e.to_string());
    let not_run = |e: windows::core::Error| Fault::NotRun(e.to_string());
    unsafe {
        let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(not_called)?;
        let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).map_err(not_called)?;
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(not_called)?;
        let (result, call) = blank.records(&list, feature);
        list.Close().map_err(not_run)?;
        host.run_own(&list, &fence, 1).map_err(not_run)?;
        let began = Instant::now();
        while fence.GetCompletedValue() < 1 {
            if began.elapsed() > AHEAD_WAIT {
                std::mem::forget((allocator, list, fence, blank));
                return Err(Fault::StillRead);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok((result, call))
    }
}

#[test]
fn only_a_one_calls_it_ahead_and_a_black_picture_takes_what_is_told() {
    assert_eq!([None, Some("0"), Some("yes"), Some(" 1 ")].map(asked_for), [false, false, false, true]);
    let made = |render| Made::by_dlss((2560, 1440, 28), render);
    assert_eq!([[2560, 1440], [1712, 960]].map(|render| megabytes(made(render))), [85, 69]);
}
