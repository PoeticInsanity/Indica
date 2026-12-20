use crate::settings::profile_text::StickSettings;

use super::PadState;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Response {
    sensitivity: f32,
    quadratic: bool,
}

impl Response {
    const PLAIN: Self = Self { sensitivity: 1.0, quadratic: false };

    fn of(percent: u16, quadratic: bool) -> Self {
        Self { sensitivity: f32::from(percent) / 100.0, quadratic }
    }

    fn shape(self, x: f32, y: f32) -> (f32, f32) {
        if self == Self::PLAIN {
            return (x, y);
        }
        let reach = x.hypot(y);
        if reach == 0.0 || !reach.is_finite() {
            return (x, y);
        }
        let pushed = reach.min(1.0);
        let eased = if self.quadratic { pushed * pushed } else { pushed };
        let scale = (eased * self.sensitivity).min(1.0) / pushed;
        (x * scale, y * scale)
    }
}

pub(super) fn shaped(pad: PadState, settings: StickSettings, gameplay: impl FnOnce() -> bool) -> PadState {
    let left = Response::of(settings.left, settings.left_quadratic);
    let right = Response::of(settings.right, settings.right_quadratic);
    with(pad, left, right, gameplay)
}

fn with(mut pad: PadState, left: Response, right: Response, gameplay: impl FnOnce() -> bool) -> PadState {
    if (left, right) == (Response::PLAIN, Response::PLAIN) || !gameplay() {
        return pad;
    }
    (pad.left_x, pad.left_y) = left.shape(pad.left_x, pad.left_y);
    (pad.right_x, pad.right_y) = right.shape(pad.right_x, pad.right_y);
    pad
}

pub(super) fn gameplay() -> bool {
    use super::mouse::{CameraGate, title};
    !coroq_gpu::overlay::menu_visible()
        && super::driving::installed()
        && !super::driving::paused_now()
        && !matches!(title::gate(), CameraGate::Menu | CameraGate::Wheel)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUADRATIC: Response = Response { quadratic: true, ..Response::PLAIN };

    fn strong(sensitivity: f32) -> Response {
        Response { sensitivity, ..Response::PLAIN }
    }

    fn near(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?} {b:?}");
    }

    #[test]
    fn the_defaults_pass_every_reading_through_unchanged() {
        let d = StickSettings::default();
        assert_eq!(Response::of(d.left, d.left_quadratic), Response::PLAIN);
        for (x, y) in [(0.0, 0.0), (0.013, -0.2), (1.0, 1.0), (-0.7071, 0.7072), (f32::NAN, 0.1)] {
            let (a, b) = Response::PLAIN.shape(x, y);
            assert_eq!((a.to_bits(), b.to_bits()), (x.to_bits(), y.to_bits()));
        }
    }

    #[test]
    fn the_quadratic_curve_eases_small_moves_and_keeps_the_full_push() {
        near(QUADRATIC.shape(0.5, 0.0), (0.25, 0.0));
        near(QUADRATIC.shape(0.0, -0.1), (0.0, -0.01));
        near(QUADRATIC.shape(-1.0, 0.0), (-1.0, 0.0));
        near(QUADRATIC.shape(0.9, 0.9), (0.9, 0.9));
        assert_eq!(QUADRATIC.shape(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn sensitivity_scales_the_push_and_stops_at_the_sticks_own_reach() {
        near(strong(0.5).shape(1.0, 0.0), (0.5, 0.0));
        near(strong(1.5).shape(0.4, 0.2), (0.6, 0.3));
        near(strong(2.0).shape(0.8, 0.0), (1.0, 0.0));
        near(strong(2.0).shape(0.9, -0.9), (0.9, -0.9));
        near(Response { sensitivity: 2.0, quadratic: true }.shape(0.5, 0.0), (0.5, 0.0));
    }

    #[test]
    fn every_response_keeps_direction_order_and_range() {
        for quadratic in [false, true] {
            for percent in StickSettings::STEPS {
                let r = Response::of(percent, quadratic);
                for degrees in (0..360).step_by(15) {
                    let (sin, cos) = (degrees as f32).to_radians().sin_cos();
                    let most = 1.0 / sin.abs().max(cos.abs());
                    let mut last = 0.0;
                    for step in 0..=100 {
                        let reach = most * step as f32 / 100.0;
                        let (x, y) = r.shape(cos * reach, sin * reach);
                        assert!(x.abs() <= 1.0001 && y.abs() <= 1.0001, "{r:?} {degrees} {reach}: {x} {y}");
                        assert!((x * sin - y * cos).abs() < 1e-4, "{r:?} turned at {degrees}");
                        let out = x * cos + y * sin;
                        assert!(out + 1e-5 >= last, "{r:?} fell back at {degrees} {reach}");
                        last = out;
                    }
                }
            }
        }
    }

    #[test]
    fn each_stick_has_its_own_response_and_the_rest_of_the_pad_is_left_alone() {
        let pad = PadState {
            buttons: 0x1234,
            left_trigger: 0.3,
            right_trigger: 0.6,
            left_x: 0.5,
            left_y: 0.0,
            right_x: 0.0,
            right_y: 0.5,
        };
        assert_eq!(with(pad, Response::PLAIN, QUADRATIC, || true), PadState { right_y: 0.25, ..pad });
        assert_eq!(with(pad, strong(0.5), Response::PLAIN, || true), PadState { left_x: 0.25, ..pad });
    }

    #[test]
    fn the_titles_menus_get_the_stick_as_it_comes() {
        let pad = PadState { left_y: 1.0, right_x: 0.5, ..Default::default() };
        assert_eq!(with(pad, strong(0.25), QUADRATIC, || false), pad);
        assert_eq!(with(pad, strong(0.25), QUADRATIC, || true), PadState { left_y: 0.25, right_x: 0.25, ..pad });
        with(pad, Response::PLAIN, Response::PLAIN, || unreachable!());
    }
}
