// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::Write;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use super::{fresh, lock, next_camera, pace};
use crate::host::frame_time::counter;
use crate::presentation::between::Stance;

const SWITCH: &str = "COROQ_SHOWN_CAMERAS";
const NAMES: &str = "image,kind,shown,began,chosen,step_ms,yaw,pitch,x,y,z";

static FILM: LazyLock<Option<Mutex<File>>> = LazyLock::new(opened);
static BETWEEN: Mutex<Option<Shot>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Title,
    KnownAhead,
    KnownLate,
    AsItWent,
    Foreseen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::host) struct Shot {
    image: u32,
    kind: Kind,
    began: i64,
    chosen: i64,
    seconds: f32,
    stance: Stance,
}

fn opened() -> Option<Mutex<File>> {
    let path = std::env::var_os(SWITCH).filter(|path| !path.is_empty())?;
    let written = File::create(&path).and_then(|mut file| {
        writeln!(file, "counter,{}", next_camera::counters_a_second())?;
        writeln!(file, "{NAMES}")?;
        Ok(file)
    });
    match written {
        Ok(file) => {
            tracing::info!(target: "coroq_gpu::host", "the camera of each image shown goes to a file of its own ({SWITCH})");
            Some(Mutex::new(file))
        }
        Err(e) => {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "the camera of each image shown is not written ({SWITCH})");
            None
        }
    }
}

pub(super) fn wanted() -> bool {
    FILM.is_some()
}

impl Shot {
    fn of(image: u32, kind: Kind) -> Option<Shot> {
        let (chosen, stance) = next_camera::chosen(image)?;
        let (began, seconds) = pace::tick(image)?;
        Some(Shot { image, kind, began, chosen, seconds, stance })
    }

    fn row(&self, shown: i64) -> String {
        let Stance { turn, place: [x, y, z] } = self.stance;
        let [east, north, up] = turn.map(|row| -f64::from(row[2]));
        let (yaw, pitch) = (north.atan2(east).to_degrees(), up.clamp(-1.0, 1.0).asin().to_degrees());
        let Shot { image, kind, began, chosen, seconds, .. } = self;
        format!("{image},{},{shown},{began},{chosen},{:.3},{yaw:.5},{pitch:.5},{x:.4},{y:.4},{z:.4}\n", *kind as u8, seconds * 1e3)
    }

    pub(in crate::host) fn at(&self, at: Instant) {
        let Some(film) = &*FILM else { return };
        let (now, counted) = (Instant::now(), counter());
        let ticks = |by: std::time::Duration| (by.as_secs_f64() * next_camera::counters_a_second() as f64) as i64;
        let shown = match at.checked_duration_since(now) {
            Some(to_come) => counted + ticks(to_come),
            None => counted - ticks(now.saturating_duration_since(at)),
        };
        let _ = lock(film).write_all(self.row(shown).as_bytes());
    }
}

pub(super) fn drawn(stance: Stance, kind: Kind) {
    if wanted() {
        let of_the_title = pace::shown().and_then(|image| Shot::of(image, kind));
        let chosen = |shot: &Shot| fresh::hand_between(shot.image).unwrap_or(shot.chosen);
        *lock(&BETWEEN) = of_the_title.map(|shot| Shot { stance, chosen: chosen(&shot), ..shot });
    }
}

pub(in crate::host) fn middle() -> Option<Shot> {
    if wanted() { lock(&BETWEEN).take() } else { None }
}

pub(in crate::host) fn whole() -> Option<Shot> {
    if !wanted() {
        return None;
    }
    let shot = pace::presenting().and_then(|image| Shot::of(image, Kind::Title))?;
    let turned = |laid: fresh::Laid| Shot { stance: shot.stance.turned(laid.by_hand, laid.arm), chosen: laid.at, ..shot };
    Some(fresh::laid(shot.image).map_or(shot, turned))
}

fn given(shot: Option<Shot>) {
    if let Some(shot) = shot {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(target: "coroq_gpu::host", "the cameras kept beside a generator are those of the images given to it, at that time ({SWITCH})");
        });
        shot.at(Instant::now());
    }
}

pub(crate) fn given_to_the_generator() {
    given(whole());
}

pub(crate) fn middle_given_to_the_generator() {
    given(middle());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looking(yaw: f64, pitch: f64) -> [[f32; 3]; 3] {
        let ((sin, cos), (up, flat)) = (yaw.to_radians().sin_cos(), pitch.to_radians().sin_cos());
        let (right, top, back) = ([sin, -cos, 0.0], [-cos * up, -sin * up, flat], [-cos * flat, -sin * flat, -up]);
        [0, 1, 2].map(|n| [right[n], top[n], back[n]].map(|n| n as f32))
    }

    #[test]
    fn a_row_says_when_an_image_was_shown_and_where_its_camera_looked() {
        for (yaw, pitch) in [(0.0, 0.0), (30.0, 0.0), (-120.0, 20.0), (179.0, -45.0)] {
            let stance = Stance { turn: looking(yaw, pitch), place: [1.5, -2.25, 30.0] };
            let shot = Shot { image: 7, kind: Kind::KnownLate, began: 100, chosen: 160, seconds: 0.025, stance };
            let row = shot.row(400);
            let cells: Vec<f64> = row.trim_end().split(',').map(|cell| cell.parse().expect("a number")).collect();
            assert_eq!((cells.len(), row.ends_with('\n')), (NAMES.split(',').count(), true));
            assert_eq!(cells[..6], [7.0, 2.0, 400.0, 100.0, 160.0, 25.0]);
            assert!((cells[6] - yaw).abs() < 1e-3 && (cells[7] - pitch).abs() < 1e-3, "{yaw} {pitch}: {row}");
            assert_eq!(cells[8..], [1.5, -2.25, 30.0]);
        }
    }

    #[test]
    fn nothing_is_kept_unless_the_file_is_asked_for() {
        drawn(Stance { turn: looking(0.0, 0.0), place: [0.0; 3] }, Kind::AsItWent);
        assert_eq!((wanted(), middle(), whole()), (false, None, None));
    }
}
