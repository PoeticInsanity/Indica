// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Camera, Inputs};
use crate::diag::turns::Turns;
use crate::presentation::between::CameraStep;
use std::array::from_fn;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

static GUARDED: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("COROQ_FG_CAMERA_GUARD")
        .ok()
        .is_none_or(|v| v.trim() != "0")
});

type Matrix = [[f32; 4]; 4];
pub(super) const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub(super) struct Motion {
    pub(super) to_previous: Matrix,
    pub(super) to_current: Matrix,
    pub(super) reset: bool,
}

pub(crate) type M4 = [[f64; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut out = [[0.0; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

pub(crate) fn single(m: &M4) -> [[f32; 4]; 4] {
    m.map(|row| row.map(|v| v as f32))
}

fn placed(axes: [[f64; 3]; 3], at: [f64; 3]) -> [M4; 2] {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let row = |[x, y, z]: [f64; 3], w: f64| [x, y, z, w];
    let to_world = [row(axes[0], 0.0), row(axes[1], 0.0), row(axes[2], 0.0), row(at, 1.0)];
    let from_world = from_fn(|n| if n < 3 { row(axes.map(|axis| axis[n]), 0.0) } else { row(axes.map(|axis| -dot(at, axis)), 1.0) });
    [to_world, from_world]
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct View {
    pub(crate) to_world: M4,
    pub(crate) from_world: M4,
    pub(crate) to_clip: M4,
    pub(crate) from_clip: M4,
    pub(crate) near: f32,
    pub(crate) far: f32,
    pub(crate) fov: f32,
    pub(crate) aspect: f32,
}

pub(crate) fn perspective(near: f64, far: f64, fov: f64, aspect: f64, inverted: bool) -> Option<(M4, M4)> {
    if !(near > 0.0
        && far > near
        && far.is_finite()
        && fov > 0.01
        && fov < 3.1
        && aspect > 0.1
        && aspect < 10.0)
    {
        return None;
    }
    let (sx, sy) = (1.0 / ((fov / 2.0).tan() * aspect), 1.0 / (fov / 2.0).tan());
    let (a, b) = if inverted {
        (near / (far - near), near * far / (far - near))
    } else {
        (far / (near - far), near * far / (near - far))
    };
    let to_clip = [
        [sx, 0.0, 0.0, 0.0],
        [0.0, sy, 0.0, 0.0],
        [0.0, 0.0, a, -1.0],
        [0.0, 0.0, b, 0.0],
    ];
    let from_clip = [
        [1.0 / sx, 0.0, 0.0, 0.0],
        [0.0, 1.0 / sy, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0 / b],
        [0.0, 0.0, -1.0, a / b],
    ];
    to_clip
        .iter()
        .chain(&from_clip)
        .flatten()
        .all(|v| v.is_finite())
        .then_some((to_clip, from_clip))
}

impl View {
    pub(super) fn of(camera: &Camera, inputs: &Inputs) -> Option<View> {
        if *GUARDED
            && (inputs.render.contains(&0)
                || inputs.vectors_size.contains(&0)
                || !inputs
                    .jitter
                    .iter()
                    .chain(&inputs.vectors_scale)
                    .all(|x| x.is_finite()))
        {
            return None;
        }
        Self::project(
            camera,
            inputs.planes,
            inputs.fov,
            inputs.depth_inverted,
            *GUARDED,
        )
    }

    pub(super) fn project(
        camera: &Camera,
        planes: [f32; 2],
        vertical: f32,
        inverted: bool,
        guarded: bool,
    ) -> Option<View> {
        let positive = |v: f32| v.is_finite() && v > 0.0;
        if guarded
            && (!planes.into_iter().all(positive)
                || ![
                    vertical,
                    camera.near,
                    camera.far,
                    camera.fov_degrees,
                    camera.aspect,
                ]
                .into_iter()
                .all(positive))
        {
            return None;
        }
        let m = camera.matrix;
        let axis = |i: usize| [f64::from(m[i][0]), f64::from(m[i][1]), f64::from(m[i][2])];
        let (right, up, back, at) = (axis(0), axis(1), axis(2), axis(3));
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let all = [right, up, back, at];
        if !all.iter().flatten().all(|v| v.is_finite())
            || (guarded && !m.iter().all(|row| row[3].is_finite()))
        {
            return None;
        }
        let unit = |a: [f64; 3]| (dot(a, a) - 1.0).abs() < 0.02;
        let square = |a: [f64; 3], b: [f64; 3]| dot(a, b).abs() < 0.02;
        if !(unit(right)
            && unit(up)
            && unit(back)
            && square(right, up)
            && square(up, back)
            && square(back, right))
        {
            return None;
        }
        let (near, far) = (
            f64::from(camera.near.min(camera.far)),
            f64::from(camera.near.max(camera.far)),
        );
        let fov = f64::from(camera.fov_degrees).to_radians();
        let aspect = f64::from(camera.aspect);
        let (least, most) = (
            f64::from(planes[0].min(planes[1])),
            f64::from(planes[0].max(planes[1])),
        );
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-3 * a.abs().max(b.abs());
        if !(close(near, least) && close(far, most) && close(fov, f64::from(vertical))) {
            return None;
        }
        let (to_clip, from_clip) = perspective(near, far, fov, aspect, inverted)?;
        let [to_world, from_world] = placed([right, up, back], at);
        if guarded
            && ![from_world, to_clip, from_clip]
                .iter()
                .flatten()
                .flatten()
                .all(|&x| (x as f32).is_finite())
        {
            return None;
        }
        Some(View {
            to_world,
            from_world,
            to_clip,
            from_clip,
            near: near as f32,
            far: far as f32,
            fov: fov as f32,
            aspect: aspect as f32,
        })
    }

    pub(crate) fn after(&self, step: &CameraStep) -> View {
        let [right, up, back, at] = self.to_world.map(|[x, y, z, _]| [x, y, z]);
        let turned = |axis: [f64; 3]| step.turned.map(|row| row[0] * axis[0] + row[1] * axis[1] + row[2] * axis[2]);
        let [to_world, from_world] = placed([right, up, back].map(turned), from_fn(|n| at[n] + step.by[n]));
        View { to_world, from_world, ..self.through(step.zoom) }
    }

    fn through(&self, zoom: [f64; 2]) -> View {
        let mut seen = *self;
        if zoom == [1.0; 2] {
            return seen;
        }
        for (n, by) in zoom.into_iter().enumerate() {
            seen.to_clip[n][n] *= by;
            seen.from_clip[n][n] /= by;
        }
        let [across, down] = [0, 1].map(|n| seen.to_clip[n][n]);
        View { fov: (2.0 * down.recip().atan()) as f32, aspect: (down / across) as f32, ..seen }
    }

    pub(super) fn motion(&self, before: Option<View>, reset: bool) -> Option<Motion> {
        self.relative_to(before, reset, *GUARDED)
    }

    fn relative_to(&self, before: Option<View>, reset: bool, guarded: bool) -> Option<Motion> {
        let reset = reset || before.is_none();
        if guarded && reset {
            return Some(Motion {
                to_previous: IDENTITY,
                to_current: IDENTITY,
                reset,
            });
        }
        let before = before.as_ref().unwrap_or(self);
        let to_previous = single(&self.clip_to_clip_of(before));
        let to_current = single(&before.clip_to_clip_of(self));
        if guarded
            && !to_previous
                .iter()
                .chain(&to_current)
                .flatten()
                .all(|v| v.is_finite())
        {
            return None;
        }
        Some(Motion {
            to_previous,
            to_current,
            reset,
        })
    }

    pub(crate) fn clip_to_clip_of(&self, other: &View) -> M4 {
        mul(
            &mul(&mul(&self.from_clip, &self.to_world), &other.from_world),
            &other.to_clip,
        )
    }

    pub(super) fn axes(&self) -> [[f32; 3]; 4] {
        let row = |i: usize, sign: f64| [0, 1, 2].map(|j| (self.to_world[i][j] * sign) as f32);
        [row(0, 1.0), row(1, 1.0), row(2, -1.0), row(3, 1.0)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reset {
    Title,
    FirstFrame,
    InputLayout,
    FrameGap,
    CameraCut,
    FastTurn,
}

impl Reset {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Reset::Title => "title",
            Reset::FirstFrame => "first_frame",
            Reset::InputLayout => "input_layout",
            Reset::FrameGap => "frame_gap",
            Reset::CameraCut => "camera_cut",
            Reset::FastTurn => "fast_turn",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sample {
    generation: u64,
    pub(super) view: View,
    extents: [[u32; 2]; 2],
    depth_inverted: bool,
    vectors_jittered: bool,
    at: Instant,
    usual: Option<Duration>,
}

const FRAME_GAP: Duration = Duration::from_millis(100);
const FRAME_GAP_TIMES: u32 = 3;

fn gap_of(usual: Option<Duration>, interval: Duration) -> bool {
    interval > FRAME_GAP || usual.is_some_and(|step| interval > step * FRAME_GAP_TIMES)
}

pub(super) fn history_gap(usual: &mut Option<Duration>, interval: Duration) -> bool {
    if gap_of(*usual, interval) {
        *usual = None;
        return true;
    }
    if !interval.is_zero() {
        *usual = Some(usual.map_or(interval, |step| (step * 7 + interval) / 8));
    }
    false
}
const CUT_TRACE: f64 = 2.0;
const FAST_TURN_TRACE: f64 = 2.931_851_652_578_136_4;
const CUT_DISTANCE: f64 = 25.0;
const CUT_FOV: f32 = 0.35;

impl Sample {
    pub(super) fn new(inputs: &Inputs, view: View, at: Instant) -> Self {
        Self::of(inputs.copies.id, view, [inputs.render, inputs.vectors_size], inputs.depth_inverted, inputs.vectors_jittered, at)
    }

    fn of(generation: u64, view: View, extents: [[u32; 2]; 2], depth_inverted: bool, vectors_jittered: bool, at: Instant) -> Self {
        Sample { generation, view, extents, depth_inverted, vectors_jittered, at, usual: None }
    }

    pub(super) fn seen_from(self, view: View) -> Self {
        Sample { view, ..self }
    }

    pub(super) fn timed(mut self, previous: Option<Self>) -> Self {
        self.usual = previous.and_then(|old| {
            let mut usual = old.usual;
            (!history_gap(&mut usual, self.at.saturating_duration_since(old.at))).then_some(usual).flatten()
        });
        self
    }

    pub(super) fn reset(self, previous: Option<Self>, title_reset: bool, guard_fast_turn: bool) -> Option<Reset> {
        if title_reset {
            return Some(Reset::Title);
        }
        let Some(old) = previous else {
            return Some(Reset::FirstFrame);
        };
        if self.generation != old.generation
            || self.extents != old.extents
            || self.depth_inverted != old.depth_inverted
            || self.vectors_jittered != old.vectors_jittered
        {
            return Some(Reset::InputLayout);
        }
        if gap_of(old.usual, self.at.saturating_duration_since(old.at)) {
            return Some(Reset::FrameGap);
        }
        let (current, earlier) = (self.view, old.view);
        let distance_squared: f64 = (0..3).map(|i| (current.to_world[3][i] - earlier.to_world[3][i]).powi(2)).sum();
        let rotation_trace: f64 = (0..3)
            .flat_map(|axis| (0..3).map(move |i| current.to_world[axis][i] * earlier.to_world[axis][i]))
            .sum();
        if distance_squared > CUT_DISTANCE * CUT_DISTANCE
            || rotation_trace < CUT_TRACE
            || (current.fov - earlier.fov).abs() > CUT_FOV
        {
            Some(Reset::CameraCut)
        } else if guard_fast_turn && rotation_trace < FAST_TURN_TRACE {
            Some(Reset::FastTurn)
        } else {
            None
        }
    }
}

pub(super) const BREAKS_SWITCH: &str = "COROQ_FG_HISTORY_BREAKS";

static BREAKS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn breaks_on() -> bool {
    static TURNS: Turns = Turns::of(BREAKS_SWITCH);
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var(BREAKS_SWITCH).ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: after a long gap between two images, or a cut of the camera the title does not tell, {} \
             ({BREAKS_SWITCH})",
            if on { "nothing is generated between them" } else { "pictures are generated between them all the same" }
        );
        on
    });
    *ON && TURNS.on()
}

#[derive(Default)]
pub(super) struct History {
    last: Option<Sample>,
}

impl History {
    fn follow(&mut self, sample: Sample) -> Option<Reset> {
        let sample = sample.timed(self.last);
        sample
            .reset(self.last.replace(sample), false, false)
            .filter(|why| matches!(why, Reset::FrameGap | Reset::CameraCut))
    }

    pub(super) fn breaks(&mut self, sample: Sample, anew: bool) -> bool {
        let Some(why) = self.follow(sample) else { return false };
        if anew || !breaks_on() {
            return false;
        }
        BREAKS[usize::from(why == Reset::CameraCut)].fetch_add(1, Relaxed);
        true
    }
}

pub(super) fn breaks_line() {
    let [gaps, cuts] = BREAKS.each_ref().map(|n| n.swap(0, Relaxed));
    if gaps + cuts != 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            gaps,
            cuts,
            "frame generation: long gaps and cuts of the camera since the last line, with nothing generated across them \
             ({BREAKS_SWITCH})"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Camera, CameraStep, History, M4, Reset, Sample, View};
    use std::time::{Duration, Instant};

    fn view(yaw: f32, x: f32, fov: f32) -> View {
        let (sin, cos) = yaw.to_radians().sin_cos();
        let camera = Camera {
            matrix: [[cos, 0.0, -sin, 0.0], [0.0, 1.0, 0.0, 0.0], [sin, 0.0, cos, 0.0], [x, 0.0, 0.0, 1.0]],
            near: 0.2,
            far: 900.0,
            fov_degrees: fov,
            aspect: 16.0 / 9.0,
        };
        View::project(&camera, [0.2, 900.0], fov.to_radians(), true, true).unwrap()
    }

    #[test]
    fn a_view_after_a_step_is_the_one_the_camera_has_there() {
        let (sin, cos) = 5f64.to_radians().sin_cos();
        let turned = [[cos, 0.0, sin], [0.0, 1.0, 0.0], [-sin, 0.0, cos]];
        let step = CameraStep { by: [0.5, 0.0, 0.0], turned, ..CameraStep::NONE };
        let (was, there) = (view(20.0, 40.0, 60.0), view(25.0, 40.5, 60.0));
        let near = |a: M4, b: M4| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-5);
        let after = was.after(&step);
        assert!(near(after.to_world, there.to_world), "{:?} {:?}", after.to_world, there.to_world);
        assert!(near(after.from_world, there.from_world), "{:?} {:?}", after.from_world, there.from_world);
        assert!(near(after.to_clip, there.to_clip) && near(was.after(&CameraStep::NONE).from_world, was.from_world));
        assert!(!near(was.to_world, there.to_world));

        let closer = view(25.0, 40.5, 58.0);
        let zoom = [30.0_f64.to_radians().tan() / 29.0_f64.to_radians().tan(); 2];
        let after = was.after(&CameraStep { zoom, ..step });
        assert!(near(after.to_world, closer.to_world) && near(after.to_clip, closer.to_clip) && near(after.from_clip, closer.from_clip));
        assert!((after.fov - closer.fov).abs() < 1e-6 && (after.aspect - closer.aspect).abs() < 1e-6);
    }

    #[test]
    fn camera_history_tells_cuts_and_fast_turns_from_ordinary_motion() {
        let start = Instant::now();
        let extents = [[1712, 960], [1712, 960]];
        let frame = |yaw, x, fov, after, extents| Sample::of(7, view(yaw, x, fov), extents, true, false, start + after);
        let old = Some(frame(0.0, 0.0, 60.0, Duration::ZERO, extents));
        let dt = Duration::from_millis(32);
        let next = frame(6.0, 0.2, 56.0, dt, extents);
        assert_eq!(next.reset(old, false, true), None);
        assert_eq!(next.reset(old, true, true), Some(Reset::Title));
        assert_eq!(next.reset(None, false, true), Some(Reset::FirstFrame));
        let remade = Sample { generation: 8, ..next };
        for guard in [false, true] {
            assert_eq!(remade.reset(old, false, guard), Some(Reset::InputLayout));
            assert_eq!(remade.reset(Some(remade), false, guard), None);
        }
        let quick = frame(21.0, 0.5, 59.0, dt, extents);
        assert_eq!(quick.reset(old, false, true), Some(Reset::FastTurn));
        assert_eq!(quick.reset(old, false, false), None);
        assert_eq!(frame(75.0, 0.0, 60.0, dt, extents).reset(old, false, true), Some(Reset::CameraCut));
        assert_eq!(frame(0.0, 30.0, 60.0, dt, extents).reset(old, false, false), Some(Reset::CameraCut));
        assert_eq!(frame(0.0, 0.0, 85.0, dt, extents).reset(old, false, false), Some(Reset::CameraCut));
        assert_eq!(frame(0.0, 0.0, 60.0, dt, [[1280, 720]; 2]).reset(old, false, true), Some(Reset::InputLayout));
        let gap = frame(0.0, 0.0, 60.0, Duration::from_secs(1), extents);
        assert_eq!(gap.reset(old, false, false), Some(Reset::FrameGap));
        let hitch = frame(0.0, 0.0, 60.0, Duration::from_millis(101), extents);
        assert_eq!(hitch.reset(old, false, false), Some(Reset::FrameGap));
    }

    #[test]
    fn history_gap_enforces_both_limits_and_recovers() {
        use super::history_gap;
        let ms = Duration::from_millis;
        let mut usual = None;
        assert!(!history_gap(&mut usual, ms(0)));
        assert_eq!(usual, None);
        assert!(!history_gap(&mut usual, ms(16)));
        assert!(!history_gap(&mut usual, ms(48)));
        assert_eq!(usual, Some(ms(20)));
        assert!(history_gap(&mut usual, ms(60) + Duration::from_micros(1)));
        assert_eq!(usual, None);
        assert!(!history_gap(&mut usual, ms(40)));
        assert!(!history_gap(&mut usual, ms(100)));
        assert!(history_gap(&mut usual, ms(100) + Duration::from_micros(1)));
        assert!(history_gap(&mut usual, ms(200)));
        assert!(!history_gap(&mut usual, ms(16)));
        assert_eq!(usual, Some(ms(16)));
    }

    #[test]
    fn a_frame_three_usual_intervals_late_starts_the_history_anew() {
        let start = Instant::now();
        let extents = [[1712, 960], [1712, 960]];
        let at = |ms: u64| Sample::of(7, view(0.0, 0.0, 60.0), extents, true, false, start + Duration::from_millis(ms));
        let mut previous = at(0).timed(None);
        for ms in (16..=160).step_by(16) {
            let next = at(ms).timed(Some(previous));
            assert_eq!(next.reset(Some(previous), false, false), None);
            previous = next;
        }
        let late = at(160 + 60).timed(Some(previous));
        assert_eq!(late.reset(Some(previous), false, false), Some(Reset::FrameGap));
        assert_eq!(late.usual, None);
    }

    #[test]
    fn only_a_gap_or_a_cut_breaks_the_history_and_only_once() {
        let start = Instant::now();
        let sample = |generation, yaw, x, ms| {
            let at = start + Duration::from_millis(ms);
            Sample::of(generation, view(yaw, x, 60.0), [[1712, 960]; 2], true, false, at)
        };
        let mut history = History::default();
        let images = [
            (sample(7, 0.0, 0.0, 0), None),
            (sample(7, 21.0, 0.5, 24), None),
            (sample(8, 21.0, 0.5, 48), None),
            (sample(8, 21.0, 40.0, 72), Some(Reset::CameraCut)),
            (sample(8, 21.0, 40.5, 96), None),
            (sample(8, 21.0, 41.0, 196), Some(Reset::FrameGap)),
            (sample(8, 21.0, 41.5, 220), None),
            (sample(8, 21.0, 42.0, 321), Some(Reset::FrameGap)),
            (sample(8, 21.0, 42.5, 345), None),
        ];
        for (n, (image, expected)) in images.into_iter().enumerate() {
            assert_eq!(history.follow(image), expected, "image {n}");
        }
    }

    #[test]
    fn ordinary_play_never_breaks_the_history() {
        const METRES_PER_SECOND: f32 = 140.0;
        const DEGREES_PER_SECOND: f32 = 500.0;
        for (fps, uneven) in [(12.0, 0.0), (20.0, 0.4), (30.0, 0.6), (60.0, 0.6), (144.0, 0.6)] {
            let (mut history, mut at) = (History::default(), 0.0);
            let start = Instant::now();
            for n in 0..400 {
                let seen = view((at * DEGREES_PER_SECOND) % 360.0, at * METRES_PER_SECOND, 60.0);
                let sample = Sample::of(7, seen, [[1712, 960]; 2], true, false, start + Duration::from_secs_f32(at));
                assert_eq!(history.follow(sample), None, "image {n} at {fps} per second");
                at += (1.0 + if n % 2 == 0 { uneven } else { -uneven }) / fps;
            }
        }
    }

    #[test]
    fn a_break_the_generator_already_starts_anew_for_is_not_told_again() {
        let start = Instant::now();
        let sample = |x, ms| {
            Sample::of(7, view(0.0, x, 60.0), [[1712, 960]; 2], true, false, start + Duration::from_millis(ms))
        };
        let mut history = History::default();
        assert!(!history.breaks(sample(0.0, 0), true));
        assert!(!history.breaks(sample(40.0, 24), true), "the title said so itself");
        assert!(!history.breaks(sample(40.0, 48), false));
    }
}
