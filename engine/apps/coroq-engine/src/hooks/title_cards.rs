// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_game::hooks::TitleCards;
use coroq_loader::callhook::{self, Regs};

use super::wide_ui::{interface_size, kept, same, switch};

const SWITCH: &str = "COROQ_TITLE_CARDS";
const SHAPE: f64 = 16.0 / 9.0;
const SAME_SHAPE: f64 = 0.01;
const TALLEST: f64 = 16.0 / 10.0;
const REACH: f32 = 4096.0;
const NOISE: u8 = 8;
const SHADE: u8 = 14;
const LIT: u8 = 24;
const WIDE_PERCENT: usize = 6;
const CLEAR_PERCENT: usize = 12;
const PART_BEHIND_A_BAR: usize = 16;
const FRAMES_OF_A_PICTURE: u8 = 10;
const GRID: [usize; 2] = [16, 9];
const POINTS: usize = GRID[0] * GRID[1];
const CHANGED: u8 = 32;
const CHANGED_POINTS_OF_A_CUT: usize = POINTS / 6;
const FRESH: Duration = Duration::from_millis(250);
const PLAYERS: usize = 8;
const LINES: u32 = 96;

const TRANSPARENCY: usize = 3;
const SIDES_OF_A_FRAME: std::ops::RangeInclusive<u32> = 64..=8192;

const KIND: u8 = 0x9F;
const MOVIE: u8 = 0x84;
const SOLID: u8 = 1;
const IN_A_WINDOW: u8 = 1;
const OPACITY: u32 = 0xFF00_0000;

#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct Item {
    texture: [u32; 3],
    from: [f32; 2],
    to: [f32; 2],
    turn: f32,
    order: [u32; 3],
    colour: u32,
    phase: [u32; 2],
    kind: u8,
    flags: u8,
    unused: u16,
    movie: u32,
    part: [f32; 4],
}

const _: () = assert!(size_of::<Item>() == 0x50);
const _: () = assert!(std::mem::offset_of!(Item, colour) == 0x2C && std::mem::offset_of!(Item, movie) == 0x3C);

impl Item {
    const NONE: Item = Item {
        texture: [0; 3],
        from: [0.0; 2],
        to: [0.0; 2],
        turn: 0.0,
        order: [0; 3],
        colour: 0,
        phase: [0; 2],
        kind: 0,
        flags: 0,
        unused: 0,
        movie: 0,
        part: [0.0; 4],
    };

    fn is_a_movie_on_the_whole_screen(&self) -> bool {
        self.kind & KIND == MOVIE && self.movie != 0 && self.turn == 0.0 && self.from == [0.0; 2] && self.to == [1.0; 2]
    }

    fn between(self, left: f32, right: f32) -> Item {
        Item { from: [left, self.from[1]], to: [right, self.to[1]], ..self }
    }

    fn down(self, top: f32, bottom: f32) -> Item {
        Item { from: [self.from[0], top], to: [self.to[0], bottom], ..self }
    }

    fn black(self) -> Item {
        Item { kind: SOLID, flags: self.flags & !IN_A_WINDOW, colour: self.colour & OPACITY, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edge {
    light: Option<u8>,
    wide: bool,
    clear: bool,
}

impl Edge {
    fn flat(self) -> bool {
        self.light.is_some()
    }

    fn lit(self) -> bool {
        self.light.is_some_and(|light| light >= LIT)
    }
}

struct Plane<'a> {
    bytes: &'a [u8],
    pitch: usize,
    size: [usize; 2],
}

impl Plane<'_> {
    fn flat(&self, right: bool, depth: usize, [across, down]: [usize; 2], spread: u8) -> Option<u8> {
        let [width, height] = self.size;
        let hidden = height / PART_BEHIND_A_BAR;
        let (mut least, mut most) = (u8::MAX, u8::MIN);
        for row in (hidden..height - hidden).step_by(down) {
            let row = &self.bytes[row * self.pitch..][..width];
            for x in (0..depth.min(width)).step_by(across) {
                let value = row[if right { width - 1 - x } else { x }];
                (least, most) = (least.min(value), most.max(value));
            }
            if most.saturating_sub(least) > spread {
                return None;
            }
        }
        (least <= most).then(|| least + (most - least) / 2)
    }

    fn points(&self) -> [u8; POINTS] {
        let [width, height] = self.size;
        let hidden = height / PART_BEHIND_A_BAR;
        std::array::from_fn(|point| {
            let [column, row] = [point % GRID[0], point / GRID[0]];
            let x = (2 * column + 1) * width / (2 * GRID[0]);
            let y = hidden + (2 * row + 1) * (height - 2 * hidden) / (2 * GRID[1]);
            self.bytes[y * self.pitch + x]
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    edges: [Edge; 2],
    points: [u8; POINTS],
}

fn is_a_cut(before: Option<Look>, now: Option<Look>) -> bool {
    before.zip(now).is_some_and(|(before, now)| {
        let changed = before.points.iter().zip(&now.points).filter(|(before, now)| before.abs_diff(**now) > CHANGED);
        changed.count() > CHANGED_POINTS_OF_A_CUT
    })
}

fn edge(planes: &[Plane; 3], right: bool) -> Edge {
    let [light, tints @ ..] = planes;
    let light = light.flat(right, 4, [3, 2], NOISE);
    let light = light.filter(|_| tints.iter().all(|tint| tint.flat(right, 2, [1, 4], NOISE).is_some()));
    let plain = |percent: usize| {
        planes.iter().all(|plane| plane.flat(right, plane.size[0] * percent / 100, [8; 2], SHADE).is_some())
    };
    let wide = light.is_some() && plain(WIDE_PERCENT);
    Edge { light, wide, clear: wide && plain(CLEAR_PERCENT) }
}

fn span([width, height]: [u32; 2], place: Place) -> Option<[f32; 2]> {
    let (width, height) = (f64::from(width), f64::from(height));
    let picture = (height * SHAPE).round();
    if width < height * TALLEST * (1.0 - SAME_SHAPE) || (width / picture - 1.0).abs() <= SAME_SHAPE || height <= 0.0 {
        return None;
    }
    let free = width - picture;
    let left = match place {
        Place::Left => 0.0,
        Place::Centre => (free / 2.0).floor(),
        Place::Right => free,
    };
    Some([left, left + picture].map(|x| (x / width) as f32))
}

fn sides(item: Item, [left, right]: [f32; 2], black: bool) -> [Option<Item>; 2] {
    let [before, after] = if black {
        [item.between(0.0, left).black(), item.between(right, 1.0).black()]
    } else {
        [item.between(left, left - REACH), item.between(right + REACH, right)]
    };
    [(left > 0.0).then_some(before), (right < 1.0).then_some(after)]
}

fn rows([width, height]: [u32; 2]) -> Option<[f32; 2]> {
    let (picture, height) = ((f64::from(width) / SHAPE).round(), f64::from(height));
    let top = ((height - picture) / 2.0).floor();
    (top > 0.0).then(|| [top, top + picture].map(|y| (y / height) as f32))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Unknown,
    Card,
    Picture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Centre,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shown {
    movie: u32,
    player: usize,
    frame: Option<[u32; 2]>,
    drawn: u8,
    kind: Kind,
    place: Place,
}

impl Shown {
    const NONE: Shown = Shown { movie: 0, player: 0, frame: None, drawn: 0, kind: Kind::Unknown, place: Place::Centre };

    fn follow(&mut self, frame: [u32; 2], edges: [Edge; 2], sides_cut: bool) {
        let before = self.frame.replace(frame);
        if before == Some(frame) || self.kind == Kind::Picture {
            return;
        }
        if before.is_some_and(|[_, drawing]| drawing != frame[1]) {
            self.place = Place::Centre;
        }
        if edges.into_iter().any(|edge| edge.wide && edge.lit()) {
            self.kind = Kind::Card;
        }
        let beside = self.kind == Kind::Card || edges.into_iter().any(|edge| edge.wide);
        let near = |at: usize| sides_cut && self.kind == Kind::Card && !edges[at].wide && edges[1 - at].clear;
        let place = match edges.map(Edge::flat) {
            [true, true] if near(0) => Some(Place::Left),
            [true, true] if near(1) => Some(Place::Right),
            [true, true] => Some(self.place),
            [true, false] if beside => Some(Place::Right),
            [false, true] if beside => Some(Place::Left),
            _ => None,
        };
        if let Some(place) = place {
            (self.drawn, self.place) = (0, place);
            return;
        }
        self.drawn += 1;
        if self.drawn == FRAMES_OF_A_PICTURE {
            (self.kind, self.place) = (Kind::Picture, Place::Centre);
        }
    }

    fn between_black_sides(&self) -> bool {
        self.kind == Kind::Picture || self.drawn > 0
    }

    fn told(&self) -> (u32, bool, Kind, Place, bool) {
        (self.movie, self.frame.is_some(), self.kind, self.place, self.between_black_sides())
    }
}

fn laid(item: Item, screen: [u32; 2], shown: &Shown) -> Option<(Item, [Option<Item>; 2])> {
    let [left, right] = span(screen, shown.place)?;
    let black = shown.between_black_sides();
    let Some([top, bottom]) = rows(screen).filter(|_| black) else {
        return Some((item.between(left, right), sides(item, [left, right], black)));
    };
    let around = [[0.0, top], [bottom, 1.0]].map(|[top, bottom]| Some(item.down(top, bottom).black()));
    Some((item.down(top, bottom), around))
}

struct Decoded {
    player: usize,
    frame: [u32; 2],
    look: Option<Look>,
    drawing: u32,
    at: Instant,
}

struct Placed {
    draw: usize,
    find: usize,
    screen: [u32; 2],
    sites: TitleCards,
}

static PLACED: OnceLock<Placed> = OnceLock::new();
static DECODED: Mutex<Vec<Decoded>> = Mutex::new(Vec::new());
static SHOWN: Mutex<Shown> = Mutex::new(Shown::NONE);
static SAID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static PICTURE: Cell<Item> = const { Cell::new(Item::NONE) };
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe fn look_at(planes: *const u8, stride: usize, size: [u32; 2]) -> Option<Look> {
    let shape = f64::from(size[0]) / f64::from(size[1]);
    if size.iter().any(|side| !SIDES_OF_A_FRAME.contains(side)) || (shape / SHAPE - 1.0).abs() > SAME_SHAPE {
        return None;
    }
    let given = |index: usize| {
        let (bytes, [given, pitch]) = unsafe {
            let at = planes.add(stride * index);
            (at.cast::<u64>().read_unaligned(), at.add(8).cast::<[u32; 2]>().read_unaligned())
        };
        (given != 0 && bytes != 0).then_some((bytes as *const u8, pitch as usize))
    };
    if given(TRANSPARENCY).is_some() {
        return None;
    }
    let plane = |index: usize| {
        let size = size.map(|side| if index == 0 { side } else { side.div_ceil(2) } as usize);
        let (bytes, pitch) = given(index).filter(|&(_, pitch)| pitch >= size[0])?;
        let bytes = unsafe { std::slice::from_raw_parts(bytes, pitch * (size[1] - 1) + size[0]) };
        Some(Plane { bytes, pitch, size })
    };
    let planes = [plane(0)?, plane(1)?, plane(2)?];
    Some(Look { edges: [edge(&planes, false), edge(&planes, true)], points: planes[0].points() })
}

unsafe fn read_edges(sites: &TitleCards, player: *const u8, set: u32, planes: *const u8, stride: usize) {
    let read = |at: usize| unsafe { player.add(at).cast::<u32>().read_unaligned() };
    let (frame, at) = ([read(sites.frame_at), set], Instant::now());
    let player = player as usize;
    if let Some(known) = lock(&DECODED).iter_mut().find(|known| known.player == player && known.frame == frame) {
        known.at = at;
        return;
    }
    let look = unsafe { look_at(planes, stride, [read(sites.size_at), read(sites.size_at + 4)]) };
    let mut decoded = Decoded { player, frame, look, drawing: 0, at };
    let mut all = lock(&DECODED);
    if let Some(known) = all.iter_mut().find(|known| known.player == player) {
        decoded.drawing = known.drawing.wrapping_add(u32::from(is_a_cut(known.look, look)));
        *known = decoded;
    } else if all.len() < PLAYERS {
        all.push(decoded);
    } else if let Some(oldest) = all.iter_mut().min_by_key(|known| known.at) {
        *oldest = decoded;
    }
}

pub(super) unsafe fn frame_decoded(player: *const u8, set: u32, planes: *const u8, stride: usize) {
    if let Some(placed) = PLACED.get() {
        unsafe { read_edges(&placed.sites, player, set, planes, stride) };
    }
}

fn last_frame(player: usize) -> Option<([u32; 2], [Edge; 2])> {
    let all = lock(&DECODED);
    let known = all.iter().find(|known| known.player == player && known.at.elapsed() < FRESH)?;
    Some(([known.frame[0], known.drawing], known.look?.edges))
}

unsafe fn draw_at_its_shape(placed: &Placed, regs: &mut Regs) {
    let item = unsafe { (regs.rcx as *const Item).read_unaligned() };
    if !item.is_a_movie_on_the_whole_screen() {
        return;
    }
    let find: unsafe extern "C" fn(u32) -> *const u8 = unsafe { std::mem::transmute(placed.find) };
    let entry = unsafe { find(item.movie) };
    let shown = {
        let mut shown = lock(&SHOWN);
        if shown.movie != item.movie {
            *shown = Shown { movie: item.movie, ..Shown::NONE };
        }
        if !entry.is_null() {
            shown.player = unsafe { entry.add(placed.sites.player_at).cast::<usize>().read_unaligned() };
        }
        let before = shown.told();
        if let Some(([frame, drawing], edges)) = last_frame(shown.player) {
            shown.follow([frame, drawing], edges, rows(placed.screen).is_some());
            if shown.told() != before && SAID.fetch_add(1, Ordering::Relaxed) < LINES {
                tracing::info!(
                    movie = item.movie,
                    frame,
                    drawing,
                    kind = ?shown.kind,
                    place = ?shown.place,
                    black_sides = shown.between_black_sides(),
                    left = ?edges[0],
                    right = ?edges[1],
                    "title cards: a cutscene's full-screen picture kept at 16:9 ({SWITCH}=0: stretched over the screen)"
                );
            }
        }
        *shown
    };
    let Some((picture, around)) = laid(item, placed.screen, &shown).filter(|_| shown.frame.is_some()) else {
        return;
    };
    let draw: unsafe extern "C" fn(*const Item, u32, u32) = unsafe { std::mem::transmute(placed.draw) };
    for side in around.iter().flatten() {
        unsafe { draw(side, regs.rdx as u32, regs.r8 as u32) };
    }
    regs.rcx = kept(&PICTURE, picture);
}

unsafe extern "C" fn card_drawn(regs: *mut Regs) {
    if let Some(placed) = PLACED.get() {
        unsafe { draw_at_its_shape(placed, &mut *regs) };
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize, wide: bool) {
    let screen = interface_size(coroq_hle::display::title_stage(), coroq_hle::display::title_output());
    let Some(screen) = screen.filter(|&screen| wide && span(screen, Place::Centre).is_some()) else {
        return;
    };
    if !switch(SWITCH) {
        tracing::info!("hook: title cards: stretched over the screen, as the title has them ({SWITCH}=0)");
        return;
    }
    let Some(sites) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.title_cards) else {
        tracing::info!("hook: none for this build (title cards): stretched over the screen, as the title has them");
        return;
    };
    let placed = Placed { draw: base + sites.draw.rva, find: base + sites.find.rva, screen, sites };
    let known = [&sites.draw, &sites.find].into_iter().all(|f| same(base, f));
    let hooked = if known {
        unsafe { callhook::redirect_call(base + sites.draw_site, placed.draw, card_drawn) }
    } else {
        Err(anyhow::anyhow!("the code is not as expected"))
    };
    match hooked {
        Ok(()) => {
            let _ = PLACED.set(placed);
            tracing::info!(
                ?screen,
                "hook: title cards: the full-screen pictures of cutscenes keep their 16:9 shape ({SWITCH}=0: stretched)"
            );
        }
        Err(e) => tracing::warn!("hook: title cards: stretched over the screen, as the title has them ({e})"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ops::Range;

    use coroq_game::output::plan_wide_pool;
    use coroq_hle::display::stage_sizes;

    use super::super::title_image;
    use super::*;

    const BACKGROUND: [u8; 3] = [44, 133, 127];
    const BLACK: [u8; 3] = [16, 128, 128];
    const ART: [u8; 3] = [150, 170, 160];
    const PADDING: usize = 64;
    const CLEAR: Edge = Edge { light: Some(44), wide: true, clear: true };
    const WIDE: Edge = Edge { clear: false, ..CLEAR };
    const NARROW: Edge = Edge { wide: false, ..WIDE };
    const DARK: Edge = Edge { light: Some(16), ..CLEAR };
    const DRAWN: Edge = Edge { light: None, ..NARROW };

    #[repr(C)]
    struct Given {
        bytes: u64,
        given: u32,
        pitch: u32,
    }

    #[derive(Clone)]
    struct Frame {
        size: [usize; 2],
        planes: [Vec<u8>; 3],
    }

    impl Frame {
        fn new(size: [usize; 2], colour: [u8; 3]) -> Frame {
            let plane = |index: usize| vec![colour[index]; (Frame::side(size[0], index) + PADDING) * Frame::side(size[1], index)];
            let mut frame = Frame { size, planes: [plane(0), plane(1), plane(2)] };
            for index in 0..3 {
                let width = Frame::side(size[0], index);
                for row in frame.planes[index].chunks_mut(width + PADDING) {
                    row[width..].fill(255);
                }
            }
            frame
        }

        fn side(side: usize, index: usize) -> usize {
            if index == 0 { side } else { side.div_ceil(2) }
        }

        fn painted(mut self, across: Range<usize>, down: Range<usize>, colour: impl Fn(usize, usize) -> [u8; 3]) -> Frame {
            for index in 0..3 {
                let scale = usize::from(index > 0) + 1;
                let pitch = Frame::side(self.size[0], index) + PADDING;
                for y in down.start / scale..down.end.div_ceil(scale) {
                    for x in across.start / scale..across.end.div_ceil(scale) {
                        self.planes[index][y * pitch + x] = colour(x * scale, y * scale)[index];
                    }
                }
            }
            self
        }

        fn with(self, across: Range<usize>, down: Range<usize>, colour: [u8; 3]) -> Frame {
            self.painted(across, down, |_, _| colour)
        }

        fn table(&self) -> [Given; 5] {
            std::array::from_fn(|index| match self.planes.get(index) {
                Some(plane) => Given {
                    bytes: plane.as_ptr() as u64,
                    given: 1,
                    pitch: (Frame::side(self.size[0], index) + PADDING) as u32,
                },
                None => Given { bytes: 0, given: 0, pitch: 0 },
            })
        }

        fn edges(&self) -> Option<[Edge; 2]> {
            edges(&self.table(), self.size.map(|side| side as u32))
        }
    }

    fn edges(table: &[Given; 5], size: [u32; 2]) -> Option<[Edge; 2]> {
        unsafe { look_at(table.as_ptr().cast(), size_of::<Given>(), size) }.map(|look| look.edges)
    }

    fn card() -> Frame {
        Frame::new([1280, 720], BACKGROUND)
    }

    fn after(frames: &[[Edge; 2]]) -> Shown {
        after_on(frames, false)
    }

    fn after_on(frames: &[[Edge; 2]], sides_cut: bool) -> Shown {
        let mut shown = Shown::NONE;
        for (number, &edges) in (1..).zip(frames) {
            shown.follow([number, 0], edges, sides_cut);
            let once = shown;
            shown.follow([number, 0], [DRAWN, DRAWN], sides_cut);
            assert_eq!(shown, once);
        }
        assert_eq!(shown.frame.is_some(), !frames.is_empty());
        shown
    }

    fn followed(frames: &[[Edge; 2]]) -> (Kind, Place) {
        let shown = after(frames);
        assert!(!shown.between_black_sides(), "{frames:?}");
        (shown.kind, shown.place)
    }

    fn movie(id: u32, opacity: u32) -> Item {
        Item {
            to: [1.0; 2],
            colour: opacity << 24 | 0xFF_FFFF,
            phase: [u32::MAX, 0x22],
            kind: MOVIE,
            movie: id,
            ..Item::NONE
        }
    }

    #[test]
    fn a_flat_background_is_told_from_art_and_from_a_picture() {
        let whole = 0..720;
        assert_eq!(card().edges(), Some([CLEAR, CLEAR]));
        let title = card().with(300..980, 200..500, [235, 128, 128]);
        assert_eq!(title.edges(), Some([CLEAR, CLEAR]));
        let near = card().with(20..900, whole.clone(), ART);
        assert_eq!(near.edges(), Some([NARROW, CLEAR]));
        for (across, edges) in [(72..1130, [NARROW, WIDE]), (150..1200, [WIDE, WIDE]), (160..1210, [CLEAR, NARROW])] {
            assert_eq!(card().with(across.clone(), 300..304, ART).edges(), Some(edges), "{across:?}");
        }
        let art = |x: usize, y: usize| [(90 + (x / 3 + y) % 120) as u8, 170, 160];
        for down in [0..720, 45..49, 300..304, 671..675] {
            assert_eq!(card().painted(700..1280, down.clone(), art).edges(), Some([CLEAR, DRAWN]), "{down:?}");
            assert_eq!(card().painted(0..500, down.clone(), art).edges(), Some([DRAWN, CLEAR]), "{down:?}");
            assert_eq!(card().painted(0..1280, down.clone(), art).edges(), Some([DRAWN, DRAWN]), "{down:?}");
        }
        let behind_bars = |frame: Frame| frame.with(0..1280, 0..40, BLACK).with(0..1280, 680..720, BLACK);
        assert_eq!(behind_bars(title).edges(), Some([CLEAR, CLEAR]));
        assert_eq!(behind_bars(card().painted(700..1280, whole.clone(), art)).edges(), Some([CLEAR, DRAWN]));
        for other_tint in [[44, 150, 127], [44, 133, 110]] {
            assert_eq!(card().with(1200..1280, 200..400, other_tint).edges(), Some([CLEAR, DRAWN]), "{other_tint:?}");
        }
        let two_colours = card().with(700..1280, whole.clone(), ART);
        assert_eq!(two_colours.edges(), Some([CLEAR, Edge { light: Some(ART[0]), ..CLEAR }]));
        let grain = card().painted(0..1280, whole.clone(), |x, y| BACKGROUND.map(|c| c + ((x * 7 + y * 13) % 6) as u8));
        assert_eq!(grain.edges().map(|edges| edges.map(|edge| (edge.light.is_some(), edge.wide))), Some([(true, true); 2]));
        let appears = |x: usize, y: usize| [(30 + (x.min(1279 - x) / 8).min(9) + y / 240) as u8, 131, 128];
        let appearing = behind_bars(card().painted(0..1280, whole.clone(), appears));
        assert_eq!(appearing.edges(), Some([Edge { light: Some(31), ..CLEAR }; 2]));
        let footage = card().painted(0..1280, whole.clone(), |x, y| [(x * 31 + y * 17) as u8, (x + y) as u8, y as u8]);
        assert_eq!(footage.edges(), Some([DRAWN, DRAWN]));
        let shaded = card().painted(0..1280, whole, |_, y| [40 + (y / 8) as u8, 133, 127]);
        assert_eq!(shaded.edges(), Some([DRAWN, DRAWN]));
        assert_eq!(Frame::new([1280, 720], BLACK).edges(), Some([DARK, DARK]));
    }

    #[test]
    fn only_a_16_by_9_movie_without_transparency_is_read() {
        for size in [[2560, 1440], [1920, 1080], [1366, 768], [640, 360]] {
            assert_eq!(Frame::new(size, BACKGROUND).edges(), Some([CLEAR, CLEAR]), "{size:?}");
        }
        for size in [[1024, 1024], [1920, 800], [1440, 1080], [720, 1280], [32, 18]] {
            assert_eq!(Frame::new(size, BACKGROUND).edges(), None, "{size:?}");
        }
        let frame = card();
        let size = [1280, 720];
        assert_eq!(edges(&frame.table(), [0, 0]), None);
        assert_eq!(edges(&frame.table(), [16_384, 9_216]), None);
        let mut table = frame.table();
        (table[3].bytes, table[3].given, table[3].pitch) = (frame.planes[0].as_ptr() as u64, 1, 1280);
        assert_eq!(edges(&table, size), None);
        for lacking in 0..3 {
            let mut table = frame.table();
            table[lacking].given = 0;
            assert_eq!(edges(&table, size), None);
            let mut table = frame.table();
            table[lacking].bytes = 0;
            assert_eq!(edges(&table, size), None);
            let mut table = frame.table();
            table[lacking].pitch = 639;
            assert_eq!(edges(&table, size), None);
        }
    }

    #[test]
    fn art_cut_by_an_edge_of_its_picture_goes_against_that_edge_of_the_screen() {
        assert_eq!(followed(&[]), (Kind::Unknown, Place::Centre));
        assert_eq!(followed(&[[CLEAR, CLEAR]; 3]), (Kind::Card, Place::Centre));
        assert_eq!(followed(&[[NARROW, CLEAR]]), (Kind::Card, Place::Centre));
        assert_eq!(followed(&[[CLEAR, Edge { light: Some(150), ..CLEAR }]]), (Kind::Card, Place::Centre));
        assert_eq!(followed(&[[CLEAR, DRAWN]]), (Kind::Card, Place::Right));
        assert_eq!(followed(&[[DRAWN, CLEAR]]), (Kind::Card, Place::Left));
        assert_eq!(followed(&[[CLEAR, CLEAR], [CLEAR, DRAWN], [CLEAR, CLEAR]]), (Kind::Card, Place::Right));
        assert_eq!(followed(&[[CLEAR, CLEAR], [DRAWN, NARROW], [CLEAR, CLEAR]]), (Kind::Card, Place::Left));
        assert_eq!(followed(&[[DARK, DARK]]), (Kind::Unknown, Place::Centre));
        assert_eq!(followed(&[[DARK, DARK], [DARK, DRAWN]]), (Kind::Unknown, Place::Right));
        assert_eq!(followed(&[[DARK, DARK], [DARK, DRAWN], [CLEAR, DRAWN]]), (Kind::Card, Place::Right));
        assert_eq!(followed(&[[DARK, DARK], [CLEAR, CLEAR]]), (Kind::Card, Place::Centre));
        assert_eq!(followed(&[[NARROW, NARROW]]), (Kind::Unknown, Place::Centre));
        assert_eq!(followed(&[[DRAWN, CLEAR], [CLEAR, DRAWN], [CLEAR, CLEAR]]), (Kind::Card, Place::Right));
        assert_eq!(followed(&[[DRAWN, CLEAR], [DRAWN, DRAWN], [DRAWN, CLEAR]]), (Kind::Card, Place::Left));
    }

    #[test]
    fn a_full_picture_never_lends_its_colours_to_the_sides() {
        let lasting = usize::from(FRAMES_OF_A_PICTURE);
        for before in [vec![], vec![[DARK, DARK]], vec![[CLEAR, DRAWN]], vec![[CLEAR, CLEAR]; 40]] {
            let known = after(&before);
            for full in [[DRAWN, DRAWN], [NARROW, DRAWN], [DRAWN, NARROW]] {
                if known.kind == Kind::Card && full != [DRAWN, DRAWN] {
                    continue;
                }
                let mut frames = before.clone();
                for _ in 1..lasting {
                    frames.push(full);
                    let shown = after(&frames);
                    assert!(shown.between_black_sides(), "{frames:?}");
                    assert_eq!((shown.kind, shown.place), (known.kind, known.place));
                }
                frames.push(full);
                for later in [[DRAWN, DRAWN], [CLEAR, CLEAR], [DARK, DARK], [CLEAR, DRAWN], [DRAWN, CLEAR]] {
                    let shown = after(&frames);
                    assert_eq!((shown.kind, shown.place), (Kind::Picture, Place::Centre), "{frames:?}");
                    assert!(shown.between_black_sides());
                    frames.push(later);
                }
            }
        }
    }

    #[test]
    fn a_16_by_9_screen_keeps_the_title_s_own_picture() {
        let sixteen_by_nine = [[3840, 2160], [2560, 1440], [1920, 1080], [1366, 768], [1360, 768]];
        for screen in sixteen_by_nine.into_iter().chain([[1600, 1200], [2160, 1440], [0, 0], [16, 0], [0, 9]]) {
            for place in [Place::Left, Place::Centre, Place::Right] {
                assert_eq!(span(screen, place), None, "{screen:?}");
            }
        }
    }

    #[test]
    fn a_16_by_10_screen_shows_a_card_from_top_to_bottom_and_the_whole_of_a_picture() {
        for screen in [[3840, 2400], [2560, 1600], [1920, 1200], [1280, 800], [2304, 1440]] {
            let [width, height] = screen.map(f64::from);
            let item = movie(7, 200);
            for (edges, place) in [([CLEAR, CLEAR], 0.5), ([DRAWN, CLEAR], 0.0), ([CLEAR, DRAWN], 1.0)] {
                let (card, around) = laid(item, screen, &after_on(&[edges], true)).expect("taller than 16:9");
                assert_eq!((around, card.down(0.0, 1.0)), ([None; 2], card), "{screen:?}");
                let [left, right] = [card.from[0], card.to[0]].map(|x| f64::from(x) * width);
                assert!((right - left - height * SHAPE).abs() <= 0.51, "{screen:?}: {left} to {right}");
                assert!((left - (width - height * SHAPE) * place).abs() <= 1.01, "{screen:?}: {left} to {right}");
                assert_eq!(card.between(0.0, 1.0), item);
            }
            let (picture, around) = laid(item, screen, &after_on(&[[DRAWN, DRAWN]], true)).expect("taller than 16:9");
            let [top, bottom] = [picture.from[1], picture.to[1]];
            assert_eq!(picture, item.down(top, bottom));
            assert!((f64::from(bottom - top) * height - width / SHAPE).abs() <= 0.51, "{screen:?}: {top} to {bottom}");
            assert!((top - 0.05).abs() < 0.001 && (bottom - 0.95).abs() < 0.001, "{screen:?}: {top} to {bottom}");
            let black = |top, bottom| Some(Item { colour: 200 << 24, kind: SOLID, ..item.down(top, bottom) });
            assert_eq!(around, [black(0.0, top), black(bottom, 1.0)]);
        }
        let not_taller = [[3840, 2160], [1366, 768], [5160, 2160], [7680, 2160]];
        assert!(not_taller.into_iter().all(|screen| rows(screen).is_none()));
    }

    #[test]
    fn a_16_by_10_screen_cuts_no_drawing_that_stops_short_of_an_edge() {
        let screen = [2560, 1600];
        let shows = |across: &Range<usize>, sides_cut: bool| {
            let edges = card().with(across.clone(), 100..600, ART).edges().expect("a card");
            let shown = after_on(&[[CLEAR, CLEAR], edges, [CLEAR, CLEAR]], sides_cut);
            assert_eq!(shown.kind, Kind::Card, "{across:?}");
            let [left, right] = span(screen, shown.place).expect("taller than 16:9");
            let on_the_screen = |x: usize| left + (right - left) * x as f32 / 1280.0;
            (shown.place, on_the_screen(across.start) >= 0.0 && on_the_screen(across.end) <= 1.0)
        };
        for (across, place) in [
            (22..700, Place::Left),
            (400..1227, Place::Right),
            (400..1228, Place::Right),
            (400..1225, Place::Right),
            (60..800, Place::Left),
            (400..1216, Place::Right),
            (154..1276, Place::Right),
            (4..1126, Place::Left),
            (80..1200, Place::Centre),
        ] {
            assert_eq!(shows(&across, true), (place, true), "{across:?}");
            assert_eq!(shows(&across, false).0, Place::Centre, "{across:?}: a screen that cuts no side");
        }
        for both in [40..1240, 60..1180, 100..1240] {
            assert_eq!(shows(&both, true), (Place::Centre, false), "{both:?}");
        }
        let dark = |edges| after_on(&[[DARK, DARK], edges], true).place;
        assert_eq!(dark([Edge { light: Some(16), ..NARROW }, DARK]), Place::Centre);
        assert_eq!(dark([DARK, Edge { light: Some(16), ..NARROW }]), Place::Centre);
    }

    #[test]
    fn a_wide_screen_shows_the_picture_at_its_shape_and_its_edge_colours_beside_it() {
        for (full, screen) in [
            ([5120, 2160], [2560, 1080]),
            ([5160, 2160], [3440, 1440]),
            ([5184, 2160], [3840, 1600]),
            ([5120, 2160], [5120, 2160]),
            ([7680, 2160], [3840, 1080]),
            ([7680, 2160], [5120, 1440]),
            ([7680, 2160], [7680, 2160]),
        ] {
            for (_, output) in stage_sizes(full, Some(screen)).into_iter().chain([(full[1], full)]) {
                let plane = interface_size(plan_wide_pool(full, output).stage, Some(output)).expect("a size");
                let [width, height] = plane.map(f64::from);
                for place in [Place::Left, Place::Centre, Place::Right] {
                    let [left, right] = span(plane, place).expect("wider than 16:9");
                    let across = (f64::from(right) - f64::from(left)) * width;
                    assert!((across - height * 16.0 / 9.0).abs() <= 0.51, "{plane:?}: {across}");
                    let margins = [f64::from(left) * width, (1.0 - f64::from(right)) * width];
                    let expected = match place {
                        Place::Left => [0.0, width - across],
                        Place::Centre => [(width - across) / 2.0; 2],
                        Place::Right => [width - across, 0.0],
                    };
                    let near = margins.iter().zip(expected).all(|(got, expected)| (got - expected).abs() <= 0.76);
                    assert!(near, "{plane:?} {place:?}: {margins:?}");
                    let card = movie(7, 200);
                    let [before, after] = sides(card, [left, right], false);
                    assert_eq!((before.is_none(), after.is_none()), (place == Place::Left, place == Place::Right));
                    for (side, edge, outer, column) in [(before, left, 0.0, 0.0), (after, right, 1.0, 1.0)] {
                        let Some(side) = side else { continue };
                        let [from, to] = [side.from[0], side.to[0]].map(f64::from);
                        let read = |x: f32| (f64::from(x) - from) / (to - from);
                        assert_eq!(read(edge), column);
                        assert!((read(outer) - column).abs() * 2560.0 < 0.5, "{plane:?}: {}", read(outer));
                        assert_eq!(Item { from: card.from, to: card.to, ..side }, card);
                        assert_eq!([side.from[1], side.to[1]], [0.0, 1.0]);
                    }
                    let [before, after] = sides(card, [left, right], true);
                    for (side, [from, to]) in [(before, [0.0, left]), (after, [right, 1.0])] {
                        let black = Item { from: [from, 0.0], to: [to, 1.0], colour: 200 << 24, kind: SOLID, ..card };
                        assert_eq!(side, (from < to).then_some(black));
                    }
                }
            }
        }
    }

    #[test]
    fn each_drawing_of_a_movie_finds_its_own_place() {
        let _turn = lock(&ONE_AT_A_TIME);
        let mut player = Player::new([1280, 720]);
        let mut shown = Shown::NONE;
        for (number, (across, drawing, place)) in (1..).zip([
            (700..1280, 0, Place::Right),
            (690..1270, 0, Place::Right),
            (680..1260, 0, Place::Right),
            (200..600, 1, Place::Centre),
            (190..590, 1, Place::Centre),
            (0..500, 1, Place::Left),
            (20..520, 1, Place::Left),
            (800..1200, 2, Place::Centre),
            (800..1280, 2, Place::Right),
            (0..400, 3, Place::Left),
            (0..0, 4, Place::Centre),
        ]) {
            player.decodes(number, &card().with(across.clone(), 100..600, ART));
            let (frame, edges) = last_frame(player.at()).expect("a frame just read");
            assert_eq!(frame, [number, drawing], "{across:?}");
            shown.follow(frame, edges, false);
            assert_eq!((shown.kind, shown.place), (Kind::Card, place), "{across:?}");
        }
        lock(&DECODED).retain(|known| known.player != player.at());
    }

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    thread_local! {
        static DRAWN_ITEMS: RefCell<Vec<(Item, u32, u32)>> = const { RefCell::new(Vec::new()) };
        static ENTRIES: RefCell<Vec<(u32, Box<[usize; 2]>)>> = const { RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn records(item: *const Item, order: u32, phase: u32) {
        DRAWN_ITEMS.with_borrow_mut(|all| all.push((unsafe { item.read_unaligned() }, order, phase)));
    }

    unsafe extern "C" fn finds(id: u32) -> *const u8 {
        ENTRIES.with_borrow(|all| {
            all.iter().find(|known| known.0 == id).map_or(std::ptr::null(), |known| known.1.as_ptr().cast())
        })
    }

    fn sites() -> TitleCards {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.title_cards).expect("the known build's sites")
    }

    struct Player(Box<[u32; 128]>);

    impl Player {
        fn new(size: [u32; 2]) -> Player {
            let mut player = Player(Box::new([0; 128]));
            let at = sites().size_at / 4;
            player.0[at..at + 2].copy_from_slice(&size);
            lock(&DECODED).retain(|known| known.player != player.at());
            player
        }

        fn at(&self) -> usize {
            self.0.as_ptr() as usize
        }

        fn decodes(&mut self, number: u32, frame: &Frame) {
            let sites = sites();
            self.0[sites.frame_at / 4] = number;
            unsafe { read_edges(&sites, self.0.as_ptr().cast(), number % 2, frame.table().as_ptr().cast(), size_of::<Given>()) };
        }
    }

    fn drawn_by(placed: &Placed, item: &Item) -> (Vec<(Item, u32, u32)>, Item) {
        let given = std::ptr::from_ref(item) as u64;
        let mut regs = Regs { r11: 0, r10: 0, r9: 0, r8: 2, rdx: 0, rcx: given, rax: 0, flags: 0, ret: 0 };
        unsafe { draw_at_its_shape(placed, &mut regs) };
        (DRAWN_ITEMS.take(), unsafe { (regs.rcx as *const Item).read_unaligned() })
    }

    #[test]
    fn the_overlay_of_a_cutscene_is_drawn_at_its_shape() {
        let _turn = lock(&ONE_AT_A_TIME);
        let screen = [5160, 2160];
        let placed = Placed { draw: records as *const () as usize, find: finds as *const () as usize, screen, sites: sites() };
        let mut player = Player::new([1280, 720]);
        ENTRIES.set(vec![(41, Box::new([0, player.at()])), (42, Box::new([0, player.at()]))]);
        let item = movie(41, 255);
        assert_eq!(drawn_by(&placed, &item), (Vec::new(), item));
        player.decodes(1, &card());
        let [left, right] = span(screen, Place::Centre).expect("wider");
        let around = |item: Item, span: [f32; 2], black| -> Vec<_> {
            sides(item, span, black).into_iter().flatten().map(|side| (side, 0, 2)).collect()
        };
        assert_eq!(drawn_by(&placed, &item), (around(item, [left, right], false), item.between(left, right)));
        player.decodes(2, &card().with(700..1280, 100..720, ART));
        let [left, right] = span(screen, Place::Right).expect("wider");
        assert_eq!(right, 1.0);
        let faded = movie(41, 90);
        assert_eq!(drawn_by(&placed, &faded), (around(faded, [left, right], false), faded.between(left, right)));
        assert_eq!(drawn_by(&placed, &faded).0.len(), 1);
        ENTRIES.with_borrow_mut(|all| all.retain(|known| known.0 != 41));
        lock(&DECODED).retain(|known| known.player != player.at());
        assert_eq!(drawn_by(&placed, &item).1, item.between(left, right));
        let next = movie(42, 255);
        assert_eq!(drawn_by(&placed, &next), (Vec::new(), next));
        player.decodes(1, &card().painted(0..1280, 0..720, |x, y| [(x * 31 + y * 17) as u8, (x + y) as u8, y as u8]));
        let [left, right] = span(screen, Place::Centre).expect("wider");
        assert_eq!(drawn_by(&placed, &next), (around(next, [left, right], true), next.between(left, right)));
        let tall = Placed { screen: [3840, 2400], ..placed };
        let bars = [[0.0, 0.05], [0.95, 1.0]].map(|[top, bottom]| (next.down(top, bottom).black(), 0, 2));
        assert_eq!(drawn_by(&tall, &next), (bars.to_vec(), next.down(0.05, 0.95)));
        let placed = Placed { screen, ..tall };
        for other in [
            Item { kind: SOLID, ..next },
            Item { movie: 0, ..next },
            Item { turn: 0.5, ..next },
            Item { to: [0.5, 1.0], ..next },
            Item { from: [0.0, 0.1], ..next },
            movie(77, 255),
        ] {
            assert_eq!(drawn_by(&placed, &other), (Vec::new(), other), "{other:?}");
        }
    }

    #[test]
    fn the_title_s_own_call_draws_the_picture_and_its_sides() {
        const LOADS_THE_ITEM: usize = 0x29E_4C19;
        const ITEM: usize = 0x7BC_4C80;
        const SEARCH: usize = 0x39C_CC50;
        const MOVIES: usize = 0x916_5B98;
        const COUNT: usize = 0x918_7418;
        const ENTRY: usize = 0x940;
        const ID_AT: usize = 0x4C8;
        let _turn = lock(&ONE_AT_A_TIME);
        let sites = sites();
        title_image::assert_holds(sites.draw.rva, sites.draw.entry);
        title_image::assert_holds(sites.find.rva, sites.find.entry);
        let code = [(LOADS_THE_ITEM, sites.draw_site + 5 - LOADS_THE_ITEM), (sites.find.rva, 0x17), (SEARCH, 0x6B)];
        let data = [sites.draw.rva, ITEM, MOVIES, MOVIES + 0x1000, MOVIES + 0x2000, COUNT];
        let Some(base) = title_image::with_code(&code, &data) else { return };
        title_image::write(base + LOADS_THE_ITEM - 4, &[0x48, 0x83, 0xEC, 0x28]);
        title_image::write(base + sites.draw_site + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        title_image::jump(base + sites.draw.rva, records as *const () as usize);
        let screen = [7680, 2160];
        let placed = Placed { draw: base + sites.draw.rva, find: base + sites.find.rva, screen, sites };
        unsafe { callhook::redirect_call(base + sites.draw_site, placed.draw, card_drawn) }.expect("the title's own call");
        assert!(PLACED.set(placed).is_ok());
        let mut player = Player::new([1280, 720]);
        for (index, id, played) in [(0, 9u32, 0), (1, 0, 0), (2, 10, player.at())] {
            let entry = base + MOVIES + index * ENTRY;
            title_image::write(entry + ID_AT, &id.to_le_bytes());
            title_image::write(entry + sites.player_at, &played.to_le_bytes());
        }
        title_image::write(base + COUNT, &3u32.to_le_bytes());
        let overlay: extern "system" fn() = unsafe { std::mem::transmute(base + LOADS_THE_ITEM - 4) };
        let shows = |item: Item| {
            unsafe { ((base + ITEM) as *mut Item).write(item) };
            overlay();
            assert_eq!(unsafe { ((base + ITEM) as *const Item).read() }, item);
            DRAWN_ITEMS.take()
        };
        let item = movie(10, 255);
        assert_eq!(shows(item), [(item, 0, 2)]);
        player.decodes(1, &card().with(0..640, 100..720, ART));
        let [left, right] = span(screen, Place::Left).expect("wider");
        assert_eq!((left, right), (0.0, 0.5));
        assert_eq!(shows(item), [(item.between(right + REACH, right), 0, 2), (item.between(left, right), 0, 2)]);
        let solid = Item { kind: SOLID, ..item };
        assert_eq!(shows(solid), [(solid, 0, 2)]);
        let unknown = movie(9, 255);
        assert_eq!(shows(unknown), [(unknown, 0, 2)]);
    }
}
