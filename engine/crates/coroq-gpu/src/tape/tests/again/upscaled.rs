// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod generated;

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::null;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::super::CARD;
use super::super::program::{CBV, DESCRIPTOR, SRV};
use super::*;
use crate::presentation::between::{CameraStep, Lens, Sight, UNTURNED, Way};
use crate::presentation::framegen::dlssfg::{Camera, set_camera_source};
use crate::presentation::middle_image::{FSR4, FSR4_LIGHT};
use crate::presentation::upscale::{clock_stopped_for_test, dlss, fsr, ngx_for_test, ngx_lock, rr, xess};

const TWICE: &str = "draw each image and the one in the middle as the title does, upscaled";
const TWICE_BUT_THE_LAST: &str = "draw each image and the one in the middle as the title does, upscaled, but the last";
const ONCE: &str = "draw each image once, upscaled";
const UPSCALED_ON: &str = "draw an image in the middle after each, upscaled";
const TWICE_EACH: &str = "draw each image and the one in the middle as the title does, upscaled, none missed";
const NEXT_BEGUN: &str = "draw an image in the middle after each, upscaled, while another thread records the next one";
const NEXT_FIRST: &str = "draw an image in the middle after each, upscaled, the next one recorded before the one it follows is sent";
const NEXT_FIRST_AWAITED: &str = "draw an image in the middle after each, upscaled, awaited though the one it follows is not sent";
const TOO_LATE: &str = "draw an image in the middle after each, upscaled, once the next one is recorded";
const REFUSED: &str = "draw an image in the middle after each, upscaled by what answers once";
const WHILE_MADE: &str = "draw an image in the middle after each, upscaled, while its upscaler makes new parts";
const IN_PART: &str = "draw an image in the middle after each, upscaled, with a part of the title's vectors";
const AS_IT_COMES: &str = "draw an image in the middle after each where its upscaler lets one, nothing said of it";
const KEPT_OUT: &str = "draw an image in the middle after each, with the word that keeps Ray Reconstruction out of it";
const LET_IN: &str = "draw an image in the middle after each, upscaled by one that its switch lets in";
const READS_CHECKED: &str = "draw an image in the middle after each, upscaled, what the card reads checked";
const ONCE_READS_CHECKED: &str = "draw each image once, upscaled, what the card reads checked";
const A_SPELL_ONCE: &str = "draw each image once, upscaled for a while";
const A_SPELL: &str = "draw an image in the middle after each where its upscaler lets one, upscaled for a while";

const UPSCALED: &str = "COROQ_MIDDLE_IMAGE_UPSCALED";
const EXACT: &str = "COROQ_MIDDLE_IMAGE_EXACT_MOTION";
const IN_TURN: &str = "COROQ_MIDDLE_IMAGE_CALL_IN_TURN";
const SOONER: &str = "COROQ_MIDDLE_IMAGE_CALL_SOONER";
const WITH_RAYS: &str = "COROQ_MIDDLE_IMAGE_RR";
const OF_FSR: &str = "COROQ_MIDDLE_IMAGE_FSR";
const OF_FSR4: &str = "COROQ_MIDDLE_IMAGE_FSR4";
const OF_XESS: &str = "COROQ_MIDDLE_IMAGE_XESS";
const VERSION: &str = "COROQ_FSR_VERSION";
const CHECKED_BY_THE_CARD: &str = "COROQ_D3D12_GBV";
const RENDER: [u32; 2] = [640, 360];
const OUTPUT: [u32; 2] = [1280, 720];
const TILE: [u32; 2] = [320, 180];
const ROW: u64 = 1280;
const FLOATS: u32 = 10;
const TWO_FLOATS: u32 = 34;
const ONE_FLOAT: u32 = 41;
const ONE_BYTE: u32 = 61;
const VECTORS: u64 = 0x100;
const AS_IT_IS: u64 = 0x600;
const WHITE: u64 = 0xc_0000;
const LAST: u64 = 8;
const MISSED: std::ops::RangeInclusive<u64> = 4..=5;
const FOR_A_WHILE: std::ops::RangeInclusive<u64> = 3..=5;
const LONGEST_ON_A_CARD: Duration = Duration::from_secs(20);
const A_STALL: Duration = Duration::from_millis(1100);
const LONGEST_MADE: Duration = Duration::from_secs(60);
const A_MAKING: Duration = Duration::from_secs(20);
const JITTER: [[f32; 2]; 4] = [[0.25, -0.375], [-0.25, 0.125], [0.375, 0.25], [-0.125, -0.25]];

#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    StandIn,
    StandInForRays,
    Dlss,
    DlssForRays,
    Fsr,
    Xess,
}

impl By {
    fn reconstructs(self) -> bool {
        matches!(self, By::StandInForRays | By::DlssForRays)
    }

    fn begins(self) {
        let ready = |ready: Result<String, String>| println!("{}", ready.expect("its library"));
        rr::set_setting(self.reconstructs());
        set_camera_source(seen_from);
        _ = crate::host::middle::CAMERA_FOR_TEST.set(half_a_step_on);
        match self {
            By::StandIn => ngx_for_test::takes_the_place_of_nvidias(),
            By::StandInForRays => {
                ngx_for_test::takes_the_place_of_nvidias();
                println!("{}", rr::probed(&rr::Probe { available: Some(1), model: true, ..Default::default() }));
            }
            By::Dlss | By::DlssForRays => ready(dlss::prepare()),
            By::Fsr => ready(fsr::prepare()),
            By::Xess => ready(xess::prepare()),
        }
        dlss::taken_for_test(match self {
            By::StandIn | By::StandInForRays | By::Dlss | By::DlssForRays => dlss::DLSS,
            By::Fsr => dlss::FSR,
            By::Xess => dlss::XESS,
        });
    }
}

const HALF_A_STEP: [f32; 3] = [0.25, 0.125, 0.0];
const HALF_A_STEP_MS: f32 = 8.25;
const FIRST: u64 = 2;
static SEEN_AT: AtomicU64 = AtomicU64::new(0);

fn seen_from() -> Option<Camera> {
    let halves = SEEN_AT.load(Ordering::Relaxed) as f32;
    let [x, y, z] = HALF_A_STEP.map(|step| halves * step);
    let matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [x, y, z, 1.0]];
    Some(Camera { matrix, near: 0.1, far: 1000.0, fov_degrees: 1f32.to_degrees(), aspect: 16.0 / 9.0 })
}

fn of_the_tree(library: &str) -> Option<std::path::PathBuf> {
    let folder = std::env::var_os("CARGO_MANIFEST_DIR")?;
    Some(Path::new(&folder).ancestors().nth(3)?.join(r"bin\native").join(library))
}

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    [UPSCALED, EXACT, IN_TURN, SOONER, WITH_RAYS].iter().for_each(|name| _ = child.env_remove(name));
    child.env("COROQ_RR_GUIDES_BEHIND", "0");
    let others = [LET_IN, READS_CHECKED, ONCE_READS_CHECKED, A_SPELL_ONCE, A_SPELL, NEXT_FIRST, NEXT_FIRST_AWAITED];
    if ROLES.contains(&role) || others.contains(&role) {
        let libraries = [("COROQ_FSR_PATH", "fsr"), ("COROQ_XESS_PATH", "xess")];
        libraries.into_iter().filter_map(|(at, name)| Some((at, of_the_tree(name)?))).for_each(|(at, folder)| _ = child.env(at, folder));
    }
    let on = [UPSCALED_ON, IN_PART, NEXT_BEGUN, NEXT_FIRST, NEXT_FIRST_AWAITED, TOO_LATE, REFUSED, WHILE_MADE, READS_CHECKED];
    if on.contains(&role) {
        child.env(SWITCH, "1").env(UPSCALED, if role == REFUSED { "0" } else { "1" });
    }
    if role == NEXT_FIRST_AWAITED {
        child.env(SOONER, "1");
    }
    if [AS_IT_COMES, A_SPELL].contains(&role) {
        child.env(SWITCH, "1");
    }
    if role == KEPT_OUT {
        child.env(SWITCH, "1").env(WITH_RAYS, "0");
    }
    if role == LET_IN {
        let fsr4 = matches!(fsr::named_by(std::env::var(VERSION).ok().as_deref()), Some(FSR4 | FSR4_LIGHT));
        let [fsr, fsr4] = if fsr4 { ["0", "1"] } else { ["1", "0"] };
        child.env(SWITCH, "1").envs([(OF_FSR, fsr), (OF_FSR4, fsr4), (OF_XESS, "1")]);
    }
    if role == IN_PART {
        child.env(EXACT, "0");
    }
    if role == TOO_LATE {
        child.env(IN_TURN, "0");
    }
    if [READS_CHECKED, ONCE_READS_CHECKED].contains(&role) {
        child.env(CHECKED_BY_THE_CARD, "states");
    }
    generated::switched(child, role);
}

fn moving_program(another: bool) -> Vec<u8> {
    let code = [
        s_shift_left(6, 4, 3),
        s_shift_left(7, 5, 3),
        v_add_integer(0, 6, 0),
        v_add_integer(1, 7, 1),
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load8(12, 8, 0),
        s_load8(20, 8, 32),
        raw_view(28, 2),
        s_buffer_load4(32, 28, 0),
        v_add_integer(6, 34, 0),
        v_mov(7, v(1)),
        image_load(2, 12, 6),
        v_mul(2, 32, 2),
        v_mul(3, 33, 3),
        v_mul(4, 35, 4),
        if another { v_mov(5, ONE) } else { Vec::new() },
        image_store(2, 20, 0),
        vec![END],
    ]
    .concat();
    let texture = |resource: u8, offset: u32| Used { resource, root: TABLE, offset, stride: 0, words: 8, at: 0, slot: 0 };
    let stage = Stage {
        at: COMPUTE,
        parameters: &[
            Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 },
            Parameter { kind: DESCRIPTOR, registers: 2, at: 2, slot: 1 },
        ],
        used: &[
            texture(SRV, 0),
            texture(UAV, 8),
            Used { resource: CBV, root: DESCRIPTOR, offset: 0, stride: 0, words: 4, at: 2, slot: 1 },
        ],
        data: &[
            (0x24, &(4u32 << 1 | 3 << 7 | 1 << 11).to_le_bytes()),
            (0x28, &8u32.to_le_bytes()),
            (0x2c, &8u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

type Constants = [f32; 4];

fn picture_at(halves: u64) -> Constants {
    let gain = 0.5 + 0.03 * (halves % 11) as f32;
    [gain, 1.0 - 0.5 * gain, f32::from_bits(halves as u32), 0.75]
}

const EVEN: [f32; 1] = [2.0];
const UNEVEN: [f32; 10] = [2.0, 6.0, 2.0, 8.0, 4.0, 10.0, 2.0, 6.0, 3.0, 7.0];
const SEEN_THROUGH: Lens = Lens { scale: [1.25, 2.25], off: [0.0; 2], depth: [0.0, 0.5] };
const PIXELS_FOR_ONE: f64 = 0.5 * 1.25 * RENDER[0] as f64;
static STEPS: OnceLock<&[f32]> = OnceLock::new();

fn steps() -> &'static [f32] {
    STEPS.get().copied().unwrap_or(&EVEN)
}

fn place(halves: u64) -> f32 {
    let step = |image: u64| steps()[image as usize % steps().len()];
    let image = halves / 2;
    (1..=image).map(step).sum::<f32>() + if halves % 2 == 0 { 0.0 } else { 0.5 * step(image) }
}

fn half_a_step_on() -> CameraStep {
    let by = CameraStep { by: HALF_A_STEP.map(f64::from), ..CameraStep::NONE };
    let image = SENT.load(Ordering::Relaxed);
    if image == 0 || steps() == EVEN {
        return by;
    }
    let drawn = Drawn::told(image).half_a_step_on();
    let to = |halves: u64| Way { turned: UNTURNED, moved: [f64::from(place(drawn.at) - place(halves)) / PIXELS_FOR_ONE, 0.0, 0.0] };
    let sight = Sight {
        lens: SEEN_THROUGH,
        to_title: to(drawn.at - 1),
        to_former: to(drawn.at - drawn.since),
        title_scale: SEEN_THROUGH.scale,
        former_scale: SEEN_THROUGH.scale,
        axes: UNTURNED,
    };
    CameraStep { sight: Some(sight), ..by }
}

#[derive(Clone, Copy, Debug)]
enum Misses {
    None,
    Two,
    Each,
    WhileUpscaled,
}

static MISSES: OnceLock<Misses> = OnceLock::new();
static ALL_ALONG: OnceLock<bool> = OnceLock::new();

fn has_one_after(image: u64) -> bool {
    match MISSES.get() {
        Some(Misses::None) => true,
        Some(Misses::Each) => false,
        Some(Misses::WhileUpscaled) => !(*FOR_A_WHILE.start()..=FOR_A_WHILE.end() + 1).contains(&image),
        Some(Misses::Two) | None => !MISSED.contains(&image),
    }
}

#[derive(Clone, Copy)]
struct Drawn {
    at: u64,
    since: u64,
}

impl Drawn {
    fn given(image: u64) -> Drawn {
        Drawn { at: 2 * image, since: 2 }
    }

    fn told(image: u64) -> Drawn {
        Drawn { at: 2 * image, since: if has_one_after(image - 1) { 1 } else { 2 } }
    }

    fn half_a_step_on(self) -> Drawn {
        Drawn { at: self.at + 1, since: self.since + 1 }
    }

    fn drawn_by_the_title_after(image: u64) -> Drawn {
        Drawn { at: 2 * image + 1, since: 1 }
    }

    fn constants(self) -> [(u64, Constants); 2] {
        [(0, picture_at(self.at)), (VECTORS, [place(self.at) - place(self.at - self.since), 0.0, 0.0, 0.0])]
    }

    fn ms(self) -> f32 {
        HALF_A_STEP_MS * if self.at == FIRST { 2.0 } else { self.since as f32 }
    }
}

const SURFACES: [u32; 6] = [29, RGBA8, RGBA8, RGBA8, TWO_FLOATS, RGBA8];
const READ_BY_THE_GUIDES: usize = 3;
const D32: u32 = 40;

struct Surfaces {
    targets: [This; 6],
    depth: This,
    views: This,
    depth_view: This,
}

impl Surfaces {
    fn new() -> Surfaces {
        let texture = |format, flags| committed(&shaped([RENDER[0], RENDER[1], 1], 1, format, flags));
        let surfaces = Surfaces {
            targets: SURFACES.map(|format| texture(format, TARGET)),
            depth: texture(D32, DEPTH),
            views: descriptor_heap(2, SURFACES.len() as u32, false),
            depth_view: descriptor_heap(3, 1, false),
        };
        for ((target, format), view) in surfaces.targets.into_iter().zip(SURFACES).zip(surfaces.places()) {
            call(device(), 20, [target as u64, at(&[format, 4, 0, 0, 0, 0]), view]);
        }
        call(device(), 21, [surfaces.depth as u64, at(&[D32, 3, 0, 0, 0, 0]), slots(surfaces.depth_view)]);
        surfaces
    }

    fn places(&self) -> [u64; 6] {
        std::array::from_fn(|n| slots(self.views) + n as u64 * DRAWN_VIEW)
    }

    fn begun(&self, list: This) {
        self.targets.into_iter().for_each(|target| turned(list, target, COMMON, READ));
        turned(list, self.depth, COMMON, DEPTHS);
    }

    fn drawn(&self, list: This, from: This) {
        self.targets.into_iter().for_each(|target| turned(list, target, READ, DRAWN));
        call(list, 50, [SURFACES.len() as u64, at(&self.places()), 0, at(&[slots(self.depth_view)])]);
        self.places().into_iter().for_each(|view| _ = call(list, 52, [view, at(&[0.25f32, 0.5, 1.0, 0.5]), 0, 0]));
        call(list, 50, [0, 0, 0, 0]);
        let whole = |of: This| [of as u64, 0, 0, 0, 0, 0];
        for (n, target) in self.targets.into_iter().enumerate() {
            if n < READ_BY_THE_GUIDES {
                turned(list, target, DRAWN, COPIED_INTO);
                call(list, 16, [at(&whole(target)), 0, 0, 0, at(&whole(from)), 0]);
                turned(list, target, COPIED_INTO, READ);
            } else {
                turned(list, target, DRAWN, READ);
            }
        }
    }
}

const PICTURE_TABLE: u64 = 0;
const VECTORS_TABLE: u64 = 1;
const DEPTH_TABLE: u64 = 2;
const KEPT_TABLE: u64 = 3;
const SURFACES_TABLE: u64 = 4;
const MASK_TABLE: u64 = 5;
const SEEN_TABLE: u64 = 6;
const TABLES: u32 = 7;
const MASK: &str = "the title's mask, still written";

struct Lists {
    all: Vec<[This; 2]>,
    next: Cell<usize>,
}

impl Lists {
    fn new() -> Lists {
        let list = || allocator(DRAWS);
        Lists { all: (0..4 * PLACES).map(|_| list()).map(|from| [from, super::super::list(DRAWS, from)]).collect(), next: Cell::new(0) }
    }

    fn recorded(&self, record: impl FnOnce(This)) -> This {
        let [from, list] = self.all[self.next.replace((self.next.get() + 1) % self.all.len())];
        call(list, 10, [from as u64, 0]);
        record(list);
        call(list, CLOSE, []);
        list
    }
}

struct Upscaling {
    images: Images,
    lists: Lists,
    views: This,
    pattern: This,
    ones: This,
    picture: This,
    vectors: This,
    depth: This,
    mask: This,
    made: This,
    kept: This,
    seen: This,
    lit: This,
    moving: This,
    keeping: This,
    context: *mut c_void,
    surfaces: Option<Surfaces>,
}

impl Upscaling {
    fn new(by: By) -> Upscaling {
        let images = Images::new();
        by.begins();
        let texture = |[width, height]: [u32; 2], format| committed(&shaped([width, height, 1], 1, format, STORES));
        let scene = Upscaling {
            images,
            lists: Lists::new(),
            views: descriptor_heap(0, 2 * TABLES, true),
            pattern: texture(RENDER, RGBA8),
            ones: texture(RENDER, RGBA8),
            picture: texture(RENDER, FLOATS),
            vectors: texture(RENDER, TWO_FLOATS),
            depth: texture(RENDER, ONE_FLOAT),
            mask: texture(RENDER, ONE_BYTE),
            made: texture(OUTPUT, FLOATS),
            kept: texture(OUTPUT, FLOATS),
            seen: texture(OUTPUT, RGBA8),
            lit: texture(RENDER, RGBA8),
            moving: compute_pipeline(&moving_program(false)),
            keeping: compute_pipeline(&moving_program(true)),
            context: context(),
            surfaces: by.reconstructs().then(Surfaces::new),
        };
        let tables = [
            (scene.pattern, scene.picture),
            (scene.ones, scene.vectors),
            (scene.ones, scene.depth),
            (scene.made, scene.kept),
            (scene.pattern, scene.lit),
            (scene.pattern, scene.mask),
            (scene.made, scene.seen),
        ];
        for (table, (shown, stored)) in (0..).zip(tables) {
            shown_view(shown, scene.table(table));
            stored_view(stored, scene.table(table) + VIEW);
        }
        let mask = crate::textures::resource::host_resource(scene.mask).expect("the mask");
        unsafe { mask.SetName(&windows::core::HSTRING::from(MASK)) }.expect("named");
        scene
    }

    fn table(&self, n: u64) -> u64 {
        slots(self.views) + 2 * n * VIEW
    }

    fn passed(&self, list: This, table: u64, constants: u64, [width, height]: [u32; 2]) {
        crate::submission::tablefill::filled(self.table(table), at(&ONE_SHOWN_ONE_STORED));
        call(list, 35, [0, self.table(table)]);
        call(list, 41, [1, constants]);
        call(list, 14, [width.div_ceil(8).into(), height.div_ceil(8).into(), 1]);
    }

    fn begun(&self) {
        self.begins();
        self.images.shown();
    }

    fn begins(&self) {
        let texel = |x: u32, y: u32| match (x / 5 + y / 7) % 3 {
            0 => [(3 * x) as u8, (2 * y) as u8, (x ^ y) as u8, 255],
            1 => [220, (x * y) as u8, 40, 255],
            _ => [(y * 5) as u8, 90, (x * 2) as u8, 255],
        };
        let memory = START as u64;
        for y in 0..TILE[1] {
            let line: Vec<[u8; 4]> = (0..TILE[0]).map(|x| texel(x, y)).collect();
            write(memory + TEXELS + u64::from(y) * ROW, &line);
        }
        write(memory + WHITE, &[u32::MAX; TILE[0] as usize]);
        write(memory + AS_IT_IS, &[1.0f32, 1.0, 0.0, 1.0]);
        write(memory + AS_IT_IS + VECTORS, &[0.5f32, 0.5, 0.0, 0.5]);
        fed_heap::written(START, LEN, Event::WriteBack);
        let list = self.images.opened(0);
        turned(list, self.pattern, COMMON, COPIED_INTO);
        self.tiled(list, self.pattern, TEXELS, TILE[1]);
        turned(list, self.pattern, COPIED_INTO, READ);
        turned(list, self.ones, COMMON, COPIED_INTO);
        self.tiled(list, self.ones, WHITE, 1);
        turned(list, self.ones, COPIED_INTO, READ);
        turned(list, self.depth, COMMON, STORED);
        self.heaps(list);
        call(list, 25, [self.moving as u64]);
        self.passed(list, DEPTH_TABLE, memory + AS_IT_IS + VECTORS, RENDER);
        turned(list, self.depth, STORED, READ);
        turned(list, self.mask, COMMON, STORED);
        self.passed(list, MASK_TABLE, memory + AS_IT_IS + VECTORS, RENDER);
        self.surfaces.iter().for_each(|surfaces| surfaces.begun(list));
        let read = [self.picture, self.vectors, self.lit].map(|texture| (texture, READ));
        let stored = [self.made, self.kept, self.seen].map(|texture| (texture, STORED));
        for (texture, state) in read.into_iter().chain(stored) {
            turned(list, texture, COMMON, state);
        }
        self.images.sent(list, 0);
    }

    fn tiled(&self, list: This, onto: This, from: u64, lines: u32) {
        let from = [self.images.buffer as u64, 1, from, u64::from(RGBA8) | u64::from(TILE[0]) << 32, u64::from(lines) | 1 << 32, ROW];
        for y in (0..RENDER[1]).step_by(lines as usize) {
            for x in (0..RENDER[0]).step_by(TILE[0] as usize) {
                call(list, 16, [at(&[onto as u64, 0, 0, 0, 0, 0]), x.into(), y.into(), 0, at(&from), 0]);
            }
        }
    }

    fn heaps(&self, list: This) {
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
    }

    fn told(&self, drawn: Drawn, constants: u64) {
        for (at_constants, values) in drawn.constants() {
            write(constants + at_constants, &values);
        }
        fed_heap::written(constants as usize, 2 * VECTORS as usize, Event::WriteBack);
    }

    fn lit(&self, list: This, surfaces: &Surfaces, constants: u64) {
        self.heaps(list);
        call(list, 25, [self.moving as u64]);
        turned(list, self.lit, READ, STORED);
        self.passed(list, SURFACES_TABLE, constants, RENDER);
        turned(list, self.lit, STORED, COPIED_FROM);
        surfaces.drawn(list, self.lit);
        turned(list, self.lit, COPIED_FROM, READ);
    }

    fn drawn(&self, list: This, image: u64, drawn: Drawn, constants: u64) {
        self.heaps(list);
        call(list, 25, [self.moving as u64]);
        let guides = [self.picture, self.vectors];
        guides.into_iter().for_each(|texture| turned(list, texture, READ, STORED));
        self.passed(list, PICTURE_TABLE, constants, RENDER);
        self.passed(list, VECTORS_TABLE, constants + VECTORS, RENDER);
        guides.into_iter().for_each(|texture| turned(list, texture, STORED, READ));
        SEEN_AT.store(drawn.at, Ordering::Relaxed);
        if ALL_ALONG.get() != Some(&false) || FOR_A_WHILE.contains(&image) {
            self.upscaled(list, image, drawn.ms());
        }
        turned(list, self.made, STORED, READ);
        call(list, 25, [self.keeping as u64]);
        self.passed(list, KEPT_TABLE, START as u64 + AS_IT_IS, OUTPUT);
        turned(list, self.kept, STORED, READ);
        turned(list, self.kept, READ, STORED);
        turned(list, self.made, READ, STORED);
    }

    fn seen_as_it_is(&self, list: This) {
        turned(list, self.made, STORED, READ);
        call(list, 25, [self.moving as u64]);
        self.passed(list, SEEN_TABLE, START as u64 + AS_IT_IS, OUTPUT);
        turned(list, self.made, READ, STORED);
    }

    fn upscaled(&self, list: This, image: u64, ms: f32) {
        let mut asked = [0u32; 0x1b0 / 4];
        let mut put = |at: usize, words: &[u32]| asked[at / 4..at / 4 + words.len()].copy_from_slice(words);
        let pointer = |of: This| [of as u64 as u32, (of as u64 >> 32) as u32];
        put(0, &[0x0001_0001]);
        put(0x10, &pointer(list));
        let given = [(0x18, self.picture, 4), (0x48, self.depth, 4), (0x78, self.vectors, 4), (0xd8, self.mask, 2), (0x138, self.made, 2)];
        for (at, texture, state) in given {
            put(at, &pointer(texture));
            put(at + 0x28, &[state]);
        }
        put(0x168, &JITTER[image as usize % JITTER.len()].map(f32::to_bits));
        put(0x170, &[1.0f32; 2].map(f32::to_bits));
        put(0x178, &RENDER);
        put(0x180, &OUTPUT);
        put(0x190, &[ms, 1.0].map(f32::to_bits));
        put(0x19c, &[1000.0f32, 0.1, 1.0, 1.0].map(f32::to_bits));
        let mut context = self.context;
        assert_eq!(dlss::dispatch(&mut context, asked.as_ptr().cast()), 0, "image {image}");
    }
}

fn context() -> *mut c_void {
    let (hdr, depth_inverted, auto_exposure) = (1, 1 << 3, 1 << 5);
    let asked = [0x0001_0000, 0, 0, 0, hdr | depth_inverted | auto_exposure, RENDER[0], RENDER[1], OUTPUT[0], OUTPUT[1], 0, 0, 0];
    let mut context = std::ptr::null_mut();
    assert_eq!(dlss::create_context(&mut context, asked.as_ptr().cast(), null()), 0);
    let since = Instant::now();
    while !dlss::made_within(context, LONGEST_MADE) {
        assert!(since.elapsed() < LONGEST_MADE, "its parts are still being made");
        std::thread::sleep(Duration::from_millis(5));
    }
    context
}

static SENT: AtomicU64 = AtomicU64::new(0);

fn half_a_step(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let number = SENT.load(Ordering::Relaxed);
    if number == 0 {
        return Vec::new();
    }
    let (was, now) = match ahead < 0.0 {
        true => (Drawn::given(number), Drawn::told(number)),
        false => (Drawn::told(number), Drawn::told(number).half_a_step_on()),
    };
    let bytes = |of: Constants| of.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let patch = |((at, was), (_, now)): ((u64, Constants), (u64, Constants))| {
        let (at, mut read) = (place_of(number) + at, [0u8; 16]);
        assert!((image.read_all)(&[(at, read.len())], &mut read));
        if told_already(ahead, &read, &bytes(now)) {
            return None;
        }
        assert_eq!(read[..], bytes(was)[..], "image {number}");
        Some(Patch { at, was: bytes(was).into(), now: bytes(now).into() })
    };
    was.constants().into_iter().zip(now.constants()).filter_map(patch).collect()
}

fn ends_in_time() {
    if std::env::var_os(CARD).is_some() {
        std::thread::spawn(|| {
            std::thread::sleep(LONGEST_ON_A_CARD);
            println!("== still at work after {LONGEST_ON_A_CARD:?}: stopped");
            std::process::exit(3);
        });
    }
}

fn while_it_makes_new_parts(by: By, work: impl FnOnce()) {
    let (begun, over) = (std::sync::Barrier::new(2), AtomicBool::new(false));
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let _nvidia = (by != By::Xess).then(|| ngx_lock::lock_to_make(|| ()));
            let _intel = (by == By::Xess).then(xess::held_for_test);
            begun.wait();
            let since = Instant::now();
            while !over.load(Ordering::Relaxed) {
                assert!(since.elapsed() < A_MAKING, "the image waits for the new parts");
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        begun.wait();
        work();
        over.store(true, Ordering::Relaxed);
    });
}

struct OnAnotherThread<'a>(&'a Upscaling);

unsafe impl Send for OnAnotherThread<'_> {}

impl OnAnotherThread<'_> {
    fn shows(self) {
        self.0.images.shown();
    }

    fn sends_and_shows(self, image: u64, lists: usize, many: usize) {
        self.0.sends(image, lists, many);
        self.0.images.shown();
    }
}

impl Upscaling {
    fn sends(&self, image: u64, lists: usize, many: usize) {
        SENT.store(image, Ordering::Relaxed);
        call(self.images.queue, 10, [many as u64, lists as u64]);
        queued(self.images.queue, 14, [self.images.fence as u64, image]);
    }
}

fn sent_once_the_next_is_called(scene: &Upscaling, (image, lists): (u64, &[This]), next: impl FnOnce() -> Vec<This>) -> Vec<This> {
    let (sends, at, many) = (OnAnotherThread(scene), lists.as_ptr() as usize, lists.len());
    let recorded = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let sent = threads.spawn(|| {
            let (sends, since) = (sends, Instant::now());
            while !recorded.load(Ordering::Relaxed) && !crate::host::middle::a_call_came_early_for_test() {
                assert!(since.elapsed() < A_MAKING, "the next image does not call its upscaler");
                std::thread::sleep(Duration::from_millis(1));
            }
            if !waits_for_the_one_before() {
                while !recorded.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            sends.sends_and_shows(image, at, many);
        });
        let next = next();
        recorded.store(true, Ordering::Relaxed);
        sent.join().expect("sent and shown");
        next
    })
}

fn waits_for_the_one_before() -> bool {
    std::env::var(SOONER).is_ok_and(|on| on == "1")
}

fn while_the_next_is_recorded(scene: &Upscaling, next: impl FnOnce() -> Vec<This>) -> Vec<This> {
    let shown = OnAnotherThread(scene);
    std::thread::scope(|threads| {
        let shown = threads.spawn(move || shown.shows());
        let next = next();
        shown.join().expect("shown");
        next
    })
}

fn upscaled(by: By, steps: &'static [f32], role: &str, folder: &Path) {
    ends_in_time();
    STEPS.set(steps).expect("set once");
    clock_stopped_for_test();
    let misses = match role {
        TOO_LATE | WHILE_MADE | NEXT_FIRST => Misses::Each,
        TWICE_EACH | NEXT_BEGUN | NEXT_FIRST_AWAITED => Misses::None,
        A_SPELL => Misses::WhileUpscaled,
        _ => Misses::Two,
    };
    MISSES.set(misses).expect("set once");
    ALL_ALONG.set(![A_SPELL_ONCE, A_SPELL].contains(&role)).expect("set once");
    let scene = Upscaling::new(by);
    crate::pipeline::wait_until_all_made();
    crate::host::PresentQueue::for_test(crate::host::host().expect("a card"));
    crate::host::middle::MOVES_FOR_TEST.set(half_a_step).expect("set once");
    let program = crate::pipeline::program_hashes(scene.keeping).next().expect("a program").to_owned();
    crate::host::middle::stands_for_test(&program);
    scene.begun();
    let recorded = |image: u64| {
        waited(scene.images.fence, (image + 1).saturating_sub(PLACES));
        let place = place_of(image);
        let twice = [TWICE, TWICE_BUT_THE_LAST, TWICE_EACH].contains(&role);
        let part = |drawn: Drawn, constants: u64| {
            scene.told(drawn, constants);
            let surfaces = scene.surfaces.as_ref().map(|surfaces| scene.lists.recorded(|list| scene.lit(list, surfaces, constants)));
            let picture = scene.lists.recorded(|list| {
                scene.drawn(list, image, drawn, constants);
                if [UPSCALED_ON, IN_PART, AS_IT_COMES, KEPT_OUT, LET_IN, READS_CHECKED].contains(&role) && image == *MISSED.start() {
                    crate::submission::list::host_list(list).expect("its host list").note_goes_only_once();
                }
            });
            surfaces.into_iter().chain([picture])
        };
        let mut lists: Vec<This> = part(if twice { Drawn::told(image) } else { Drawn::given(image) }, place).collect();
        if twice && has_one_after(image) && !(role == TWICE_BUT_THE_LAST && image == LAST) {
            lists.extend(part(Drawn::drawn_by_the_title_after(image), place + 2 * VECTORS));
        }
        lists
    };
    let mut next = None;
    for image in 1..=LAST {
        let lists = next.take().unwrap_or_else(|| recorded(image));
        if role == TOO_LATE {
            next = Some(recorded(image + 1));
        }
        let next_first = [NEXT_FIRST, NEXT_FIRST_AWAITED].contains(&role) && image > 1;
        if !next_first {
            scene.sends(image, lists.as_ptr() as usize, lists.len());
        }
        match role {
            _ if next_first => next = Some(sent_once_the_next_is_called(&scene, (image, &lists), || recorded(image + 1))),
            WHILE_MADE => while_it_makes_new_parts(by, || scene.images.shown()),
            NEXT_BEGUN => next = Some(while_the_next_is_recorded(&scene, || recorded(image + 1))),
            _ => scene.images.shown(),
        }
        waited(scene.images.fence, image);
        if role == ONCE && image == 1 {
            std::thread::sleep(A_STALL);
        }
        std::fs::write(folder.join(format!("{image}.made")), texels(scene.made)).expect("written");
    }
    std::fs::write(folder.join("kept"), texels(scene.kept)).expect("written");
    println!("{}", ended_after_an_answer(crate::host::middle::calls_ended_after_an_answer_for_test()));
    println!("== by Ray Reconstruction, with the image's own guides, with older ones, not at all: {:?}", rr::dispatches_for_test());
    crate::host::host().expect("a card").log_messages();
}

fn floats(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes.chunks_exact(2).map(|half| {
        let half = u32::from(u16::from_le_bytes([half[0], half[1]]));
        let (sign, power, rest) = (if half >> 15 == 1 { -1.0 } else { 1.0 }, half >> 10 & 31, (half & 0x3ff) as f32 / 1024.0);
        sign * if power == 0 { rest * 2f32.powi(-14) } else { (1.0 + rest) * 2f32.powi(power as i32 - 15) }
    })
}

fn apart([a, b]: [std::path::PathBuf; 2]) -> [f32; 2] {
    let [a, b] = [a, b].map(|file| std::fs::read(file).expect("a picture"));
    assert_eq!(a.len(), OUTPUT[0] as usize * OUTPUT[1] as usize * 8);
    let (mut most, mut sum) = (0f32, 0f64);
    for (a, b) in floats(&a).zip(floats(&b)) {
        let apart = (a - b).abs();
        most = most.max(if apart.is_finite() { apart } else { f32::MAX });
        sum += f64::from(apart);
    }
    [most, (sum / (a.len() / 2) as f64) as f32]
}

pub(super) fn faults(told: &str) -> Vec<&str> {
    const NO_DEVELOPER_MODE: &str = "id=1223 ";
    faults_but(told, &[NO_DEVELOPER_MODE])
}

struct Compared {
    what: &'static str,
    of: [usize; 2],
    file: Option<&'static str>,
    alike: bool,
}

const ROLES: [&str; 11] =
    [TWICE, TWICE, UPSCALED_ON, TWICE_BUT_THE_LAST, ONCE, IN_PART, TWICE_EACH, NEXT_BEGUN, REFUSED, TOO_LATE, WHILE_MADE];
const ON: usize = 2;
const BEFORE_THE_FIRST_CALL: u64 = 1;
const DRAWN_AGAIN: [u64; 11] = [0, 0, LAST + 1 - 2, 0, 0, LAST + 1 - 2, 0, LAST + 1, 1, 1, 1];
const TOLD_WHY: [(usize, &str); 3] =
    [(8, "its upscaler keeps a history of its own"), (9, "had already answered the next image"), (10, "its upscaler gave no second answer")];

const COMPARED: [Compared; 9] = [
    Compared { what: "the same scene twice", of: [0, 1], file: None, alike: true },
    Compared { what: "the image in the middle against the one the title would draw", of: [0, ON], file: None, alike: true },
    Compared { what: "the title's own last image against the one it would draw", of: [3, ON], file: Some("kept"), alike: true },
    Compared { what: "the image in the middle against the title's own", of: [4, ON], file: None, alike: false },
    Compared { what: "while the next image is recorded, against the one the title would draw", of: [6, 7], file: None, alike: true },
    Compared { what: "an image refused against one drawn once", of: [4, 8], file: None, alike: true },
    Compared { what: "an image asked for too late against one drawn once", of: [4, 9], file: None, alike: true },
    Compared { what: "an image asked for during a making against one drawn once", of: [4, 10], file: None, alike: true },
    Compared { what: "with a part of the title's vectors against the one the title would draw", of: [0, 5], file: None, alike: false },
];

fn compared_with_rays<const N: usize>(test: &str) -> bool {
    compared_by::<N>(test, true)
}

fn compared<const N: usize>(test: &str) -> bool {
    compared_by::<N>(test, false)
}

fn compared_by<const N: usize>(test: &str, rays: bool) -> bool {
    let played = || COMPARED.iter().filter(|compared| compared.of.iter().all(|&of| of < N));
    let (told, all) = told_and_kept(test, std::array::from_fn::<_, N, _>(|n| ROLES[n]), |folders| {
        let made = |of: usize, image: u64| folders[of].join(format!("{image}.made"));
        assert!((2..=LAST).all(|image| apart([image - 1, image].map(|image| made(ON, image))) != [0.0; 2]), "nothing moves");
        let of = |compared: &Compared| match compared.file {
            Some(file) => vec![apart(compared.of.map(|of| folders[of].join(file)))],
            None => (1..=LAST).map(|image| apart(compared.of.map(|of| made(of, image)))).collect(),
        };
        played().map(of).collect::<Vec<Vec<[f32; 2]>>>()
    });
    for (compared, apart) in played().zip(&all) {
        println!("== {} (most, mean): {apart:?}", compared.what);
    }
    let drawn = told.each_ref().map(|told| images_drawn_again(told));
    let faults = told.each_ref().map(|told| faults(told).len());
    println!("== images drawn again: {drawn:?}; faults: {faults:?}");
    assert_eq!(drawn[..], DRAWN_AGAIN[..N]);
    for role in [ON, 5, 7].into_iter().filter(|&role| role < N) {
        assert!(each_answer_ends_its_call(&told[role], drawn[role]), "\"{}\" sends more behind an answer", ROLES[role]);
    }
    let by = |told: &String| told.split_once("not at all: [").and_then(|(_, counts)| counts.split_once(']')).map(|(counts, _)| counts.to_owned());
    let asked_for = |counts: String| if rays { counts != "0, 0, 0" && counts.ends_with(", 0, 0") } else { counts == "0, 0, 0" };
    assert!(told.iter().all(|told| by(told).is_some_and(asked_for)), "not by what was asked for");
    assert!(TOLD_WHY.iter().all(|&(of, why)| told.get(of).is_none_or(|told| told.contains(why))), "nothing says why");
    let apart = |(compared, all): (&Compared, &Vec<[f32; 2]>)| compared.alike || all.iter().all(|apart| apart[0] > 0.0);
    assert!(played().zip(&all).all(apart), "nothing tells them apart");
    let alike = |(compared, all): (&Compared, &Vec<[f32; 2]>)| !compared.alike || all.iter().all(|apart| *apart == [0.0; 2]);
    played().zip(&all).all(alike) && faults.iter().all(|&faults| faults == 0)
}

#[test]
fn an_upscaled_image_in_the_middle_follows_the_one_shown_before_it() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandIn, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared::<11>("upscaled::an_upscaled_image_in_the_middle_follows_the_one_shown_before_it"));
}

fn waits_when_called_too_soon(test: &str, by: By) -> bool {
    if let Some((role, folder)) = role() {
        upscaled(by, &UNEVEN, &role, &folder);
        return false;
    }
    let told = goes_like(test, [TWICE_EACH, NEXT_FIRST_AWAITED], LAST + 1);
    let said = |what: &str| told.matches(what).count();
    let early = said("and came 1 times before the image it follows was sent");
    let (waits, answered) = (said(" times in vain"), said(", 0 times in vain"));
    println!("== {early} calls came too soon; {answered} of the {waits} lines that tell of waits have none in vain");
    assert!(early as u64 == LAST - 1, "{told}");
    assert!(waits > 0 && answered == waits, "a wait in vain: {told}");
    true
}

#[test]
fn a_reconstruction_called_too_soon_waits_for_the_one_of_the_image_in_the_middle() {
    let test = "upscaled::a_reconstruction_called_too_soon_waits_for_the_one_of_the_image_in_the_middle";
    waits_when_called_too_soon(test, By::StandInForRays);
}

#[test]
#[ignore = "upscales with the FSR of the tree, the one of COROQ_FSR_VERSION, on the software card 1.0.23, a minute; 4-light asks for COROQ_FSR4_AHEAD=0"]
fn fsr_called_too_soon_waits_for_the_one_of_the_image_in_the_middle() {
    waits_when_called_too_soon("upscaled::fsr_called_too_soon_waits_for_the_one_of_the_image_in_the_middle", By::Fsr);
}

#[test]
#[ignore = "upscales with the XeSS of the tree, on the software card, a minute"]
fn xess_called_too_soon_waits_for_the_one_of_the_image_in_the_middle() {
    waits_when_called_too_soon("upscaled::xess_called_too_soon_waits_for_the_one_of_the_image_in_the_middle", By::Xess);
}

#[test]
fn a_call_that_comes_before_the_image_it_follows_is_sent_waits_once_told_to() {
    let test = "upscaled::a_call_that_comes_before_the_image_it_follows_is_sent_waits_once_told_to";
    if !waits_when_called_too_soon(test, By::StandIn) {
        return;
    }
    let [told] = told_by(test, [NEXT_FIRST]);
    assert_eq!(images_drawn_again(&told), BEFORE_THE_FIRST_CALL + 1, "{told}");
    let (went_first, early) = (" 1 as it had answered the next image", "and came 1 times before the image it follows was sent");
    assert_eq!([went_first, early].map(|why| told.matches(why).count() as u64), [LAST - 1; 2], "{told}");
    assert!(told.contains(TOLD_WHY[1].1) && faults(&told).is_empty(), "{told}");
}

#[test]
fn an_image_in_the_middle_is_reconstructed_from_where_it_is_seen() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandInForRays, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared_with_rays::<11>("upscaled::an_image_in_the_middle_is_reconstructed_from_where_it_is_seen"));
}

#[test]
fn a_part_of_the_vectors_is_enough_where_the_camera_goes_evenly() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandIn, &EVEN, &role, &folder);
        return;
    }
    assert!(compared::<3>("upscaled::a_part_of_the_vectors_is_enough_where_the_camera_goes_evenly"));
}

fn ended_after_an_answer(calls: u64) -> String {
    format!("== {calls} calls to the card ended right after an answer")
}

fn each_answer_ends_its_call(told: &str, drawn: u64) -> bool {
    told.contains(&ended_after_an_answer(drawn - BEFORE_THE_FIRST_CALL))
}

fn as_it_comes(test: &str, like: &'static str, drawn: u64) -> String {
    goes_like(test, [like, AS_IT_COMES], drawn)
}

fn goes_like(test: &str, [like, role]: [&'static str; 2], drawn: u64) -> String {
    let ([_, told], apart) = told_and_kept(test, [like, role], |folders| {
        (1..=LAST).map(|image| apart(folders.map(|folder| folder.join(format!("{image}.made"))))).collect::<Vec<_>>()
    });
    println!("== \"{role}\" against \"{like}\" (most, mean): {apart:?}");
    assert_eq!(images_drawn_again(&told), drawn, "{told}");
    assert!(apart.iter().all(|apart| *apart == [0.0; 2]) && faults(&told).is_empty(), "{told}");
    told
}

#[test]
fn an_image_in_the_middle_goes_with_dlss_when_nothing_is_said() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandIn, &UNEVEN, &role, &folder);
        return;
    }
    let told = as_it_comes("upscaled::an_image_in_the_middle_goes_with_dlss_when_nothing_is_said", TWICE, DRAWN_AGAIN[ON]);
    assert!(each_answer_ends_its_call(&told, DRAWN_AGAIN[ON]), "{told}");
}

#[test]
fn ray_reconstruction_goes_into_the_image_in_the_middle_when_nothing_is_said() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandInForRays, &UNEVEN, &role, &folder);
        return;
    }
    let test = "upscaled::ray_reconstruction_goes_into_the_image_in_the_middle_when_nothing_is_said";
    let told = as_it_comes(test, TWICE, DRAWN_AGAIN[ON]);
    assert!(each_answer_ends_its_call(&told, DRAWN_AGAIN[ON]), "{told}");
}

#[test]
fn a_word_keeps_ray_reconstruction_out_of_the_image_in_the_middle() {
    if let Some((role, folder)) = role() {
        upscaled(By::StandInForRays, &UNEVEN, &role, &folder);
        return;
    }
    let (refused, why) = TOLD_WHY[0];
    let test = "upscaled::a_word_keeps_ray_reconstruction_out_of_the_image_in_the_middle";
    let told = goes_like(test, [ONCE, KEPT_OUT], DRAWN_AGAIN[refused]);
    assert!(told.contains(why), "nothing says why");
}

#[test]
#[ignore = "upscales with the FSR of the tree, on the software card, a few minutes"]
fn fsr_upscales_an_image_in_the_middle_the_same() {
    if let Some((role, folder)) = role() {
        upscaled(By::Fsr, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared::<10>("upscaled::fsr_upscales_an_image_in_the_middle_the_same"));
}

#[test]
#[ignore = "upscales with the FSR of the tree, on the software card, a minute"]
fn an_image_in_the_middle_goes_as_soon_as_fsr_comes_and_is_back_after_it() {
    if let Some((role, folder)) = role() {
        upscaled(By::Fsr, &UNEVEN, &role, &folder);
        return;
    }
    let test = "upscaled::an_image_in_the_middle_goes_as_soon_as_fsr_comes_and_is_back_after_it";
    let while_fsr_is_there_and_once_after = FOR_A_WHILE.count() as u64 + 1;
    let told = goes_like(test, [A_SPELL_ONCE, A_SPELL], LAST + 1 - while_fsr_is_there_and_once_after);
    assert!(told.contains(TOLD_WHY[0].1), "nothing says why");
}

#[test]
#[ignore = "upscales with the FSR of the tree, the one of COROQ_FSR_VERSION, on the software card, a minute"]
fn fsr_draws_an_image_in_the_middle_once_its_switch_lets_it_in() {
    if let Some((role, folder)) = role() {
        upscaled(By::Fsr, &UNEVEN, &role, &folder);
        return;
    }
    let told = goes_like("upscaled::fsr_draws_an_image_in_the_middle_once_its_switch_lets_it_in", [TWICE, LET_IN], DRAWN_AGAIN[ON]);
    assert!(each_answer_ends_its_call(&told, DRAWN_AGAIN[ON]), "{told}");
}

#[test]
#[ignore = "upscales with the XeSS of the tree, on the software card, a few minutes"]
fn xess_upscales_an_image_in_the_middle_the_same() {
    if let Some((role, folder)) = role() {
        upscaled(By::Xess, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared::<11>("upscaled::xess_upscales_an_image_in_the_middle_the_same"));
}

#[test]
#[ignore = "upscales with the XeSS of the tree, on the software card, a minute"]
fn xess_draws_an_image_in_the_middle_once_its_switch_lets_it_in() {
    if let Some((role, folder)) = role() {
        upscaled(By::Xess, &UNEVEN, &role, &folder);
        return;
    }
    let told = goes_like("upscaled::xess_draws_an_image_in_the_middle_once_its_switch_lets_it_in", [TWICE, LET_IN], DRAWN_AGAIN[ON]);
    assert!(each_answer_ends_its_call(&told, DRAWN_AGAIN[ON]), "{told}");
}

#[test]
#[ignore = "upscales with the XeSS of the tree, on the software card, every read checked by it, a few minutes"]
fn xess_reads_a_mask_the_title_still_writes_as_it_should() {
    if let Some((role, folder)) = role() {
        upscaled(By::Xess, &UNEVEN, &role, &folder);
        return;
    }
    let [told] = told_by("upscaled::xess_reads_a_mask_the_title_still_writes_as_it_should", [READS_CHECKED]);
    assert!(told.contains("reactive mask is given as") && told.contains("GPU-BASED VALIDATION"), "{told}");
    assert_eq!(images_drawn_again(&told), DRAWN_AGAIN[ON]);
    let wrong: Vec<&str> = faults(&told).into_iter().filter(|line| line.contains(MASK)).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "upscales on an RTX of this PC, whose number COROQ_TEST_TAPE_CARD gives, with the DLSS of COROQ_DLSS_PATH, one minute"]
fn nvidias_own_upscales_an_image_in_the_middle_the_same() {
    if let Some((role, folder)) = role() {
        upscaled(By::Dlss, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared::<8>("upscaled::nvidias_own_upscales_an_image_in_the_middle_the_same"));
}

#[test]
#[ignore = "reconstructs on an RTX of this PC, whose number COROQ_TEST_TAPE_CARD gives, with the DLSS of COROQ_DLSS_PATH, one minute"]
fn nvidias_own_reconstructs_an_image_in_the_middle_the_same() {
    if let Some((role, folder)) = role() {
        upscaled(By::DlssForRays, &UNEVEN, &role, &folder);
        return;
    }
    assert!(compared_with_rays::<8>("upscaled::nvidias_own_reconstructs_an_image_in_the_middle_the_same"));
}

fn leaves_direct3d_nothing_to_say(test: &str, roles: [&str; 2]) {
    let told = told_by(test, roles);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, DRAWN_AGAIN[ON]]);
    let said = told.each_ref().map(|told| faults(told));
    println!("== faults said by Direct3D 12 (each image once, one in the middle after each): {:?}", said.each_ref().map(Vec::len));
    let all: std::collections::BTreeSet<&str> = said.iter().flatten().copied().collect();
    all.iter().take(12).for_each(|line| println!("== {line}"));
    assert_eq!(said[0].len(), said[1].len());
}

#[test]
#[ignore = "upscales with the FSR of the tree, on the software card, every read checked by it, a few minutes"]
fn fsr_leaves_direct3d_nothing_to_say_of_what_the_card_reads() {
    if let Some((role, folder)) = role() {
        upscaled(By::Fsr, &UNEVEN, &role, &folder);
        return;
    }
    let test = "upscaled::fsr_leaves_direct3d_nothing_to_say_of_what_the_card_reads";
    leaves_direct3d_nothing_to_say(test, [ONCE_READS_CHECKED, READS_CHECKED]);
}

#[test]
#[ignore = "upscales on an RTX of this PC, whose number COROQ_TEST_TAPE_CARD gives, with Direct3D 12's checks, half a minute"]
fn nvidias_own_leaves_direct3d_nothing_to_say() {
    if let Some((role, folder)) = role() {
        upscaled(By::Dlss, &UNEVEN, &role, &folder);
        return;
    }
    leaves_direct3d_nothing_to_say("upscaled::nvidias_own_leaves_direct3d_nothing_to_say", [ONCE, UPSCALED_ON]);
}

#[test]
#[ignore = "reconstructs on an RTX of this PC, whose number COROQ_TEST_TAPE_CARD gives, with Direct3D 12's checks, half a minute"]
fn nvidias_own_reconstruction_leaves_direct3d_nothing_to_say() {
    if let Some((role, folder)) = role() {
        upscaled(By::DlssForRays, &UNEVEN, &role, &folder);
        return;
    }
    leaves_direct3d_nothing_to_say("upscaled::nvidias_own_reconstruction_leaves_direct3d_nothing_to_say", [ONCE, UPSCALED_ON]);
}
