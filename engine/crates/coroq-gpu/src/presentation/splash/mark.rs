// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE_WINDING,
};
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1PathGeometry};
use windows::core::Result;

use super::gpu::point;
use crate::brand;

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

    fn at(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        [self.x + u * self.k, self.y + v * self.k]
    }
}

enum Step {
    Line([f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
}

pub(crate) struct Outline {
    start: [f32; 2],
    steps: Vec<Step>,
}

impl Outline {
    pub(crate) fn geometry(&self, factory: &ID2D1Factory) -> Result<ID2D1PathGeometry> {
        unsafe {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            sink.BeginFigure(point(self.start[0], self.start[1]), D2D1_FIGURE_BEGIN_FILLED);
            for step in &self.steps {
                match *step {
                    Step::Line(to) => sink.AddLine(point(to[0], to[1])),
                    Step::Cubic(c1, c2, to) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: point(c1[0], c1[1]),
                        point2: point(c2[0], c2[1]),
                        point3: point(to[0], to[1]),
                    }),
                }
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(path)
        }
    }

    pub(crate) fn points(&self, steps: usize) -> Vec<[f32; 2]> {
        let steps = steps.max(1);
        let mut points = vec![self.start];
        let mut current = self.start;
        for step in &self.steps {
            match *step {
                Step::Line(to) => {
                    points.push(to);
                    current = to;
                }
                Step::Cubic(c1, c2, to) => {
                    for n in 1..=steps {
                        let t = n as f32 / steps as f32;
                        let u = 1.0 - t;
                        let x = u * u * u * current[0] + 3.0 * u * u * t * c1[0] + 3.0 * u * t * t * c2[0] + t * t * t * to[0];
                        let y = u * u * u * current[1] + 3.0 * u * u * t * c1[1] + 3.0 * u * t * t * c2[1] + t * t * t * to[1];
                        points.push([x, y]);
                    }
                    current = to;
                }
            }
        }
        points
    }
}

pub(crate) fn leaves(place: &Place) -> Vec<Outline> {
    brand::LEAFLETS
        .iter()
        .map(|&(angle, factor)| {
            let at = |x: f32, y: f32| place.at(brand::leaf_point(x * factor, y * factor, angle));
            let mut steps = Vec::with_capacity(brand::LEAF_CURVES.len());
            let start = at(0.0, 2.0);
            let mut current = (0.0f32, 2.0f32);
            for curve in brand::LEAF_CURVES {
                let end = (curve[4], curve[5]);
                steps.push(Step::Cubic(at(curve[0], curve[1]), at(curve[2], curve[3]), at(end.0, end.1)));
                current = end;
            }
            let _ = current;
            Outline { start, steps }
        })
        .collect()
}

pub(crate) fn veins(place: &Place) -> Vec<Outline> {
    let mut paths = Vec::new();
    for &(angle, factor) in &brand::LEAFLETS {
        for vein in brand::LEAF_VEINS {
            let from = place.at(brand::leaf_point(vein[0] * factor, vein[1] * factor, angle));
            let to = place.at(brand::leaf_point(vein[2] * factor, vein[3] * factor, angle));
            paths.push(Outline { start: from, steps: vec![Step::Line(to)] });
        }
    }
    paths
}

pub(crate) fn stem(place: &Place) -> Outline {
    let at = |x: f32, y: f32| place.at([64.0 + 0.86 * x, 104.0 + 0.86 * y]);
    Outline {
        start: at(0.0, 0.0),
        steps: vec![Step::Cubic(at(-2.0, 10.0), at(2.0, 18.0), at(0.0, 28.0))],
    }
}

pub(crate) fn leaf_polygons(place: &Place) -> Vec<Vec<[f32; 2]>> {
    leaves(place).iter().map(|outline| outline.points(8)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = Place { x: 10.0, y: 20.0, k: 1.0 };

    #[test]
    fn the_leaf_fan_has_seven_leaflets_inside_its_place() {
        let polygons = leaf_polygons(&HERE);
        assert_eq!(polygons.len(), 7);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for point in polygons.iter().flatten() {
            assert!(point[0] >= HERE.x && point[0] <= HERE.x + brand::GRID, "{point:?}");
            assert!(point[1] >= HERE.y && point[1] <= HERE.y + brand::GRID, "{point:?}");
            x0 = x0.min(point[0]);
            y0 = y0.min(point[1]);
            x1 = x1.max(point[0]);
            y1 = y1.max(point[1]);
        }
        assert!(x1 - x0 > 45.0 && y1 - y0 > 65.0, "{x0} {y0} {x1} {y1}");
        assert_eq!(veins(&HERE).len(), 35);
        let stem = stem(&HERE).points(8);
        assert!(stem.last().unwrap()[1] > y1);
    }
}
