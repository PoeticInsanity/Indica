// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::turns::Turns;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_GENERATED_LENS";

static TOLD: Mutex<Told> = Mutex::new(Told::NONE);

#[derive(Debug, PartialEq)]
struct Told {
    images: u32,
    most: f32,
}

impl Told {
    const NONE: Told = Told { images: 0, most: 0.0 };

    fn said(&self) -> Option<String> {
        let Told { images, most } = self;
        (*images > 0).then(|| {
            format!(
                "it was told the lens of {images} images in the middle drawn while the title's zoom changed, up to {:.2} % from the \
                 title's own",
                100.0 * most
            )
        })
    }
}

fn only_if_on(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(SWITCH);
    *ON.get_or_init(|| {
        let on = only_if_on(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "frame generation: an image in the middle drawn while the title's zoom changes is given to XeSS, FSR and Streamline with \
             {} ({SWITCH}: off unless 1)",
            if on { "its own zoom" } else { "the zoom of the title's image before it" }
        );
        on
    }) && TURNS.on()
}

fn apart(title: &View, here: &View) -> Option<f32> {
    let opening = |view: &View| [view.from_clip[0][0], view.from_clip[1][1]];
    let (was, is) = (opening(title), opening(here));
    (was != is).then(|| [0, 1].map(|n| (is[n] / was[n] - 1.0).abs() as f32).into_iter().fold(0.0, f32::max))
}

pub(super) fn is_another(title: &View, here: &View) -> bool {
    let Some(by) = apart(title, here).filter(|_| on()) else {
        return false;
    };
    let mut told = held(&TOLD);
    (told.images, told.most) = (told.images + 1, told.most.max(by));
    true
}

pub(super) fn fov(title: &View, here: &View, given: f32) -> f32 {
    if is_another(title, here) { here.fov } else { given }
}

fn taken() -> Option<String> {
    std::mem::replace(&mut *held(&TOLD), Told::NONE).said()
}

pub(super) fn line() {
    if let Some(said) = taken() {
        tracing::info!(target: "coroq_gpu::host", "frame generation: {said} ({SWITCH})");
    }
}

#[cfg(test)]
pub(super) fn taken_for_test() -> Option<String> {
    taken()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::between::CameraStep;

    #[test]
    fn a_field_of_view_is_the_title_s_own_until_the_zoom_changes() {
        let camera = Camera { matrix: camera::IDENTITY, near: 0.2, far: 900.0, fov_degrees: 60.0, aspect: 16.0 / 9.0 };
        let title = View::project(&camera, [0.2, 900.0], 60f32.to_radians(), true, true).expect("a view");
        let seen = |by: f64| title.after(&CameraStep { zoom: [by; 2], ..CameraStep::NONE });
        assert_eq!(apart(&title, &seen(1.0)), None);
        assert_eq!(fov(&title, &seen(1.0), 1.25), 1.25, "what the title gave, to the bit");
        let zoomed = seen(1.03);
        assert!(apart(&title, &zoomed).is_some_and(|by| (0.029..0.031).contains(&by)));
        let closer = 2.0 * (30f64.to_radians().tan() / 1.03).atan();
        assert!((f64::from(zoomed.fov) - closer).abs() < 1e-6);
        assert_eq!(fov(&title, &zoomed, 1.25), if on() { zoomed.fov } else { 1.25 }, "as before unless asked");
    }

    #[test]
    fn the_lens_of_the_image_in_the_middle_is_told_only_when_asked() {
        assert!([None, Some(""), Some("0"), Some("auto"), Some("off")].into_iter().all(|value| !only_if_on(value)));
        assert!([Some("1"), Some(" On "), Some("true")].into_iter().all(only_if_on));
        assert_eq!(Told::NONE.said(), None);
        let told = Told { images: 3, most: 0.0213 };
        assert!(told.said().is_some_and(|said| said.contains("lens of 3 images") && said.contains("up to 2.13 %")));
    }
}
