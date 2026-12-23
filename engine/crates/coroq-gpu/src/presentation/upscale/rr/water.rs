// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::guides::{self, GUIDE_FORMAT, UNUSED, WATER_CALM, WATER_KEPT};
use super::hit::Frame;
use crate::device::object::This;
use crate::host::HostList;

const TRACES: [&str; 2] = ["049459e0c78e0d50", "11276d0c8bbe180a"];
pub(crate) const SURFACE_VIEW: (usize, u64) = (1, 9);
pub(crate) const DEPTH_VIEW: (usize, u64) = (1, 3);
pub(super) const KEPT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_UINT;

const LATELY: u64 = 3;
pub(super) const REFUSED_BEFORE_SAID: u32 = 120;
const NON_PIXEL_SHADER_RESOURCE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATES(0x40);

pub(crate) fn traces(program: &str) -> bool {
    TRACES.contains(&program)
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = guides::unwritten_by(std::env::var("COROQ_RR_WATER").ok().as_deref()) && !guides::normals_in_view();
        tracing::info!(
            on,
            "DLSS Ray Reconstruction: the water's guides at the dispatch: the surface the title traces its reflections \
             from, else a calm one where the guides made at the submission found the sky and the depth there has a \
             surface (COROQ_RR_WATER)"
        );
        on
    })
}

pub(crate) fn asked() -> bool {
    !super::idle() && super::expected() && on()
}

struct Keeper {
    texture: ID3D12Resource,
    size: [u32; 2],
    frame: u64,
    depth: usize,
}

unsafe impl Send for Keeper {}

static KEEPER: Mutex<Option<Keeper>> = Mutex::new(None);
static LIVE: AtomicBool = AtomicBool::new(false);
static KEPT: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);
static GIVEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn formats(surface: &D3D12_RESOURCE_DESC, depth: &D3D12_RESOURCE_DESC, render: [u32; 2]) -> Option<DXGI_FORMAT> {
    let fits = |d: &D3D12_RESOURCE_DESC| guides::one_picture(d) && d.Width == u64::from(render[0]) && d.Height == render[1];
    if !fits(surface) || !fits(depth) || !matches!(surface.Format, DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM) {
        return None;
    }
    guides::depth_view_format(depth.Format)
}

fn texture(device: &ID3D12Device, size: [u32; 2]) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: KEPT_FORMAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, NON_PIXEL_SHADER_RESOURCE, None, &mut made) }.ok()?;
    let made = made?;
    crate::memory::host_pools::committed(crate::memory::host_pools::Pool::Sharpen, &heap, &made);
    Some(made)
}

fn target(render: [u32; 2], frame: u64, depth: usize) -> Option<ID3D12Resource> {
    let mut keeper = KEEPER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(keeper) = keeper.as_mut().filter(|k| k.size == render) {
        (keeper.frame, keeper.depth) = (frame, depth);
        return Some(keeper.texture.clone());
    }
    let texture = texture(&crate::host::host()?.device, render)?;
    LIVE.store(true, Relaxed);
    if let Some(old) = keeper.replace(Keeper { texture: texture.clone(), size: render, frame, depth }) {
        crate::host::retire(old.texture);
    }
    Some(texture)
}

pub(crate) fn keep(list: &HostList, surface: This, depth: This) -> bool {
    let (Some(render), Ok(pass)) = (super::last_render(), guides::pass()) else { return false };
    if pass.water.is_none() {
        return false;
    }
    let made = crate::textures::resource::host_copy_made;
    let (Some(surface_copy), Some(depth_copy)) = (made(surface), made(depth)) else { return false };
    let [surface_desc, depth_desc] = [&surface_copy, &depth_copy].map(|copy| unsafe { copy.texture.GetDesc() });
    let Some(depth_format) = formats(&surface_desc, &depth_desc, render) else {
        static SAID: AtomicBool = AtomicBool::new(false);
        if REFUSED.fetch_add(1, Relaxed) + 1 == REFUSED_BEFORE_SAID && !SAID.swap(true, Relaxed) {
            tracing::info!(
                render = format_args!("{}x{}", render[0], render[1]),
                surface = format_args!("{}x{} {}", surface_desc.Width, surface_desc.Height, surface_desc.Format.0),
                depth = format_args!("{}x{} {}", depth_desc.Width, depth_desc.Height, depth_desc.Format.0),
                "DLSS Ray Reconstruction: the water's surface is not of the size or the formats looked for, {REFUSED_BEFORE_SAID} \
                 times in a row (not kept; said once)"
            );
        }
        return false;
    };
    REFUSED.store(0, Relaxed);
    let depth_made = depth_copy.texture.as_raw() as usize;
    let Some(target) = target(render, crate::submission::frame::current(), depth_made) else { return false };
    list.uses(surface, &surface_copy, NON_PIXEL_SHADER_RESOURCE.0 as u32);
    list.uses(depth, &depth_copy, NON_PIXEL_SHADER_RESOURCE.0 as u32);
    {
        let _native = list.list.native_section();
        pass.keep(&list.list, &surface_copy.texture, (&depth_copy.texture, depth_format), &target, render);
    }
    for texture in [&target, &surface_copy.texture, &depth_copy.texture] {
        list.keep(texture);
    }
    KEPT.fetch_add(1, Relaxed);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(
            render = format_args!("{}x{}", render[0], render[1]),
            "DLSS Ray Reconstruction: the water's surface is kept where the title traces its reflections"
        );
    }
    true
}

pub(super) fn traced_from(depth: &ID3D12Resource) -> bool {
    let keeper = KEEPER.lock().unwrap_or_else(|e| e.into_inner());
    keeper.as_ref().is_some_and(|k| k.depth == depth.as_raw() as usize)
}

fn kept_lately(render: [u32; 2]) -> Option<ID3D12Resource> {
    let now = crate::submission::frame::current();
    let keeper = KEEPER.lock().unwrap_or_else(|e| e.into_inner());
    keeper.as_ref().filter(|k| k.size == render && now.saturating_sub(k.frame) <= LATELY).map(|k| k.texture.clone())
}

pub(crate) fn give(list: &HostList, state: &mut crate::submission::draw::State, ready: &super::Ready, f: &Frame) -> Option<ID3D12Resource> {
    if !on() {
        return None;
    }
    let kept = kept_lately(f.render).filter(|_| f.depth_inverted);
    if kept.is_none() && !ready.calm_water {
        return None;
    }
    if let Err(why) = write(list, ready, f, kept.as_ref()) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(why, "DLSS Ray Reconstruction: no water guides at the dispatch (said once)");
        }
        return None;
    }
    state.after_foreign(list);
    GIVEN[usize::from(kept.is_none())].fetch_add(1, Relaxed);
    kept
}

fn write(list: &HostList, ready: &super::Ready, f: &Frame, kept: Option<&ID3D12Resource>) -> Result<(), &'static str> {
    let pass = guides::pass().map_err(|_| "its pass is not made")?;
    if pass.water.is_none() {
        return Err("its programs are not made");
    }
    let depth_format = guides::depth_read(f.depth, f.render).ok_or("its depth's format or size")?;
    let guides = [&ready.diffuse, &ready.specular, &ready.normals].map(|raw| unsafe { ID3D12Resource::from_raw_borrowed(raw) });
    let [Some(diffuse), Some(specular), Some(normals)] = guides else { return Err("a guide is missing") };
    {
        let _native = list.list.native_section();
        crate::diag::card_time::own(list, "layer: DLSS Ray Reconstruction's water guides");
        let give = Give { kept, calm: ready.calm_water, depth: (f.depth, depth_format), inverted: f.depth_inverted };
        pass.give(&list.list, &give, [diffuse, specular, normals], f.render, &ready.matrices);
    }
    for texture in [diffuse, specular, normals].into_iter().chain(kept) {
        list.keep(texture);
    }
    Ok(())
}

struct Give<'a> {
    kept: Option<&'a ID3D12Resource>,
    calm: bool,
    depth: (&'a ID3D12Resource, DXGI_FORMAT),
    inverted: bool,
}

impl guides::Pass {
    fn keep(
        &self,
        l: &ID3D12GraphicsCommandList,
        surface: &ID3D12Resource,
        (depth, depth_format): (&ID3D12Resource, DXGI_FORMAT),
        target: &ID3D12Resource,
        size: [u32; 2],
    ) {
        let Some(water) = &self.water else { return };
        let mut words = [0u32; guides::CONSTANT_WORDS as usize];
        words[..2].copy_from_slice(&size);
        self.run(
            l,
            &water.keep,
            [(Some(surface), DXGI_FORMAT_R8G8B8A8_UNORM), UNUSED, UNUSED, (Some(depth), depth_format)],
            [UNUSED, UNUSED, UNUSED, (Some(target), KEPT_FORMAT)],
            &words,
            size,
        );
    }

    fn give(&self, l: &ID3D12GraphicsCommandList, give: &Give, guides: [&ID3D12Resource; 3], render: [u32; 2], m: &super::Matrices) {
        let Some(water) = &self.water else { return };
        let mut words = guides::with_depth(guides::constants(render, m, false, false), Some(give.inverted));
        words[2] |= (u32::from(give.kept.is_some()) * WATER_KEPT) | (u32::from(give.calm) * WATER_CALM);
        let [diffuse, specular, normals] = guides.map(|guide| (Some(guide), GUIDE_FORMAT));
        self.run(
            l,
            &water.give,
            [UNUSED, UNUSED, UNUSED, (Some(give.depth.0), give.depth.1)],
            [diffuse, specular, normals, (give.kept, KEPT_FORMAT)],
            &words,
            render,
        );
    }
}

pub(super) fn counts() -> [u64; 3] {
    [&KEPT, &GIVEN[0], &GIVEN[1]].map(|count| count.swap(0, Relaxed))
}

pub(super) fn release() {
    if LIVE.load(Relaxed)
        && LIVE.swap(false, Relaxed)
        && let Some(old) = KEEPER.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        crate::host::retire(old.texture);
    }
}

#[cfg(test)]
mod tests {
    use super::super::bench::{Bench, half};
    use super::super::hit::ENTRY_BYTES;
    use super::*;

    const SIZE: [u32; 2] = [16, 8];
    const ONE: u16 = 0x3C00;
    const HALF: u16 = 0x3800;
    const UPWARD: [f32; 3] = [0.1, 0.97, 0.2];
    const FACING_DOWN: [f32; 3] = [0.3, -0.6, -0.7];

    #[test]
    fn only_the_programs_that_trace_from_the_water_are_read() {
        for program in ["049459e0c78e0d50", "11276d0c8bbe180a"] {
            assert!(traces(program), "{program}");
        }
        for program in [super::super::hit::RESOLVE, "049459e0c78e0d5", "unknown", ""] {
            assert!(!traces(program), "{program}");
        }
    }

    #[test]
    fn the_views_sit_where_the_trace_reads_them() {
        assert_eq!(SURFACE_VIEW.1 * ENTRY_BYTES, 72 * 4);
        assert_eq!(DEPTH_VIEW.1 * ENTRY_BYTES, 24 * 4);
        assert!(TRACES.iter().all(|program| traces(program)) && !traces("71883e40620a567a"));
    }

    #[test]
    fn only_a_surface_of_the_picture_s_size_is_kept() {
        let picture = |format, [width, height]: [u32; 2]| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(width),
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let surface = picture(DXGI_FORMAT_R8G8B8A8_UNORM, [1706, 960]);
        let depth = picture(DXGI_FORMAT_R32_TYPELESS, [1706, 960]);
        assert_eq!(formats(&surface, &depth, [1706, 960]), Some(DXGI_FORMAT_R32_FLOAT));
        assert_eq!(formats(&surface, &depth, [2560, 1440]), None);
        assert_eq!(formats(&surface, &picture(DXGI_FORMAT_R32_TYPELESS, [853, 480]), [1706, 960]), None);
        assert_eq!(formats(&picture(DXGI_FORMAT_R16G16_FLOAT, [1706, 960]), &depth, [1706, 960]), None);
        let many = D3D12_RESOURCE_DESC { SampleDesc: DXGI_SAMPLE_DESC { Count: 4, Quality: 0 }, ..surface };
        assert_eq!(formats(&many, &depth, [1706, 960]), None);
    }

    fn packed(n: [f32; 3], rest: u32) -> u32 {
        let sum = n.iter().map(|c| c.abs()).sum::<f32>();
        let (x, y) = (n[0] / sum, n[1] / sum);
        let [x, y] = if n[2] < 0.0 { [(1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)] } else { [x, y] };
        let code = |v: f32| ((v * 0.5 + 0.5) * 4095.0).round() as u32;
        code(x) | code(y) << 12 | rest << 24
    }

    fn camera() -> super::super::Matrices {
        super::super::Matrices {
            world_to_view: [[0.0; 4]; 4],
            view_to_clip: [[0.0; 4]; 4],
            right: [0.3, 0.0, 0.0],
            up: [0.0, 0.24, -0.18],
            forward: [0.0, -0.6, -0.8],
        }
    }

    const WATER: [f32; 8] = [0.0, 0.02, 0.03, 0.01999, 0.01, 0.0, 0.0, 0.01];
    const SCENE: [f32; 8] = [0.02, 0.02, 0.02, 0.02, 0.02, 0.02, 0.0, 0.0];
    const UNWRITTEN: [bool; 8] = [false, false, false, false, false, true, true, true];
    const SEEN: [bool; 8] = [false, true, true, true, false, false, false, true];
    const EMPTY_ROW: u32 = 6;
    const CALM_DIFFUSE: [f32; 4] = [0.02, 0.03, 0.035, 1.0];

    type Texels = Vec<[u16; 4]>;

    struct Stage {
        bench: Bench,
        pass: guides::Pass,
        scene: ID3D12Resource,
        kept: ID3D12Resource,
    }

    impl Stage {
        fn new() -> Stage {
            let mut b = Bench::new();
            let pass = guides::make_pass_on(&b.device).expect("the pass");
            let facing = |x| if x < 8 { packed(UPWARD, 0x80 | 5) } else { packed(FACING_DOWN, 0x40 | 63) };
            let surface = b.picture(DXGI_FORMAT_R8G8B8A8_UNORM, SIZE, |x, y| if y == EMPTY_ROW { facing(x) & !0xff_ffff } else { facing(x) });
            let depth = b.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, _| WATER[x as usize % 8]);
            let scene = b.picture(DXGI_FORMAT_R32_FLOAT, SIZE, |x, _| SCENE[x as usize % 8]);
            let kept = b.picture(KEPT_FORMAT, SIZE, |_, _| [u16::MAX; 4]);
            pass.keep(&b.list, &surface, (&depth, DXGI_FORMAT_R32_FLOAT), &kept, SIZE);
            Stage { bench: b, pass, scene, kept }
        }

        fn guides(&mut self) -> [ID3D12Resource; 3] {
            [[HALF, HALF, HALF, ONE], [HALF, 0, 0, ONE], [0, ONE, 0, HALF]].map(|written| {
                self.bench.picture(GUIDE_FORMAT, SIZE, |x, _| if UNWRITTEN[x as usize % 8] { [0; 4] } else { written })
            })
        }

        fn give(&self, keeps: bool, calm: bool, guides: &[ID3D12Resource; 3]) {
            let give = Give { kept: keeps.then_some(&self.kept), calm, depth: (&self.scene, DXGI_FORMAT_R32_FLOAT), inverted: true };
            self.pass.give(&self.bench.list, &give, guides.each_ref(), SIZE, &camera());
        }
    }

    fn values(texels: &Texels) -> Vec<[f32; 4]> {
        texels.iter().map(|t| t.map(half)).collect()
    }

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
    }

    #[test]
    fn the_kept_surface_gives_its_guides_where_the_water_is_seen() {
        for calm in [false, true] {
            let mut stage = Stage::new();
            let guides = stage.guides();
            stage.give(true, calm, &guides);
            let read: Vec<Texels> = stage.bench.read(&[&guides[0], &guides[1], &guides[2], &stage.kept]);
            let [diffuse, specular, normals] = [0, 1, 2].map(|guide| values(&read[guide]));
            for (y, x) in (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (y, x as usize))) {
                let at = (y * SIZE[0]) as usize + x;
                let seen = SEEN[x % 8] && y != EMPTY_ROW;
                let (n, roughness) = if x < 8 { (UPWARD, 5.0 / 63.0) } else { (FACING_DOWN, 1.0) };
                let long = n.iter().map(|c| c * c).sum::<f32>().sqrt();
                assert_eq!(read[3][at], [0, 0, u16::from(seen), 0], "pixel {x}, {y}");
                match x % 8 {
                    _ if seen => {
                        assert_eq!(diffuse[at], [0.0, 0.0, 0.0, 1.0], "pixel {x}");
                        assert!(near(normals[at], [n[0] / long, n[1] / long, n[2] / long, roughness]), "pixel {x}: {:?}", normals[at]);
                        assert!((0.005..0.25).contains(&specular[at][0]) && specular[at][3] == 1.0, "pixel {x}: {:?}", specular[at]);
                    }
                    left if !UNWRITTEN[left] => {
                        assert_eq!(diffuse[at], [0.5, 0.5, 0.5, 1.0], "pixel {x}");
                        assert_eq!(specular[at], [0.5, 0.0, 0.0, 1.0], "pixel {x}");
                        assert_eq!(normals[at], [0.0, 1.0, 0.0, 0.5], "pixel {x}");
                    }
                    bare if calm && SCENE[bare] > 0.0 => {
                        assert!(near(diffuse[at], CALM_DIFFUSE), "pixel {x}: {:?}", diffuse[at]);
                        assert!((normals[at][3] - 0.03).abs() < 1e-3, "pixel {x}: {:?}", normals[at]);
                    }
                    _ => assert_eq!((diffuse[at], specular[at], normals[at]), ([0.0; 4], [0.0; 4], [0.0; 4]), "pixel {x}"),
                }
            }
        }
    }

    #[test]
    fn a_kept_surface_is_given_once() {
        let mut stage = Stage::new();
        let [first, again, untouched] = [(); 3].map(|()| stage.guides());
        stage.give(true, false, &first);
        stage.give(true, false, &again);
        let all: Vec<&ID3D12Resource> = [&first, &again, &untouched].into_iter().flatten().collect();
        let read: Vec<Texels> = stage.bench.read(&all);
        assert!((0..3).all(|guide| read[guide] != read[6 + guide]));
        assert_eq!(read[3..6], read[6..9], "a dispatch without a trace of its own takes no older water");
    }

    #[test]
    fn without_a_kept_surface_only_the_calm_rule_writes() {
        let mut stage = Stage::new();
        let guides = stage.guides();
        stage.give(false, true, &guides);
        let read: Vec<Texels> = stage.bench.read(&[&guides[0], &guides[2]]);
        let [diffuse, normals] = [0, 1].map(|guide| values(&read[guide]));
        for x in 0..SIZE[0] as usize {
            let calm = UNWRITTEN[x % 8] && SCENE[x % 8] > 0.0;
            let left = if UNWRITTEN[x % 8] { [0.0; 4] } else { [0.0, 1.0, 0.0, 0.5] };
            assert_eq!(normals[x] == left, !calm, "pixel {x}: {:?}", normals[x]);
            assert_eq!(near(diffuse[x], CALM_DIFFUSE), calm, "pixel {x}: {:?}", diffuse[x]);
        }
    }
}
