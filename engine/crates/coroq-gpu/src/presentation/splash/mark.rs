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

pub(super) const GRID: f32 = 48.0;
pub(super) const REACH: f32 = 45.93;
const TIP: (f32, f32) = (39.93, 12.53);
const SHOWN: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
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

pub(super) fn pose(seconds: f32) -> Pose {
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

pub(super) fn rest() -> Pose {
    pose(0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

impl Place {
    fn at(&self, (u, v): (f32, f32)) -> (f32, f32) {
        (self.x + u * self.k, self.y + v * self.k)
    }
}

enum Step {
    Line((f32, f32)),
    Arc((f32, f32), f32, f32, bool, bool),
}

fn figure(factory: &ID2D1Factory, start: (f32, f32), steps: &[Step]) -> Result<ID2D1PathGeometry> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(point(start.0, start.1), D2D1_FIGURE_BEGIN_FILLED);
        for step in steps {
            match *step {
                Step::Line((x, y)) => sink.AddLine(point(x, y)),
                Step::Arc((x, y), rx, ry, large, clockwise) => sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: point(x, y),
                    size: D2D_SIZE_F { width: rx, height: ry },
                    rotationAngle: 0.0,
                    sweepDirection: if clockwise { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                }),
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
    }
}

pub(super) fn ring(factory: &ID2D1Factory, place: &Place) -> Result<ID2D1PathGeometry> {
    let k = place.k;
    figure(
        factory,
        place.at((36.5, 3.51)),
        &[
            Step::Arc(place.at((22.4, 47.95)), 24.0 * k, 24.0 * k, true, false),
            Step::Line(place.at((26.26, 35.78))),
            Step::Arc(place.at((32.64, 15.67)), 12.0 * k, 12.0 * k, true, true),
        ],
    )
}

pub(super) fn drop(factory: &ID2D1Factory, place: &Place, pose: &Pose) -> Result<ID2D1PathGeometry> {
    let swell = |u: f32, v: f32| place.at((TIP.0 + (u - TIP.0) * pose.sx, TIP.1 + (v - TIP.1) * pose.sy));
    figure(
        factory,
        place.at(TIP),
        &[Step::Line(swell(45.65, 30.56)), Step::Arc(swell(34.21, 30.56), 6.0 * place.k * pose.sx, 6.0 * place.k * pose.sy, true, true)],
    )
}

pub(super) fn bead(factory: &ID2D1Factory, place: &Place, pose: &Pose) -> Result<Option<ID2D1PathGeometry>> {
    if pose.opacity <= SHOWN {
        return Ok(None);
    }
    let x = TIP.0;
    let bead = pose.bead.max(0.05);
    let neck = pose.neck.clamp(0.0, bead);
    let length = (pose.bottom - pose.top).max(bead - neck + 0.001);
    let top = pose.bottom - length;
    let s = (bead - neck) / length;
    let c = (1.0 - s * s).max(0.0).sqrt();
    let k = place.k;
    let mut steps = vec![
        Step::Line(place.at((x + bead * c, pose.bottom - bead * s))),
        Step::Arc(place.at((x - bead * c, pose.bottom - bead * s)), bead * k, bead * k, true, true),
        Step::Line(place.at((x - neck * c, top - neck * s))),
    ];
    if neck * k > 0.01 {
        steps.push(Step::Arc(place.at((x + neck * c, top - neck * s)), neck * k, neck * k, false, true));
    }
    figure(factory, place.at((x + neck * c, top - neck * s)), &steps).map(Some)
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

    #[test]
    fn the_samples_are_met_on_their_frames() {
        for (i, &sy) in drip::SCALE_Y.iter().enumerate() {
            assert!((pose(i as f32 / drip::FPS).sy - sy).abs() < 1e-4);
        }
    }
}
