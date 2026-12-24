// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Indica seven-leaflet mark in its 128-unit square, shared by the launch
//! window, the world curtain and the overlay marks.

pub(crate) const GRID: f32 = 128.0;

pub(crate) const LEAFLETS: [(f32, f32); 7] = [
    (-64.0, 42.0 / 86.0),
    (-43.0, 58.0 / 86.0),
    (-22.0, 74.0 / 86.0),
    (0.0, 1.0),
    (22.0, 74.0 / 86.0),
    (43.0, 58.0 / 86.0),
    (64.0, 42.0 / 86.0),
];

pub(crate) const LEAF_CURVES: [[f32; 6]; 8] = [
    [-6.45, -6.88, -14.19, -13.76, -13.42, -22.36],
    [-24.51, -29.24, -24.51, -34.40, -14.96, -37.84],
    [-26.32, -47.30, -23.74, -53.32, -11.87, -58.48],
    [-14.19, -68.80, -5.68, -79.12, 0.0, -86.0],
    [5.68, -79.12, 14.19, -68.80, 11.87, -58.48],
    [23.74, -53.32, 26.32, -47.30, 14.96, -37.84],
    [24.51, -34.40, 24.51, -29.24, 13.42, -22.36],
    [14.19, -13.76, 6.45, -6.88, 0.0, 0.0],
];

pub(crate) const LEAF_VEINS: [[f32; 4]; 5] = [
    [0.0, -0.02, 0.0, -75.68],
    [0.0, -0.20, -14.19, -39.56],
    [0.0, -0.20, 14.19, -39.56],
    [0.0, -0.40, -11.87, -56.76],
    [0.0, -0.40, 11.87, -56.76],
];

pub(crate) fn leaf_point(x: f32, y: f32, angle: f32) -> [f32; 2] {
    let (sin, cos) = angle.to_radians().sin_cos();
    let ly = y - 14.0;
    let rx = x * cos - ly * sin;
    let ry = x * sin + ly * cos;
    [64.0 + 0.86 * rx, 104.0 + 0.86 * ry]
}

/// A closed polygon for each leaflet, in the shared 128-unit square.
pub(crate) fn leaf_polygons(steps: usize) -> Vec<Vec<[f32; 2]>> {
    let steps = steps.max(1);
    let mut polygons = Vec::with_capacity(LEAFLETS.len());
    for (angle, factor) in LEAFLETS {
        let mut points = Vec::with_capacity(LEAF_CURVES.len() * steps + 1);
        points.push(leaf_point(0.0, 2.0 * factor, angle));
        let mut current = (0.0f32, 2.0f32 * factor);
        for curve in LEAF_CURVES {
            let [c1x, c1y, c2x, c2y, ex, ey] = curve.map(|value| value * factor);
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                let u = 1.0 - t;
                let x = u * u * u * current.0 + 3.0 * u * u * t * c1x + 3.0 * u * t * t * c2x + t * t * t * ex;
                let y = u * u * u * current.1 + 3.0 * u * u * t * c1y + 3.0 * u * t * t * c2y + t * t * t * ey;
                points.push(leaf_point(x, y, angle));
            }
            current = (ex, ey);
        }
        polygons.push(points);
    }
    polygons
}

/// The sampled stem below the fan: `M 0 0 C -2 10 2 18 0 28`.
pub(crate) fn stem_points(steps: usize) -> Vec<[f32; 2]> {
    let steps = steps.max(1);
    let (c1, c2, end) = ((-2.0, 10.0), (2.0, 18.0), (0.0, 28.0));
    (0..=steps)
        .map(|step| {
            let t = step as f32 / steps as f32;
            let u = 1.0 - t;
            let x = 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * end.0;
            let y = 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * end.1;
            [64.0 + 0.86 * x, 104.0 + 0.86 * y]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fan_sits_inside_its_128_unit_square_and_the_stem_reaches_below() {
        let polygons = leaf_polygons(8);
        assert_eq!(polygons.len(), 7);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for point in polygons.iter().flatten() {
            assert!(point[0] >= 0.0 && point[0] <= 128.0 && point[1] >= 0.0 && point[1] <= 128.0, "{point:?}");
            x0 = x0.min(point[0]);
            y0 = y0.min(point[1]);
            x1 = x1.max(point[0]);
            y1 = y1.max(point[1]);
        }
        assert!(x1 - x0 > 45.0 && y1 - y0 > 65.0, "{x0} {y0} {x1} {y1}");
        let stem = stem_points(8);
        assert!(stem.last().unwrap()[1] > y1 && stem.last().unwrap()[1] <= 128.0);
    }
}
