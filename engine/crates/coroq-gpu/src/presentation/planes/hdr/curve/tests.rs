// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::{HdrCompositor, Lit, lit, record_hdr};
use super::*;
use crate::presentation::display::Layout;
use crate::presentation::framegen::dlssfg::{
    replayed::{Bench, bench},
    texture,
};
use crate::presentation::hdr::{FORMAT, Look, set_drawn_peak, set_look, space};
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, in_a_process_with, is_the_child};

mod cost;
mod pictures;

const SDR: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
const DRAWN: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;
const SIZE: [u32; 2] = [1024, 32];
const WHITE: f32 = 200.0;
const PEAK: &str = "COROQ_TEST_HDR_PEAK";

struct Expected {
    look: Look,
    drawn: f32,
    screen: Option<f32>,
    greys: [f32; CODES.len()],
    colours: [[f32; 3]; COLOURS.len()],
}

const CODES: [u32; 20] = [0, 64, 153, 254, 365, 419, 450, 520, 562, 592, 616, 636, 653, 668, 692, 712, 744, 769, 846, 1023];
const COLOURS: [[u32; 3]; 6] = [[1023, 0, 0], [0, 700, 0], [0, 0, 650], [690, 300, 120], [200, 668, 610], [600, 590, 400]];

const EXPECTED: [Expected; 8] = [
    Expected {
        look: Look::Soft,
        drawn: 1000.0,
        screen: None,
        greys: [
            0.00, 64.00, 153.00, 254.00, 365.00, 419.00, 450.00, 520.00, 562.00, 592.00,
            614.98, 632.51, 646.26, 657.50, 673.77, 685.71, 701.75, 711.66, 788.39, 967.19,
        ],
        colours: [
            [967.19, 0.00, 0.00], [0.00, 678.72, 0.00], [0.00, 0.00, 643.91],
            [672.50, 287.48, 113.19], [194.08, 657.50, 599.71], [599.90, 589.90, 399.91],
        ],
    },
    Expected {
        look: Look::Soft,
        drawn: 400.0,
        screen: None,
        greys: [
            0.00, 64.00, 153.00, 254.00, 365.00, 419.00, 450.00, 520.00, 562.00, 592.00,
            613.60, 627.80, 637.14, 643.58, 667.42, 687.32, 719.19, 744.12, 821.09, 998.99,
        ],
        colours: [
            [998.99, 0.00, 0.00], [0.00, 675.38, 0.00], [0.00, 0.00, 635.68],
            [665.43, 282.50, 110.51], [186.39, 643.58, 586.08], [599.75, 589.75, 399.79],
        ],
    },
    Expected {
        look: Look::Soft,
        drawn: 400.0,
        screen: Some(270.0),
        greys: [
            0.00, 64.00, 153.00, 254.00, 365.00, 419.00, 450.00, 520.00, 562.00, 592.00,
            612.04, 619.65, 622.46, 623.97, 624.74, 624.74, 624.74, 624.74, 624.74, 624.74,
        ],
        colours: [
            [624.74, 0.00, 0.00], [0.00, 624.74, 0.00], [0.00, 0.00, 622.11],
            [624.74, 268.78, 103.26], [175.85, 623.97, 566.93], [599.75, 589.75, 399.79],
        ],
    },
    Expected {
        look: Look::Contrast,
        drawn: 1000.0,
        screen: None,
        greys: [
            0.00, 50.46, 131.81, 235.76, 358.27, 419.01, 453.77, 531.07, 576.08, 607.34,
            631.71, 651.53, 668.00, 682.22, 704.32, 722.07, 749.13, 769.03, 846.00, 1023.00,
        ],
        colours: [
            [1023.00, 0.00, 0.00], [0.00, 711.49, 0.00], [0.00, 0.00, 665.12],
            [702.51, 309.10, 125.03], [208.17, 682.22, 623.96], [615.53, 605.46, 413.43],
        ],
    },
    Expected {
        look: Look::Contrast,
        drawn: 400.0,
        screen: None,
        greys: [
            0.00, 48.62, 129.51, 234.56, 358.32, 419.01, 453.41, 528.70, 571.52, 600.69,
            623.03, 640.89, 655.50, 668.00, 692.00, 712.00, 744.00, 769.00, 846.00, 1023.00,
        ],
        colours: [
            [1023.00, 0.00, 0.00], [0.00, 700.00, 0.00], [0.00, 0.00, 652.96],
            [690.00, 300.00, 120.00], [200.00, 668.00, 610.00], [608.24, 598.20, 407.11],
        ],
    },
    Expected {
        look: Look::Contrast,
        drawn: 400.0,
        screen: Some(270.0),
        greys: [
            0.00, 48.62, 129.51, 234.56, 358.32, 419.01, 453.41, 528.70, 571.52, 600.69,
            617.60, 623.20, 624.59, 624.74, 624.74, 624.74, 624.74, 624.74, 624.74, 624.74,
        ],
        colours: [
            [624.74, 0.00, 0.00], [0.00, 624.74, 0.00], [0.00, 0.00, 624.48],
            [624.74, 269.60, 103.68], [176.47, 624.74, 568.08], [607.87, 597.84, 406.79],
        ],
    },
    Expected {
        look: Look::Original,
        drawn: 400.0,
        screen: Some(270.0),
        greys: [
            0.00, 64.00, 153.00, 254.00, 365.00, 419.00, 450.00, 520.00, 562.00, 592.00,
            613.66, 622.19, 624.49, 624.74, 624.74, 624.74, 624.74, 624.74, 624.74, 624.74,
        ],
        colours: [
            [624.74, 0.00, 0.00], [0.00, 624.74, 0.00], [0.00, 0.00, 624.30],
            [624.74, 269.60, 103.68], [176.47, 624.74, 568.08], [600.00, 590.00, 400.00],
        ],
    },
    Expected {
        look: Look::Original,
        drawn: 400.0,
        screen: Some(350.0),
        greys: [
            0.00, 64.00, 153.00, 254.00, 365.00, 419.00, 450.00, 520.00, 562.00, 592.00,
            616.00, 636.00, 650.81, 652.97, 652.97, 652.97, 652.97, 652.97, 652.97, 652.97,
        ],
        colours: [
            [652.97, 0.00, 0.00], [0.00, 652.97, 0.00], [0.00, 0.00, 649.20],
            [652.97, 289.46, 114.26], [191.79, 652.97, 595.67], [600.00, 590.00, 400.00],
        ],
    },
];

fn scene(x: u32, y: u32) -> [u32; 3] {
    match y {
        0 => [x; 3],
        1 => [x, 0, 0],
        2 => [0, x, 0],
        3 => [0, 0, x],
        4 => COLOURS[x as usize % COLOURS.len()],
        _ => {
            let mixed = (x ^ y << 16).wrapping_mul(0x9E37_79B1);
            [mixed >> 2 & 1023, mixed >> 12 & 1023, mixed >> 22]
        }
    }
}

fn packed([r, g, b]: [u32; 3]) -> u32 {
    r | g << 10 | b << 20 | 3 << 30
}

fn codes(texel: u32) -> [u32; 3] {
    [texel & 1023, texel >> 10 & 1023, texel >> 20 & 1023]
}

fn interface(x: u32, _: u32) -> u32 {
    match x % 1024 {
        512..640 => 0xff80_8080,
        640..768 => 0x8080_8080,
        _ => 0,
    }
}

struct Drawing {
    bench: Bench,
    pass: HdrCompositor,
    curved: Curved,
    size: [u32; 2],
    scene: ID3D12Resource,
    interface: ID3D12Resource,
    target: ID3D12Resource,
}

fn surface([width, height]: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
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

fn texels([width, height]: [u32; 2], of: impl Fn(u32, u32) -> u32) -> Vec<u8> {
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| of(x, y).to_le_bytes()).collect()
}

impl Drawing {
    fn new(size: [u32; 2]) -> Drawing {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let mut bench = bench(host);
        let (scenery, over) = (surface(size, FORMAT, READ), surface(size, SDR, READ));
        bench.written((&scenery, READ), (FORMAT, size), &texels(size, |x, y| packed(scene(x % 1024, y % 32))));
        bench.written((&over, READ), (SDR, size), &texels(size, interface));
        Drawing {
            bench,
            pass: HdrCompositor::new(&host.device).expect("the pass"),
            curved: Curved::new(&host.device).expect("the pass of the curves"),
            size,
            scene: scenery,
            interface: over,
            target: surface(size, FORMAT, DRAWN),
        }
    }

    fn draw(&mut self, curve: Option<Curve>, interface: Option<f32>) {
        let Drawing { bench, pass, curved, size, target, .. } = self;
        let host = bench.host;
        let scene = Lit { texture: &self.scene, viewed: FORMAT, space: space::G2084_P2020 };
        let over = Lit { texture: &self.interface, viewed: SDR, space: space::G22_P709 };
        let (at, places) = (host.rtv(0, Some(&*target), None), [[0, 0, size[0], size[1]]; 2]);
        let (over, white) = (interface.map(|_| &over), interface.unwrap_or(WHITE));
        bench.run(|list| {
            let curve = curve.map(|curve| (&*curved, curve));
            assert!(pass.draw(&host.device, list, at, places, FORMAT, &scene, over, true, white, curve, None));
        });
    }

    fn picture(&mut self, curve: Option<Curve>, interface: Option<f32>) -> Vec<[u32; 3]> {
        self.draw(curve, interface);
        codes_of(&self.bench.read((&self.target, DRAWN), (FORMAT, self.size)))
    }

    fn shown(&mut self, over: bool) -> Vec<u8> {
        let Drawing { bench, scene, interface, target, size, .. } = self;
        let scene = Lit { texture: scene, viewed: FORMAT, space: space::G2084_P2020 };
        let over = over.then_some(Lit { texture: interface, viewed: SDR, space: space::G22_P709 });
        let host = bench.host;
        bench.run(|list| assert!(record_hdr(host, list, target, (&Layout::whole(*size), FORMAT), &scene, over.as_ref(), None)));
        bench.read((target, DRAWN), (FORMAT, *size))
    }
}

fn codes_of(bytes: &[u8]) -> Vec<[u32; 3]> {
    bytes.as_chunks::<4>().0.iter().map(|&texel| codes(u32::from_le_bytes(texel))).collect()
}

fn row(picture: &[[u32; 3]], y: usize) -> &[[u32; 3]] {
    &picture[y * 1024..][..1024]
}

fn light(code: f32) -> f32 {
    hdr::pq_decode(code / 1023.0)
}

fn near(drawn: [u32; 3], wanted: [f32; 3]) -> bool {
    drawn.into_iter().zip(wanted).all(|(code, wanted)| (code as f32 - wanted).abs() <= 0.75)
}

#[test]
fn each_curve_draws_the_values_computed_apart() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "each_curve_draws_the_values_computed_apart", true);
    }
    let mut drawing = Drawing::new(SIZE);
    let as_given: Vec<[u32; 3]> = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| scene(x, y))).collect();
    assert!(drawing.picture(None, None) == as_given, "the title's picture is not drawn as it is");
    let without = drawing.picture(None, Some(WHITE));
    for expected in &EXPECTED {
        let Expected { look, drawn, screen, .. } = *expected;
        let named = format!("{look:?}, {drawn} nits drawn, a screen of {screen:?}");
        let curve = Curve::of(look, drawn, screen).expect("a curve");
        let picture = drawing.picture(Some(curve), None);
        let grey = row(&picture, 0);
        for (code, wanted) in CODES.into_iter().zip(expected.greys) {
            assert!(near(grey[code as usize], [wanted; 3]), "{named}: grey {code}: {:?}, {wanted} expected", grey[code as usize]);
        }
        for (at, wanted) in expected.colours.into_iter().enumerate() {
            let drawn = row(&picture, 4)[at];
            assert!(near(drawn, wanted), "{named}: {:?}: {drawn:?}, {wanted:?} expected", COLOURS[at]);
        }
        for channel in 0..3 {
            let alone = row(&picture, 1 + channel);
            assert!(grey.iter().map(|texel| texel[channel]).is_sorted(), "{named}: a brighter grey is drawn darker");
            for (code, (alone, grey)) in alone.iter().zip(grey).enumerate() {
                let only = std::array::from_fn(|other| if other == channel { grey[channel] } else { 0 });
                assert_eq!(*alone, only, "{named}: the pure colour {channel} at {code}");
            }
        }
        let still = match (look, screen) {
            (Look::Soft, _) => 592,
            (Look::Original, Some(270.0)) => 603,
            (Look::Original, _) => 645,
            (Look::Contrast, _) => 0,
        };
        let brightest = screen.map_or(1023, |peak| (1023.0 * hdr::pq_encode(peak / 10_000.0)).round() as u32);
        let mut off = 0f32;
        for (&given, &made) in as_given.iter().zip(&picture) {
            let most = given.into_iter().max().unwrap_or(0);
            assert!(most > still || made == given, "{named}: {given:?} is drawn as {made:?}");
            assert!(made.into_iter().all(|code| code <= brightest), "{named}: {given:?} is drawn as {made:?}");
            if light(most as f32) * 10_000.0 <= drawn && most > 0 {
                let top = made.into_iter().max().unwrap_or(0) as f32;
                for (code, made) in given.into_iter().zip(made) {
                    let part = light(code as f32) / light(most as f32);
                    let [least, highest] = [top - 0.75, top + 0.75].map(|top| 1023.0 * hdr::pq_encode(part * light(top)));
                    let made = made as f32;
                    off = off.max(least - made).max(made - highest);
                }
            }
        }
        assert!(off <= 0.75, "{named}: a colour is {off} codes away from its own hue");
        let whites = [80.0, WHITE, 500.0].map(|white| drawing.picture(Some(curve), Some(white)));
        for (at, &alone) in picture.iter().enumerate() {
            let (x, drawn) = (at as u32 % 1024, whites.each_ref().map(|picture| picture[at]));
            match interface(x, 0) >> 24 {
                0 => assert_eq!(drawn, [alone; 3], "{named}: the interface's brightness moves the scene"),
                255 => assert!(drawn[1] == without[at] && drawn[0] < drawn[1] && drawn[1] < drawn[2], "{named}: {drawn:?}"),
                _ => {}
            }
        }
        println!("{named}: as computed, the hue at most {off:.2} codes away");
    }
}

fn routes() -> Vec<bool> {
    let spaces = [space::G22_P709, space::G10_P709, space::G2084_P2020, space::G10_P2020, space::G2084_P3];
    let pictures = [FORMAT, SDR, DXGI_FORMAT_R16G16B16A16_FLOAT];
    let of = |scene| pictures.into_iter().flat_map(move |picture| [true, false].map(|alone| lit(scene, picture, alone)));
    spaces.into_iter().flat_map(of).collect()
}

fn routes_expected(curve: bool) -> Vec<bool> {
    (0..30).map(|at| at != 12 || curve).collect()
}

fn made() -> bool {
    let since = Instant::now();
    while MADE.get().is_none() {
        assert!(since.elapsed().as_secs() < 60, "the pipeline of the curves is not made");
        std::thread::yield_now();
    }
    !curve_failed()
}

#[test]
fn only_a_dim_screen_or_a_look_changes_the_picture() {
    let name = "only_a_dim_screen_or_a_look_changes_the_picture";
    if !is_the_child() {
        return ["270", "400", "1000"].into_iter().for_each(|peak| in_a_process_with(module_path!(), name, true, &[(PEAK, peak)]));
    }
    let peak: f32 = std::env::var(PEAK).expect("a peak").parse().expect("a peak");
    let mut drawing = Drawing::new(SIZE);
    hdr::on_a_screen_of(peak);
    hdr::shot_output_pq(true);
    set_drawn_peak(peak.clamp(400.0, 1000.0) as u32);
    let mut shown = |over: bool| drawing.shown(over);
    let first = [false, true].map(&mut shown);
    for look in Look::ALL {
        set_look(look);
        assert!(routes() == routes_expected(false) && [false, true].map(&mut shown) == first, "{look:?} before its pipeline is made");
    }
    set_look(Look::Original);
    prepare_curve();
    assert!(made() && !hdr::look_failed());
    let dim = peak < 400.0;
    let mut seen = Vec::new();
    for look in [Look::Original, Look::Soft, Look::Contrast, Look::Original] {
        set_look(look);
        let changed = dim || look != Look::Original;
        let pictures = [false, true].map(&mut shown);
        assert_eq!(routes(), routes_expected(changed), "{look:?} on a screen of {peak} nits");
        assert_eq!(pictures != first, changed, "{look:?} on a screen of {peak} nits");
        assert_eq!((hdr::look_shown(), of(space::G22_P709).is_none()), (look, true));
        seen.push(pictures);
    }
    assert!(seen[0] == seen[3] && seen[0] != seen[1] && seen[1] != seen[2] && seen[2] != seen[0]);
    hdr::shot_output_pq(false);
    let in_sdr = [Look::Original, Look::Soft, Look::Contrast].map(|look| {
        set_look(look);
        assert!(routes().into_iter().all(|lit| lit) && of(space::G2084_P2020).is_none());
        shown(true)
    });
    assert!(in_sdr.iter().all(|picture| *picture == in_sdr[0]), "a look changes the picture of an SDR screen");
}

#[test]
fn a_look_whose_pipeline_is_refused_leaves_the_titles_picture() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_look_whose_pipeline_is_refused_leaves_the_titles_picture", false);
    }
    hdr::on_a_screen_of(270.0);
    hdr::shot_output_pq(true);
    set_look(Look::Contrast);
    assert!(!hdr::look_failed() && hdr::look_shown() == Look::Contrast);
    assert!(MADE.set(None).is_ok());
    assert!(hdr::look_failed() && hdr::look_shown() == Look::Original);
    assert!(routes() == routes_expected(false) && of(space::G2084_P2020).is_none());
}

#[test]
fn a_curve_is_made_only_where_it_changes_something() {
    let of = |look, drawn, screen| Curve::of(look, drawn, screen).is_some();
    for (drawn, screen) in [(1000.0, None), (1000.0, Some(1000.0)), (400.0, Some(400.0)), (400.0, None)] {
        assert_eq!(Look::ALL.map(|look| of(look, drawn, screen)), [false, true, true], "{drawn} nits drawn, a screen of {screen:?}");
    }
    assert_eq!(Look::ALL.map(|look| of(look, 400.0, Some(399.0))), [true; 3]);
    assert_eq!(size_of::<Curve>(), 4 * CURVE_HLSL.split_once('}').expect("its constants").0.matches("float ").count());
}
