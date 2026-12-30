// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::camera::View;
use super::super::super::replayed::half;
use super::super::super::{Camera, Inputs, copies_for_test, depth_before, edge_light, inputs_for_test, still_light, uncovered};
use super::*;
use crate::presentation::framegen::fsrfg::{Context, Frame, flags};

const PICTURES: &str = "COROQ_TEST_FSR_PICTURES";
const WAYS: &str = "COROQ_TEST_FSR_WAYS";
const KEPT: &str = "COROQ_TEST_FSR_KEPT";
const SMALL: Sizes = Sizes { shown: [1280, 720], given: [856, 480] };
const PLAYED: Sizes = Sizes { shown: [2560, 1440], given: [1712, 960] };
const WHOLE: Sizes = Sizes { shown: [2560, 1440], given: [2560, 1440] };
const FRAMES: usize = 14;
const NEAR: f32 = 0.1;
const FAR: f32 = 10_000.0;
const FOV: f32 = 0.87;
const HEIGHT: f32 = 2.2;
const WALLS: f32 = 9.0;
const ROOFS: f32 = 8.0;
const CAR_AT: f32 = 6.0;
const CAR: [f32; 2] = [0.95, 1.5];
const POST: [f32; 3] = [4.6, 0.14, 5.0];
const BETWEEN_POSTS: f32 = 7.0;

#[derive(Clone, Copy)]
struct Way {
    name: &'static str,
    step: f32,
    vectors: f32,
    infinite: bool,
    hudless: bool,
    blur: f32,
    dark: f32,
    bent: f32,
    planes: [f32; 2],
    frame_ms: f32,
    sizes: Sizes,
    low: f32,
    shade: bool,
    before: bool,
    edges: bool,
    uncovered: bool,
    stays: bool,
    posts: bool,
    late: bool,
}

const AS_GIVEN: Way = Way {
    name: "as given",
    step: 0.5,
    vectors: 1.0,
    infinite: false,
    hudless: true,
    blur: 0.0,
    dark: 0.0,
    bent: 0.0,
    planes: [NEAR, FAR],
    frame_ms: 16.7,
    sizes: SMALL,
    low: 0.12,
    shade: false,
    before: false,
    edges: false,
    uncovered: false,
    stays: false,
    posts: false,
    late: false,
};

const AS_PLAYED: Way = Way { name: "as played", step: 0.67, frame_ms: 24.0, sizes: PLAYED, low: 0.3, shade: true, ..AS_GIVEN };

const EACH: [Way; 41] = [
    AS_GIVEN,
    Way { name: "vectors halved", vectors: 0.5, ..AS_GIVEN },
    Way { name: "vectors of nothing", vectors: 0.0, ..AS_GIVEN },
    Way { name: "vectors the other way", vectors: -1.0, ..AS_GIVEN },
    Way { name: "depth said infinite", infinite: true, ..AS_GIVEN },
    Way { name: "no picture without the interface", hudless: false, ..AS_GIVEN },
    Way { name: "planes the other way", planes: [FAR, NEAR], ..AS_GIVEN },
    Way { name: "40 a second", step: 0.75, frame_ms: 25.0, ..AS_GIVEN },
    Way { name: "blur of a fourth", blur: 0.25, ..AS_GIVEN },
    Way { name: "blur of three fourths", blur: 0.75, ..AS_GIVEN },
    Way { name: "dark edges", dark: 0.6, ..AS_GIVEN },
    Way { name: "bent by the lens", bent: 0.04, ..AS_GIVEN },
    Way { name: "bent more", bent: 0.1, ..AS_GIVEN },
    AS_PLAYED,
    Way { name: "as played, depth of before", before: true, ..AS_PLAYED },
    Way { name: "as played, edges", edges: true, ..AS_PLAYED },
    Way { name: "as played, both", before: true, edges: true, ..AS_PLAYED },
    Way { name: "lower car", low: 0.15, ..AS_PLAYED },
    Way { name: "lower car, depth of before", low: 0.15, before: true, ..AS_PLAYED },
    Way { name: "faster", step: 1.0, ..AS_PLAYED },
    Way { name: "faster, depth of before", step: 1.0, before: true, ..AS_PLAYED },
    Way { name: "faster, both", step: 1.0, before: true, edges: true, ..AS_PLAYED },
    Way { name: "as played, uncovered", uncovered: true, ..AS_PLAYED },
    Way { name: "as played, edges and uncovered", edges: true, uncovered: true, ..AS_PLAYED },
    Way { name: "lower car, uncovered", low: 0.15, uncovered: true, ..AS_PLAYED },
    Way { name: "faster, uncovered", step: 1.0, uncovered: true, ..AS_PLAYED },
    Way { name: "as played, what stays", stays: true, ..AS_PLAYED },
    Way { name: "as played, all three", edges: true, uncovered: true, stays: true, ..AS_PLAYED },
    Way { name: "faster, all three", step: 1.0, edges: true, uncovered: true, stays: true, ..AS_PLAYED },
    Way { name: "posts, all three", edges: true, uncovered: true, stays: true, posts: true, ..AS_PLAYED },
    Way { name: "posts, faster, all three", step: 1.0, edges: true, uncovered: true, stays: true, posts: true, ..AS_PLAYED },
    Way { name: "posts", posts: true, ..AS_PLAYED },
    Way { name: "posts, depth one image late", posts: true, late: true, ..AS_PLAYED },
    Way { name: "posts, faster", step: 1.0, posts: true, ..AS_PLAYED },
    Way { name: "posts, faster, depth one image late", step: 1.0, posts: true, late: true, ..AS_PLAYED },
    Way { name: "posts, uncovered", posts: true, uncovered: true, ..AS_PLAYED },
    Way { name: "posts, faster, uncovered", step: 1.0, posts: true, uncovered: true, ..AS_PLAYED },
    Way { name: "posts, edges", posts: true, edges: true, ..AS_PLAYED },
    Way { name: "posts, faster, edges", step: 1.0, posts: true, edges: true, ..AS_PLAYED },
    Way { name: "whole size", step: 1.0, sizes: WHOLE, ..AS_PLAYED },
    Way { name: "whole size, depth of before", step: 1.0, sizes: WHOLE, before: true, ..AS_PLAYED },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum On {
    Car,
    Ground,
    Post,
    Wall,
    Sky,
}

fn soft(u: f32, v: f32, size: f32, wide: f32) -> f32 {
    let (x, y) = (u / size, v / size);
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (s, t) = (ease(x - i), ease(y - j));
    let at = |a: f32, b: f32| grain((i + a) as i32, (j + b) as i32) as f32 / 63.0 - 0.5;
    let low = at(0.0, 0.0) * (1.0 - s) + at(1.0, 0.0) * s;
    let high = at(0.0, 1.0) * (1.0 - s) + at(1.0, 1.0) * s;
    (low * (1.0 - t) + high * t) * (1.5 - wide / size).clamp(0.0, 1.0)
}

fn slopes() -> [f32; 2] {
    let down = (FOV / 2.0).tan();
    [down * 16.0 / 9.0, down]
}

fn to_a_post([right, up]: [f32; 2], went: f32) -> Option<f32> {
    let first = BETWEEN_POSTS - went.rem_euclid(BETWEEN_POSTS);
    let [side, half, high] = POST;
    let there = |far: &f32| (right.abs() * far - side).abs() < half && (0.0..high).contains(&(HEIGHT + up * far));
    (0..12).map(|n| first + n as f32 * BETWEEN_POSTS).filter(|far| *far > 1.0).find(there)
}

fn met(way: &Way, [x, y]: [f32; 2], went: f32) -> (On, f32, [f32; 3]) {
    let [across, down] = slopes();
    let (right, up) = (x * across, y * down);
    let (car_x, car_y) = (right * CAR_AT, HEIGHT + up * CAR_AT);
    if car_x.abs() < CAR[0] && (way.low..CAR[1]).contains(&car_y) {
        let light = car_y < 0.75 && car_x.abs() > 0.65 && car_y > 0.6;
        let glass = car_y > 0.95 && car_x.abs() < 0.8;
        let fine = 24.0 * soft(car_x, car_y, 0.09, 0.0);
        let own = if light { [210.0, 30.0, 25.0] } else if glass { [40.0, 48.0, 58.0] } else { [150.0, 155.0, 165.0] };
        return (On::Car, CAR_AT, own.map(|part| part + fine));
    }
    if let Some(far) = way.posts.then(|| to_a_post([right, up], went)).flatten() {
        let fine = 30.0 * soft(right * far, HEIGHT + up * far, 0.12, 0.0);
        return (On::Post, far, [196.0, 178.0, 60.0].map(|part| part + fine));
    }
    let to_ground = if up < 0.0 { -HEIGHT / up } else { f32::MAX };
    let to_wall = if right == 0.0 { f32::MAX } else { WALLS / right.abs() };
    let wide = |far: f32| far * down * 2.0 / way.sizes.shown[1] as f32;
    if to_ground < to_wall {
        let far = to_ground;
        let (side, along) = (right * far, far + went);
        let wide = wide(far) * (far / HEIGHT).max(1.0);
        let line = side.abs() < 0.08 && along.rem_euclid(6.0) < 3.0 || (side.abs() - 3.5).abs() < 0.08;
        let base = if line { 205.0 } else { 88.0 };
        let rough = 60.0 * soft(side, along, 0.35, wide) + 50.0 * soft(side, along, 0.08, wide) + 40.0 * soft(side, along, 1.7, wide);
        let shaded = way.shade && side > -CAR[0] - 0.8 && side < CAR[0] * 0.6 && far > CAR_AT - 1.1 + 0.25 * side;
        let light = if shaded { 0.35 } else { 1.0 };
        return (On::Ground, far, [base + rough, base + rough, base + 4.0 + rough].map(|part| part * light));
    }
    let above = HEIGHT + up * to_wall;
    if to_wall < 400.0 && above < ROOFS {
        let along = to_wall + went;
        let wide = wide(to_wall) * (to_wall / WALLS).max(1.0);
        let window = along.rem_euclid(3.0) < 1.4 && above.rem_euclid(2.7) > 1.1;
        let base = if window { [52.0, 64.0, 80.0] } else { [168.0, 140.0, 112.0] };
        let rough = 50.0 * soft(along, above, 0.25, wide) + 40.0 * soft(along + 90.0, above, 1.3, wide);
        return (On::Wall, to_wall, base.map(|part| part + rough));
    }
    (On::Sky, f32::MAX, [120.0 + 40.0 * y, 160.0 + 30.0 * y, 215.0])
}

fn place([x, y]: [i32; 2], [width, height]: [u32; 2]) -> [f32; 2] {
    [(x as f32 + 0.5) / width as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / height as f32 * 2.0]
}

fn seen(way: &Way, pixel: [i32; 2], went: f32) -> u32 {
    let [x, y] = place(pixel, way.sizes.shown);
    let off = x * x + y * y;
    let at = [x, y].map(|part| part * (1.0 + way.bent * (off - 0.5)));
    let times = if way.blur > 0.0 { 9 } else { 1 };
    let mut sum = [0.0f32; 3];
    for n in 0..times {
        let part = if times == 1 { 0.0 } else { (n as f32 / (times - 1) as f32 - 0.5) * way.blur * way.step };
        let (_, _, own) = met(way, at, went + part);
        sum.iter_mut().zip(own).for_each(|(sum, own)| *sum += own / times as f32);
    }
    let light = 1.0 - way.dark * (off / 2.0).powi(2);
    let [r, g, b] = sum.map(|part| (part * light).clamp(0.0, 255.0) as u8);
    u32::from_le_bytes([r, g, b, 255])
}

fn drawn(way: &Way, went: f32) -> Vec<u32> {
    let [width, height] = way.sizes.shown;
    let row = |y: i32| (0..width as i32).map(move |x| seen(way, [x, y], went));
    let rows: Vec<i32> = (0..height as i32).collect();
    std::thread::scope(|scope| {
        let parts: Vec<_> = rows.chunks(rows.len().div_ceil(6)).map(|rows| scope.spawn(|| rows.iter().flat_map(|&y| row(y)).collect::<Vec<_>>())).collect();
        parts.into_iter().flat_map(|part| part.join().expect("drawn")).collect()
    })
}

fn depth_of(way: &Way, pixel: [i32; 2], went: f32) -> u32 {
    let (on, far, _) = met(way, place(pixel, way.sizes.given), went);
    let (a, b) = (NEAR / (FAR - NEAR), NEAR * FAR / (FAR - NEAR));
    if on == On::Sky { 0 } else { (b / far - a).to_bits() }
}

fn vector_of(way: &Way, pixel: [i32; 2], went: f32) -> u32 {
    let given = way.sizes.given;
    let at = place(pixel, given);
    let (on, far, _) = met(way, at, went);
    if matches!(on, On::Car | On::Sky) {
        return 0;
    }
    let was = at.map(|part| part * far / (far + way.step));
    let moved = [(was[0] - at[0]) * given[0] as f32 / 2.0, (at[1] - was[1]) * given[1] as f32 / 2.0];
    let [x, y] = moved.map(|part| part * way.vectors).map(|part| if part.abs() < 1e-3 { 0 } else { half(part).into() });
    x | y << 16
}

impl Step {
    fn view(&self, copies: &std::sync::Arc<super::super::super::InputCopies>, sizes: &Sizes) -> Option<(Inputs, View)> {
        let [right, up, forward, at] = self.axes;
        let [near, far] = self.planes;
        let inputs = Inputs { planes: self.planes, fov: self.fov, jitter: self.jitter, ..inputs_for_test(copies.clone(), sizes.given, 1) };
        let row = |[x, y, z]: [f32; 3], w: f32| [x, y, z, w];
        let camera = Camera {
            matrix: [row(right, 0.0), row(up, 0.0), row(forward.map(|part| -part), 0.0), row(at, 1.0)],
            near,
            far,
            fov_degrees: self.fov.to_degrees(),
            aspect: sizes.shown[0] as f32 / sizes.shown[1] as f32,
        };
        View::of(&camera, &inputs).map(|view| (inputs, view))
    }
}

struct Handed {
    picture: ID3D12Resource,
    bare: ID3D12Resource,
    output: ID3D12Resource,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
}

impl Handed {
    fn new(shown: [u32; 2], given: [u32; 2]) -> Handed {
        let made = |desc: D3D12_RESOURCE_DESC, state| texture(&desc, state).expect("a texture");
        let written = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, ..flat(shown, FORMAT) };
        Handed {
            picture: made(written, INPUT_REST),
            bare: made(written, INPUT_REST),
            output: made(written, PICTURE_REST),
            depth: made(flat(given, DXGI_FORMAT_R32_FLOAT), INPUT_REST),
            vectors: made(flat(given, DXGI_FORMAT_R16G16_FLOAT), INPUT_REST),
        }
    }
}

struct Step {
    picture: Vec<u32>,
    depth: Vec<u32>,
    vectors: Vec<u32>,
    jitter: [f32; 2],
    planes: [f32; 2],
    fov: f32,
    frame_ms: f32,
    axes: [[f32; 3]; 4],
}

#[derive(Clone, Copy)]
struct Sizes {
    shown: [u32; 2],
    given: [u32; 2],
}

fn read(title: &mut Title, picture: &ID3D12Resource, [width, height]: [u32; 2]) -> Vec<[u8; 4]> {
    let (copy, at) = snaps::read_back_buffer(&title.host.device, &crate::host::desc_of(picture)).expect("a copy");
    title.sends(|list| {
        unsafe { snaps::record_copy(list, picture, &copy, at) };
        Vec::new()
    });
    title.landed();
    let mut bytes = std::ptr::null_mut();
    unsafe { copy.Map(0, None, Some(&mut bytes)) }.expect("mapped");
    let texel = |x: u32, y: u32| unsafe { bytes.byte_add((y * at.Footprint.RowPitch + 4 * x) as usize).cast::<[u8; 4]>().read() };
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| texel(x, y)).collect()
}

fn generated(
    title: &mut Title,
    sizes: &Sizes,
    (more, hudless, before, [edges, mends, stays]): (u32, bool, bool, [bool; 3]),
    steps: impl Iterator<Item = Step>,
    mut each: impl FnMut(usize, Vec<[u8; 4]>),
) {
    let context = Context::make(sizes.shown, FORMAT, sizes.given, flags(true, false, false, FORMAT) | more, None).expect("a context");
    let given = Handed::new(sizes.shown, sizes.given);
    let copies = copies_for_test(1, [given.depth.clone(), given.vectors.clone()]);
    let kept = edges.then(edge_light::Edges::default);
    let mended = mends.then(uncovered::Uncovered::default);
    let stayed = stays.then(still_light::StillLight::default);
    let mut earlier = None;
    for (n, step) in steps.enumerate() {
        let of = |texels: &'_ [u32], [width, _]: [u32; 2], x: i32, y: i32| texels[(y * width as i32 + x) as usize];
        let picture = |x, y| of(&step.picture, sizes.shown, x, y);
        title.writes(&[
            (&given.picture, INPUT_REST, &picture),
            (&given.bare, INPUT_REST, &picture),
            (&given.depth, INPUT_REST, &|x, y| of(&step.depth, sizes.given, x, y)),
            (&given.vectors, INPUT_REST, &|x, y| of(&step.vectors, sizes.given, x, y)),
        ]);
        title.landed();
        let [right, up, forward, position] = step.axes;
        let view = (before || mends).then(|| step.view(&copies, sizes)).flatten();
        let seen_from = |before| view.as_ref().map(|(inputs, now)| depth_before::Of::new(inputs, *now, Some(before)).expect("two views"));
        let of = earlier.and_then(seen_from);
        let still = view.as_ref().and_then(|(_, now)| seen_from(earlier.unwrap_or(*now)));
        earlier = view.as_ref().map(|(_, view)| *view);
        let mut deep = None;
        if let Some(of) = of.as_ref().filter(|_| before) {
            title.sends(|list| {
                deep = Some(depth_before::tests::given_before(list, &copies, of).clone());
                Vec::new()
            });
            title.landed();
        }
        let frame = Frame {
            swap_chain: windows::core::Interface::as_raw(&title.chain.raw),
            depth: deep.as_ref().unwrap_or(&given.depth),
            vectors: &given.vectors,
            picture: &given.picture,
            output: &given.output,
            size: sizes.shown,
            format: FORMAT,
            render: sizes.given,
            jitter: step.jitter,
            vectors_scale: [1.0; 2],
            planes: step.planes,
            fov: step.fov,
            frame_ms: step.frame_ms,
            reset: n == 0,
            position,
            up,
            right,
            forward,
            hudless: hudless.then_some(&given.bare),
            interface_apart: false,
            still: still.filter(|_| mends).map(|of| (&given.depth, of)),
        };
        title.sends(|list| {
            unsafe { list.ResourceBarrier(&[transition(&given.output, PICTURE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]) };
            context.generate(list, &frame).expect("generated");
            if let Some(edges) = &kept {
                edge_light::tests::corrected(list, edges, &frame.given(n as u64));
            }
            if let (Some(mended), Some(given)) = (&mended, frame.uncovers(n as u64)) {
                uncovered::tests::mends(list, mended, &given);
            }
            if let Some(stayed) = &stayed {
                still_light::tests::corrected(list, stayed, &frame.given(n as u64));
            }
            unsafe { list.ResourceBarrier(&[transition(&given.output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PICTURE_REST)]) };
            Vec::new()
        });
        title.landed();
        each(n, read(title, &given.output, sizes.shown));
    }
    title.landed();
}

fn of_the_road(way: &Way, n: usize) -> Step {
    let went = way.step * n as f32;
    let [width, height] = way.sizes.given;
    let each = |of: &dyn Fn([i32; 2]) -> u32| (0..width * height).map(|at| of([(at % width) as i32, (at / width) as i32])).collect();
    Step {
        picture: drawn(way, went),
        depth: each(&|pixel| depth_of(way, pixel, if way.late { went - way.step } else { went })),
        vectors: each(&|pixel| vector_of(way, pixel, went)),
        jitter: [0.0; 2],
        planes: way.planes,
        fov: FOV,
        frame_ms: way.frame_ms,
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, HEIGHT, -went]],
    }
}

fn kept_from_the_game(folder: &std::path::Path) -> (Sizes, Vec<String>) {
    let text = std::fs::read_to_string(folder.join("steps.txt")).expect("steps.txt");
    let mut lines = text.lines().map(str::to_owned);
    let sizes: Vec<u32> = lines.next().expect("the sizes").split_whitespace().map(|part| part.parse().expect("a size")).collect();
    (Sizes { shown: [sizes[0], sizes[1]], given: [sizes[2], sizes[3]] }, lines.collect())
}

fn of_the_game(folder: &std::path::Path, line: &str) -> Step {
    let mut parts = line.split_whitespace();
    let name = parts.next().expect("a name").to_owned();
    let numbers: Vec<f32> = parts.map(|part| part.parse().expect("a number")).collect();
    let texels = |what: &str| -> Vec<u32> {
        let bytes = std::fs::read(folder.join(format!("{name}.{what}"))).expect("a file of the step");
        bytes.chunks_exact(4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]])).collect()
    };
    let three = |at: usize| [numbers[at], numbers[at + 1], numbers[at + 2]];
    Step {
        picture: texels("picture"),
        depth: texels("depth"),
        vectors: texels("vectors"),
        jitter: [numbers[0], numbers[1]],
        planes: [numbers[2], numbers[3]],
        fov: numbers[4],
        frame_ms: numbers[5],
        axes: [three(6), three(9), three(12), three(15)],
    }
}

fn starts() -> Title {
    let host = card();
    let title = Title::new(host, SIZE, RENDER);
    asked_for_fsr();
    until("FSR", || can(Generator::Fsr).then_some(()));
    ask(0);
    title
}

fn ends(title: Title) {
    let host = title.host;
    title.landed();
    PresentQueue::for_test(host).idle();
    drop(title);
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    let faults = said::faults();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

fn goes_again() {
    let folder = std::path::PathBuf::from(std::env::var_os(KEPT).expect("a folder"));
    let (sizes, lines) = kept_from_the_game(&folder);
    let mut title = starts();
    let names: Vec<_> = lines.iter().map(|line| line.split_whitespace().next().expect("a name")).collect();
    let mends = [([false; 3], "again"), ([false, false, true], "stays"), ([true, true, false], "corrected"), ([true; 3], "three")];
    for (mends, called) in mends {
        let steps = lines.iter().map(|line| of_the_game(&folder, line));
        let keeps = |n: usize, picture: Vec<[u8; 4]>| kept_in(&folder, &format!("{}-{called}", names[n]), &picture, sizes.shown);
        generated(&mut title, &sizes, (0, true, false, mends), steps, keeps);
    }
    ends(title);
}

fn kept_in(folder: &std::path::Path, name: &str, picture: &[[u8; 4]], [width, height]: [u32; 2]) {
    let mut bytes = format!("P6 {width} {height} 255\n").into_bytes();
    bytes.extend(picture.iter().flat_map(|texel| texel[..3].iter().copied()));
    std::fs::write(folder.join(format!("{}.ppm", name.replace(' ', "-"))), bytes).expect("a picture kept");
}

fn kept(way: &Way, name: &str, picture: &[[u8; 4]]) {
    if let Some(folder) = std::env::var_os(PICTURES) {
        kept_in(std::path::Path::new(&folder), name, picture, way.sizes.shown);
    }
}

fn behind_a_post(way: &Way, [x, y]: [i32; 2], n: i32) -> bool {
    let [u, v] = place([x + 12 * (n - 4), y], way.sizes.shown);
    let [across, down] = slopes();
    to_a_post([u * across, v * down], way.step * (FRAMES as f32 - 1.5)).is_some()
}

fn places(way: &Way, pixel: [i32; 2]) -> &'static str {
    let [u, v] = place(pixel, way.sizes.shown);
    let [across, down] = slopes();
    let (side, up) = (u * across * CAR_AT, HEIGHT + v * down * CAR_AT);
    let within = |wider: f32| side.abs() < CAR[0] + wider && (way.low - wider..CAR[1] + wider).contains(&up);
    match () {
        () if within(-0.05) => "the car",
        () if within(0.35) => "around the car",
        () if way.posts && (0..9).any(|n| behind_a_post(way, pixel, n)) => "around the posts",
        () if u.abs() > 0.88 => "the two edges",
        () if v < -0.88 => "the lower edge",
        () => "the rest",
    }
}

fn off(way: &Way, generated: &[[u8; 4]], went: f32) -> Vec<(&'static str, f64, f64)> {
    let mut told: Vec<(&'static str, f64, u32, u32)> = ["the car", "around the car", "around the posts", "the two edges", "the lower edge", "the rest"].map(|name| (name, 0.0, 0, 0)).to_vec();
    let width = way.sizes.shown[0];
    for (at, texel) in generated.iter().enumerate() {
        let pixel = [(at as u32 % width) as i32, (at as u32 / width) as i32];
        let there = seen(way, pixel, went).to_le_bytes();
        let by = texel[..3].iter().zip(there).map(|(&a, b)| f64::from(a.abs_diff(b))).sum::<f64>() / 3.0;
        let one = told.iter_mut().find(|one| one.0 == places(way, pixel)).expect("a place");
        (one.1, one.2, one.3) = (one.1 + by, one.2 + u32::from(by > 24.0), one.3 + 1);
    }
    told.into_iter().map(|(name, sum, far, count)| (name, sum / f64::from(count.max(1)), 100.0 * f64::from(far) / f64::from(count.max(1)))).collect()
}

fn drives() {
    let mut title = starts();
    let asked = std::env::var(WAYS).unwrap_or_default();
    for way in EACH.iter().filter(|way| asked.is_empty() || asked.split(';').any(|name| name == way.name)) {
        let last = way.step * (FRAMES - 1) as f32;
        let more = if way.infinite { 1 << 4 } else { 0 };
        let mut picture = Vec::new();
        generated(&mut title, &way.sizes, (more, way.hudless, way.before, [way.edges, way.uncovered, way.stays]), (0..FRAMES).map(|n| of_the_road(way, n)), |_, last| picture = last);
        kept(way, way.name, &picture);
        for (what, went) in [("before", last - way.step), ("halfway", last - way.step / 2.0), ("after", last)] {
            let own: Vec<_> = drawn(way, went).into_iter().map(u32::to_le_bytes).collect();
            kept(way, &format!("{}-{what}", way.name), &own);
            if what == "before" {
                let told: Vec<_> = off(way, &own, last - way.step / 2.0).iter().map(|(name, by, far)| format!("{name} {by:.1} ({far:.1} %)")).collect();
                println!("{:>34}, the title's before: {}", way.name, told.join(", "));
            }
        }
        let told: Vec<_> = off(way, &picture, last - way.step / 2.0).iter().map(|(name, by, far)| format!("{name} {by:.1} ({far:.1} %)")).collect();
        println!("{:>34}, generated         : {}", way.name, told.join(", "));
    }
    ends(title);
}

#[test]
#[ignore = "drives a made-up road with the FidelityFX folder of COROQ_FSR_PATH on the software card and tells how far each generated picture is from the true one"]
fn what_a_car_leaves_behind_it() {
    if std::env::var_os(CHILD).is_some() {
        return drives();
    }
    let asked = std::env::var(WAYS).unwrap_or_default();
    for way in EACH.iter().filter(|way| asked.is_empty() || asked.split(';').any(|name| name == way.name)) {
        let (_, ended_well) = in_a_process_of_its_own(module_path!(), "what_a_car_leaves_behind_it", "0", &[(SOFTWARE, "1"), (WAYS, way.name)]);
        assert!(ended_well, "{}", way.name);
    }
}

#[test]
#[ignore = "generates again, on the software card, what COROQ_FG_INPUT_SNAPS kept of a drive (COROQ_TEST_FSR_KEPT=<folder>, made ready by voiture.py)"]
fn what_the_game_gave_is_generated_again() {
    if std::env::var_os(CHILD).is_some() {
        return goes_again();
    }
    let (_, ended_well) = in_a_process_of_its_own(module_path!(), "what_the_game_gave_is_generated_again", "0", &[(SOFTWARE, "1")]);
    assert!(ended_well);
}
