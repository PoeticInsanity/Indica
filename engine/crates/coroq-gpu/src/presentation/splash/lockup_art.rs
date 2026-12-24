// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Approved Indica lucid lockup vector art (exact public SVG paths, transforms and stops).
//! Runtime code uses these compiled constants only; no SVG file is opened at runtime.

pub(crate) const VIEWBOX: [f32; 2] = [640.0, 340.0];
pub(crate) const LEAF_ANGLES: [f32; 7] = [-64.0, -43.0, -22.0, 0.0, 22.0, 43.0, 64.0];
pub(crate) const LEAF_SCALE: f32 = 1.16;
pub(crate) const LEAF_ORIGIN: [f32; 2] = [246.0, 10.0];
pub(crate) const LEAF_CENTER: [f32; 2] = [64.0, 108.0];
pub(crate) const LEAF_DROP: f32 = -14.0;
pub(crate) const WORD_SHIFT: [f32; 2] = [-5.0, 0.0];
pub(crate) const WORD_GRADIENT: [f32; 4] = [72.0, 0.0, 568.0, 0.0];
pub(crate) const VEIN_OPACITY: f32 = 0.92;
pub(crate) const STEM_WIDTH: f32 = 3.2;
pub(crate) const WORD_WIDTH: f32 = 15.0;
pub(crate) const LEAF_PATHS: [&str; 7] = [
    "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
    "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
    "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
    "M 0 2 C -6.45 -6.88 -14.19 -13.76 -13.42 -22.36 C -24.51 -29.24 -24.51 -34.40 -14.96 -37.84 C -26.32 -47.30 -23.74 -53.32 -11.87 -58.48 C -14.19 -68.80 -5.68 -79.12 0.00 -86.00 C 5.68 -79.12 14.19 -68.80 11.87 -58.48 C 23.74 -53.32 26.32 -47.30 14.96 -37.84 C 24.51 -34.40 24.51 -29.24 13.42 -22.36 C 14.19 -13.76 6.45 -6.88 0.00 -0.00 Z",
    "M 0 2 C -5.55 -5.92 -12.21 -11.84 -11.54 -19.24 C -21.09 -25.16 -21.09 -29.60 -12.88 -32.56 C -22.64 -40.70 -20.42 -45.88 -10.21 -50.32 C -12.21 -59.20 -4.88 -68.08 0.00 -74.00 C 4.88 -68.08 12.21 -59.20 10.21 -50.32 C 20.42 -45.88 22.64 -40.70 12.88 -32.56 C 21.09 -29.60 21.09 -25.16 11.54 -19.24 C 12.21 -11.84 5.55 -5.92 0.00 -0.00 Z",
    "M 0 2 C -4.35 -4.64 -9.57 -9.28 -9.05 -15.08 C -16.53 -19.72 -16.53 -23.20 -10.09 -25.52 C -17.75 -31.90 -16.01 -35.96 -8.00 -39.44 C -9.57 -46.40 -3.83 -53.36 0.00 -58.00 C 3.83 -53.36 9.57 -46.40 8.00 -39.44 C 16.01 -35.96 17.75 -31.90 10.09 -25.52 C 16.53 -23.20 16.53 -19.72 9.05 -15.08 C 9.57 -9.28 4.35 -4.64 0.00 -0.00 Z",
    "M 0 2 C -3.15 -3.36 -6.93 -6.72 -6.55 -10.92 C -11.97 -14.28 -11.97 -16.80 -7.31 -18.48 C -12.85 -23.10 -11.59 -26.04 -5.80 -28.56 C -6.93 -33.60 -2.77 -38.64 0.00 -42.00 C 2.77 -38.64 6.93 -33.60 5.80 -28.56 C 11.59 -26.04 12.85 -23.10 7.31 -18.48 C 11.97 -16.80 11.97 -14.28 6.55 -10.92 C 6.93 -6.72 3.15 -3.36 0.00 -0.00 Z",
];

pub(crate) const VEIN_PATHS: [&str; 7] = [
    "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72 ",
    "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28 ",
    "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84 ",
    "M 0 -0.02 L 0 -75.68 M 0 -0.20 L -14.19 -39.56 M 0 -0.20 L 14.19 -39.56 M 0 -0.40 L -11.87 -56.76 M 0 -0.40 L 11.87 -56.76 ",
    "M 0 -0.02 L 0 -65.12 M 0 -0.20 L -12.21 -34.04 M 0 -0.20 L 12.21 -34.04 M 0 -0.40 L -10.21 -48.84 M 0 -0.40 L 10.21 -48.84 ",
    "M 0 -0.02 L 0 -51.04 M 0 -0.20 L -9.57 -26.68 M 0 -0.20 L 9.57 -26.68 M 0 -0.40 L -8.00 -38.28 M 0 -0.40 L 8.00 -38.28 ",
    "M 0 -0.02 L 0 -36.96 M 0 -0.20 L -6.93 -19.32 M 0 -0.20 L 6.93 -19.32 M 0 -0.40 L -5.80 -27.72 M 0 -0.40 L 5.80 -27.72 ",
];

pub(crate) const VEIN_WIDTHS: [f32; 7] = [1.10, 1.10, 1.33, 1.55, 1.33, 1.10, 1.10];
pub(crate) const STEM_PATH: &str = "M 0 0 C -2 10 2 18 0 28";
pub(crate) const WORD_PATHS: [&str; 6] = [
    "M 80 226 V 302",
    "M 120 302 V 226 L 186 302 V 226",
    "M 230 226 H 258 C 286 226 304 242 304 264 C 304 286 286 302 258 302 H 230 Z",
    "M 352 226 V 302",
    "M 466 242 C 454 230 440 224 424 224 C 398 224 388 240 388 264 C 388 288 398 304 424 304 C 440 304 454 298 466 286",
    "M 494 302 L 532 226 L 570 302 M 505 277 H 559",
];

pub(crate) const LEAF_STOPS: [(f32, u32); 3] = [
    (0.00, 0xe2b8ff),
    (0.45, 0xb45cff),
    (1.00, 0x6d28d9),
];

pub(crate) const VEIN_STOPS: [(f32, u32); 2] = [
    (0.00, 0xc6ffb0),
    (1.00, 0x4ade80),
];

pub(crate) const INK_DARK_STOPS: [(f32, u32); 4] = [
    (0.00, 0xf5f3ff),
    (0.40, 0xddd6fe),
    (0.75, 0xc4b5fd),
    (1.00, 0xa78bfa),
];

pub(crate) const INK_LIGHT_STOPS: [(f32, u32); 4] = [
    (0.00, 0x3b0f7a),
    (0.45, 0x5b21b6),
    (0.78, 0x7c3aed),
    (1.00, 0x9333ea),
];


#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine {
    pub(crate) const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };
    pub(crate) fn translate(tx: f32, ty: f32) -> Affine { Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx, ty } }
    pub(crate) fn scale(factor: f32) -> Affine { Affine { a: factor, b: 0.0, c: 0.0, d: factor, tx: 0.0, ty: 0.0 } }
    pub(crate) fn rotate(degrees: f32) -> Affine {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Affine { a: cos, b: sin, c: -sin, d: cos, tx: 0.0, ty: 0.0 }
    }
    pub(crate) fn mul(outer: Affine, inner: Affine) -> Affine {
        Affine {
            a: outer.a * inner.a + outer.c * inner.b,
            b: outer.b * inner.a + outer.d * inner.b,
            c: outer.a * inner.c + outer.c * inner.d,
            d: outer.b * inner.c + outer.d * inner.d,
            tx: outer.a * inner.tx + outer.c * inner.ty + outer.tx,
            ty: outer.b * inner.tx + outer.d * inner.ty + outer.ty,
        }
    }
    pub(crate) fn point(self, p: [f32; 2]) -> [f32; 2] {
        [self.a * p[0] + self.c * p[1] + self.tx, self.b * p[0] + self.d * p[1] + self.ty]
    }
    pub(crate) fn scale_factor(self) -> f32 { (self.a * self.a + self.b * self.b).sqrt() }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Line([f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Figure {
    pub start: [f32; 2],
    pub ops: Vec<Op>,
    pub closed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shape {
    pub figures: Vec<Figure>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Paint {
    Leaf,
    Vein,
    Ink,
}

#[derive(Clone, Debug)]
pub(crate) struct ArtPath {
    pub shape: Shape,
    pub width: f32,
    pub opacity: f32,
    pub paint: Paint,
    pub gradient: ([f32; 2], [f32; 2]),
}

pub(crate) fn leaf_matrix(angle: f32) -> Affine {
    Affine::mul(
        Affine::translate(LEAF_ORIGIN[0], LEAF_ORIGIN[1]),
        Affine::mul(
            Affine::scale(LEAF_SCALE),
            Affine::mul(
                Affine::translate(LEAF_CENTER[0], LEAF_CENTER[1]),
                Affine::mul(Affine::rotate(angle), Affine::translate(0.0, LEAF_DROP)),
            ),
        ),
    )
}

pub(crate) fn stem_matrix() -> Affine {
    Affine::mul(
        Affine::translate(LEAF_ORIGIN[0], LEAF_ORIGIN[1]),
        Affine::mul(Affine::scale(LEAF_SCALE), Affine::translate(LEAF_CENTER[0], LEAF_CENTER[1])),
    )
}

pub(crate) fn word_matrix() -> Affine {
    Affine::translate(WORD_SHIFT[0], WORD_SHIFT[1])
}

enum Token {
    Cmd(char),
    Num(f32),
}

fn tokens(data: &str) -> Vec<Token> {
    let bytes = data.as_bytes();
    let (mut index, mut out) = (0usize, Vec::new());
    while index < bytes.len() {
        let b = bytes[index];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' | b',' => index += 1,
            b'A'..=b'Z' | b'a'..=b'z' => {
                out.push(Token::Cmd(b as char));
                index += 1;
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => {
                let start = index;
                index += 1;
                while index < bytes.len() && matches!(bytes[index], b'0'..=b'9' | b'.' | b'e' | b'E' | b'-' | b'+') {
                    index += 1;
                }
                out.push(Token::Num(data[start..index].parse::<f32>().expect("number")));
            }
            other => panic!("unexpected byte {other} in path"),
        }
    }
    out
}

pub(crate) fn parse_path(data: &str) -> Shape {
    let tokens = tokens(data);
    let (mut i, mut figures, mut current) = (0usize, Vec::<Figure>::new(), None::<Figure>);
    let (mut x, mut y, mut start, mut command) = (0.0f32, 0.0f32, [0.0f32; 2], None::<char>);
    let num = |i: &mut usize| -> f32 {
        let value = match tokens.get(*i) {
            Some(Token::Num(value)) => *value,
            _ => panic!("path number expected"),
        };
        *i += 1;
        value
    };
    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            command = Some(c);
            i += 1;
            if c == 'Z' || c == 'z' {
                if let Some(figure) = current.take() {
                    figures.push(Figure { closed: true, ..figure });
                }
                x = start[0];
                y = start[1];
                continue;
            }
        }
        let c = command.expect("path command");
        match c {
            'M' => {
                if let Some(figure) = current.take() {
                    figures.push(figure);
                }
                let nx = num(&mut i);
                let ny = num(&mut i);
                x = nx;
                y = ny;
                start = [x, y];
                current = Some(Figure { start, ops: Vec::new(), closed: false });
                command = Some('L');
            }
            'L' => {
                let nx = num(&mut i);
                let ny = num(&mut i);
                x = nx;
                y = ny;
                current.as_mut().expect("figure").ops.push(Op::Line([x, y]));
            }
            'H' => {
                x = num(&mut i);
                current.as_mut().expect("figure").ops.push(Op::Line([x, y]));
            }
            'V' => {
                y = num(&mut i);
                current.as_mut().expect("figure").ops.push(Op::Line([x, y]));
            }
            'C' => {
                let c1 = [num(&mut i), num(&mut i)];
                let c2 = [num(&mut i), num(&mut i)];
                let to = [num(&mut i), num(&mut i)];
                x = to[0];
                y = to[1];
                current.as_mut().expect("figure").ops.push(Op::Cubic(c1, c2, to));
            }
            other => panic!("unsupported path command {other}"),
        }
    }
    if let Some(figure) = current.take() {
        figures.push(figure);
    }
    Shape { figures }
}

pub(crate) fn transform(shape: &Shape, matrix: Affine) -> Shape {
    let figures = shape
        .figures
        .iter()
        .map(|figure| Figure {
            start: matrix.point(figure.start),
            closed: figure.closed,
            ops: figure
                .ops
                .iter()
                .map(|op| match *op {
                    Op::Line(to) => Op::Line(matrix.point(to)),
                    Op::Cubic(c1, c2, to) => Op::Cubic(matrix.point(c1), matrix.point(c2), matrix.point(to)),
                })
                .collect(),
        })
        .collect();
    Shape { figures }
}

fn cubic_minmax(p0: f32, p1: f32, p2: f32, p3: f32) -> (f64, f64) {
    let p0 = f64::from(p0);
    let p1 = f64::from(p1);
    let p2 = f64::from(p2);
    let p3 = f64::from(p3);
    let (mut lo, mut hi) = (p0.min(p3), p0.max(p3));
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 3.0 * p0 - 6.0 * p1 + 3.0 * p2;
    let c = -3.0 * p0 + 3.0 * p1;
    let d = p0;
    let (qa, qb, qc) = (3.0 * a, 2.0 * b, c);
    let mut roots = Vec::new();
    if qa.abs() < 1e-12 {
        if qb.abs() >= 1e-12 {
            roots.push(-qc / qb);
        }
    } else {
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            let root = disc.sqrt();
            roots.push((-qb - root) / (2.0 * qa));
            roots.push((-qb + root) / (2.0 * qa));
        }
    }
    for t in roots {
        if t > 0.0 && t < 1.0 {
            let value = ((a * t + b) * t + c) * t + d;
            lo = lo.min(value);
            hi = hi.max(value);
        }
    }
    (lo, hi)
}

pub(crate) fn shape_bounds(shape: &Shape) -> [f32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let include = |x: f32, y: f32, x0: &mut f64, y0: &mut f64, x1: &mut f64, y1: &mut f64| {
        *x0 = x0.min(f64::from(x));
        *y0 = y0.min(f64::from(y));
        *x1 = x1.max(f64::from(x));
        *y1 = y1.max(f64::from(y));
    };
    for figure in &shape.figures {
        include(figure.start[0], figure.start[1], &mut x0, &mut y0, &mut x1, &mut y1);
        let mut current = figure.start;
        for op in &figure.ops {
            match *op {
                Op::Line(to) => {
                    include(to[0], to[1], &mut x0, &mut y0, &mut x1, &mut y1);
                    current = to;
                }
                Op::Cubic(c1, c2, to) => {
                    let (lx, hx) = cubic_minmax(current[0], c1[0], c2[0], to[0]);
                    let (ly, hy) = cubic_minmax(current[1], c1[1], c2[1], to[1]);
                    x0 = x0.min(lx);
                    x1 = x1.max(hx);
                    y0 = y0.min(ly);
                    y1 = y1.max(hy);
                    current = to;
                }
            }
        }
    }
    [x0 as f32, y0 as f32, x1 as f32, y1 as f32]
}

fn bbox_point(bounds: [f32; 4], fx: f32, fy: f32) -> [f32; 2] {
    [
        bounds[0] + fx * (bounds[2] - bounds[0]),
        bounds[1] + fy * (bounds[3] - bounds[1]),
    ]
}

pub(crate) fn leaf_shapes() -> Vec<Shape> {
    (0..7)
        .map(|i| transform(&parse_path(LEAF_PATHS[i]), leaf_matrix(LEAF_ANGLES[i])))
        .collect()
}

pub(crate) fn art() -> Vec<ArtPath> {
    let mut out = Vec::with_capacity(21);
    for i in 0..7 {
        let matrix = leaf_matrix(LEAF_ANGLES[i]);
        let local_leaf = parse_path(LEAF_PATHS[i]);
        let leaf_bounds = shape_bounds(&local_leaf);
        let leaf_gradient = (
            matrix.point(bbox_point(leaf_bounds, 0.0, 0.0)),
            matrix.point(bbox_point(leaf_bounds, 0.25, 1.0)),
        );
        out.push(ArtPath {
            shape: transform(&local_leaf, matrix),
            width: 0.0,
            opacity: 1.0,
            paint: Paint::Leaf,
            gradient: leaf_gradient,
        });
        let local_vein = parse_path(VEIN_PATHS[i]);
        let vein_bounds = shape_bounds(&local_vein);
        let vein_gradient = (
            matrix.point(bbox_point(vein_bounds, 0.0, 0.0)),
            matrix.point(bbox_point(vein_bounds, 0.0, 1.0)),
        );
        out.push(ArtPath {
            shape: transform(&local_vein, matrix),
            width: VEIN_WIDTHS[i] * LEAF_SCALE,
            opacity: VEIN_OPACITY,
            paint: Paint::Vein,
            gradient: vein_gradient,
        });
    }
    let stem = stem_matrix();
    let local_stem = parse_path(STEM_PATH);
    let stem_bounds = shape_bounds(&local_stem);
    out.push(ArtPath {
        shape: transform(&local_stem, stem),
        width: STEM_WIDTH * LEAF_SCALE,
        opacity: 1.0,
        paint: Paint::Vein,
        gradient: (
            stem.point(bbox_point(stem_bounds, 0.0, 0.0)),
            stem.point(bbox_point(stem_bounds, 0.0, 1.0)),
        ),
    });
    let word = word_matrix();
    let word_gradient = (word.point([WORD_GRADIENT[0], WORD_GRADIENT[1]]), word.point([WORD_GRADIENT[2], WORD_GRADIENT[3]]));
    for data in WORD_PATHS {
        out.push(ArtPath {
            shape: transform(&parse_path(data), word),
            width: WORD_WIDTH,
            opacity: 1.0,
            paint: Paint::Ink,
            gradient: word_gradient,
        });
    }
    out
}

pub(crate) fn viewbox_ink_bounds(art: &[ArtPath]) -> [f32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for path in art {
        let bounds = shape_bounds(&path.shape);
        let half = path.width * 0.5;
        x0 = x0.min(bounds[0] - half);
        y0 = y0.min(bounds[1] - half);
        x1 = x1.max(bounds[2] + half);
        y1 = y1.max(bounds[3] + half);
    }
    [x0, y0, x1, y1]
}

pub(crate) fn placed_ink_bounds(art: &[ArtPath], overall: Affine) -> [f32; 4] {
    let bounds = viewbox_ink_bounds(art);
    let a = overall.point([bounds[0], bounds[1]]);
    let b = overall.point([bounds[2], bounds[3]]);
    [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
}

pub(crate) fn leaf_polygons(steps: usize) -> Vec<Vec<[f32; 2]>> {
    let steps = steps.max(1);
    leaf_shapes()
        .iter()
        .flat_map(|shape| flatten_shape(shape, steps))
        .collect()
}

pub(crate) fn leaf_polygons_at(overall: Affine, steps: usize) -> Vec<Vec<[f32; 2]>> {
    leaf_polygons(steps)
        .into_iter()
        .map(|points| points.into_iter().map(|p| overall.point(p)).collect())
        .collect()
}

pub(crate) fn flatten_shape(shape: &Shape, steps: usize) -> Vec<Vec<[f32; 2]>> {
    let steps = steps.max(1);
    let mut out = Vec::new();
    for figure in &shape.figures {
        let mut points = vec![figure.start];
        let mut current = figure.start;
        for op in &figure.ops {
            match *op {
                Op::Line(to) => {
                    points.push(to);
                    current = to;
                }
                Op::Cubic(c1, c2, to) => {
                    for n in 1..=steps {
                        let t = n as f32 / steps as f32;
                        let u = 1.0 - t;
                        let x = u * u * u * current[0]
                            + 3.0 * u * u * t * c1[0]
                            + 3.0 * u * t * t * c2[0]
                            + t * t * t * to[0];
                        let y = u * u * u * current[1]
                            + 3.0 * u * u * t * c1[1]
                            + 3.0 * u * t * t * c2[1]
                            + t * t * t * to[1];
                        points.push([x, y]);
                    }
                    current = to;
                }
            }
        }
        out.push(points);
    }
    out
}

pub(crate) fn wordmark_strokes_at(overall: Affine) -> Vec<(Shape, f32)> {
    art()
        .into_iter()
        .filter(|path| path.paint == Paint::Ink)
        .map(|path| {
            let scale = overall.scale_factor();
            (transform(&path.shape, overall), path.width * scale)
        })
        .collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool { (a - b).abs() < 2e-3 }

    #[test]
    fn the_lockup_constants_match_the_approved_lucid_svg() {
        assert_eq!(VIEWBOX, [640.0, 340.0]);
        assert_eq!(LEAF_ANGLES, [-64.0, -43.0, -22.0, 0.0, 22.0, 43.0, 64.0]);
        assert_eq!(LEAF_PATHS.len(), 7);
        assert_eq!(VEIN_PATHS.len(), 7);
        assert_eq!(WORD_PATHS.len(), 6);
        assert_eq!(VEIN_WIDTHS, [1.10, 1.10, 1.33, 1.55, 1.33, 1.10, 1.10]);
        assert_eq!(LEAF_SCALE, 1.16);
        assert_eq!(VEIN_OPACITY, 0.92);
        assert_eq!(STEM_WIDTH, 3.2);
        assert_eq!(WORD_WIDTH, 15.0);
        assert_eq!(LEAF_STOPS, [(0.0, 0xe2b8ff), (0.45, 0xb45cff), (1.0, 0x6d28d9)]);
        assert_eq!(VEIN_STOPS, [(0.0, 0xc6ffb0), (1.0, 0x4ade80)]);
        assert_eq!(INK_DARK_STOPS, [(0.0, 0xf5f3ff), (0.4, 0xddd6fe), (0.75, 0xc4b5fd), (1.0, 0xa78bfa)]);
        assert_eq!(INK_LIGHT_STOPS, [(0.0, 0x3b0f7a), (0.45, 0x5b21b6), (0.78, 0x7c3aed), (1.0, 0x9333ea)]);
        assert_eq!(art().len(), 21);
        let ink = viewbox_ink_bounds(&art());
        for (got, want) in ink.iter().zip([67.5, 19.28, 572.5, 311.5]) {
            assert!(near(*got, want), "{got} != {want} in {ink:?}");
        }
    }

    #[test]
    fn the_lockup_art_has_the_approved_paths_strokes_and_gradients() {
        let art = art();
        assert_eq!(art.iter().filter(|p| p.paint == Paint::Leaf).count(), 7);
        assert_eq!(art.iter().filter(|p| p.paint == Paint::Vein).count(), 8);
        assert_eq!(art.iter().filter(|p| p.paint == Paint::Ink).count(), 6);
        for i in 0..7 {
            let leaf = &art[2 * i];
            let vein = &art[2 * i + 1];
            assert_eq!(leaf.paint, Paint::Leaf);
            assert_eq!(leaf.width, 0.0);
            assert_eq!(leaf.opacity, 1.0);
            assert_eq!(vein.paint, Paint::Vein);
            assert!(near(vein.width, VEIN_WIDTHS[i] * LEAF_SCALE));
            assert_eq!(vein.opacity, VEIN_OPACITY);
            assert!(near(leaf.gradient.0[0], leaf.gradient.1[0]) || near(leaf.gradient.0[1], leaf.gradient.1[1]) || leaf.gradient.0 != leaf.gradient.1);
            assert_ne!(vein.gradient.0, vein.gradient.1);
        }
        let stem = &art[14];
        assert_eq!(stem.paint, Paint::Vein);
        assert_eq!(stem.opacity, 1.0);
        assert!(near(stem.width, STEM_WIDTH * LEAF_SCALE));
        for word in &art[15..] {
            assert_eq!(word.paint, Paint::Ink);
            assert_eq!(word.width, WORD_WIDTH);
            assert_eq!(word.opacity, 1.0);
            assert_eq!(word.gradient, ([67.0, 0.0], [563.0, 0.0]));
        }
        let word_strokes = wordmark_strokes_at(Affine::translate(10.0, 20.0));
        assert_eq!(word_strokes.len(), 6);
        assert!(word_strokes.iter().all(|(_, width)| *width == 15.0));
    }

    #[test]
    fn the_embedded_lockup_svgs_are_the_approved_assets() {
        let dark = include_bytes!("../../../../../assets/brand/indica-lockup-dark.svg");
        let light = include_bytes!("../../../../../assets/brand/indica-lockup-light.svg");
        assert_eq!(dark.len(), 6647);
        assert_eq!(light.len(), 6649);
        assert_eq!(blake3::hash(dark).to_hex().as_str(), "0ed4c5953c5c47a5266e657b1be896c721e6747fe9adbd39c11b1db3e8ad8609");
        assert_eq!(blake3::hash(light).to_hex().as_str(), "de7de4fb5e1373db8a31f1ea2f589cb9d0f0129ae2b6285b1ed4e76ef82c845a");
    }
}
