// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::{
    DISPLAY_RESOLUTION_MV, DispatchUpscale, FSR4_REFUSED, Handle, INPUT_SLOTS, OUTPUT_SLOT, Running, Terms, make, runs,
};
use crate::presentation::upscale::ahead::Ahead;
use crate::presentation::upscale::ffx::models::{self, Refusal, Turn};
use crate::presentation::upscale::ffx::{self, Header};
use crate::presentation::upscale::ngx_lock;

pub(super) fn used() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_FSR4_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            "FSR 4: {} (COROQ_FSR4_AHEAD: on unless 0)",
            if on {
                "its programs are made on a thread of their own while FSR 3.1 draws, and no picture waits for them"
            } else {
                "its programs are made on the title's thread, at the first picture that needs them"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

static MAKING: AtomicU32 = AtomicU32::new(0);

pub(super) fn making() -> bool {
    MAKING.load(Relaxed) > 0
}

struct Told(());

fn announce() -> Told {
    MAKING.fetch_add(1, Relaxed);
    Told(())
}

impl Drop for Told {
    fn drop(&mut self) {
        MAKING.fetch_sub(1, Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mode {
    render: [u32; 2],
    upscale: [u32; 2],
    sharpen: u8,
    flags: u32,
}

#[derive(Clone, Copy)]
struct Picture(DispatchUpscale);

unsafe impl Send for Picture {}

impl Picture {
    fn like(title: &DispatchUpscale) -> Self {
        let resources = [ffx::Resource::NONE; 7];
        let header = Header::new(ffx::DISPATCH_UPSCALE);
        Self(DispatchUpscale { header, command_list: std::ptr::null_mut(), resources, reset: 1, ..*title })
    }

    fn first_of(terms: &Terms) -> Self {
        Self(DispatchUpscale {
            header: Header::new(ffx::DISPATCH_UPSCALE),
            command_list: std::ptr::null_mut(),
            resources: [ffx::Resource::NONE; 7],
            jitter: [0.0; 2],
            vectors_scale: [1.0; 2],
            render: terms.max_render,
            upscale: terms.max_upscale,
            sharpen: 0,
            sharpness: 0.0,
            frame_ms: 16.7,
            pre_exposure: 1.0,
            reset: 1,
            planes: [0.1, 10_000.0],
            fov: 1.0,
            meters: 1.0,
            flags: 0,
        })
    }

    fn mode(&self) -> Mode {
        let DispatchUpscale { render, upscale, sharpen, flags, .. } = self.0;
        Mode { render, upscale, sharpen, flags }
    }

    fn on(&self, aside: &Aside) -> DispatchUpscale {
        let mut dispatch = DispatchUpscale { command_list: aside.list.as_raw(), ..self.0 };
        for (slot, texture) in INPUT_SLOTS.into_iter().chain([OUTPUT_SLOT]).zip(&aside.textures) {
            let state = if slot == OUTPUT_SLOT { ffx::STATE_UNORDERED_ACCESS } else { ffx::STATE_COMPUTE_READ };
            dispatch.resources[slot] = ffx::resource(texture, state);
        }
        dispatch
    }
}

struct Aside {
    list: ID3D12GraphicsCommandList,
    _allocator: ID3D12CommandAllocator,
    textures: [ID3D12Resource; 4],
}

fn without_memory(device: &ID3D12Device, [width, height]: [u32; 2], format: DXGI_FORMAT) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_64KB_UNDEFINED_SWIZZLE,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateReservedResource(&desc, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, None, &mut made)? };
    made.ok_or_else(windows::core::Error::empty)
}

impl Aside {
    fn new(device: &ID3D12Device, terms: &Terms) -> windows::core::Result<Self> {
        let texture = |size, format| without_memory(device, size, format);
        let (render, upscale) = (terms.max_render, terms.max_upscale);
        let vectors = if terms.flags & DISPLAY_RESOLUTION_MV != 0 { upscale } else { render };
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let allocator: ID3D12CommandAllocator = unsafe { device.CreateCommandAllocator(kind)? };
        Ok(Self {
            list: unsafe { device.CreateCommandList(0, kind, &allocator, None)? },
            _allocator: allocator,
            textures: [
                texture(render, DXGI_FORMAT_R16G16B16A16_FLOAT)?,
                texture(render, DXGI_FORMAT_R32_FLOAT)?,
                texture(vectors, DXGI_FORMAT_R16G16_FLOAT)?,
                texture(upscale, DXGI_FORMAT_R16G16B16A16_FLOAT)?,
            ],
        })
    }
}

static READY_BEFORE: Mutex<Vec<(u64, Terms)>> = Mutex::new(Vec::new());

fn ready_before() -> std::sync::MutexGuard<'static, Vec<(u64, Terms)>> {
    READY_BEFORE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(super) fn forget_ready() {
    ready_before().clear();
}

pub(super) struct Ready {
    pub(super) handle: Handle,
    pub(super) running: Option<Running>,
}

pub(super) struct Coming {
    wanted: Option<u64>,
    maker: Ahead<Ready>,
    begun: bool,
    tried: Vec<Mode>,
}

impl Coming {
    pub(super) fn of(wanted: Option<u64>) -> Self {
        Self { wanted, maker: Ahead::of("FSR 4"), begun: false, tried: Vec::new() }
    }

    pub(super) fn is_ready_for(wanted: u64, terms: &Terms) -> bool {
        ready_before().contains(&(wanted, *terms))
    }

    pub(super) fn turn(&self) -> Turn {
        if self.wanted.is_some() { Turn::DrawsWhatIsReady } else { Turn::Draws }
    }

    pub(super) fn begin(&mut self, terms: &Terms, title: Option<&DispatchUpscale>) {
        let Some(wanted) = self.wanted.filter(|_| !self.begun && !FSR4_REFUSED.load(Relaxed)) else { return };
        let picture = title.map_or_else(|| Picture::first_of(terms), Picture::like);
        if self.tried.contains(&picture.mode()) {
            tracing::warn!(mode = ?picture.mode(), "FSR 4: made ready for this mode and still not whole: FSR 3.1 goes on drawing");
            self.wanted = None;
            return;
        }
        self.tried.push(picture.mode());
        self.begun = true;
        crate::presentation::splash::launcher_state("fsr4", "early");
        let (terms, told) = (*terms, announce());
        self.maker.begin(move |context| {
            let ready = make_ready(wanted, &terms, &picture, context);
            drop(told);
            ready.into_iter().collect()
        });
    }

    pub(super) fn taken(&mut self) -> Option<Ready> {
        if !self.begun {
            return None;
        }
        if !self.maker.ends_within(Duration::ZERO) {
            self.maker.went_on_without();
            return None;
        }
        self.begun = false;
        let ready = self.maker.take().pop();
        if ready.is_none() {
            self.wanted = None;
        }
        ready
    }

    #[cfg(test)]
    pub(super) fn ends_within(&self, patience: Duration) -> bool {
        self.maker.ends_within(patience)
    }
}

fn below_the_title() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

fn make_ready(wanted: u64, terms: &Terms, picture: &Picture, context: &Weak<AtomicU64>) -> Option<Ready> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    below_the_title();
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let _inside = ngx_lock::enter()?;
    let asked = || context.strong_count() > 0 && !FSR4_REFUSED.load(Relaxed) && !ffx::device_removed();
    made(wanted, terms, picture, asked).unwrap_or_else(|why| {
        tracing::warn!("FSR 4: not made ready, FSR 3.1 goes on drawing: {why}");
        None
    })
}

fn made(wanted: u64, terms: &Terms, picture: &Picture, asked: impl Fn() -> bool) -> Result<Option<Ready>, String> {
    let (Some(api), Some(host)) = (ffx::api(), crate::host::host().filter(|_| asked())) else { return Ok(None) };
    let began = Instant::now();
    let offered = ffx::versions(ffx::CREATE_UPSCALE);
    let context = || {
        let refused = |code| format!("the runtime refused its context ({code})");
        let mut handle = make(api, terms, &offered, vec![Some(wanted)]).map_err(refused)?;
        let running = runs(&mut handle);
        Ok::<_, String>(Ready { handle, running })
    };
    let Ready { handle: mut first, .. } = context()?;
    let aside = Aside::new(&host.device, terms).map_err(|e| format!("there is no list to record it on ({e})"))?;
    let dispatch = picture.on(&aside);
    let (result, refused) =
        models::watched(Turn::MakesReady, || unsafe { (api.dispatch)(&mut first.0, &dispatch.header) });
    drop((aside, first));
    if let Some(Refusal::ByDriver(code)) = refused {
        super::refused_by_the_driver(code);
        return Ok(None);
    }
    if result != ffx::OK {
        return Err(format!("its picture was refused ({result})"));
    }
    let made_ms = began.elapsed().as_secs_f64() * 1e3;
    if !asked() {
        return Ok(None);
    }
    let ready = context()?;
    if picture.mode() == Picture::first_of(terms).mode() {
        ready_before().push((wanted, *terms));
    }
    tracing::info!(
        runs = ready.running.as_ref().map_or_else(|| "?".to_owned(), |r| r.provider.label()),
        light = ready.running.as_ref().is_some_and(|r| r.light),
        mode = ?picture.mode(),
        programs_kept = models::programs_kept(),
        made_ms = format_args!("{made_ms:.0}"),
        ready_ms = format_args!("{:.0}", began.elapsed().as_secs_f64() * 1e3),
        "FSR 4: ready, off the title's thread; it draws from the next picture on"
    );
    Ok(Some(ready))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMS: Terms = Terms { flags: 0x29, max_render: [1712, 960], max_upscale: [2560, 1440], headers: None };

    #[test]
    fn fsr_4_is_made_ready_apart_unless_turned_off() {
        assert!(on_of(None) && on_of(Some("1")) && on_of(Some("")));
        assert!(!on_of(Some("0")) && !on_of(Some(" 0 ")));
    }

    #[test]
    fn a_context_that_does_not_want_fsr_4_begins_nothing_and_makes_its_own_programs() {
        let mut coming = Coming::of(None);
        coming.begin(&TERMS, None);
        assert!(!coming.begun && coming.tried.is_empty() && coming.taken().is_none());
        assert_eq!(coming.turn(), Turn::Draws);
        assert_eq!(Coming::of(Some(4)).turn(), Turn::DrawsWhatIsReady);
    }

    #[test]
    fn a_mode_made_ready_and_still_not_whole_is_not_tried_again() {
        let mut coming = Coming::of(Some(4));
        let title = Picture::first_of(&TERMS).0;
        coming.tried.push(Picture::like(&title).mode());
        coming.begin(&TERMS, Some(&title));
        assert!(!coming.begun && coming.wanted.is_none(), "FSR 3.1 goes on drawing");
    }

    #[test]
    fn the_picture_made_aside_is_the_titles_without_what_belongs_to_it() {
        let title = DispatchUpscale { render: [1280, 720], sharpen: 1, flags: 2, reset: 0, ..Picture::first_of(&TERMS).0 };
        let aside = Picture::like(&DispatchUpscale { command_list: 8 as *mut _, ..title });
        assert_eq!(aside.mode(), Mode { render: [1280, 720], upscale: [2560, 1440], sharpen: 1, flags: 2 });
        assert!(aside.0.command_list.is_null() && aside.0.resources.iter().all(|r| r.resource.is_null()) && aside.0.reset == 1);
        assert_ne!(aside.mode(), Picture::first_of(&TERMS).mode());
    }
}
