// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle;

const FILM: &str = "COROQ_SHOWN_CAMERAS";
const IMAGES: u32 = 6;
const TURNS_BY: f64 = 10.0;

fn looking(degrees: f64) -> [[f32; 3]; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [[sin, 0.0, -cos], [-cos, 0.0, -sin], [0.0, 1.0, 0.0]].map(|row| row.map(|value| value as f32))
}

fn counter() -> i64 {
    let mut ticks = 0;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut ticks) };
    ticks
}

fn plays() {
    let mut title = generating_with_a_stand_in();
    title.settled();
    for n in 1..=IMAGES {
        middle::title_clock_moved(0.033);
        middle::image_built(n.into());
        let before = counter();
        middle::title_chose_its_camera(looking(TURNS_BY * f64::from(n)), [n as f32, 0.0, 0.0], None);
        let after = counter();
        middle::image_presented(n.into());
        assert!((before..=after).contains(&middle::title_looked_at().expect("a camera")), "picture {n}");
        assert!(title.frame(n, false), "picture {n}");
        title.settled();
    }
    title.ends();
}

#[test]
fn the_camera_of_each_of_the_titles_pictures_is_written_while_frames_are_generated() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "the_camera_of_each_of_the_titles_pictures_is_written_while_frames_are_generated";
    let film = std::env::temp_dir().join(format!("coroq-generated-cameras-{}.csv", std::process::id()));
    let more = [(SOFTWARE, "1"), (FILM, film.to_str().expect("a path"))];
    let (_, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &more);
    let told = std::fs::read_to_string(&film).unwrap_or_default();
    let _ = std::fs::remove_file(&film);
    assert!(ended_well);
    let rows: Vec<Vec<f64>> = told.lines().skip(2).map(|row| row.split(',').map(|cell| cell.parse().expect("a number")).collect()).collect();
    assert_eq!(rows.len(), IMAGES as usize, "{told}");
    for (n, row) in (1..).zip(&rows) {
        let near = (row[6] - TURNS_BY * f64::from(n)).abs() < 1e-3;
        assert!(near && [row[1], row[8]] == [0.0, f64::from(n)] && row[2] >= row[4], "picture {n}: {told}");
    }
}
