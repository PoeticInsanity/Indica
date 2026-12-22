// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE_WINDING};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    ID2D1Factory, ID2D1PathGeometry,
};
use windows::core::Result;

use super::gpu::point;
use crate::overlay::design::tokens::motion::drip;

pub(crate) const GRID: f32 = 48.0;
pub(crate) const REACH: f32 = 45.93;
const TIP: (f32, f32) = (39.93, 12.53);
const SHOWN: f32 = 0.002;
const FLATNESS: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub sx: f32,
    pub sy: f32,
    pub top: f32,
    pub neck: f32,
    pub bottom: f32,
    pub bead: f32,
    pub opacity: f32,
}

fn sample(table: &[f32], at: f32) -> f32 {
    let last = table.len().saturating_sub(1);
    let i = at.floor();
    let f = at - i;
    let get = |k: f32| table[(k.max(0.0) as usize).min(last)];
    let (p0, p1, p2, p3) = (get(i - 1.0), get(i), get(i + 1.0), get(i + 2.0));
    0.5 * (2.0 * p1 + (p2 - p0) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f + (3.0 * p1 - p0 - 3.0 * p2 + p3) * f * f * f)
}

pub(crate) fn pose(seconds: f32) -> Pose {
    let at = seconds.rem_euclid(drip::LOOP / 1000.0) * drip::FPS;
    Pose {
        sx: sample(&drip::SCALE_X, at),
        sy: sample(&drip::SCALE_Y, at),
        top: sample(&drip::TOP, at),
        neck: sample(&drip::NECK, at),
        bottom: sample(&drip::BOTTOM, at),
        bead: sample(&drip::BEAD, at),
        opacity: sample(&drip::OPACITY, at).clamp(0.0, 1.0),
    }
}

pub(crate) fn rest() -> Pose {
    pose(0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

impl Place {
    pub(crate) fn scaled(&self, by: f32, origin: [f32; 2]) -> Place {
        Place { x: origin[0] + self.x * by, y: origin[1] + self.y * by, k: self.k * by }
    }

    fn at(&self, (u, v): (f32, f32)) -> (f32, f32) {
        (self.x + u * self.k, self.y + v * self.k)
    }
}

#[derive(Clone, Copy, Debug)]
struct Arc {
    to: (f32, f32),
    radii: (f32, f32),
    large: bool,
    clockwise: bool,
}

impl Arc {
    fn points(&self, from: (f32, f32)) -> Vec<[f32; 2]> {
        let (rx, ry) = self.radii;
        let middle = ((from.0 + self.to.0) / 2.0, (from.1 + self.to.1) / 2.0);
        let half = ((from.0 - self.to.0) / 2.0 / rx, (from.1 - self.to.1) / 2.0 / ry);
        let reach = half.0 * half.0 + half.1 * half.1;
        let grown = reach.sqrt().max(1.0);
        let half = (half.0 / grown, half.1 / grown);
        let side = if self.large == self.clockwise { -1.0 } else { 1.0 };
        let away = side * (grown * grown / reach - 1.0).max(0.0).sqrt();
        let centre = (away * half.1, -away * half.0);
        let start = (half.1 - centre.1).atan2(half.0 - centre.0);
        let mut turn = (-half.1 - centre.1).atan2(-half.0 - centre.0) - start;
        if self.clockwise && turn < 0.0 {
            turn += std::f32::consts::TAU;
        } else if !self.clockwise && turn > 0.0 {
            turn -= std::f32::consts::TAU;
        }
        let (rx, ry) = (rx * grown, ry * grown);
        let count = (turn.abs() * (rx.max(ry) / (8.0 * FLATNESS)).sqrt()).ceil().max(2.0) as usize;
        (1..=count)
            .map(|n| {
                let (sin, cos) = (start + turn * n as f32 / count as f32).sin_cos();
                [middle.0 + rx * (centre.0 + cos), middle.1 + ry * (centre.1 + sin)]
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Line((f32, f32)),
    Arc(Arc),
}

#[derive(Clone, Debug)]
pub(crate) struct Outline {
    start: (f32, f32),
    steps: Vec<Step>,
}

impl Outline {
    pub(super) fn geometry(&self, factory: &ID2D1Factory) -> Result<ID2D1PathGeometry> {
        unsafe {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            sink.BeginFigure(point(self.start.0, self.start.1), D2D1_FIGURE_BEGIN_FILLED);
            for step in &self.steps {
                match *step {
                    Step::Line((x, y)) => sink.AddLine(point(x, y)),
                    Step::Arc(arc) => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: point(arc.to.0, arc.to.1),
                        size: D2D_SIZE_F { width: arc.radii.0, height: arc.radii.1 },
                        rotationAngle: 0.0,
                        sweepDirection: if arc.clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if arc.large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    }),
                }
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(path)
        }
    }

    pub(crate) fn points(&self) -> Vec<[f32; 2]> {
        let mut points = vec![[self.start.0, self.start.1]];
        let mut at = self.start;
        for step in &self.steps {
            match step {
                Step::Line(to) => {
                    points.push([to.0, to.1]);
                    at = *to;
                }
                Step::Arc(arc) => {
                    points.extend(arc.points(at));
                    at = arc.to;
                }
            }
        }
        points
    }
}

pub(crate) fn ring(place: &Place) -> Outline {
    let arc = |to, radius: f32, clockwise| Step::Arc(Arc { to: place.at(to), radii: (radius * place.k, radius * place.k), large: true, clockwise });
    Outline {
        start: place.at((36.5, 3.51)),
        steps: vec![arc((22.4, 47.95), 24.0, false), Step::Line(place.at((26.26, 35.78))), arc((32.64, 15.67), 12.0, true)],
    }
}

pub(crate) fn drop(place: &Place, pose: &Pose) -> Outline {
    let swell = |u: f32, v: f32| place.at((TIP.0 + (u - TIP.0) * pose.sx, TIP.1 + (v - TIP.1) * pose.sy));
    let radii = (6.0 * place.k * pose.sx, 6.0 * place.k * pose.sy);
    Outline {
        start: place.at(TIP),
        steps: vec![Step::Line(swell(45.65, 30.56)), Step::Arc(Arc { to: swell(34.21, 30.56), radii, large: true, clockwise: true })],
    }
}

pub(crate) fn bead(place: &Place, pose: &Pose) -> Option<Outline> {
    if pose.opacity <= SHOWN {
        return None;
    }
    let x = TIP.0;
    let bead = pose.bead.max(0.05);
    let neck = pose.neck.clamp(0.0, bead);
    let length = (pose.bottom - pose.top).max(bead - neck + 0.001);
    let top = pose.bottom - length;
    let s = (bead - neck) / length;
    let c = (1.0 - s * s).max(0.0).sqrt();
    let k = place.k;
    let arc = |to, radius: f32, large| Step::Arc(Arc { to: place.at(to), radii: (radius * k, radius * k), large, clockwise: true });
    let start = (x + neck * c, top - neck * s);
    let mut steps = vec![
        Step::Line(place.at((x + bead * c, pose.bottom - bead * s))),
        arc((x - bead * c, pose.bottom - bead * s), bead, true),
        Step::Line(place.at((x - neck * c, top - neck * s))),
    ];
    if neck * k > 0.01 {
        steps.push(arc(start, neck, false));
    }
    Some(Outline { start: place.at(start), steps })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loop_starts_and_ends_at_rest() {
        let start = pose(0.0);
        assert!((start.sx - 1.0).abs() < 1e-4 && (start.sy - 1.0).abs() < 1e-4);
        assert_eq!(start.opacity, 0.0);
        let end = pose(drip::LOOP / 1000.0 - 0.01);
        assert!((end.sx - 1.0).abs() < 1e-4 && (end.sy - 1.0).abs() < 1e-4);
        assert_eq!(end.opacity, 0.0);
        assert_eq!(pose(drip::LOOP / 1000.0 + 0.25), pose(0.25));
    }

    const HERE: Place = Place { x: 10.0, y: 20.0, k: 2.0 };

    fn grid(points: &[[f32; 2]]) -> Vec<(f32, f32)> {
        points.iter().map(|p| ((p[0] - HERE.x) / HERE.k, (p[1] - HERE.y) / HERE.k)).collect()
    }

    #[test]
    fn the_ring_runs_between_two_circles_about_the_same_centre() {
        let points = grid(&ring(&HERE).points());
        assert!(points.len() > 40);
        for (x, y) in points {
            let away = ((x - 24.0).powi(2) + (y - 24.0).powi(2)).sqrt();
            assert!((11.95..=24.05).contains(&away), "{x} {y} is {away} away");
        }
    }

    #[test]
    fn the_drop_at_rest_hangs_from_its_tip() {
        let points = grid(&drop(&HERE, &rest()).points());
        let across = |pick: fn(&(f32, f32)) -> f32| {
            points.iter().map(pick).fold((f32::MAX, f32::MIN), |(low, high), v| (low.min(v), high.max(v)))
        };
        let ((left, right), (top, bottom)) = (across(|p| p.0), across(|p| p.1));
        assert!((left - 33.93).abs() < 0.05 && (right - 45.93).abs() < 0.05, "{left} {right}");
        assert!((top - TIP.1).abs() < 1e-3 && (bottom - 38.37).abs() < 0.05, "{top} {bottom}");
    }

    #[test]
    fn the_samples_are_met_on_their_frames() {
        for (i, &sy) in drip::SCALE_Y.iter().enumerate() {
            assert!((pose(i as f32 / drip::FPS).sy - sy).abs() < 1e-4);
        }
    }
}
