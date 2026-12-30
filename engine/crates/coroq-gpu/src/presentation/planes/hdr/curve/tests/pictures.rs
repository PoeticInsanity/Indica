// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::time::Duration;

use super::*;

const SWITCH: &str = "COROQ_HDR_PICTURES";

#[test]
fn the_pictures_kept_for_a_trial_are_those_of_each_look() {
    if !is_the_child() {
        let folder = std::env::temp_dir().join(format!("coroq-hdr-pictures-{}", std::process::id()));
        let given = [(SWITCH, folder.to_str().expect("a folder"))];
        in_a_process_with(module_path!(), "the_pictures_kept_for_a_trial_are_those_of_each_look", true, &given);
        return std::fs::remove_dir_all(folder).expect("the folder goes away");
    }
    let folder = PathBuf::from(std::env::var_os(SWITCH).expect("a folder"));
    let mut drawing = Drawing::new(SIZE);
    hdr::on_a_screen_of(270.0);
    hdr::shot_output_pq(true);
    set_drawn_peak(400);
    set_look(Look::Soft);
    prepare_curve();
    assert!(made());
    let before_the_world = drawing.shown(true);
    crate::diag::capture::show_the_scene();
    let shown = [(); 2].map(|()| drawing.shown(true));
    assert!(shown == [(); 2].map(|()| before_the_world.clone()), "keeping the pictures changes the one shown");
    let list = || std::fs::read_to_string(folder.join("pictures.txt")).unwrap_or_default();
    let since = Instant::now();
    while list().lines().count() < 5 {
        assert!(since.elapsed().as_secs() < 30, "not saved: {}", list());
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut alone = |curve| {
        drawing.draw(curve, None);
        drawing.bench.read((&drawing.target, DRAWN), (FORMAT, SIZE))
    };
    let curves = Look::ALL.map(|look| Curve::of(look, 400.0, Some(270.0)));
    let expected = [
        ("plain", None, alone(None)),
        ("original", curves[0], alone(curves[0])),
        ("soft", curves[1], alone(curves[1])),
        ("contrast", curves[2], alone(curves[2])),
        ("shown", curves[1], before_the_world),
    ];
    let list = list();
    assert_eq!(list.lines().count(), 5, "{list}");
    for (line, (name, curve, texels)) in list.lines().zip(expected) {
        let file = format!("01-{name}.rgb10a2");
        assert!(line.starts_with(&format!("{file} 1024 32 ")) && line.ends_with(&format!(" us {curve:?}")), "{line}");
        assert!(std::fs::read(folder.join(&file)).expect("a picture") == texels, "{file}");
    }
    println!("{list}");
}
