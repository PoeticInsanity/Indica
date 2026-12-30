// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET,
    ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};

use crate::host::{HostList, transition};
use crate::presentation::display::Layout;
use crate::presentation::framegen::hudless;
use crate::presentation::planes::Filter;

pub(super) const UI_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

pub(super) const RECOMPOSE_AFTER: u32 = 8;

const MOST: usize = 8;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch(std::env::var("COROQ_SL_HUDLESS_DRAWN").ok().as_deref());
        tracing::info!(
            on,
            "frame generation through Streamline: the frame without the interface {} (COROQ_SL_HUDLESS_DRAWN)",
            if on {
                "drawn as the back buffer is, in the swap chain's format, from the copy in front of the interface or \
                 from the picture where the interface is a plane of its own"
            } else {
                "given as the copy in front of the interface, only where the picture fills the window"
            }
        );
        on
    })
}

pub(super) fn ui_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch(std::env::var("COROQ_SL_UI").ok().as_deref());
        tracing::info!(
            on,
            "frame generation through Streamline: the interface planes {} (COROQ_SL_UI)",
            if on {
                "drawn alone into a texture of their own, tagged as the interface's colour and alpha, and laid over the \
                 generated frames again once they come in a row"
            } else {
                "left to the difference between the back buffer and the frame without them"
            }
        );
        on
    })
}

fn switch(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| {
        v == "0" || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("no")
    })
}

pub(crate) struct Texture {
    pub(super) texture: ID3D12Resource,
}

struct Ring {
    made_for: ([u32; 2], i32),
    textures: Vec<Arc<Texture>>,
}

static HUDLESS: Mutex<Option<Ring>> = Mutex::new(None);
static UI: Mutex<Option<Ring>> = Mutex::new(None);

pub(super) struct Drawn {
    pub(super) hudless: Arc<Texture>,
    pub(super) ui: Option<Arc<Texture>>,
    pub(super) format: DXGI_FORMAT,
    pub(super) size: [u32; 2],
    pub(super) copy: Option<Arc<hudless::Picture>>,
}

static DRAWN: Mutex<Option<Option<Drawn>>> = Mutex::new(None);

static FULL: AtomicU64 = AtomicU64::new(0);

static MADE: AtomicBool = AtomicBool::new(false);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Copy,
    Scene,
    Whole,
}

fn source_of(copy: bool, one_plane: bool, whole: bool) -> Option<Source> {
    match (copy, one_plane, whole) {
        (true, _, _) => Some(Source::Copy),
        (false, true, _) => None,
        (false, false, true) => Some(Source::Whole),
        (false, false, false) => Some(Source::Scene),
    }
}

pub(super) fn wants_recomposition(run: u32, on: bool) -> bool {
    run > 0 && (on || run >= RECOMPOSE_AFTER)
}

fn acquire(ring: &Mutex<Option<Ring>>, size: [u32; 2], format: DXGI_FORMAT, most: usize, what: &str) -> Option<Arc<Texture>> {
    let made_for = (size, format.0);
    let mut ring = held(ring);
    if ring.as_ref().is_none_or(|r| r.made_for != made_for) {
        *ring = Some(Ring { made_for, textures: Vec::new() });
    }
    let ring = ring.as_mut()?;
    if let Some(free) = ring.textures.iter().find(|t| Arc::strong_count(t) == 1) {
        return Some(free.clone());
    }
    if ring.textures.len() >= most {
        FULL.fetch_add(1, Relaxed);
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                textures = ring.textures.len(),
                "frame generation through Streamline: every texture of {what} still in use by earlier presents; none \
                 is drawn for this one (said once; counted)"
            );
        }
        return None;
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    };
    let texture = crate::presentation::framegen::dlssfg::texture(&desc, hudless::REST)?;
    crate::host::name(&texture, || format!("frame generation through Streamline: {what}"));
    let made = Arc::new(Texture { texture });
    ring.textures.push(made.clone());
    MADE.store(true, Relaxed);
    tracing::debug!(
        textures = ring.textures.len(),
        picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
        "frame generation through Streamline: a texture of {what} made"
    );
    Some(made)
}

fn most() -> usize {
    super::buffers().map_or(MOST, |b| (super::window(b) + 3).min(MOST))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    host: &crate::host::Host,
    copy_list: &HostList,
    layout: &Layout,
    format: DXGI_FORMAT,
    scene: &ID3D12Resource,
    scene_format: DXGI_FORMAT,
    filter: Option<Filter>,
    whole: bool,
    one_plane: bool,
    copy: Option<Arc<hudless::Picture>>,
    panel: bool,
    interface: impl FnOnce(&ID3D12Resource, DXGI_FORMAT) -> bool,
) {
    *held(&DRAWN) = Some(None);
    let Some(source) = source_of(copy.is_some(), one_plane, whole) else { return };
    let size = layout.buffers;
    let most = most();
    let Some(target) = acquire(&HUDLESS, size, format, most, "the frame without the interface") else { return };
    let list: &ID3D12GraphicsCommandList = &copy_list.list;
    let drawn = unsafe {
        match source {
            Source::Copy | Source::Scene => {
                let from = match (&copy, source) {
                    (Some(picture), Source::Copy) => &picture.texture,
                    _ => scene,
                };
                list.ResourceBarrier(&[transition(&target.texture, hudless::REST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
                if source == Source::Copy {
                    list.ResourceBarrier(&[transition(from, hudless::REST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)]);
                }
                crate::presentation::planes::bars(host, list, &target.texture, layout);
                let drawn = crate::presentation::planes::record_scene(host, list, &target.texture, (layout, format), (from, scene_format), filter);
                if source == Source::Copy {
                    list.ResourceBarrier(&[transition(from, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, hudless::REST)]);
                }
                list.ResourceBarrier(&[transition(&target.texture, D3D12_RESOURCE_STATE_RENDER_TARGET, hudless::REST)]);
                drawn
            }
            Source::Whole => {
                let desc = scene.GetDesc();
                let fits = [desc.Width as u32, desc.Height] == size
                    && crate::host::display_format(desc.Format).is_some_and(|f| f == format);
                if fits {
                    list.ResourceBarrier(&[transition(&target.texture, hudless::REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
                    list.CopyResource(&target.texture, scene);
                    list.ResourceBarrier(&[transition(&target.texture, D3D12_RESOURCE_STATE_COPY_DEST, hudless::REST)]);
                } else {
                    static SAID: AtomicBool = AtomicBool::new(false);
                    if !SAID.swap(true, Relaxed) {
                        tracing::warn!(
                            picture = format_args!("{}x{} format {}", desc.Width, desc.Height, desc.Format.0),
                            window = format_args!("{}x{} format {}", size[0], size[1], format.0),
                            "frame generation through Streamline: the picture copied whole does not fit the window; no \
                             frame without the interface is given (said once)"
                        );
                    }
                }
                fits
            }
        }
    };
    if !drawn {
        return;
    }
    copy_list.keep(&target.texture);
    if let Some(picture) = &copy {
        copy_list.keep(&picture.texture);
    }
    static KIND: Mutex<Option<Source>> = Mutex::new(None);
    if held(&KIND).replace(source) != Some(source) {
        tracing::info!(
            from = ?source,
            picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
            "frame generation through Streamline: the frame without the interface drawn as the back buffer"
        );
    }
    let ui = (source != Source::Copy && !panel && ui_on())
        .then(|| ui_alone(host, copy_list, size, most, interface))
        .flatten();
    *held(&DRAWN) = Some(Some(Drawn { hudless: target, ui, format, size, copy }));
}

fn ui_alone(
    host: &crate::host::Host,
    copy_list: &HostList,
    size: [u32; 2],
    most: usize,
    interface: impl FnOnce(&ID3D12Resource, DXGI_FORMAT) -> bool,
) -> Option<Arc<Texture>> {
    let target = acquire(&UI, size, UI_FORMAT, most, "the interface alone")?;
    let list: &ID3D12GraphicsCommandList = &copy_list.list;
    unsafe {
        list.ResourceBarrier(&[transition(&target.texture, hudless::REST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
        let rtv = host.rtv(0, Some(&target.texture), None);
        list.ClearRenderTargetView(rtv, &[0.0; 4], None);
    }
    let drawn = interface(&target.texture, UI_FORMAT);
    unsafe {
        list.ResourceBarrier(&[transition(&target.texture, D3D12_RESOURCE_STATE_RENDER_TARGET, hudless::REST)]);
    }
    copy_list.keep(&target.texture);
    drawn.then_some(target)
}

pub(super) fn take() -> Option<Option<Drawn>> {
    held(&DRAWN).take()
}

pub(super) fn with_drawn<R>(f: impl FnOnce(Option<&Option<Drawn>>) -> R) -> R {
    let drawn = held(&DRAWN);
    f(drawn.as_ref())
}

pub(super) fn forget() {
    *held(&DRAWN) = None;
    *held(&HUDLESS) = None;
    *held(&UI) = None;
    MADE.store(false, Relaxed);
}

pub(super) fn release_idle() -> usize {
    if !MADE.load(Relaxed) || hudless::looking() {
        return 0;
    }
    let rings = [held(&HUDLESS).take(), held(&UI).take()];
    let drawn = held(&DRAWN).take();
    MADE.store(false, Relaxed);
    let textures = rings.iter().flatten().map(|r| r.textures.len()).sum();
    crate::host::retire((rings, drawn));
    textures
}

#[cfg(test)]
mod checks {
    use super::*;

    #[test]
    fn the_frame_without_the_interface_is_the_copy_then_the_picture() {
        assert_eq!(source_of(true, true, false), Some(Source::Copy));
        assert_eq!(source_of(true, false, true), Some(Source::Copy));
        assert_eq!(source_of(false, true, false), None);
        assert_eq!(source_of(false, false, true), Some(Source::Whole));
        assert_eq!(source_of(false, false, false), Some(Source::Scene));
    }

    #[test]
    fn recomposition_waits_for_a_run_and_stops_at_once() {
        assert!(!wants_recomposition(0, false));
        assert!(!wants_recomposition(0, true));
        assert!(!wants_recomposition(RECOMPOSE_AFTER - 1, false));
        assert!(wants_recomposition(RECOMPOSE_AFTER, false));
        assert!(wants_recomposition(1, true));
    }

    #[test]
    fn the_switches_read_off_words() {
        assert!(switch(None));
        assert!(switch(Some("1")));
        assert!(!switch(Some("0")));
        assert!(!switch(Some(" Off ")));
    }
}
