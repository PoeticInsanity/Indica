// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RENDER_TARGET_VIEW_DESC, D3D12_RENDER_TARGET_VIEW_DESC_0, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RTV_DIMENSION_TEXTURE2D, D3D12_TEX2D_RTV,
    D3D12_TEXTURE_LAYOUT_UNKNOWN, D3D12_VIEWPORT, ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN};
use windows::core::Interface;

use super::{Bracket, COMPOSITE, COUNTS, DRAWN, LEDGER, Picture, Pool, REST, SCENES, WAITING, bracket_for, held};
use crate::device::object::This;
use crate::host::{HostList, transition};
use crate::submission::barriers::{
    ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COPY_SOURCE, LAYOUT_RENDER_TARGET, LAYOUT_UNORDERED_ACCESS, WHOLE, around,
    layout_permits, record_textures,
};
use crate::textures::resource::HostTexture;

const GENERIC_READ: u32 = 1;
const DIRECT_GENERIC_READ: u32 = 19;
const BLEND_ZERO: i32 = 1;
const BLEND_ONE: i32 = 2;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_for(std::env::var("COROQ_FG_HUDLESS_HDR").ok().as_deref());
        tracing::info!(
            on,
            "frame generation, the picture without the interface: where the title draws the picture it presents from \
             another one its interface was composited into (HDR), its last pass is drawn once more from that picture as \
             it stood in front of the composite (COROQ_FG_HUDLESS_HDR=0: not)"
        );
        on
    })
}

fn on_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

struct Pending {
    title: usize,
    recording: u64,
    frame: u64,
    copy: Arc<HostTexture>,
    scene: ID3D12Resource,
    saved: ID3D12Resource,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static PENDING_ANY: AtomicBool = AtomicBool::new(false);

struct Ours {
    made_for: ([u32; 2], i32),
    scene: ID3D12Resource,
    saved: ID3D12Resource,
}

static OURS: Mutex<Option<Ours>> = Mutex::new(None);

static PICTURES: Mutex<Option<Pool>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Candidate {
    title: usize,
    recording: u64,
    target: usize,
    pipeline: usize,
}

const OTHERS: usize = 8;

thread_local! {
    static CANDIDATE: Cell<Option<Candidate>> = const { Cell::new(None) };
    static OTHER: [Cell<usize>; OTHERS] = const { [const { Cell::new(0) }; OTHERS] };
    static OTHER_NEXT: Cell<usize> = const { Cell::new(0) };
    static LAST_PASS: Cell<(usize, bool)> = const { Cell::new((0, false)) };
}

static CANDIDATE_ANY: AtomicBool = AtomicBool::new(false);

pub(crate) struct Drawn {
    pub(crate) target: Option<usize>,
    pub(crate) view: Option<D3D12_RENDER_TARGET_VIEW_DESC>,
    pub(crate) viewport: Option<D3D12_VIEWPORT>,
    pub(crate) scissor: Option<RECT>,
    pub(crate) as_given: bool,
    pub(crate) call: Call,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Plain { vertices: u32, instances: u32, first: u32, first_instance: u32 },
    Indexed { indices: u32, instances: u32, first: u32, base: i32, first_instance: u32 },
}

#[inline]
pub(super) fn shown(list: &HostList, title: This, target: usize, pipeline: This) {
    if PENDING_ANY.load(Relaxed) {
        last_pass(list, title, target, pipeline);
    }
}

#[inline]
pub(super) fn may_composite(pipeline: This) -> bool {
    let at = pipeline as usize;
    at != 0 && on() && !OTHER.with(|seen| seen.iter().any(|p| p.get() == at))
}

#[inline(never)]
pub(super) fn scene(list: &HostList, title: This, target: usize, pipeline: This) {
    if COMPOSITE.iter().all(|hash| crate::pipeline::program_hashes(pipeline).any(|p| p == *hash)) {
        composited(list, title, target, pipeline);
        return;
    }
    let next = OTHER_NEXT.get();
    OTHER.with(|seen| seen[next % OTHERS].set(pipeline as usize));
    OTHER_NEXT.set(next.wrapping_add(1));
}

fn blends_onto(state: &str) -> Option<bool> {
    blend_of(state).map(|(on, _, dst)| on && dst != BLEND_ZERO)
}

fn overwrites(state: &str) -> Option<bool> {
    blend_of(state).map(|(on, src, dst)| !on || (src == BLEND_ONE && dst == BLEND_ZERO))
}

fn blend_of(state: &str) -> Option<(bool, i32, i32)> {
    let mut words = state[state.rfind("blend ")? + "blend ".len()..].split_whitespace();
    let on = match words.next()? {
        "true" => true,
        "false" => false,
        _ => return None,
    };
    let mut field = |name: &str| (words.next()? == name).then(|| words.next()?.parse::<i32>().ok()).flatten();
    let src = field("src")?;
    let dst = field("dst")?;
    Some((on, src, dst))
}

fn plain(desc: &D3D12_RESOURCE_DESC) -> bool {
    desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.DepthOrArraySize == 1
        && desc.MipLevels == 1
        && desc.SampleDesc.Count == 1
}

fn said_once(said: &AtomicBool, say: impl FnOnce()) {
    if !said.swap(true, Relaxed) {
        say();
    }
}

#[cold]
fn composited(list: &HostList, title: This, target: usize, pipeline: This) {
    let (title, recording) = (title as usize, list.id());
    if held(&PENDING).as_ref().is_some_and(|p| (p.title, p.recording) == (title, recording)) {
        return;
    }
    let Some(p) = crate::pipeline::host_pipeline(pipeline) else { return };
    if blends_onto(&p.state) != Some(true) {
        static SAID: AtomicBool = AtomicBool::new(false);
        said_once(&SAID, || {
            tracing::info!(
                state = %p.state,
                "frame generation, the picture without the interface: the title's composite draws into a picture it does \
                 not present without blending onto it; its last pass is not drawn again (said once)"
            );
        });
        return;
    }
    drop(p);
    let Some((host, _)) = crate::textures::resource::host_side(target as This) else { return };
    if host.rest().is_some() {
        return;
    }
    let desc = unsafe { host.texture.GetDesc() };
    if !plain(&desc) {
        return;
    }
    let layout = list.layout_here(&host, 0);
    let bracket = bracket_for(layout);
    if bracket == Bracket::Refused {
        static SAID: AtomicBool = AtomicBool::new(false);
        said_once(&SAID, || {
            tracing::info!(
                layout,
                "frame generation, the picture without the interface: the picture the title composites its interface \
                 into stands in a layout it cannot be copied from at the composite; not copied (said once)"
            );
        });
        return;
    }
    let Some((scene, saved)) = ours(&desc) else { return };
    {
        let _native = list.list.native_section();
        let raw: &ID3D12GraphicsCommandList = &list.list;
        bracketed(raw, &host.texture, layout, ACCESS_COPY_SOURCE, bracket, || unsafe {
            raw.ResourceBarrier(&[transition(&scene, REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
            raw.CopyResource(&scene, &host.texture);
            raw.ResourceBarrier(&[transition(&scene, D3D12_RESOURCE_STATE_COPY_DEST, REST)]);
        });
    }
    list.keep(&scene);
    list.hold(Box::new(host.clone()));
    COUNTS[SCENES].fetch_add(1, Relaxed);
    let frame = crate::submission::frame::current();
    *held(&PENDING) = Some(Pending { title, recording, frame, copy: host, scene, saved });
    PENDING_ANY.store(true, Relaxed);
    static FIRST: AtomicBool = AtomicBool::new(false);
    said_once(&FIRST, || {
        tracing::info!(
            picture = format_args!("{}x{} format {}", desc.Width, desc.Height, desc.Format.0),
            "frame generation, the picture without the interface: the title composites its interface into a picture it \
             does not present; that picture first copied in front of the composite"
        );
    });
}

fn ours(desc: &D3D12_RESOURCE_DESC) -> Option<(ID3D12Resource, ID3D12Resource)> {
    let made_for = ([desc.Width as u32, desc.Height], desc.Format.0);
    let mut ours = held(&OURS);
    if let Some(o) = ours.as_ref().filter(|o| o.made_for == made_for) {
        return Some((o.scene.clone(), o.saved.clone()));
    }
    let like = D3D12_RESOURCE_DESC {
        Alignment: 0,
        Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
        Flags: D3D12_RESOURCE_FLAG_NONE,
        ..*desc
    };
    let scene = super::super::dlssfg::texture(&like, REST)?;
    let saved = super::super::dlssfg::texture(&like, REST)?;
    crate::host::name(&scene, || "frame generation: the title's picture in front of its interface composite".into());
    crate::host::name(&saved, || "frame generation: the title's picture with its interface, kept aside".into());
    *ours = Some(Ours { made_for, scene: scene.clone(), saved: saved.clone() });
    Some((scene, saved))
}

#[cold]
fn last_pass(list: &HostList, title: This, target: usize, pipeline: This) {
    let frame = crate::submission::frame::current();
    if !held(&PENDING).as_ref().is_some_and(|p| frame.saturating_sub(p.frame) <= 1) {
        return;
    }
    if held(&LEDGER).copied_in(title as usize, list.id()) {
        return;
    }
    if !redrawn(pipeline) {
        return;
    }
    CANDIDATE.set(Some(Candidate { title: title as usize, recording: list.id(), target, pipeline: pipeline as usize }));
    CANDIDATE_ANY.store(true, Relaxed);
}

fn redrawn(pipeline: This) -> bool {
    let at = pipeline as usize;
    let (known, fit) = LAST_PASS.get();
    if known == at && at != 0 {
        return fit;
    }
    let Some(p) = crate::pipeline::host_pipeline(pipeline) else { return false };
    let stores = p.stages.iter().any(|s| {
        let t = s.translated();
        t.stores || t.stores_images
    });
    let fit = !p.compute && !p.mesh && !stores && overwrites(&p.state) == Some(true);
    if !fit {
        static SAID: AtomicBool = AtomicBool::new(false);
        said_once(&SAID, || {
            let programs: Vec<&str> = crate::pipeline::program_hashes(pipeline).collect();
            tracing::info!(
                programs = %programs.join(" + "),
                stores,
                state = %p.state,
                "frame generation, the picture without the interface: the pass drawing the picture the title presents \
                 blends onto it or stores; not drawn again (said once)"
            );
        });
    }
    LAST_PASS.set((at, fit));
    fit
}

pub(crate) fn waits() -> bool {
    CANDIDATE_ANY.load(Relaxed) && CANDIDATE.get().is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refused {
    Dropped,
    NotTheDraw,
    NotWhole,
    OtherSize,
    ViewFormat,
    Layout,
    NoPicture,
    Query,
}

pub(crate) fn after(list: &HostList, pipeline: This, ran: bool, drawn: &Drawn) {
    let Some(candidate) = CANDIDATE.take() else { return };
    CANDIDATE_ANY.store(false, Relaxed);
    if !ran {
        return refused(Refused::Dropped);
    }
    let this = Candidate {
        title: candidate.title,
        recording: list.id(),
        target: drawn.target.unwrap_or(0),
        pipeline: pipeline as usize,
    };
    if this != candidate || !drawn.as_given {
        return refused(Refused::NotTheDraw);
    }
    let Some(pending) = held(&PENDING).take() else { return };
    PENDING_ANY.store(false, Relaxed);
    if let Err(why) = again(list, candidate.title, drawn, candidate.target, pending) {
        refused(why);
    }
}

fn refused(why: Refused) {
    static SAID: Mutex<Vec<Refused>> = Mutex::new(Vec::new());
    let mut said = held(&SAID);
    if said.contains(&why) {
        return;
    }
    said.push(why);
    tracing::info!(
        ?why,
        "frame generation, the picture without the interface: the title's last pass not drawn again this time (said \
         once each)"
    );
}

fn whole(viewport: Option<D3D12_VIEWPORT>, scissor: Option<RECT>, size: [u32; 2]) -> bool {
    let [w, h] = size.map(|n| n as f32);
    let seen = viewport.is_some_and(|v| v.TopLeftX <= 0.0 && v.TopLeftY <= 0.0 && v.TopLeftX + v.Width >= w && v.TopLeftY + v.Height >= h);
    let cut = scissor.is_some_and(|s| s.left > 0 || s.top > 0 || s.right < size[0] as i32 || s.bottom < size[1] as i32);
    seen && !cut
}

fn copy_dest_bracket(layout: u32) -> Bracket {
    match layout {
        l if layout_permits(l, ACCESS_COPY_DEST) => Bracket::AsIs,
        GENERIC_READ | DIRECT_GENERIC_READ | LAYOUT_RENDER_TARGET | LAYOUT_UNORDERED_ACCESS | LAYOUT_COPY_SOURCE => Bracket::Around,
        _ => Bracket::Refused,
    }
}

fn bracketed(raw: &ID3D12GraphicsCommandList, texture: &ID3D12Resource, layout: u32, access: u32, bracket: Bracket, f: impl FnOnce()) {
    let [to, back] = around(texture, WHOLE, layout, access);
    if bracket == Bracket::Around {
        record_textures(raw, std::slice::from_ref(&to));
    }
    f();
    if bracket == Bracket::Around {
        record_textures(raw, std::slice::from_ref(&back));
    }
}

fn picture(size: [u32; 2], format: DXGI_FORMAT) -> Option<Arc<Picture>> {
    let made_for = (size, format.0);
    let mut pool = held(&PICTURES);
    if pool.as_ref().is_none_or(|p| p.made_for != made_for) {
        *pool = Some(Pool { made_for, pictures: Vec::new() });
    }
    let retained = super::kept_longer() + crate::presentation::framewarp::held_longer();
    pool.as_mut()?.acquire(retained, super::window::room, |desc| {
        let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, ..*desc };
        super::super::dlssfg::texture(&desc, REST)
    })
}

fn again(list: &HostList, title: usize, drawn: &Drawn, target: usize, pending: Pending) -> Result<(), Refused> {
    let (shown, _) = crate::textures::resource::host_side(target as This).ok_or(Refused::NotTheDraw)?;
    if shown.rest().is_some() || Arc::ptr_eq(&shown, &pending.copy) {
        return Err(Refused::NotTheDraw);
    }
    let desc = unsafe { shown.texture.GetDesc() };
    let size = [desc.Width as u32, desc.Height];
    let format = crate::host::display_format(desc.Format).filter(|_| plain(&desc)).ok_or(Refused::NotTheDraw)?;
    let from = unsafe { pending.copy.texture.GetDesc() };
    if [from.Width as u32, from.Height] != size {
        return Err(Refused::OtherSize);
    }
    if !whole(drawn.viewport, drawn.scissor, size) {
        return Err(Refused::NotWhole);
    }
    if list.queries().open() {
        return Err(Refused::Query);
    }
    let viewed = drawn.view.map(|v| v.Format).filter(|&f| f != DXGI_FORMAT_UNKNOWN).unwrap_or(desc.Format);
    if viewed != format {
        return Err(Refused::ViewFormat);
    }
    let layout = list.layout_here(&pending.copy, 0);
    let (out, into) = (bracket_for(layout), copy_dest_bracket(layout));
    if out == Bracket::Refused || into == Bracket::Refused {
        return Err(Refused::Layout);
    }
    let host = crate::host::host().ok_or(Refused::NoPicture)?;
    let h = picture(size, format).ok_or(Refused::NoPicture)?;
    let x = &pending.copy.texture;
    let ours = D3D12_RENDER_TARGET_VIEW_DESC {
        Format: format,
        ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
        Anonymous: D3D12_RENDER_TARGET_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_RTV { MipSlice: 0, PlaneSlice: 0 } },
    };
    {
        let _native = list.list.native_section();
        let raw: &ID3D12GraphicsCommandList = &list.list;
        unsafe {
            bracketed(raw, x, layout, ACCESS_COPY_SOURCE, out, || {
                raw.ResourceBarrier(&[transition(&pending.saved, REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
                raw.CopyResource(&pending.saved, x);
                raw.ResourceBarrier(&[transition(&pending.saved, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            });
            bracketed(raw, x, layout, ACCESS_COPY_DEST, into, || {
                raw.ResourceBarrier(&[transition(&pending.scene, REST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                raw.CopyResource(x, &pending.scene);
                raw.ResourceBarrier(&[transition(&pending.scene, D3D12_RESOURCE_STATE_COPY_SOURCE, REST)]);
            });
            raw.ResourceBarrier(&[transition(&h.texture, REST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let into_h = host.rtv(0, Some(&h.texture), Some(&ours));
            raw.OMSetRenderTargets(1, Some(std::ptr::from_ref(&into_h)), false, None);
            match drawn.call {
                Call::Plain { vertices, instances, first, first_instance } => {
                    raw.DrawInstanced(vertices, instances, first, first_instance);
                }
                Call::Indexed { indices, instances, first, base, first_instance } => {
                    raw.DrawIndexedInstanced(indices, instances, first, base, first_instance);
                }
            }
            raw.ResourceBarrier(&[transition(&h.texture, D3D12_RESOURCE_STATE_RENDER_TARGET, REST)]);
            bracketed(raw, x, layout, ACCESS_COPY_DEST, into, || {
                raw.CopyResource(x, &pending.saved);
            });
            raw.ResourceBarrier(&[transition(&pending.saved, D3D12_RESOURCE_STATE_COPY_SOURCE, REST)]);
            let into_p = host.rtv(0, Some(&shown.texture), drawn.view.as_ref());
            raw.OMSetRenderTargets(1, Some(std::ptr::from_ref(&into_p)), false, None);
        }
    }
    list.keep(&h.texture);
    list.keep(&pending.scene);
    list.keep(&pending.saved);
    list.hold(Box::new(pending.copy.clone()));
    list.hold(Box::new(shown.clone()));
    COUNTS[DRAWN].fetch_add(1, Relaxed);
    held(&LEDGER).recorded(title, list.id(), shown.texture.as_raw() as usize, h);
    WAITING.store(true, Relaxed);
    static FIRST: AtomicBool = AtomicBool::new(false);
    said_once(&FIRST, || {
        tracing::info!(
            picture = format_args!("{}x{} format {}", size[0], size[1], format.0),
            call = ?drawn.call,
            "frame generation, the picture without the interface: the title's last pass first drawn again from its \
             picture as it stood in front of the composite"
        );
    });
    Ok(())
}

pub(super) fn forget() {
    *held(&PENDING) = None;
    PENDING_ANY.store(false, Relaxed);
    *held(&OURS) = None;
    *held(&PICTURES) = None;
}

#[cfg(test)]
mod checks {
    use super::*;

    const COMPOSITE_STATE: &str = "depth false write 0 func 8; stencil false read 0xff write 0xff front [fail 1 depth-fail 1 \
        pass 1 func 8] back [fail 1 depth-fail 1 pass 1 func 8]; cull 1 front-ccw false; blend true src 5 dst 6 op 1 mask 0xf";
    const BLIT_STATE: &str = "depth false write 0 func 8; stencil false read 0xff write 0xff front [fail 1 depth-fail 1 \
        pass 1 func 8] back [fail 1 depth-fail 1 pass 1 func 8]; cull 1 front-ccw false; blend false src 2 dst 1 op 1 mask 0xf";

    #[test]
    fn the_switch_is_read() {
        assert!(on_for(None));
        assert!(on_for(Some("1")));
        assert!(!on_for(Some("0")));
    }

    #[test]
    fn blend_states_are_read_from_the_state_line() {
        assert_eq!(blend_of(COMPOSITE_STATE), Some((true, 5, 6)));
        assert_eq!(blends_onto(COMPOSITE_STATE), Some(true));
        assert_eq!(overwrites(COMPOSITE_STATE), Some(false));
        assert_eq!(blends_onto(BLIT_STATE), Some(false));
        assert_eq!(overwrites(BLIT_STATE), Some(true));
        assert_eq!(overwrites("blend true src 2 dst 1 op 1 mask 0xf"), Some(true), "one, zero: written over");
        assert_eq!(blends_onto("blend true src 2 dst 1 op 1 mask 0xf"), Some(false));
        assert_eq!(blend_of("no blend here"), None);
        assert_eq!(blend_of(""), None);
    }

    #[test]
    fn only_a_pass_over_the_whole_picture_is_drawn_again() {
        let full = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 3840.0, Height: 2160.0, MinDepth: 0.0, MaxDepth: 1.0 };
        let size = [3840, 2160];
        assert!(whole(Some(full), None, size));
        assert!(whole(Some(full), Some(RECT { left: 0, top: 0, right: 3840, bottom: 2160 }), size));
        assert!(!whole(Some(full), Some(RECT { left: 0, top: 0, right: 1920, bottom: 2160 }), size), "a half");
        assert!(!whole(Some(D3D12_VIEWPORT { Width: 1920.0, ..full }), None, size));
        assert!(!whole(None, None, size), "no viewport known");
    }

    #[test]
    fn copies_into_the_title_picture_are_bracketed_from_its_read_layouts_only() {
        assert_eq!(copy_dest_bracket(crate::submission::barriers::LAYOUT_COPY_DEST), Bracket::AsIs);
        assert_eq!(copy_dest_bracket(crate::submission::barriers::LAYOUT_COMMON), Bracket::AsIs);
        assert_eq!(copy_dest_bracket(GENERIC_READ), Bracket::Around);
        assert_eq!(copy_dest_bracket(LAYOUT_RENDER_TARGET), Bracket::Around);
        assert_eq!(copy_dest_bracket(4), Bracket::Refused, "a depth layout");
        assert_eq!(copy_dest_bracket(crate::submission::barriers::LAYOUT_UNDEFINED), Bracket::Refused);
    }
}
