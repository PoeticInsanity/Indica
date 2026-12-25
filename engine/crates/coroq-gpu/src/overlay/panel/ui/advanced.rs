// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::facts::Step;
use super::*;

pub(super) const WIDTH: f32 = 664.0;
const SIDE: f32 = 24.0;
const TOP: f32 = 24.0;
const BOTTOM: f32 = 18.0;
const FIRST: f32 = 192.0;
const COLUMN_GAP: f32 = 24.0;
const HERO: f32 = 62.0;
const GRAPH: [f32; 2] = [372.0, 72.0];
const UNDER: f32 = 83.0;
const LOWER: f32 = 17.0;
const LEAST_GAP: f32 = 8.0;
const LINE: f32 = 16.0;
const NAME: f32 = 44.0;
const BAR: [f32; 2] = [176.0, 6.0];
const FIGURE: f32 = 42.0;
const UNIT: f32 = 52.0;
const DETAILS: f32 = NAME + BAR[0] + FIGURE + UNIT + 20.0;
const APART: f32 = 16.0;
const ROW_GAP: f32 = 12.0;
const TICK: [f32; 2] = [1.5, 14.0];

pub(super) fn draw(pen: &mut Pen, i: &Inputs) -> ([f32; 2], Option<GraphAt>) {
    let s = pen.s;
    let rate = Rate::of(i.sample, i.large_rendered);
    let (left, mut top) = (SIDE * s, TOP * s);
    if let Some(run) = &i.run {
        top = run.header(pen, left, (WIDTH - SIDE) * s, top);
    }
    let two_rates = second_of(&rate, i.words()).is_some();
    let under = top + (UNDER + if two_rates { LOWER } else { 0.0 }) * s;
    let (hero_right, mut y) = hero(pen, i, &rate, left, [top, under]);
    let column = left + (FIRST + COLUMN_GAP) * s;
    let mut graph = None;
    let mut wide = i.shows(1) || i.run.is_some();
    if i.shows(1) {
        let height = GRAPH[1] + if two_rates && i.shows(0) { LOWER } else { 0.0 };
        let rect = Rect::new(column.round(), top.round(), (GRAPH[0] * s).round(), (height * s).round());
        let guides = if i.fast { [SIXTY, FAST] } else { [THIRTY, SIXTY] };
        graph = Some(GraphAt { rect, guides: guides.to_vec(), bare: pen.bare });
        y = y.max(rect.bottom());
    }
    if i.shows(0) && stats(pen, i, &rate, column, under) {
        wide = true;
        y = y.max(under + LINE * s);
    }
    let mut gap = 22.0 * s;
    if let Some(note) = i.note() {
        y = pen.note(&note, left, y + 18.0 * s, (WIDTH - 2.0 * SIDE) * s);
        (gap, wide) = (16.0 * s, true);
    }
    let rows = rows(pen, i, left, y + gap);
    if let Some(bottom) = rows {
        (y, gap, wide) = (bottom, 24.0 * s, true);
    }
    if i.shows(5) {
        let steps = facts::path(i.sample);
        if !steps.is_empty() {
            y = path(pen, &steps, left, y + gap);
            wide = true;
        }
    }
    if i.shows(6) {
        let release = std::env::var("COROQ_RELEASE").ok();
        let release = facts::release(release.as_deref());
        let foot = Foot::of(i.sample, i.info, &release);
        y = pen.foot(&foot, &facts::played(i.sample), left, (WIDTH - SIDE) * s, y + 16.0 * s);
        wide = true;
    }
    let width = if wide { WIDTH * s } else { hero_right.max(left + FIRST * s) + SIDE * s };
    ([width, y + BOTTOM * s], graph)
}

fn hero(pen: &mut Pen, i: &Inputs, rate: &Rate, left: f32, [top, under]: [f32; 2]) -> (f32, f32) {
    let s = pen.s;
    let w = i.words();
    let Some(number) = rate.hero.map(whole) else { return (left, top + HERO * s) };
    let style = if number.len() > 3 { Style::Hero } else { Style::HeroWide };
    let color = ink(pen.inks.ink, 1.0);
    let base = pen.base(Style::HeroWide, top, HERO);
    let x = figures::hero(pen.out, pen.font, style, left, base, &number, color) + 10.0 * s;
    let unit = pen.base(figures::UNIT, top + (HERO - 13.0) * s, 12.0);
    let right = figures::caps(pen.out, pen.font, x, unit, &w.fps, ink(pen.inks.muted, 1.0));
    let mut y = top + HERO * s;
    if let Some((number, word)) = second_of(rate, w) {
        let base = (top + 94.0 * s).round();
        let x = figures::hero(pen.out, pen.font, Style::SecondWide, left, base, &number, color) + 7.0 * s;
        pen.text(Style::Label, x, base, &word, pen.inks.muted);
        y = base + 4.0 * s;
    }
    let base = pen.base(Style::Label, under, LINE);
    let mut x = left;
    if let Some(limit) = rate.limit {
        x = pair(pen, x, base, &w.limit, &limit.to_string(), "", pen.inks.ink) + 16.0 * s;
        y = under + LINE * s;
    }
    if let Some(ms) = rate.frame_ms.filter(|_| i.shows(0)) {
        pair(pen, x, base, &w.frame, &w.number(ms, 1), &w.units.ms, pen.inks.ink);
        y = under + LINE * s;
    }
    (right, y)
}

fn pair_width(pen: &Pen, name: &str, value: &str, unit: &str) -> f32 {
    pen.width(Style::Label, name) + 6.0 * pen.s + pen.with_unit_width(Style::Count, value, unit)
}

fn pair(pen: &mut Pen, x: f32, base: f32, name: &str, value: &str, unit: &str, tone: Tone) -> f32 {
    let end = pen.text(Style::Label, x, base, name, pen.inks.muted) + 6.0 * pen.s;
    pen.with_unit(Style::Count, end, base, value, unit, tone)
}

struct Pair<'a> {
    name: &'a str,
    value: String,
    unit: &'a str,
    tone: Tone,
}

fn stats_said<'a>(pen: &Pen, i: &'a Inputs, rate: &Rate, room: f32) -> (Vec<Pair<'a>>, f32) {
    let s = pen.s;
    let w = i.words();
    let Some(p) = i.sample.pacing else { return (Vec::new(), 0.0) };
    let rates = [p.low1, p.low01].map(|low| rate.low(low).map(whole));
    let slow = if p.hitches > 0 { pen.inks.amber } else { pen.inks.ink };
    let ink = pen.inks.ink;
    let [low1, low01] = rates;
    let said = [
        (w.lows[0].as_str(), low1, "", ink),
        (w.lows[1].as_str(), low01, "", ink),
        (w.longest.as_str(), Some(w.number(p.max_ms, 1)), w.units.ms.as_str(), ink),
        (w.hitches.as_str(), Some(p.hitches.to_string()), "", slow),
    ];
    let mut said: Vec<Pair> =
        said.into_iter().filter_map(|(name, value, unit, tone)| Some(Pair { name, value: value?, unit, tone })).collect();
    loop {
        let taken: f32 = said.iter().map(|pair| pair_width(pen, pair.name, &pair.value, pair.unit)).sum();
        let gap = (room - taken) / (said.len() as f32 - 1.0).max(1.0);
        if gap >= LEAST_GAP * s || said.len() < 3 {
            return (said, gap.min(20.0 * s));
        }
        said.remove(1);
    }
}

fn stats(pen: &mut Pen, i: &Inputs, rate: &Rate, x: f32, top: f32) -> bool {
    let (said, gap) = stats_said(pen, i, rate, (WIDTH - SIDE) * pen.s - x);
    let base = pen.base(Style::Label, top, LINE);
    let mut at = x;
    for Pair { name, value, unit, tone } in &said {
        at = pair(pen, at, base, name, value, unit, *tone) + gap;
    }
    !said.is_empty()
}

struct Row<'a> {
    name: &'a str,
    fraction: f32,
    bar: Rgba,
    tick: Option<f32>,
    value: String,
    tone: Tone,
    unit: String,
    details: Vec<(&'a str, String)>,
}

fn time_row<'a>(pen: &Pen, i: &'a Inputs, part: Part) -> Option<Row<'a>> {
    let (w, st) = (i.words(), i.sample);
    let (name, ms) = match part {
        Part::Cpu => ("CPU", st.timing.cpu_ms?),
        Part::Gpu => ("GPU", st.timing.gpu_ms?),
    };
    let scale = facts::time_scale(st);
    let on = facts::held_by(st) == Some(part);
    let percent = |v: Option<f32>| v.map(|v| w.percent(v));
    let details = match part {
        Part::Cpu => vec![(w.load.as_str(), percent(st.cpu_total)), (w.busiest.as_str(), percent(st.cpu_busiest))],
        Part::Gpu => vec![
            (w.load.as_str(), percent(st.gpu_busy.map(|v| v as f32))),
            ("", st.gpu_temp.map(|v| format!("{v} \u{b0}C"))),
            ("", st.gpu_clock.map(|v| format!("{} {}", w.number(v as f32 / 1000.0, 2), w.units.gigahertz))),
            ("", st.gpu_power.map(|v| format!("{v:.0} {}", w.units.watts))),
        ],
    };
    Some(Row {
        name,
        fraction: ms / scale.full_ms,
        bar: if on { ink(pen.inks.flame, 1.0) } else { ink(pen.inks.copper, CALM) },
        tick: scale.target_ms.map(|target| target / scale.full_ms),
        value: w.number(ms, 1),
        tone: pen.held_tone(part, facts::held_by(st)),
        unit: w.units.ms.clone(),
        details: details.into_iter().filter_map(|(name, value)| Some((name, value?))).collect(),
    })
}

fn memory_row<'a>(pen: &Pen, w: &'a Words, name: &'a str, room: Room, uses: Vec<(&'a str, String)>) -> Row<'a> {
    let [bar, tone] = pen.room_tones(&room);
    Row {
        name,
        fraction: room.fraction(),
        bar: ink(bar, CALM),
        tick: None,
        value: room.used_text(w),
        tone,
        unit: room.total_text(w),
        details: uses,
    }
}

fn rows_said<'a>(pen: &Pen, i: &'a Inputs, uses: &'a [(String, u64)]) -> Vec<Row<'a>> {
    let (w, st) = (i.words(), i.sample);
    let size = |bytes: u64| w.number(facts::gib(bytes), 1);
    let mut rows = Vec::new();
    rows.extend(time_row(pen, i, Part::Cpu).filter(|_| i.shows(2)));
    rows.extend(time_row(pen, i, Part::Gpu).filter(|_| i.shows(3)));
    if i.shows(4) {
        rows.extend(facts::video_memory(st).map(|room| {
            memory_row(pen, w, &w.vram, room, uses.iter().map(|(name, bytes)| (name.as_str(), size(*bytes))).collect())
        }));
        rows.extend(facts::pc_memory(st).map(|room| {
            memory_row(pen, w, &w.ram, room, st.private.map(|bytes| ("Indica", size(bytes))).into_iter().collect())
        }));
    }
    rows
}

fn rows(pen: &mut Pen, i: &Inputs, left: f32, top: f32) -> Option<f32> {
    let s = pen.s;
    let uses = facts::memory_uses(i.sample);
    let rows = rows_said(pen, i, &uses);
    let mut y = top;
    for row in &rows {
        draw_row(pen, row, left, y);
        y += (LINE + ROW_GAP) * s;
    }
    (!rows.is_empty()).then_some(y - ROW_GAP * s)
}

fn draw_row(pen: &mut Pen, row: &Row, left: f32, top: f32) {
    let s = pen.s;
    let middle = top + LINE / 2.0 * s;
    let base = pen.base(Style::Row, top, LINE);
    pen.text(Style::Body, left, pen.base(Style::Body, top, LINE), row.name, pen.inks.ink);
    let height = (BAR[1] * s).round();
    let bar = Rect::new((left + NAME * s).round(), (middle - height / 2.0).round(), (BAR[0] * s).round(), height);
    figures::bar(pen.out, bar, row.fraction, row.bar, pen.bare);
    if let Some(at) = row.tick.filter(|at| at.is_finite()) {
        let [width, height] = TICK.map(|v| v * s);
        let x = (bar.x + bar.w * at.clamp(0.0, 1.0)).min(bar.right() - width);
        pen.out.round(Rect::new(x, middle - height / 2.0, width, height), width / 2.0, ink(pen.inks.ink, 0.7));
    }
    let figure = left + (NAME + BAR[0] + FIGURE) * s;
    pen.text_right(Style::Row, figure, base, &row.value, row.tone);
    let small = pen.base(Style::Label, top, LINE);
    let unit = pen.text(Style::Label, figure + UNIT_GAP * s, small, &row.unit, pen.inks.faint);
    let mut x = (left + DETAILS * s).max(unit + 12.0 * s);
    let (fitting, gap) = details_fitting(pen, &row.details, (WIDTH - SIDE) * s - x);
    for (name, value) in row.details.iter().take(fitting) {
        pen.text(Style::Label, x, small, name, pen.inks.muted);
        x = pen.text(Style::Detail, x + named_width(pen, name), small, value, pen.inks.ink) + gap;
    }
}

fn named_width(pen: &Pen, name: &str) -> f32 {
    if name.is_empty() { 0.0 } else { pen.width(Style::Label, name) + WORD_GAP * pen.s }
}

fn details_fitting(pen: &Pen, details: &[(&str, String)], room: f32) -> (usize, f32) {
    let widths: Vec<f32> =
        details.iter().map(|(name, value)| named_width(pen, name) + pen.width(Style::Detail, value)).collect();
    (1..=widths.len())
        .rev()
        .map(|count| (count, (room - widths[..count].iter().sum::<f32>()) / (count as f32 - 1.0).max(1.0)))
        .find(|&(count, gap)| gap >= if count > 1 { LEAST_GAP * pen.s } else { 0.0 })
        .map_or((0, 0.0), |(count, gap)| (count, gap.min(APART * pen.s)))
}

const LOOSE: Spacing = Spacing { arrow: 18.0, gap: 6.0 };
const TIGHT: Spacing = Spacing { arrow: 14.0, gap: 4.0 };
const WIDEST: f32 = 44.0;

#[derive(Clone, Copy)]
struct Spacing {
    arrow: f32,
    gap: f32,
}

struct Said<'a> {
    value: &'a str,
    name: &'a str,
    cost: Option<&'a str>,
}

impl Said<'_> {
    fn width(&self, pen: &Pen) -> f32 {
        let cost = self.cost.map_or(0.0, |cost| WORD_GAP * pen.s + pen.width(Style::Fine, cost));
        (pen.width(Style::Step, self.value) + cost).max(pen.width(Style::Fine, self.name))
    }
}

impl Spacing {
    fn fitted(self, pen: &Pen, steps: &[Said], room: f32) -> Spacing {
        let arrows = steps.len().saturating_sub(1) as f32;
        let taken: f32 = steps.iter().map(|step| step.width(pen)).sum::<f32>() / pen.s;
        Spacing { gap: (room / pen.s - taken - arrows * self.arrow) / (2.0 * arrows).max(1.0), ..self }
    }
}

fn path_said<'a>(pen: &Pen, steps: &'a [Step], room: f32) -> (Vec<Said<'a>>, Spacing) {
    let said = |short: bool, costs: bool| -> Vec<Said<'a>> {
        steps
            .iter()
            .map(|step| Said {
                value: step.short.as_deref().filter(|_| short).unwrap_or(&step.value),
                name: &step.name,
                cost: step.cost.as_deref().filter(|_| costs),
            })
            .collect()
    };
    for (short, costs, spacing) in [(false, true, LOOSE), (true, true, LOOSE), (true, true, TIGHT), (false, false, LOOSE)] {
        let shown = said(short, costs);
        let fitted = spacing.fitted(pen, &shown, room);
        if fitted.gap >= spacing.gap {
            return (shown, fitted);
        }
    }
    let shown = said(true, false);
    let fitted = TIGHT.fitted(pen, &shown, room);
    (shown, fitted)
}

fn path(pen: &mut Pen, steps: &[Step], left: f32, top: f32) -> f32 {
    let s = pen.s;
    let (shown, Spacing { arrow: length, gap }) = path_said(pen, steps, (WIDTH - 2.0 * SIDE) * s);
    let gap = gap.min(WIDEST);
    let value = pen.base(Style::Step, top, LINE);
    let name = pen.base(Style::Fine, top + 19.0 * s, 14.0);
    let mut x = left;
    for (at, step) in shown.iter().enumerate() {
        if at > 0 {
            arrow(pen, (x + gap * s).round(), top + 4.0 * s, length);
            x += (2.0 * gap + length) * s;
        }
        let mut above = pen.text(Style::Step, x, value, step.value, pen.inks.ink);
        if let Some(cost) = step.cost {
            above = pen.text(Style::Fine, above + WORD_GAP * s, value, cost, pen.inks.muted);
        }
        x = above.max(pen.text(Style::Fine, x, name, step.name, pen.inks.faint));
    }
    top + 33.0 * s
}

fn arrow(pen: &mut Pen, x: f32, y: f32, length: f32) {
    let s = pen.s;
    let at = |dx: f32, dy: f32| [x + dx * s, y + dy * s];
    let color = ink(pen.inks.ink, 0.5);
    let end = length - 2.0;
    pen.out.path(&[at(1.0, 5.0), at(end - 1.0, 5.0)], 1.3 * s, color);
    pen.out.path(&[at(end - 4.0, 1.0), at(end, 5.0), at(end - 4.0, 9.0)], 1.3 * s, color);
}

#[cfg(test)]
mod tests {
    use super::super::super::given::{self, State};
    use super::super::tests::{inputs, languages};
    use super::*;

    fn each_language(mut check: impl FnMut(&Pen, &str, State, &Inputs)) {
        for (font, codes) in languages(1.0) {
            let mut out = DrawList::new();
            let pen = Pen { out: &mut out, font: &font, inks: figures::inks(), s: 1.0, bare: false };
            for code in codes {
                for state in State::ALL {
                    let sample = given::sample(state, Words::in_language(code));
                    let widest = band::Widest::default();
                    check(&pen, code, state, &inputs(&font, &sample, View::Advanced, &widest));
                }
            }
        }
    }

    #[test]
    fn the_path_fits_in_every_language_and_keeps_its_costs_when_it_can() {
        each_language(|pen, code, state, i| {
            let steps = facts::path(i.sample);
            let (said, spacing) = path_said(pen, &steps, WIDTH - 2.0 * SIDE);
            assert!(spacing.gap >= TIGHT.gap, "{code} {state:?}: {}", spacing.gap);
            if state == State::Generation {
                assert_eq!(said.iter().filter(|step| step.cost.is_some()).count(), 2, "{code}");
            }
        });
    }

    #[test]
    fn an_upscaler_turned_off_fits_beside_every_other_step() {
        use super::super::super::super::upscaling::{For, Upscaling};
        use super::super::super::system::Upscaler;
        each_language(|pen, code, state, i| {
            if state != State::Generation {
                return;
            }
            for (up, fsr) in [(Upscaler::Dlss, None), (Upscaler::Fsr, Some("4.0.2".to_owned())), (Upscaler::Xess, None)] {
                let upscaling = Upscaling::TurnedOff(up, For::Generation);
                let render = Some(([2560, 1440, 3840, 2160], false));
                let sample = Sample { upscaling, fsr, render, output: Some([3840, 2160]), ..i.sample.clone() };
                let steps = facts::path(&sample);
                let (said, spacing) = path_said(pen, &steps, WIDTH - 2.0 * SIDE);
                assert!(spacing.gap >= TIGHT.gap && said.len() == 6, "{code} {up:?}: {}", spacing.gap);
            }
        });
    }

    #[test]
    fn the_last_line_names_the_pc_beside_indica_s_own_low_latency() {
        let mut said = Vec::new();
        each_language(|pen, code, state, i| {
            if state != State::Generation {
                return;
            }
            let foot = Foot::of(i.sample, Some(&given::info(state)), "1.4.2");
            let mark = pen.font.mark(Mark::Small).advance + 9.0 + 5.0;
            let words = ["Indica", "1.4.2", &facts::played(i.sample)].map(|text| pen.width(Style::Fine, text)).iter().sum::<f32>();
            let parts = foot.about.iter().chain(&foot.machine).map(|part| FOOT_GAP + pen.width(Style::Fine, part)).sum::<f32>();
            said.push((code.to_owned(), mark + words + parts + FOOT_GAP));
        });
        assert!(said.len() == 9 && said.iter().all(|(_, taken)| *taken <= WIDTH - 2.0 * SIDE), "{said:?}");
    }

    #[test]
    fn every_figure_has_room_in_every_language() {
        each_language(|pen, code, state, i| {
            let rate = Rate::of(i.sample, false);
            let room = WIDTH - 2.0 * SIDE - FIRST - COLUMN_GAP;
            assert_eq!(stats_said(pen, i, &rate, room).0.len(), 4, "{code} {state:?}");
            let uses = facts::memory_uses(i.sample);
            for row in rows_said(pen, i, &uses) {
                let (fitting, _) = details_fitting(pen, &row.details, WIDTH - 2.0 * SIDE - DETAILS);
                assert_eq!(fitting, row.details.len(), "{code} {state:?} {}", row.name);
            }
        });
    }

    #[test]
    fn a_line_of_details_comes_closer_before_it_leaves_one_out() {
        each_language(|pen, code, _, i| {
            let load = i.words().load.as_str();
            let details = [(load, "100 %"), ("", "104 \u{b0}C"), ("", "600 W")].map(|(name, value)| (name, value.to_owned()));
            let widths: Vec<f32> =
                details.iter().map(|(name, value)| named_width(pen, name) + pen.width(Style::Detail, value)).collect();
            let (two, three) = (widths[0] + widths[1], widths.iter().sum::<f32>());
            let given = |room: f32| {
                let (count, gap) = details_fitting(pen, &details, room);
                (count, gap.round())
            };
            assert_eq!(given(three + 2.0 * APART + 40.0), (3, APART), "{code}");
            assert_eq!(given(three + 2.0 * 12.0), (3, 12.0), "{code}");
            assert_eq!(given(three + 2.0 * LEAST_GAP - 1.0), (2, APART), "{code}");
            assert_eq!(given(two + LEAST_GAP - 1.0), (1, APART), "{code}");
            assert_eq!(given(widths[0] - 1.0).0, 0, "{code}");
        });
    }

    #[test]
    fn a_line_too_long_leaves_out_the_rarest_low() {
        each_language(|pen, code, _, i| {
            let rate = Rate::of(i.sample, false);
            let said = |room: f32| stats_said(pen, i, &rate, room).0;
            let taken = said(WIDTH).iter().map(|pair| pair_width(pen, pair.name, &pair.value, pair.unit)).sum();
            let names: Vec<&str> = said(taken).iter().map(|pair| pair.name).collect();
            let w = i.words();
            assert_eq!(names, [&w.lows[0], &w.longest, &w.hitches], "{code}");
        });
    }
}
