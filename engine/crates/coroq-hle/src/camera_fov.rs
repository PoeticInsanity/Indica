// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use coroq_gpu::presentation::display;

use crate::modules::input::gameinput::{driving, mouse};

pub const FIELDS_OF_VIEW: [u32; 9] = [0, 85, 90, 95, 100, 105, 110, 115, 120];

const TITLE_VERTICAL: f32 = 50.0;
const ZOOM_VERTICAL: f32 = 20.0;
const WIDEST_VERTICAL: f32 = 130.0;
const EASE_SECONDS: f32 = 0.15;

static ON_FOOT: AtomicU32 = AtomicU32::new(0);
static VEHICLE: AtomicU32 = AtomicU32::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);
static CINEMATIC: AtomicBool = AtomicBool::new(false);

pub fn set_hooked() {
    HOOKED.store(true, Ordering::Release);
}

pub fn hooked() -> bool {
    HOOKED.load(Ordering::Acquire)
}

fn offered(degrees: u32) -> u32 {
    if FIELDS_OF_VIEW.contains(&degrees) { degrees } else { 0 }
}

pub fn set_on_foot(degrees: u32) {
    let degrees = offered(degrees);
    if ON_FOOT.swap(degrees, Ordering::AcqRel) != degrees {
        tracing::info!(degrees, "camera: the third-person field of view on foot (0: the game's)");
    }
}

pub fn set_vehicle(degrees: u32) {
    let degrees = offered(degrees);
    if VEHICLE.swap(degrees, Ordering::AcqRel) != degrees {
        tracing::info!(degrees, "camera: the third-person field of view in a vehicle (0: the game's)");
    }
}

pub fn on_foot_setting() -> u32 {
    ON_FOOT.load(Ordering::Acquire)
}

pub fn vehicle_setting() -> u32 {
    VEHICLE.load(Ordering::Acquire)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    OnFoot,
    Vehicle,
}

fn factor_of(horizontal: u32) -> f32 {
    if horizontal == 0 {
        return 1.0;
    }
    let wanted = ((horizontal as f32).to_radians() / 2.0).tan() * 9.0 / 16.0;
    (wanted / (TITLE_VERTICAL.to_radians() / 2.0).tan()).max(1.0)
}

fn widened(fov: f32, factor: f32) -> f32 {
    if factor <= 1.0 || !(1.0..WIDEST_VERTICAL).contains(&fov) {
        return fov;
    }
    let weight = ((fov - ZOOM_VERTICAL) / (TITLE_VERTICAL - ZOOM_VERTICAL)).clamp(0.0, 1.0);
    if weight == 0.0 {
        return fov;
    }
    let factor = 1.0 + (factor - 1.0) * weight;
    let wide = 2.0 * ((fov.to_radians() / 2.0).tan() * factor).atan();
    wide.to_degrees().min(WIDEST_VERTICAL)
}

struct Eased {
    view: Option<View>,
    factor: f32,
    at: Option<Instant>,
}

impl Eased {
    fn step(&mut self, view: Option<View>, wanted: f32, seconds: f32) -> f32 {
        let cut = self.view.is_none() || view.is_none();
        self.view = view;
        let part = if cut { 1.0 } else { 1.0 - (-seconds / EASE_SECONDS).exp() };
        self.factor += (wanted - self.factor) * part;
        if (self.factor - wanted).abs() < 0.001 {
            self.factor = wanted;
        }
        self.factor
    }
}

static EASED: Mutex<Eased> = Mutex::new(Eased { view: None, factor: 1.0, at: None });

fn playing() -> bool {
    driving::installed() && !driving::paused_now() && mouse::title::ui_mode() == mouse::UiMode::World
}

fn current_view(held: Option<View>, cinematic: bool) -> Option<View> {
    if crate::first_person::on() || cinematic {
        return None;
    }
    if !playing() {
        return held;
    }
    Some(if driving::seat_now() == driving::Seat::OnFoot { View::OnFoot } else { View::Vehicle })
}

pub(crate) fn cinematic() -> bool {
    CINEMATIC.load(Ordering::Relaxed)
}

fn heightened(fov: f32, output: Option<[u32; 2]>) -> f32 {
    let Some([width, height]) = output.filter(|&size| display::taller(size)) else {
        return fov;
    };
    if !(0.1..170.0).contains(&fov) {
        return fov;
    }
    let factor = height as f32 * 16.0 / (width as f32 * 9.0);
    (2.0 * ((fov.to_radians() / 2.0).tan() * factor).atan()).to_degrees()
}

pub fn adjusted(fov: f32, cinematic: bool) -> f32 {
    heightened(chosen(fov, cinematic), display::title_output())
}

fn chosen(fov: f32, cinematic: bool) -> f32 {
    CINEMATIC.store(cinematic, Ordering::Relaxed);
    if on_foot_setting() == 0 && vehicle_setting() == 0 {
        return fov;
    }
    let mut eased = EASED.lock().unwrap_or_else(PoisonError::into_inner);
    let view = current_view(eased.view, cinematic);
    let wanted = view.map_or(1.0, |v| {
        factor_of(match v {
            View::OnFoot => on_foot_setting(),
            View::Vehicle => vehicle_setting(),
        })
    });
    let now = Instant::now();
    let seconds = eased.at.replace(now).map_or(0.0, |was| now.duration_since(was).as_secs_f32());
    let factor = eased.step(view, wanted, seconds);
    widened(fov, factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn horizontal_at_16_by_9(vertical: f32) -> f32 {
        (2.0 * ((vertical.to_radians() / 2.0).tan() * 16.0 / 9.0).atan()).to_degrees()
    }

    #[test]
    fn the_titles_normal_view_becomes_the_width_chosen() {
        for chosen in [90, 100, 120] {
            let made = widened(TITLE_VERTICAL, factor_of(chosen));
            assert!((horizontal_at_16_by_9(made) - chosen as f32).abs() < 0.01, "{chosen}: {made}");
        }
    }

    #[test]
    fn the_titles_view_is_untouched_by_default_and_never_narrowed() {
        assert_eq!(widened(TITLE_VERTICAL, factor_of(0)), TITLE_VERTICAL);
        assert_eq!(widened(TITLE_VERTICAL, factor_of(60)), TITLE_VERTICAL);
    }

    #[test]
    fn a_taller_output_shows_the_width_of_16_by_9_and_more_above_and_below() {
        let horizontal = |vertical: f32, [w, h]: [u32; 2]| {
            (2.0 * ((vertical.to_radians() / 2.0).tan() * w as f32 / h as f32).atan()).to_degrees()
        };
        for fov in [2.0, 8.0, TITLE_VERTICAL, 75.0, WIDEST_VERTICAL] {
            for size in [[2560, 1600], [1920, 1200], [3456, 2160], [1680, 1050]] {
                let made = heightened(fov, Some(size));
                assert!(made > fov, "{fov} at {size:?}: {made}");
                let seen = horizontal(made, size);
                assert!((seen - horizontal_at_16_by_9(fov)).abs() < 0.01, "{fov} at {size:?}: {seen}");
            }
            for size in [None, Some([2560, 1440]), Some([1920, 1080]), Some([3440, 1440]), Some([5120, 1440])] {
                assert_eq!(heightened(fov, size), fov, "{size:?}");
            }
        }
        for odd in [0.0, -1.0, f32::NAN, 179.0] {
            assert_eq!(heightened(odd, Some([2560, 1600])).to_bits(), odd.to_bits());
        }
    }

    #[test]
    fn a_zoomed_view_is_widened_less_and_a_scope_not_at_all() {
        let factor = factor_of(120);
        assert_eq!(widened(ZOOM_VERTICAL, factor), ZOOM_VERTICAL);
        assert_eq!(widened(8.0, factor), 8.0);
        let aiming = widened(35.0, factor);
        assert!(aiming > 35.0 && aiming < widened(TITLE_VERTICAL, factor));
    }

    #[test]
    fn a_cut_takes_the_factor_at_once_and_a_view_change_eases() {
        let mut eased = Eased { view: None, factor: 1.0, at: None };
        assert_eq!(eased.step(Some(View::OnFoot), 1.5, 0.0), 1.5);
        let next = eased.step(Some(View::Vehicle), 2.0, 0.016);
        assert!(next > 1.5 && next < 2.0);
        assert_eq!(eased.step(None, 1.0, 0.016), 1.0);
    }

    #[test]
    fn only_offered_values_are_kept() {
        assert_eq!(offered(100), 100);
        assert_eq!(offered(97), 0);
        assert_eq!(offered(70), 0);
    }
}
