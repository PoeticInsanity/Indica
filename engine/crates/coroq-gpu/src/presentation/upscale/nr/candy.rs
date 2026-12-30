// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of CandyFX pre-frame-generation processing as IndicaFX
// from Candy v1.5.1 (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy is the
// upstream project; Candy-LARP / LMB / larp-more-better v0.8.1 lineage and Beer by Foxhound
// attribution are retained from the Candy source. Road/frame-generation detail is wired
// through dlssfg::detail. Indica defaults keep the layer off; raw reflections come from Coroq's own Beer path.

//! IndicaFX: detail, contrast and colour on the finished picture, before frame generation. Selective
//! port of CandyFX from Candy v1.5.1 (Candy-LARP lineage); road detail is applied to generated pictures
//! through `dlssfg::detail`.
//!
//! On DLSS 5's picture it also reads the title's, as the original does inside the model's resolve: the title's
//! colours stay and skin, motion and lights are changed less.

use std::sync::atomic::AtomicU8;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8_UNORM;

use super::*;
use crate::memory::card_budget::figures_now;

const SHADER: &str = include_str!("candy.hlsl");
// Even an untaken glint branch changed HDR rounding on hardware. Compile
// the original wide-colour path separately and only when it is needed.
const WIDE_SHADER: &str = concat!("#define CANDY_WIDE 1\n", include_str!("candy.hlsl"));
const READS: u32 = 5;
const VIEWS: u32 = READS + 2;

/// Only 4 and 34 to 37 act on DLSS 5's result alone. The layer uses spare slots from the original grade.
pub const DEFAULT: [f32; 40] = [
    0.0, 0.0, 0.0, 0.15, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 5.0, 0.22, -0.06, 0.05, 0.05, 0.80,
    0.70, 1.0, 0.22, 0.02, 0.0, 1.0, 0.09, 6500.0, 1.04, 0.0, 1.0, 0.20, 0.15, 0.30, 0.35, 1.0, 0.30, 0.0, 0.0,
];
pub const ENABLED: usize = 14;
pub const SUN_MAP: usize = 1;
static KEEP_SUN_MAP: AtomicBool = AtomicBool::new(false);

pub fn keep_sun_map() -> bool {
    KEEP_SUN_MAP.load(Relaxed)
}

/// Protect warm midtones and highlights from the extra saturation in this grade.
pub const NATURAL: usize = 2;
/// Likewise: the frame's own detail in the pictures DLSS generates.
pub const ROAD: usize = 6;
/// Likewise: slopes without visible steps.
pub const SOFT: usize = 5;

/// Off until the menu's side has read its file: tests and tools without it show the plain picture.
static ASKED: Mutex<[f32; 40]> = Mutex::new({
    let mut fx = DEFAULT;
    fx[ENABLED] = 0.0;
    fx
});

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Constants {
    mode: u32,
    hdr: u32,
    src_srgb: u32,
    steps: u32,
    src: [u32; 2],
    work: [u32; 2],
    white: f32,
    max_ratio: f32,
    peak: f32,
    history_valid: u32,
    vectors_size: [u32; 2],
    vectors_scale: [f32; 2],
    fx: [f32; 40],
    steady_vectors: f32, // the original mix slot, 1 for motion without camera jitter
}

const WORDS: u32 = (size_of::<Constants>() / 4) as u32;
const _: () = assert!(WORDS == 57);

struct Grade {
    state: State,
    size: [u32; 2],
    kind: Picture,
    output: Arc<HostTexture>,
    /// What the last frame showed.
    history: Arc<HostTexture>,
    // Ungraded luminance and flash state, flipped with the graded frame on successful submission.
    lights: Option<[ID3D12Resource; 2]>,
    last_neural: bool,
}

static GRADE: Mutex<Option<Grade>> = Mutex::new(None);
/// Kept for the run: switching to compare must not compile it again.
static PASS: Mutex<Option<Result<Pass, String>>> = Mutex::new(None);
static WIDE_PASS: Mutex<Option<Result<Pass, String>>> = Mutex::new(None);

fn grade_pass(device: &ID3D12Device, shader: &str) -> Result<Pass, String> {
    let writes = if shader == SHADER { 2 } else { 1 };
    Pass::with_outputs(device, shader, READS, WORDS, VIEWS, writes)
}

// A failed shader must not stall every present. Switching off allows a fresh attempt.
fn cached_pass(slot: &mut Option<Result<Pass, String>>, device: &ID3D12Device, shader: &str) -> Result<Pass, String> {
    slot.get_or_insert_with(|| grade_pass(device, shader)).clone()
}
static GUIDES: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Standing {
    /// Off, or no picture yet.
    Off,
    Active,
    NoRoom,
    /// Not a picture it reads, or the card refused something.
    Unread,
}

static STANDING: AtomicU8 = AtomicU8::new(Standing::Off as u8);

pub fn standing() -> Standing {
    use self::Standing::*;
    [Off, Active, NoRoom, Unread][usize::from(STANDING.load(Relaxed))]
}

fn stands(now: Standing) {
    if STANDING.swap(now as u8, Relaxed) != now as u8 {
        tracing::info!(?now, "IndicaFX");
    }
}

fn clamped(index: usize, value: f32) -> f32 {
    if !value.is_finite() {
        return DEFAULT[index];
    }
    match index {
        8..=13 => value.clamp(0.8, 1.2),
        17 | 39 => value.clamp(-1.0, 1.0),
        26 | 29 => value.clamp(0.5, 1.5),
        28 => value.clamp(3500.0, 9500.0),
        _ => value.clamp(0.0, 1.0),
    }
}

/// Takes the menu's values, by the original's numbers.
pub fn ask(values: impl IntoIterator<Item = (usize, f32)>) {
    let mut fx = held(&ASKED);
    for (index, value) in values {
        fx[index] = clamped(index, value);
        if index == ENABLED && fx[index] <= 0.5 {
            for pass in [&PASS, &WIDE_PASS] {
                let mut slot = held(pass);
                if matches!(*slot, Some(Err(_))) {
                    *slot = None;
                }
            }
        } else if index == SUN_MAP {
            KEEP_SUN_MAP.store(fx[index] > 0.5, Relaxed);
        } else if index == ROAD {
            crate::presentation::framegen::dlssfg::detail::turn(fx[index] != 0.0);
        }
    }
}

/// [`epoch`], or a mark of its own while only IndicaFX wants the frame's motion vectors.
pub(crate) fn guide_epoch() -> u64 {
    if !expected() && GUIDES.load(Relaxed) { u64::MAX } else { epoch() }
}

/// IndicaFX on `neural`, DLSS 5's picture of `shown`, or on `shown` itself; `neural` as it was where it cannot.
pub(crate) fn present(
    host: &Host,
    shown: &HostTexture,
    neural: Option<Enhanced>,
    size: [u32; 2],
    format: DXGI_FORMAT,
) -> Option<Enhanced> {
    graded(host, shown, neural.as_ref(), size, format)
        .map(|picture| Enhanced { picture, after: None, guides: None })
        .or(neural)
}

fn graded(
    host: &Host,
    shown: &HostTexture,
    neural: Option<&Enhanced>,
    size: [u32; 2],
    format: DXGI_FORMAT,
) -> Option<Arc<HostTexture>> {
    let fx = *held(&ASKED);
    let wanted = fx[ENABLED] > 0.5 && !CLOSED.load(Relaxed);
    let guides = wanted && !expected() && upscaling();
    let had_guides = GUIDES.swap(guides, Relaxed);
    if had_guides && !guides && !expected() {
        crate::presentation::framegen::dlssfg::release_nr_inputs();
    }
    let mut slot = held(&GRADE);
    let desc = unsafe { shown.texture.GetDesc() };
    let (space, _) = crate::presentation::hdr::frame();
    let kind = scene_hdr10(space)
        .and_then(|hdr| picture(desc.Format, hdr))
        .filter(|kind| valid_surface(&desc, size, format, *kind));
    if let Some(old) = slot.as_mut()
        && (!wanted || old.size != size || Some(old.kind) != kind)
    {
        if old.state.reap() < old.state.sent {
            old.state.gap = true;
            return None;
        }
        *slot = None;
    }
    if !wanted {
        stands(Standing::Off);
        return None;
    }
    let Some(kind) = kind else {
        stands(Standing::Unread);
        return None;
    };
    if slot.is_none() {
        // Its two pictures. Once made they stay: a look that comes and goes with a short squeeze is worse.
        if !fits_budget(figures_now(), [[0, 0], size]) {
            stands(Standing::NoRoom);
            return None;
        }
        match Grade::new(host, size, kind) {
            Ok(grade) => *slot = Some(grade),
            Err(why) => {
                if standing() != Standing::Unread {
                    tracing::warn!("IndicaFX: {why}; the picture is shown as it is");
                }
                stands(Standing::Unread);
                return None;
            }
        }
    }
    let picture = slot.as_mut()?.draw(host, shown, neural, fx);
    if picture.is_some() {
        stands(Standing::Active);
    }
    picture
}

impl Grade {
    fn new(host: &Host, size: [u32; 2], kind: Picture) -> Result<Grade, String> {
        if !usable(&host.device, kind.view, false, false) || !usable(&host.device, kind.store, true, true) {
            return Err(format!("the card cannot write pictures of format {}", kind.store.0));
        }
        let common = D3D12_RESOURCE_STATE_COMMON;
        let make = || {
            let made = texture(host, size, kind.store, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, common)?;
            Ok::<_, String>(Arc::new(HostTexture::own(made, common.0 as u32)))
        };
        // The extra pair costs four bytes per pixel. Fall back to the original grade if
        // unsupported or short on memory. Allocate the two colour targets first.
        let room = figures_now().is_some_and(|f| f.budget.saturating_sub(f.used) >= passes::pixels(size).saturating_mul(12));
        let (output, history) = (make()?, make()?);
        let mut lights = None;
        if !kind.hdr && kind.store == DXGI_FORMAT_R8G8B8A8_UNORM && room && usable(&host.device, DXGI_FORMAT_R8G8_UNORM, true, true) {
            let light = || texture(host, size, DXGI_FORMAT_R8G8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, common);
            if let Ok(a) = light() && let Ok(b) = light() {
                lights = Some([a, b]);
            }
        }
        let (slot, shader) = if lights.is_some() { (&PASS, SHADER) } else { (&WIDE_PASS, WIDE_SHADER) };
        let pass = cached_pass(&mut held(slot), &host.device, shader)?;
        let fence = unsafe { host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.map_err(|e| e.to_string())?;
        let mut state = State::with(fence, None);
        state.pass = Some(pass);
        Ok(Grade { state, size, kind, output, history, lights, last_neural: false })
    }

    fn draw(
        &mut self,
        host: &Host,
        shown: &HostTexture,
        neural: Option<&Enhanced>,
        fx: [f32; 40],
    ) -> Option<Arc<HostTexture>> {
        let Grade { state: s, size, kind, output, history, lights, last_neural } = self;
        let (size, kind) = (*size, *kind);
        let next = s.sent + 1;
        if !slot_available(next, s.reap()) {
            s.gap = true;
            return None;
        }
        let pass = s.pass.clone()?;
        // Taking them while DLSS 5 is expected would rob it of its next frame's.
        let inputs = match neural {
            Some(neural) => neural.guides.clone(),
            None if expected() => None,
            None => crate::presentation::framegen::dlssfg::take_for_nr(u64::MAX),
        }
        .filter(|i| fresh_dispatch(i.serial, s.last_serial));
        if let Some((fence, value)) = neural.and_then(|neural| neural.after.as_ref()) {
            host.queue_after(crate::submission::queue::host_queues::GRAPHICS, fence, *value);
        }
        let neural = neural.map(|neural| &neural.picture.texture);
        let mut vectors_size = [1, 1];
        let mut vectors_scale = [1.0; 2];
        let motion = inputs.as_ref().and_then(|i| {
            let desc = unsafe { i.vectors.GetDesc() };
            if desc.SampleDesc.Count != 1 || desc.DepthOrArraySize != 1 {
                return None;
            }
            let view = match desc.Format.0 {
                33 | 34 => 34,
                15 | 16 => 16,
                9 | 10 => 10,
                37 => 37,
                _ => return None,
            };
            vectors_size = guide_region(i.vectors_size, [desc.Width as u32, desc.Height]);
            vectors_scale = i.vectors_scale.map(scale_or_one);
            Some((&i.vectors, DXGI_FORMAT(view)))
        });
        let constants = Constants {
            mode: if neural.is_some() { 1 } else { 2 },
            hdr: u32::from(kind.hdr),
            src_srgb: u32::from(kind.srgb_view),
            steps: if kind.store == DXGI_FORMAT_R8G8B8A8_UNORM { 255 } else { 0 },
            src: size,
            work: size,
            // The run's own: the interface's white changes live, the scene does not.
            white: crate::presentation::hdr::scene_white(),
            max_ratio: MAX_RATIO,
            peak: crate::presentation::hdr::known_peak().map_or(500.0, |nits| (nits as f32).max(80.0)),
            history_valid: u32::from(!s.gap && *last_neural == neural.is_some()
                && motion.is_some() && inputs.as_ref().is_some_and(|i| !i.reset)),
            vectors_size,
            vectors_scale,
            fx,
            steady_vectors: if inputs.as_ref().is_some_and(|i| !i.vectors_jittered) { 1.0 } else { 0.0 },
        };
        let slot = (next % u64::from(VIEW_RING)) as u32 * VIEWS;
        let ran = s.run_as(host, Origin::Candy, |list| {
            use crate::submission::barriers::{ACCESS_SHADER_RESOURCE, bracket, record_textures};
            let (read, unread) = bracket(shown, ACCESS_SHADER_RESOURCE);
            let (common, srv) = (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
            record_textures(list, &read);
            unsafe {
                if let Some(neural) = neural {
                    list.ResourceBarrier(&[transition(neural, common, srv)]);
                }
                list.ResourceBarrier(&[
                    transition(&history.texture, common, srv),
                    transition(&output.texture, common, OUTPUT_REST),
                ]);
                let reads = [
                    Some((&shown.texture, kind.view)),
                    neural.map(|neural| (neural, kind.store)),
                    lights.as_ref().map(|pair| (&pair[0], DXGI_FORMAT_R8G8_UNORM)),
                    motion,
                    Some((&history.texture, kind.store)),
                ];
                let colour = (&output.texture, kind.store);
                if let Some([past, current]) = lights.as_ref() {
                    list.ResourceBarrier(&[
                        transition(past, common, srv),
                        transition(current, common, OUTPUT_REST),
                    ]);
                    let targets = [colour, (current, DXGI_FORMAT_R8G8_UNORM)];
                    pass.dispatch_to(list, slot, reads, &targets, &constants, size);
                    list.ResourceBarrier(&[
                        transition(past, srv, common),
                        transition(current, OUTPUT_REST, common),
                    ]);
                } else {
                    pass.dispatch(list, slot, reads, colour, &constants, size);
                }
                list.ResourceBarrier(&[
                    transition(&history.texture, srv, common),
                    transition(&output.texture, OUTPUT_REST, common),
                ]);
                if let Some(neural) = neural {
                    list.ResourceBarrier(&[transition(neural, srv, common)]);
                }
            }
            record_textures(list, &unread);
        });
        static MOVED: AtomicBool = AtomicBool::new(false);
        static NEURAL: AtomicBool = AtomicBool::new(false);
        let first = |said: &AtomicBool| !said.swap(true, Relaxed);
        if ran && (next == 1 || motion.is_some() && first(&MOVED) || neural.is_some() && first(&NEURAL)) {
            let motion_vectors = motion.map(|_| (vectors_size, vectors_scale));
            tracing::info!(?size, format = kind.store.0, hdr = kind.hdr, ?motion_vectors, neural = neural.is_some(),
                glint_history = lights.is_some(), steady_vectors = constants.steady_vectors, "IndicaFX: drawn");
        }
        s.gap = !ran || motion.is_none();
        if let Some(inputs) = &inputs {
            s.last_serial = inputs.serial;
        }
        let guides = inputs.map(|i| (i.hold, i.depth, i.vectors));
        s.retire(Box::new((guides, Held(Some(shown.texture.clone())), Held(neural.cloned()))));
        if !ran {
            return None;
        }
        *last_neural = neural.is_some();
        if let Some(pair) = lights {
            pair.swap(0, 1);
        }
        std::mem::swap(output, history);
        Some(history.clone())
    }
}

#[cfg(test)]
mod tests;
