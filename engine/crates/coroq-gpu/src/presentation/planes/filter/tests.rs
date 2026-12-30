// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

use super::super::{Lit, prepare_curve, record, record_hdr, record_scene};
use super::*;
use crate::presentation::display::{Layout, interface_in_window};
use crate::presentation::framegen::dlssfg::{
    replayed::{Bench, bench},
    texture,
};
use crate::presentation::hdr::{Look, set_drawn_peak, set_look, space};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const RGBA: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const BGRA: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const TEN: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
const DRAWN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
const SIZE: [u32; 2] = [256, 64];
const SDR_WEIGHT: f64 = 0.0722;
const HDR_WEIGHT: f64 = 0.0593;

const EXPECTED: [([u32; 3], [u32; 3], [u32; 3]); 10] = [
    ([255, 240, 215], [254, 239, 227], [253, 238, 238]),
    ([214, 190, 140], [214, 190, 149], [213, 189, 157]),
    ([200, 170, 120], [200, 170, 127], [199, 169, 134]),
    ([224, 172, 130], [224, 172, 138], [223, 171, 146]),
    ([96, 120, 52], [96, 120, 56], [96, 120, 59]),
    ([120, 78, 54], [120, 78, 58], [120, 78, 61]),
    ([255, 150, 40], [255, 150, 43], [255, 150, 46]),
    ([128, 128, 128], [128, 128, 128], [128, 128, 128]),
    ([255, 255, 0], [255, 255, 0], [255, 255, 0]),
    ([120, 170, 225], [120, 170, 225], [120, 170, 225]),
];

fn surface(format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    sized(SIZE, format, state)
}

fn sized([width, height]: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: if state == DRAWN { D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    texture(&desc, state).expect("a texture")
}

fn most(format: DXGI_FORMAT) -> u32 {
    if format == TEN { 1023 } else { 255 }
}

fn packed(format: DXGI_FORMAT, [r, g, b]: [u32; 3], alpha: u32) -> u32 {
    match format {
        TEN => r | g << 10 | b << 20 | (alpha & 3) << 30,
        BGRA => b | g << 8 | r << 16 | alpha << 24,
        _ => r | g << 8 | b << 16 | alpha << 24,
    }
}

fn parts(format: DXGI_FORMAT, texel: u32) -> [u32; 3] {
    match format {
        TEN => [texel & 1023, texel >> 10 & 1023, texel >> 20 & 1023],
        BGRA => [texel >> 16 & 255, texel >> 8 & 255, texel & 255],
        _ => [texel & 255, texel >> 8 & 255, texel >> 16 & 255],
    }
}

fn colour(format: DXGI_FORMAT, x: u32, y: u32) -> [u32; 3] {
    let most = most(format);
    match y {
        0 => [x * most / 255; 3],
        1 => EXPECTED[x as usize % EXPECTED.len()].0.map(|code| code * most / 255),
        _ => {
            let mixed = (x ^ y << 16).wrapping_mul(0x9E37_79B1);
            [mixed >> 2 & most, mixed >> 12 & most, mixed >> 22 & most]
        }
    }
}

fn scene(format: DXGI_FORMAT) -> Vec<u32> {
    let texels = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)));
    texels.map(|(x, y)| packed(format, colour(format, x, y), x)).collect()
}

fn interface() -> Vec<u32> {
    let texel = |x: u32| match x {
        64..128 => 0xff40_90c0,
        128..160 => 0x8020_4060,
        _ => 0,
    };
    (0..SIZE[1]).flat_map(|_| (0..SIZE[0]).map(texel)).collect()
}

fn bytes(texels: &[u32]) -> Vec<u8> {
    texels.iter().flat_map(|texel| texel.to_le_bytes()).collect()
}

fn texels(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|&texel| u32::from_le_bytes(texel)).collect()
}

fn less_yellow(l: [f64; 3], strength: f64, weight: f64) -> [f64; 3] {
    let [r, g, b] = l;
    let lift = strength * (r.min(g) - b).clamp(0.0, 0.30 * b);
    [r - lift * weight, g - lift * weight, b + lift * (1.0 - weight)]
}

fn sdr(code: [u32; 3], most: u32, strength: f64) -> [f64; 3] {
    let most = f64::from(most);
    let light = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let encoded = |l: f64| if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    less_yellow(code.map(|c| light(f64::from(c) / most)), strength, SDR_WEIGHT).map(|l| encoded(l) * most)
}

fn yellow_at_all([r, g, b]: [u32; 3]) -> bool {
    b != 0 && r.min(g) > b
}

struct Drawing {
    bench: Bench,
    format: DXGI_FORMAT,
    scene: ID3D12Resource,
    interface: ID3D12Resource,
    target: ID3D12Resource,
}

impl Drawing {
    fn new(host: &'static crate::host::Host, format: DXGI_FORMAT) -> Drawing {
        let mut bench = bench(host);
        let (scenery, over) = (surface(format, READ), surface(RGBA, READ));
        bench.written((&scenery, READ), (format, SIZE), &bytes(&scene(format)));
        bench.written((&over, READ), (RGBA, SIZE), &bytes(&interface()));
        Drawing { bench, format, scene: scenery, interface: over, target: surface(format, DRAWN) }
    }

    fn drawn(&mut self, record: impl FnOnce(&crate::host::Host, &ID3D12GraphicsCommandList, &Surfaces<'_>)) -> Vec<u32> {
        let Drawing { bench, format, scene, interface, target } = self;
        let host = bench.host;
        let of = Surfaces { scene, interface, target, format: *format, layout: Layout::whole(SIZE) };
        bench.run(|list| record(host, list, &of));
        texels(&bench.read((target, DRAWN), (*format, SIZE)))
    }

    fn in_sdr(&mut self, filter: Option<Filter>, over: bool) -> Vec<u32> {
        self.drawn(|host, list, of| {
            assert!(record_scene(host, list, of.target, (&of.layout, of.format), (of.scene, of.format), filter));
            assert!(!over || record(host, list, of.target, &of.layout, of.format, of.interface, RGBA, true));
        })
    }

    fn in_hdr(&mut self, filter: Option<Filter>, over: bool) -> Vec<u32> {
        self.drawn(|host, list, of| {
            let scene = Lit { texture: of.scene, viewed: of.format, space: space::G2084_P2020 };
            let over = over.then_some(Lit { texture: of.interface, viewed: RGBA, space: space::G22_P709 });
            assert!(record_hdr(host, list, of.target, (&of.layout, of.format), &scene, over.as_ref(), filter));
        })
    }
}

struct Surfaces<'a> {
    scene: &'a ID3D12Resource,
    interface: &'a ID3D12Resource,
    target: &'a ID3D12Resource,
    format: DXGI_FORMAT,
    layout: Layout,
}

fn on_the_software_card() -> &'static crate::host::Host {
    crate::host::install_warp();
    crate::host::host().expect("the software card")
}

fn ready(hdr: bool, format: DXGI_FORMAT) -> Filter {
    let since = Instant::now();
    loop {
        if let Some(filter) = filter_for(hdr, format, false) {
            return filter;
        }
        assert!(color_filter::held().is_none() && since.elapsed().as_secs() < 60, "no pipeline: {:?}", color_filter::held());
        std::thread::yield_now();
    }
}

fn on_an_hdr_screen() {
    hdr::on_a_screen_of(1000.0);
    hdr::shot_output_pq(true);
    set_drawn_peak(1000);
    set_look(Look::Soft);
    prepare_curve();
    let since = Instant::now();
    while !lit(space::G2084_P2020, TEN, true) {
        assert!(since.elapsed().as_secs() < 60, "the pipeline of the curves is not made");
        std::thread::yield_now();
    }
}

fn none_started() -> bool {
    PLACES.iter().all(|place| !place.started.load(Ordering::Relaxed) && place.made.get().is_none())
}

fn routes() -> Vec<(bool, bool, bool)> {
    let spaces = [space::G22_P709, space::G10_P709, space::G2084_P2020, space::G10_P2020, space::G2084_P3];
    let mut all = Vec::new();
    for (hdr, space) in [false, true].into_iter().flat_map(|hdr| spaces.map(|space| (hdr, space))) {
        for picture in [RGBA, BGRA, TEN, DXGI_FORMAT_R16G16B16A16_FLOAT] {
            for (alone, fits) in [(true, true), (true, false), (false, true), (false, false)] {
                let format = if hdr { hdr::FORMAT } else { picture };
                let laid = laying(hdr, format, (space, picture), alone, fits);
                let lit_before = hdr && lit(space, picture, alone);
                assert!(laid.filter.is_some() || (laid.lit, laid.copied) == (lit_before, !lit_before && fits));
                all.push((laid.lit, laid.copied, laid.filter.is_some()));
            }
        }
    }
    all
}

#[test]
fn off_keeps_the_route_and_the_bytes_and_makes_nothing() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "off_keeps_the_route_and_the_bytes_and_makes_nothing", true);
    }
    let host = on_the_software_card();
    hdr::on_a_screen_of(1000.0);
    hdr::shot_output_pq(true);
    let off = routes();
    assert!(off.iter().all(|(_, _, filter)| !filter) && none_started(), "something is made for a filter that is off");
    assert!(off.iter().any(|(_, copied, _)| *copied), "no picture is copied");
    for format in [RGBA, BGRA, TEN] {
        let mut drawing = Drawing::new(host, format);
        assert!(drawing.in_sdr(None, false) == scene(format), "{format:?}: the title's picture is not drawn as it is");
        let before = drawing.drawn(|host, list, of| {
            assert!(record(host, list, of.target, &of.layout, of.format, of.scene, of.format, false));
        });
        assert!(before == scene(format), "{format:?}: the draw of a scene is another one");
    }
    let mut lit = Drawing::new(host, TEN);
    let opaque = scene(TEN).into_iter().map(|texel| texel | 3 << 30).collect::<Vec<_>>();
    assert!(lit.in_hdr(None, false) == opaque, "the title's HDR picture is not drawn as it is");
    assert!(none_started() && color_filter::held().is_none());
    color_filter::set(50);
    ready(false, RGBA);
    ready(false, BGRA);
    ready(false, TEN);
    ready(false, DXGI_FORMAT_R16G16B16A16_FLOAT);
    ready(true, TEN);
    assert!(routes().iter().all(|&(_, copied, filter)| filter && !copied), "a picture is copied past the filter");
    color_filter::set(0);
    assert!(routes() == off, "turned off again, the route is another one");
}

#[test]
fn an_sdr_picture_has_the_values_computed_apart() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "an_sdr_picture_has_the_values_computed_apart", true);
    }
    let host = on_the_software_card();
    for format in [RGBA, BGRA, TEN] {
        let mut drawing = Drawing::new(host, format);
        let (given, over) = (scene(format), interface());
        let plain = drawing.in_sdr(None, true);
        for percent in [25, 50, 75, 100] {
            color_filter::set(percent);
            let filter = ready(false, format);
            let (alone, with) = (drawing.in_sdr(Some(filter), false), drawing.in_sdr(Some(filter), true));
            let mut off = 0f64;
            for (at, (&from, &to)) in given.iter().zip(&alone).enumerate() {
                let (code, made) = (parts(format, from), parts(format, to));
                assert_eq!(packed(format, [0; 3], u32::MAX) & from, packed(format, [0; 3], u32::MAX) & to, "its alpha");
                if !yellow_at_all(code) {
                    assert_eq!(to, from, "{format:?}, {percent} %: {code:?} has no yellow and is drawn as {made:?}");
                }
                for (made, wanted) in made.into_iter().zip(sdr(code, most(format), f64::from(percent) / 100.0)) {
                    off = off.max((f64::from(made) - wanted).abs());
                }
                match over[at] >> 24 {
                    0 => assert_eq!(with[at], to, "{format:?}, {percent} %: where the interface shows nothing"),
                    255 => assert_eq!(with[at], plain[at], "{format:?}, {percent} %: the interface changes"),
                    _ => {}
                }
            }
            assert!(off <= 0.75, "{format:?}, {percent} %: {off} codes away");
            println!("{format:?}, {percent} %: at most {off:.2} codes away");
        }
    }
    let mut drawing = Drawing::new(host, RGBA);
    for (percent, of) in [(50, 0), (100, 1)] {
        color_filter::set(percent);
        let row = drawing.in_sdr(Some(ready(false, RGBA)), false).split_off(SIZE[0] as usize);
        for (texel, (from, half, full)) in row.into_iter().zip(EXPECTED) {
            assert_eq!(parts(RGBA, texel), [half, full][of], "{from:?} at {percent} %");
        }
    }
}

#[test]
fn an_hdr_picture_has_the_values_computed_apart_in_every_look() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "an_hdr_picture_has_the_values_computed_apart_in_every_look", true);
    }
    let host = on_the_software_card();
    on_an_hdr_screen();
    let mut drawing = Drawing::new(host, TEN);
    let (given, over) = (scene(TEN), interface());
    for percent in [25, 100] {
        color_filter::set(percent);
        let filter = ready(true, TEN);
        let strength = f64::from(percent) / 100.0;
        set_look(Look::Original);
        let alone = drawing.in_hdr(Some(filter), false);
        let mut off = 0f64;
        for (&from, &to) in given.iter().zip(&alone) {
            let (code, made) = (parts(TEN, from), parts(TEN, to));
            assert!(yellow_at_all(code) || made == code, "{percent} %: {code:?} has no yellow and is drawn as {made:?}");
            let light = code.map(|c| f64::from(hdr::pq_decode(c as f32 / 1023.0)));
            let wanted = less_yellow(light, strength, HDR_WEIGHT).map(|l| f64::from(hdr::pq_encode(l as f32)) * 1023.0);
            for (made, wanted) in made.into_iter().zip(wanted) {
                off = off.max((f64::from(made) - wanted).abs());
            }
        }
        assert!(off <= 0.75, "{percent} %: {off} codes away");
        println!("HDR, {percent} %: at most {off:.2} codes away");
        let mut filtered = Drawing::new(host, TEN);
        filtered.bench.written((&filtered.scene, READ), (TEN, SIZE), &bytes(&alone));
        for look in Look::ALL {
            set_look(look);
            let (at_once, apart) = (drawing.in_hdr(Some(filter), false), filtered.in_hdr(None, false));
            let away = at_once.iter().zip(&apart).flat_map(|(&a, &b)| {
                parts(TEN, a).into_iter().zip(parts(TEN, b)).map(|(a, b)| a.abs_diff(b))
            });
            assert!(away.max() <= Some(2), "{look:?}, {percent} %: not the look of the filtered picture");
            let (plain, with) = (drawing.in_hdr(None, true), drawing.in_hdr(Some(filter), true));
            for (at, over) in over.iter().enumerate() {
                match over >> 24 {
                    0 => assert_eq!(with[at], at_once[at], "{look:?}, {percent} %: where the interface shows nothing"),
                    255 => assert_eq!(with[at], plain[at], "{look:?}, {percent} %: the interface changes"),
                    _ => {}
                }
            }
        }
    }
    hdr::shot_output_pq(false);
    set_look(Look::Original);
    let (plain, filtered) = (drawing.in_hdr(None, true), drawing.in_hdr(Some(ready(true, TEN)), true));
    assert!(plain != filtered, "an HDR title on an SDR output has no filter");
}

#[test]
fn an_interface_centred_at_its_own_shape_is_drawn_there_in_hdr_too() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "an_interface_centred_at_its_own_shape_is_drawn_there_in_hdr_too", true);
    }
    let host = on_the_software_card();
    on_an_hdr_screen();
    let mut wide = Drawing::new(host, TEN);
    let mut centred = Drawing::new(host, TEN);
    const OWN: u32 = 114;
    const ROW: u32 = 128;
    let from = (SIZE[0] - OWN) / 2;
    let texel = |x: u32, y: u32| [0xff40_90c0, 0x8020_4060, 0, 0xff10_f020][((x / 9 + y / 7) % 4) as usize];
    let rows = |width: u32| (0..SIZE[1]).flat_map(move |y| (0..width).map(move |x| (x, y)));
    let of_the_wide = |(x, y): (u32, u32)| if (from..from + OWN).contains(&x) { texel(x - from, y) } else { 0 };
    wide.bench.written((&wide.interface, READ), (RGBA, SIZE), &bytes(&rows(SIZE[0]).map(of_the_wide).collect::<Vec<_>>()));
    centred.interface = sized([OWN, SIZE[1]], RGBA, READ);
    let own = rows(ROW).map(|(x, y)| if x < OWN { texel(x, y) } else { 0 }).collect::<Vec<_>>();
    centred.bench.written((&centred.interface, READ), (RGBA, [OWN, SIZE[1]]), &bytes(&own));
    crate::presentation::display::set_interface_centred();
    color_filter::set(100);
    let filter = ready(true, TEN);
    for (look, filter) in [(Look::Original, None), (Look::Soft, None), (Look::Soft, Some(filter))] {
        set_look(look);
        let wanted = wide.in_hdr(filter, true);
        assert_eq!(interface_in_window(), [0.0, 0.0, 1.0, 1.0], "{look:?}: it fills the picture");
        let drawn = centred.in_hdr(filter, true);
        let off = wanted.iter().zip(&drawn).flat_map(|(&a, &b)| parts(TEN, a).into_iter().zip(parts(TEN, b)).map(|(a, b)| a.abs_diff(b)));
        assert!(off.max() <= Some(1), "{look:?}, filter {}: the interface is not at its own shape", filter.is_some());
        let own = [from as f32 / SIZE[0] as f32, 0.0, OWN as f32 / SIZE[0] as f32, 1.0];
        let there = interface_in_window();
        assert!(own.iter().zip(&there).all(|(a, b)| (a - b).abs() < 1e-4), "{look:?}: the mouse is told {there:?} for {own:?}");
    }
}

#[test]
fn a_filter_whose_pipeline_is_refused_leaves_the_picture_and_says_so() {
    if !is_the_child() {
        let name = "a_filter_whose_pipeline_is_refused_leaves_the_picture_and_says_so";
        return in_a_process_of_its_own(module_path!(), name, false);
    }
    color_filter::set(75);
    for place in &PLACES {
        place.started.store(true, Ordering::Relaxed);
    }
    let before = routes();
    assert!(before.iter().all(|(_, _, filter)| !filter) && color_filter::held().is_none(), "still being made");
    for place in &PLACES {
        assert!(place.made.set(None).is_ok());
    }
    assert!(routes() == before && color_filter::held() == Some(Held::Refused));
    color_filter::set(0);
    assert!(routes() == before && color_filter::held().is_none());
}

#[test]
fn an_interface_in_the_picture_and_another_makers_generation_keep_the_filter_out() {
    let held = |apart: bool, made: Made| {
        let (filter, held) = decided(0.5, apart, || made);
        assert!(filter.is_none());
        held
    };
    assert_eq!(held(true, Made::Waits), Some(Held::Interface));
    assert_eq!(held(true, Made::Refused), Some(Held::Interface));
    assert_eq!(held(false, Made::Waits), None);
    assert_eq!(held(false, Made::Refused), Some(Held::Refused));
}
