// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "overlay-shot")]
mod cut;
#[cfg(feature = "overlay-shot")]
pub use cut::{Ruler, texts as cut_texts};
mod fade;
pub(super) mod font;
pub use font::{chinese_available, chinese_family};
pub(super) mod icon;
pub(super) mod lucide;
mod mark;
mod motion;
mod paint;
mod rate;
mod rows;
mod sheet;
pub use sheet::*;
mod sides;

use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::design::{self, pal};
use super::kit::{self, Surface};
use super::panel::draw::{DrawList, Rect};
use super::panel::gpu::Buffer;
use super::panel::{Fonts, PAINTER, painter};
use font::Font;
use motion::{Motion, Part};
use paint::{Paint, Zone, c};
use rate::Rate;

#[cfg(feature = "menu-captures")]
pub mod capture;

const W: f32 = 1320.;
const H: f32 = 800.;
const MARGIN: f32 = 32.;
const LEGIBLE: f32 = 0.86;
const SCRIM: f32 = 0.42;
const OPACITY: f32 = 0.88;

fn scale(w: u32, h: u32) -> f32 {
    let (w, h) = (w as f32, h as f32);
    let fits = (w / (W + MARGIN)).min(h / (H + MARGIN));
    (h / 1080.).max(fits.min(LEGIBLE)).min(fits).clamp(0.01, 3.)
}

#[derive(Default)]
struct Touch {
    size: [u32; 2],
    card: Rect,
    zones: Vec<(Rect, Zone)>,
}

static TOUCH: Mutex<Option<Touch>> = Mutex::new(None);

pub fn hit(x: f32, y: f32) -> Hit {
    TOUCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(Hit::Outside, |t| t.at(x, y))
}

pub fn closed_list(row: usize) -> bool {
    let list = |t: &Touch| t.zones.iter().any(|(_, zone)| *zone == Zone::Plain(Hit::Value(row)));
    TOUCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(list)
}

pub fn pictures() -> [u64; 2] {
    [super::presents::frames(), super::presents::shown()]
}

impl Touch {
    fn at(&self, x: f32, y: f32) -> Hit {
        let (x, y) = (x * self.size[0] as f32, y * self.size[1] as f32);
        let inside = |r: &Rect| x >= r.x && x < r.right() && y >= r.y && y < r.bottom();
        let Some((r, zone)) = self.zones.iter().rev().find(|(r, _)| inside(r)) else {
            return if inside(&self.card) { Hit::Card } else { Hit::Outside };
        };
        let along = |at: f32, from: f32, room: f32| ((at - from) / room.max(1.)).clamp(0., 1.);
        match zone {
            Zone::Plain(hit) => *hit,
            Zone::Track(row) => {
                let knob = r.h * 16. / 34.;
                Hit::Track(*row, along(x, r.x + knob / 2., r.w - knob))
            }
            Zone::Scroll(thumb) => Hit::Scroll(along(y, r.y + thumb / 2., r.h - thumb)),
        }
    }
}

struct Laid {
    number: u64,
    size: [u32; 2],
    font: Arc<Font>,
    buffer: Arc<Buffer>,
    quads: usize,
    panes: Vec<super::glass::Pane>,
    theme: u8,
    stand: Stand,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Stand {
    pub sheet: Option<Rect>,
    pub strip: Option<Rect>,
    pub sample: Option<Rect>,
    pub share: f32,
}

pub(super) struct Drawn {
    pub kept: Vec<Arc<Buffer>>,
    pub stand: Stand,
}

struct State {
    fonts: Fonts,
    laid: Option<Laid>,
    out: DrawList,
    motion: Motion,
    rate: Rate,
    seen: (u32, u32),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(super) fn record(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    size: [u32; 2],
) -> Option<Drawn> {
    if size[0] == 0 || size[1] == 0 {
        return None;
    }
    let mut held = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = held.get_or_insert_with(|| State {
        fonts: Fonts::of(font::Set::Menu),
        laid: None,
        out: DrawList::new(),
        motion: Motion::new(true),
        rate: Rate::new(),
        seen: (0, 0),
    });
    let mut making = PAINTER.lock().unwrap_or_else(|e| e.into_inner());
    let painter = painter(&mut making, format)?;
    let pipeline = painter.pipeline(host, format)?;
    let (font, atlas) = st.fonts.at(scale(size[0], size[1]).clamp(0.5, 4.))?;
    let changed = {
        let shown = super::SHEET.lock().unwrap_or_else(|e| e.into_inner());
        let (number, sheet) = shown.as_ref()?;
        let same = st
            .laid
            .as_ref()
            .is_some_and(|l| l.number == *number && l.size == size && Arc::ptr_eq(&l.font, &font) && l.theme == design::theme_key());
        (!same || st.motion.moving()).then(|| (*number, sheet.clone()))
    };
    if let Some((number, sheet)) = changed {
        let out = &mut st.out;
        out.clear();
        let mut touch = Touch { size, ..Touch::default() };
        if st.seen.0 != sheet.opening {
            st.motion = Motion::new(crate::presentation::splash::still());
        }
        let fresh = std::mem::replace(&mut st.seen, (sheet.opening, sheet.view)) != (sheet.opening, sheet.view);
        st.motion.begin(super::now());
        let stand;
        (st.rate.place, stand) = lay_out(out, &font, &mut st.motion, &mut touch, &sheet, fresh);
        st.motion.end();
        *TOUCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(touch);
        st.laid = painter.upload(host, &out.verts).map(|buffer| Laid {
            number,
            size,
            font: font.clone(),
            buffer,
            quads: out.quads(),
            panes: out.panes.clone(),
            theme: design::theme_key(),
            stand,
        });
    }
    let laid = st.laid.as_ref()?;
    let rate = st.rate.draw(painter, host, &font);
    let behind = super::glass::prepare(host, list, back, format, size, &laid.panes);
    let mut quads = vec![(&*laid.buffer, laid.quads)];
    quads.extend(rate.iter().map(|(buffer, quads)| (&**buffer, *quads)));
    painter.draw(host, list, back, format, size, &pipeline, &atlas, &font, &quads, behind.as_ref());
    let mut kept = vec![atlas, laid.buffer.clone()];
    kept.extend(rate.map(|(buffer, _)| buffer));
    kept.extend(behind.iter().flat_map(super::glass::Backdrop::kept));
    Some(Drawn { kept, stand: laid.stand })
}

fn lay_out(
    out: &mut DrawList,
    font: &Font,
    motion: &mut Motion,
    touch: &mut Touch,
    m: &Sheet,
    fresh: bool,
) -> (Option<rate::Place>, Stand) {
    let size = touch.size;
    let s = scale(size[0], size[1]);
    let (w, h) = (size[0] as f32, size[1] as f32);
    let origin = [((w - W * s) / 2.).round(), ((h - H * s) / 2.).round()];
    let card = Rect::new(origin[0], origin[1], (W * s).round(), (H * s).round());
    touch.card = card;
    let [open] = motion.glide_from(Part::Sheet, [0.], [1.], motion::OPEN);
    let [see] = motion.glide(Part::See, [f32::from(m.see_game)], motion::SEE);
    let [live] = motion.glide(Part::Rate, [f32::from(!m.foot.rate.is_empty())], motion::VIEW);
    let shown = open * (1. - see);
    let mut stand = Stand::default();
    if shown > 0.004 {
        stand.sheet = Some(card);
        out.rect(Rect::new(0., 0., w, h), c(pal().scrim, SCRIM * shown));
        let start = out.verts.len();
        kit::body(out, start, card, s, OPACITY, shown, &Surface { dim: SCRIM, ..Surface::DIALOG });
        out.fade = shown;
        let mut p = Paint { out, font, s, origin, motion, zones: &mut touch.zones, clip: None };
        sides::rail(&mut p, m);
        sides::search(&mut p, m);
        let view = p.motion.turn(fresh && open >= 1.);
        let [bar] = p.motion.glide(Part::Bar, [f32::from(m.bar.is_some())], motion::RISE);
        p.out.fade = shown * view;
        sides::head(&mut p, m);
        let told = sides::help(&mut p, m);
        if m.sets_panel {
            (stand.sample, stand.share) = (Some(sides::sample(&p, told)), shown * view);
        }
        let end = LIST_END + (LIST_OVER_BAR - LIST_END) * bar;
        let top = rows::list(&mut p, m, fresh, end);
        p.out.fade = shown;
        sides::hints(&mut p, m);
        if let Some(b) = &m.bar {
            sides::bar(&mut p, b, bar);
        }
        if let Some(list) = &m.list {
            sides::popover(&mut p, m, list, top);
        }
        out.fade = 1.;
    }
    if see > 0.004 {
        let mut p = Paint { out, font, s, origin, motion, zones: &mut touch.zones, clip: None };
        stand.strip = sides::strip(&mut p, m, size, see);
    }
    let share = shown * live;
    let rate = (share > 0.004).then(|| rate::Place { origin, scale: s, share, up: sides::above_quit(m), word: m.foot.rate.clone() });
    (rate, stand)
}

#[cfg(feature = "overlay-shot")]
pub(super) fn stand() -> Stand {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|st| st.laid.as_ref()).map_or_else(Stand::default, |laid| laid.stand)
}

#[cfg(feature = "overlay-shot")]
pub(super) fn settled(still: bool) -> bool {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|st| st.laid.is_some() && st.fonts.idle() && !(still && st.motion.moving()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_fits_every_screen_and_stays_legible_on_small_ones() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160), (3440, 1440), (1024, 768), (1280, 1024)] {
            let s = scale(w, h);
            assert!(W * s <= w as f32 && H * s <= h as f32, "{w} x {h}: {s}");
        }
        assert_eq!(scale(1920, 1080), 1.);
        assert_eq!(scale(3840, 2160), 2.);
        assert!(scale(1280, 720) > 0.85);
    }

    fn stands(sheet: &Sheet, size: [u32; 2]) -> Stand {
        let font = font::build(scale(size[0], size[1]), crate::presentation::window::Script::Latin, font::Set::Menu).unwrap();
        let (mut out, mut motion, mut touch) = (DrawList::new(), Motion::new(true), Touch { size, ..Touch::default() });
        motion.begin(std::time::Instant::now());
        lay_out(&mut out, &font, &mut motion, &mut touch, sheet, true).1
    }

    fn a_page() -> Sheet {
        let row = Row {
            at: 0,
            key: 1,
            kind: Kind::Row,
            depth: 0,
            y: 0.,
            label: "Corner".into(),
            under: String::new(),
            flag: None,
            waits: None,
            control: Control::None,
            enabled: true,
            focused: true,
        };
        let help = Help { title: "Corner".into(), passages: vec![Passage::Text("Where the panel stands.".into()); 3] };
        Sheet { rows: vec![row], help, sets_panel: true, ..Sheet::default() }
    }

    #[test]
    fn a_word_without_room_is_cut_with_a_mark_that_is_drawn() {
        for (letters, size) in [(0.5, [64, 48]), (0.5, [640, 360]), (2., [1920, 1080]), (3., [1280, 720]), (4., [640, 360])] {
            let font = font::build(letters, crate::presentation::window::Script::Latin, font::Set::Menu).unwrap();
            assert!(font.face(font::Style::Word).own('\u{2026}').is_some_and(|mark| mark.width > 0));
            let mut touch = Touch { size, ..Touch::default() };
            lay_out(&mut DrawList::new(), &font, &mut Motion::new(true), &mut touch, &a_page(), true);
        }
    }

    #[test]
    fn the_menu_says_where_it_stands_and_where_a_sample_of_the_panel_goes() {
        let page = a_page();
        for size in [[1280, 720], [1920, 1080], [3440, 1440]] {
            let s = scale(size[0], size[1]);
            let Stand { sheet: Some(sheet), strip: None, sample: Some(room), share: 1. } = stands(&page, size) else { panic!("{size:?}") };
            assert!((sheet.w - W * s).abs() <= 1. && (sheet.h - H * s).abs() <= 1., "{size:?}: {sheet:?}");
            let within = |v: f32, from: f32| (v - from) / s;
            let [left, right] = [room.x, room.right()].map(|x| within(x, sheet.x));
            let [top, bottom] = [room.y, room.bottom()].map(|y| within(y, sheet.y));
            assert!(left > rows::RIGHT && right < W - 24. && top > 160. && top < 260. && bottom < H - 40., "{size:?}: {room:?}");
            let other = stands(&Sheet { sets_panel: false, ..page.clone() }, size);
            assert_eq!(other, Stand { sheet: Some(sheet), ..Stand::default() });
            let aside = stands(&Sheet { see_game: true, ..page.clone() }, size);
            let Stand { sheet: None, strip: Some(strip), sample: None, .. } = aside else { panic!("{size:?}: {aside:?}") };
            assert!(strip.y > sheet.y + sheet.h / 2. && strip.bottom() < size[1] as f32, "{size:?}: {strip:?}");
            let over = stands(&Sheet { see_game: true, strip_high: true, ..page.clone() }, size).strip.unwrap();
            assert_eq!([over.x, over.y, over.w, over.h], [strip.x, size[1] as f32 - strip.bottom(), strip.w, strip.h], "{size:?}");
        }
    }

    #[test]
    fn segments_too_wide_for_their_row_close_into_a_list() {
        let font = font::build(1., crate::presentation::window::Script::Latin, font::Set::Menu).unwrap();
        let zones = |names: &[&str], lists: bool| {
            let names = names.iter().map(|&name| name.to_owned()).collect();
            let row = Row {
                at: 3,
                key: 1,
                kind: Kind::Row,
                depth: 0,
                y: 0.,
                label: "Shadows".into(),
                under: String::new(),
                flag: None,
                waits: None,
                control: Control::Segments { names, picked: Some(1), lists },
                enabled: true,
                focused: true,
            };
            let mut touch = Touch { size: [1920, 1080], ..Touch::default() };
            let sheet = Sheet { rows: vec![row], ..Sheet::default() };
            lay_out(&mut DrawList::new(), &font, &mut Motion::new(true), &mut touch, &sheet, true);
            let hits = touch.zones.into_iter().filter_map(|(_, zone)| if let Zone::Plain(hit) = zone { Some(hit) } else { None });
            hits.filter(|hit| matches!(hit, Hit::Choice(3, _) | Hit::Value(3) | Hit::Less(3) | Hit::More(3))).collect::<Vec<_>>()
        };
        let long = ["Sonne und Lampen", "Nur die Sonne", "Wie im Spiel"];
        assert_eq!(zones(&["Off", "On"], true), [Hit::Choice(3, 0), Hit::Choice(3, 1)]);
        assert_eq!(zones(&long, true), [Hit::Value(3)]);
        assert_eq!(zones(&long, false), [Hit::Value(3), Hit::Less(3), Hit::More(3)]);
    }

    fn achievement_sheet(rows: Vec<Row>) -> Sheet {
        Sheet { rows, length: 520., ..Sheet::default() }
    }

    fn progress_row(at: usize, y: f32, kind: Kind, trophy: bool, focused: bool) -> Row {
        Row {
            at,
            key: 10 + at as u64,
            kind,
            depth: 0,
            y,
            label: format!("Achievement row {at} {}", "long name ".repeat(12)),
            under: format!("Description {at} {}", "detail ".repeat(36)),
            flag: trophy.then(|| Flag { word: "Completion trophy".into(), strong: true }),
            waits: None,
            control: Control::Progress {
                value: "54 of 54 base achievements".into(),
                status: "In Bearbeitung".into(),
                line: "Unlocked 2026-12-28".into(),
                at: if trophy { 54 } else { 25 },
                of: if trophy { 54 } else { 100 },
                trophy,
                unlocked: trophy,
            },
            enabled: true,
            focused,
        }
    }

    #[test]
    fn achievement_rows_and_long_filter_strings_paint_and_keep_their_hit_zones() {
        let font = font::build(1., crate::presentation::window::Script::Latin, font::Set::Menu).unwrap();
        let long_filter = ["Sonne und Lampen", "Nur die Sonne", "Wie im Spiel", "Noch eins"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let filter_row = |names: Vec<String>, y: f32| Row {
            at: 0,
            key: 1,
            kind: Kind::Filter,
            depth: 0,
            y,
            label: "Filter achievements".into(),
            under: String::new(),
            flag: None,
            waits: None,
            control: Control::Segments { names, picked: Some(0), lists: true },
            enabled: true,
            focused: true,
        };
        let long_row = filter_row(long_filter.clone(), 0.);
        let short_row = filter_row(vec!["All".into(), "In progress".into(), "Unlocked".into(), "Locked".into()], 0.);
        let banner = Row {
            at: 1,
            key: 2,
            kind: Kind::Banner,
            depth: 0,
            y: 44.,
            label: "Banner text ".repeat(20),
            under: String::new(),
            flag: None,
            waits: None,
            control: Control::None,
            enabled: true,
            focused: false,
        };
        let base = progress_row(2, 124., Kind::Achievement { trophy: false }, false, false);
        let trophy = progress_row(3, 268., Kind::Achievement { trophy: true }, true, true);

        let zones = |row: Row| {
            let mut touch = Touch { size: [1920, 1080], ..Touch::default() };
            let sheet = achievement_sheet(vec![row, banner.clone(), base.clone(), trophy.clone()]);
            lay_out(&mut DrawList::new(), &font, &mut Motion::new(true), &mut touch, &sheet, true);
            touch.zones.into_iter().filter_map(|(_, zone)| if let Zone::Plain(hit) = zone { Some(hit) } else { None }).collect::<Vec<_>>()
        };
        let long_zones = zones(long_row.clone());
        assert!(long_zones.contains(&Hit::Value(0)), "long filter names fall back to a list: {long_zones:?}");
        assert!(!long_zones.iter().any(|hit| matches!(hit, Hit::Choice(0, _))));
        let short_zones = zones(short_row);
        assert!(short_zones.contains(&Hit::Choice(0, 0)), "short filter names are segmented: {short_zones:?}");
        assert!(long_zones.contains(&Hit::Row(2)) && long_zones.contains(&Hit::Row(3)));
        assert!(!long_zones.iter().any(|hit| matches!(hit, Hit::Row(1))), "banners are not focusable rows");

        // The same achievement row can be drawn as the game-side strip.
        let mut touch = Touch { size: [1920, 1080], ..Touch::default() };
        let sheet = Sheet { see_game: true, ..achievement_sheet(vec![long_row, banner, base, trophy]) };
        lay_out(&mut DrawList::new(), &font, &mut Motion::new(true), &mut touch, &sheet, true);
    }

    #[test]
    fn the_part_drawn_last_takes_the_pointer() {
        let touch = Touch {
            size: [1000, 1000],
            card: Rect::new(100., 100., 800., 800.),
            zones: vec![
                (Rect::new(200., 200., 400., 40.), Zone::Plain(Hit::Row(3))),
                (Rect::new(500., 200., 100., 34.), Zone::Track(3)),
                (Rect::new(700., 200., 20., 400.), Zone::Scroll(100.)),
            ],
        };
        assert_eq!(touch.at(0.05, 0.5), Hit::Outside);
        assert_eq!(touch.at(0.5, 0.8), Hit::Card);
        assert_eq!(touch.at(0.21, 0.21), Hit::Row(3));
        let along = |x: f32| match touch.at(x, 0.21) {
            Hit::Track(3, at) => at,
            other => panic!("{other:?}"),
        };
        assert!(along(0.508) < 0.01 && along(0.599) > 0.99);
        assert_eq!(touch.at(0.71, 0.4), Hit::Scroll(0.5));
    }
}
