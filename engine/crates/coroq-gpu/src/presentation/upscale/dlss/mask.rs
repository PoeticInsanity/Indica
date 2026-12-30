// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod combine;

pub(super) use combine::clear;

use super::{Kind, This, c_void};
use crate::host::HostList;
use crate::submission::barriers::{
    self, ACCESS_SHADER_RESOURCE, LAYOUT_UNORDERED_ACCESS, TextureBarrier,
};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R32_FLOAT,
};
use windows::core::Interface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SuperMask {
    Off,
    PresetF,
    Force,
}

impl SuperMask {
    pub(super) fn binds(self, preset_f: impl FnOnce() -> bool) -> bool {
        match self {
            Self::Off => false,
            Self::PresetF => preset_f(),
            Self::Force => true,
        }
    }
}

pub(super) fn super_mask() -> SuperMask {
    static MODE: std::sync::OnceLock<SuperMask> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = super_mask_by(std::env::var("COROQ_DLSS_REACTIVE").ok().as_deref());
        tracing::info!(
            ?mode,
            "DLSS Super Resolution: the title's reactive and transparency masks combined into a binary current-colour \
             bias (COROQ_DLSS_REACTIVE: off by default, 1 with preset F only, the one preset that reads it, force on \
             any preset)"
        );
        mode
    })
}

fn super_mask_by(value: Option<&str>) -> SuperMask {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => SuperMask::PresetF,
        Some("force" | "all") => SuperMask::Force,
        _ => SuperMask::Off,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RrMask {
    Fireflies,
    Smooth,
    Bias,
    Responsivity,
    Reactive,
    Off,
}

impl RrMask {
    fn reads_the_title_s(self) -> bool {
        matches!(self, Self::Bias | Self::Responsivity | Self::Reactive)
    }
}

pub(super) fn rr_mask() -> RrMask {
    static MODE: std::sync::OnceLock<RrMask> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let reactive = crate::presentation::upscale::rr::bias_mask();
        let mode = rr_mask_by(std::env::var("COROQ_DLSS_RR_MASK").ok().as_deref(), reactive);
        tracing::info!(
            ?mode,
            "DLSS Ray Reconstruction: its mask (COROQ_DLSS_RR_MASK: fireflies by default, them alone as the \
             current-colour bias; smooth, the same, but none on a smooth surface while beer's reflections are drawn; bias, \
             the title's reactive and transparency masks too; responsivity, the same as its responsivity mask; reactive, \
             the title's reactive mask alone, as COROQ_RR_BIAS_MASK=1; off)"
        );
        mode
    })
}

fn rr_mask_by(value: Option<&str>, reactive: bool) -> RrMask {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "none") => RrMask::Off,
        Some("bias" | "1" | "on" | "true") => RrMask::Bias,
        Some("responsivity" | "resp" | "r16f") => RrMask::Responsivity,
        Some("reactive" | "title") => RrMask::Reactive,
        Some("smooth") => RrMask::Smooth,
        None | Some("") if reactive => RrMask::Reactive,
        _ => RrMask::Fireflies,
    }
}

pub(super) fn rr_clamp_color() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_off(std::env::var("COROQ_RR_SANITIZE_COLOR").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: its colour read from a copy without NaN, infinity or negatives and at most 65000 \
             (COROQ_RR_SANITIZE_COLOR: on unless 0)"
        );
        on
    })
}

pub(super) fn rr_cleans_color() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = rr_clamp_color() && on_unless_off(std::env::var("COROQ_RR_CLEAN_ONCE").ok().as_deref());
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: its colour cleaned once, by the pass that limits it, not by a pass of its own \
             first (COROQ_RR_CLEAN_ONCE: on unless 0)"
        );
        on
    })
}

fn on_unless_off(value: Option<&str>) -> bool {
    !matches!(value.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "off" | "false" | "no"))
}

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Omit,
    Read,
    Transition,
}

fn access(desc: &D3D12_RESOURCE_DESC, render: [u32; 2], alias: bool, layout: u32) -> Access {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.MipLevels != 1
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
        || render.contains(&0)
        || desc.Width < u64::from(render[0])
        || desc.Height < render[1]
        || desc
            .Flags
            .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
    {
        return Access::Omit;
    }
    if alias || barriers::layout_permits(layout, ACCESS_SHADER_RESOURCE) {
        Access::Read
    } else if layout == LAYOUT_UNORDERED_ACCESS {
        Access::Transition
    } else {
        Access::Omit
    }
}

fn take<'a>(list: &HostList, resource: This, render: [u32; 2], back: &mut Vec<TextureBarrier>) -> Option<&'a ID3D12Resource> {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var_os("COROQ_DLSS_MASK_LAYOUT").is_none_or(|v| v != "0")
    });
    if resource.is_null() {
        return None;
    }
    if !*ON {
        return super::input_resource(list, resource);
    }
    take_checked(list, resource, render, back)
}

fn take_checked<'a>(list: &HostList, resource: This, render: [u32; 2], back: &mut Vec<TextureBarrier>) -> Option<&'a ID3D12Resource> {
    let (texture, alias) = super::resolved_input(list, resource)?;
    let copy = crate::textures::resource::host_copy_made(resource)?;
    if copy.texture.as_raw() != texture.as_raw() {
        return None;
    }
    let desc = unsafe { texture.GetDesc() };
    let layout = list.layout_here(&copy, 0);
    match access(&desc, render, alias, layout) {
        Access::Omit => return None,
        Access::Read => {}
        Access::Transition => {
            let [there, again] = barriers::around(texture, barriers::WHOLE, layout, ACCESS_SHADER_RESOURCE);
            barriers::record_textures(&list.list, &[there]);
            back.push(again);
        }
    }
    Some(texture)
}

struct Back<'a> {
    list: &'a HostList,
    barriers: Vec<TextureBarrier>,
}

impl<'a> Back<'a> {
    fn new(list: &'a HostList) -> Self {
        Self { list, barriers: Vec::new() }
    }
}

impl Drop for Back<'_> {
    fn drop(&mut self) {
        barriers::record_textures(&self.list.list, &self.barriers);
    }
}

fn one_typed_channel(format: DXGI_FORMAT) -> bool {
    matches!(format, DXGI_FORMAT_R8_UNORM | DXGI_FORMAT_R16_UNORM | DXGI_FORMAT_R16_FLOAT | DXGI_FORMAT_R32_FLOAT)
}

pub(crate) struct Lent<'a> {
    pub(crate) texture: Option<&'a ID3D12Resource>,
    back: Back<'a>,
}

impl<'a> Lent<'a> {
    pub(crate) fn given_back_on(mut self, list: &'a HostList) {
        self.back.list = list;
    }
}

pub(crate) fn lend<'a>(list: &'a HostList, resource: This, render: [u32; 2]) -> Lent<'a> {
    let mut back = Back::new(list);
    let texture = crate::textures::resource::host_resource(resource)
        .filter(|t| one_typed_channel(unsafe { t.GetDesc() }.Format))
        .and_then(|_| take_checked(list, resource, render, &mut back.barriers));
    Lent { texture, back }
}

pub(super) fn reads_the_title_s(sr: bool, rr: bool) -> bool {
    needs(sr, rr.then(rr_mask))
}

fn needs(sr: bool, rr: Option<RrMask>) -> bool {
    sr || rr.is_some_and(RrMask::reads_the_title_s)
}

pub(super) struct Asked<'a> {
    pub(super) reactive: This,
    pub(super) transparency: This,
    pub(super) color: &'a ID3D12Resource,
    pub(super) as_given: bool,
    pub(super) render: [u32; 2],
    pub(super) alloc: [u32; 2],
    pub(super) sr: bool,
    pub(super) rr: bool,
    pub(super) roughness: Option<&'a ID3D12Resource>,
}

pub(super) struct Masks<'a> {
    back: Back<'a>,
    sr: Option<*mut c_void>,
    rr: Option<*mut c_void>,
    rr_mode: RrMask,
    pub(super) rr_color: Option<ID3D12Resource>,
}

impl<'a> Masks<'a> {
    pub(super) fn given_back_on(mut self, list: &'a HostList) {
        self.back.list = list;
    }

    pub(super) fn bound(&self) -> bool {
        self.sr.is_some() || self.rr.is_some()
    }

    pub(super) fn super_bias(&self) -> *mut c_void {
        self.sr.unwrap_or(std::ptr::null_mut())
    }

    pub(super) fn reconstruction(&self) -> (*mut c_void, *mut c_void) {
        let mask = self.rr.unwrap_or(std::ptr::null_mut());
        match self.rr_mode {
            RrMask::Fireflies | RrMask::Smooth | RrMask::Bias | RrMask::Reactive => (mask, std::ptr::null_mut()),
            RrMask::Responsivity => (std::ptr::null_mut(), mask),
            RrMask::Off => (std::ptr::null_mut(), std::ptr::null_mut()),
        }
    }

    pub(super) fn read_by(&self, kind: Kind) -> bool {
        reads(kind, self.super_bias(), self.reconstruction())
    }
}

fn reads(kind: Kind, super_bias: *mut c_void, reconstruction: (*mut c_void, *mut c_void)) -> bool {
    match kind {
        Kind::Super => !super_bias.is_null(),
        Kind::Reconstruction => reconstruction != (std::ptr::null_mut(), std::ptr::null_mut()),
    }
}

pub(super) fn prepare<'a>(list: &'a HostList, state: &mut crate::submission::draw::State, asked: &Asked<'_>) -> Masks<'a> {
    let rr_mode = if asked.rr { rr_mask() } else { RrMask::Off };
    let clamp = asked.rr && rr_clamp_color();
    let mut masks = Masks { back: Back::new(list), sr: None, rr: None, rr_mode, rr_color: None };
    let combined = asked.sr || matches!(rr_mode, RrMask::Bias | RrMask::Responsivity);
    let reactive = (asked.sr || rr_mode.reads_the_title_s())
        .then(|| take(list, asked.reactive, asked.render, &mut masks.back.barriers))
        .flatten();
    let transparency = (combined && asked.transparency != asked.reactive)
        .then(|| take(list, asked.transparency, asked.render, &mut masks.back.barriers))
        .flatten();
    if asked.sr && (reactive.is_some() || transparency.is_some()) {
        masks.sr = combine::record(list, state, reactive, transparency, asked.render, asked.alloc)
            .or_else(|| reactive.map(Interface::as_raw));
    }
    if rr_mode == RrMask::Reactive {
        masks.rr = reactive.map(Interface::as_raw);
    }
    let format = match rr_mode {
        RrMask::Fireflies | RrMask::Smooth | RrMask::Bias => Some(combine::RrFormat::Bias),
        RrMask::Responsivity => Some(combine::RrFormat::Responsivity),
        RrMask::Reactive | RrMask::Off => None,
    };
    if format.is_some() || clamp {
        let [reactive, transparency] = [reactive, transparency].map(|m| m.filter(|_| rr_mode.reads_the_title_s()));
        let (color, as_given) = (asked.color, asked.as_given);
        let roughness = asked.roughness.filter(|_| rr_mode == RrMask::Smooth);
        let prep = combine::record_rr(
            list, state, reactive, transparency, color, roughness, as_given, format, clamp, asked.render, asked.alloc,
        );
        said_smooth(rr_mode, roughness.is_some());
        masks.rr = masks.rr.or(prep.mask);
        masks.rr_color = prep.color;
    }
    said(&masks, reactive.is_some(), transparency.is_some(), asked);
    masks
}

fn said_smooth(mode: RrMask, by_roughness: bool) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    if mode != RrMask::Smooth || SAID[usize::from(by_roughness)].swap(true, Relaxed) {
        return;
    }
    let marked = if by_roughness {
        "beer's reflections are drawn, a lone bright point is marked on a rough surface alone"
    } else {
        "beer's reflections are not drawn, every lone bright point is marked"
    };
    tracing::info!("DLSS Ray Reconstruction: its mask by roughness (COROQ_DLSS_RR_MASK=smooth): {marked} (said once)");
}

fn said(masks: &Masks<'_>, reactive: bool, transparency: bool, asked: &Asked<'_>) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static SUPER: AtomicBool = AtomicBool::new(false);
    static RECONSTRUCTION: AtomicBool = AtomicBool::new(false);
    if masks.sr.is_some() && !SUPER.swap(true, Relaxed) {
        tracing::info!(
            reactive,
            transparency,
            "DLSS Super Resolution: the title's masks combined into its binary current-colour bias (said once)"
        );
    }
    if asked.rr && (masks.rr.is_some() || masks.rr_color.is_some()) && !RECONSTRUCTION.swap(true, Relaxed) {
        tracing::info!(
            reactive,
            transparency,
            mode = ?masks.rr_mode,
            mask = masks.rr.is_some(),
            colour_clamped = masks.rr_color.is_some(),
            "DLSS Ray Reconstruction: its mask, from its fireflies and the title's masks where asked, and its colour \
             clamped (said once)"
        );
    }
}

#[cfg(test)]
mod mode_tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    #[test]
    fn a_mask_is_lent_only_in_a_typed_format_of_one_channel() {
        for format in [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R32_FLOAT] {
            assert!(one_typed_channel(format), "{format:?}");
        }
        for format in [
            DXGI_FORMAT_UNKNOWN,
            DXGI_FORMAT_R8_TYPELESS,
            DXGI_FORMAT_R8_UINT,
            DXGI_FORMAT_R8_SNORM,
            DXGI_FORMAT_R16_TYPELESS,
            DXGI_FORMAT_R32_TYPELESS,
            DXGI_FORMAT_R32_UINT,
            DXGI_FORMAT_R8G8_UNORM,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_FORMAT_D32_FLOAT,
        ] {
            assert!(!one_typed_channel(format), "{format:?}");
        }
    }

    #[test]
    fn super_resolution_takes_the_mask_with_preset_f_or_when_forced() {
        assert_eq!(super_mask_by(None), SuperMask::Off);
        assert_eq!(super_mask_by(Some("0")), SuperMask::Off);
        assert_eq!(super_mask_by(Some(" On ")), SuperMask::PresetF);
        assert_eq!(super_mask_by(Some("force")), SuperMask::Force);
        assert!(!SuperMask::Off.binds(|| true));
        assert!(SuperMask::PresetF.binds(|| true) && !SuperMask::PresetF.binds(|| false));
        assert!(SuperMask::Force.binds(|| false));
    }

    #[test]
    fn the_continuous_history_stops_only_for_a_mask_super_resolution_reads() {
        let (none, some) = (std::ptr::null_mut(), std::ptr::dangling_mut::<c_void>());
        let keeps = |exposure, bias, reconstruction| {
            let optional = [exposure, reads(Kind::Super, bias, reconstruction)];
            super::super::history::eligible(0, 1, 1.0, optional, false)
        };
        assert!(keeps(false, none, (none, none)));
        assert!(keeps(false, none, (some, none)));
        assert!(!keeps(false, some, (none, none)));
        assert!(!keeps(true, none, (none, none)));
        assert!(reads(Kind::Reconstruction, none, (some, none)) && reads(Kind::Reconstruction, none, (none, some)));
        assert!(!reads(Kind::Reconstruction, some, (none, none)));
    }

    #[test]
    fn ray_reconstruction_takes_the_title_s_masks_only_when_told() {
        for none in [None, Some(""), Some("fireflies"), Some("x")] {
            assert_eq!(rr_mask_by(none, false), RrMask::Fireflies, "{none:?}");
        }
        for bias in ["bias", " 1 ", "On", "true"] {
            assert_eq!(rr_mask_by(Some(bias), true), RrMask::Bias, "{bias}");
        }
        assert_eq!(rr_mask_by(None, true), RrMask::Reactive);
        assert_eq!(rr_mask_by(Some("R16F"), false), RrMask::Responsivity);
        assert_eq!(rr_mask_by(Some(" off "), true), RrMask::Off);
        assert_eq!(rr_mask_by(Some("reactive"), false), RrMask::Reactive);
        assert_eq!(rr_mask_by(Some(" Smooth "), false), RrMask::Smooth);
        assert!([RrMask::Fireflies, RrMask::Smooth, RrMask::Off].into_iter().all(|mode| !mode.reads_the_title_s()));
        assert!([RrMask::Bias, RrMask::Responsivity, RrMask::Reactive].into_iter().all(RrMask::reads_the_title_s));
        assert!(needs(true, None) && needs(true, Some(RrMask::Off)) && needs(false, Some(RrMask::Bias)));
        assert!(!needs(false, None) && !needs(false, Some(RrMask::Fireflies)));
        assert!(on_unless_off(None) && on_unless_off(Some("1")) && !on_unless_off(Some(" OFF ")));
    }
}
