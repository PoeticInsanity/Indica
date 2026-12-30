// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use super::input::{Input, now_us};
use super::pose::{Motion, Prediction};

const SWITCH: &str = "COROQ_FRAME_WARP_TRACE";
const HEADER: &str = "shown_us,picture,turned_us,part,image,own_yaw,own_pitch,added_yaw,added_pitch,yaw,pitch,by,even,mouse_x,mouse_y,mouse_age_us,image_age_us,round";

#[derive(Clone, Copy, Debug)]
struct Turned {
    at_us: u64,
    part: f64,
    image: u64,
    own: [f64; 2],
    added: [f64; 2],
    by: &'static str,
    even: bool,
    mouse: [i32; 2],
    mouse_age_us: u64,
    image_age_us: u64,
    round: bool,
}

impl Turned {
    fn line(&self, shown_us: Option<u64>, picture: &str) -> String {
        let shown = shown_us.map_or_else(String::new, |at| at.to_string());
        let ([yaw, pitch], [more_yaw, more_pitch]) = (self.own, self.added);
        format!(
            "{shown},{picture},{},{:.3},{},{yaw:.4},{pitch:.4},{more_yaw:.4},{more_pitch:.4},{:.4},{:.4},{},{},{},{},{},{},{}",
            self.at_us,
            self.part,
            self.image,
            yaw + more_yaw,
            pitch + more_pitch,
            self.by,
            u8::from(self.even),
            self.mouse[0],
            self.mouse[1],
            self.mouse_age_us,
            self.image_age_us,
            u8::from(self.round),
        )
    }
}

static WAITING: Mutex<Option<Turned>> = Mutex::new(None);

fn lines() -> Option<&'static Mutex<Sender<String>>> {
    static LINES: OnceLock<Option<Mutex<Sender<String>>>> = OnceLock::new();
    LINES
        .get_or_init(|| {
            let path = PathBuf::from(std::env::var_os(SWITCH).filter(|v| !v.is_empty())?);
            let (send, receive) = channel();
            let opened = std::fs::File::create(&path).and_then(|mut file| {
                writeln!(file, "{HEADER}")?;
                std::thread::Builder::new().name("coroq-warp-trace".to_owned()).spawn(move || write(file, receive))
            });
            match opened {
                Ok(_) => tracing::info!(
                    path = %path.display(),
                    "frame warp: a line for each picture shown while frames are generated, with where its camera looks and \
                     the turn added to it, in degrees ({SWITCH})"
                ),
                Err(e) => {
                    tracing::warn!(path = %path.display(), error = %e, "frame warp: no file for its trace ({SWITCH})");
                    return None;
                }
            }
            Some(Mutex::new(send))
        })
        .as_ref()
}

fn write(mut file: std::fs::File, lines: Receiver<String>) {
    for line in lines {
        if writeln!(file, "{line}").is_err() {
            return;
        }
    }
}

fn send(to: &Mutex<Sender<String>>, line: String) {
    let _ = to.lock().unwrap_or_else(|e| e.into_inner()).send(line);
}

fn swap(new: Option<Turned>) -> Option<Turned> {
    std::mem::replace(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()), new)
}

pub(super) fn turned(motion: &Motion, now: Input, image: u64, part: f64, inverted: bool, prediction: &Prediction) {
    let Some(to) = lines() else { return };
    let turned = Turned {
        at_us: now.time_us,
        part,
        image,
        own: motion.own_angles(part, inverted),
        added: if prediction.active { [prediction.yaw_deg, prediction.pitch_deg] } else { [0.0; 2] },
        by: if !prediction.active {
            "nothing"
        } else if prediction.used_mouse {
            "mouse"
        } else {
            "stick"
        },
        even: motion.alike,
        mouse: now.mouse,
        mouse_age_us: now.time_us.saturating_sub(now.mouse_us),
        image_age_us: now.time_us.saturating_sub(motion.current.input.time_us),
        round: motion.round.is_some(),
    };
    if let Some(earlier) = swap(Some(turned)) {
        send(to, earlier.line(None, "not said"));
    }
}

pub(crate) fn shown(picture: &str) {
    let Some(to) = lines() else { return };
    let at = now_us();
    let line = swap(None).map_or_else(|| format!("{at},{picture}{}", ",".repeat(16)), |turned| turned.line(Some(at), picture));
    send(to, line);
}

#[cfg(test)]
mod tests {
    use super::super::pose::{Conditioning, Stamp, tests::yaw_view};
    use super::*;
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

    fn input(time_us: u64) -> Input {
        Input { time_us, mouse_us: time_us, gameplay: true, stick: [1.0, 0.0], ..Input::default() }
    }

    fn two_pictures_and_one_untouched() {
        let at = now_us() + 1_000_000;
        let earlier = Stamp { view: yaw_view(0.0), input: input(at) };
        let current = Stamp { view: yaw_view(2.0_f64.to_radians()), input: input(at + 33_333) };
        let motion = Motion::new(earlier, current, &mut [1.0, 0.0], false).alike(true);
        let mut conditioning = Conditioning::default();
        let _ = motion.predict(input(at + 50_000), 0.0, true, [2560, 1440], &mut conditioning, false);
        for (part, late, picture) in [(0.5, 60_000, "generated"), (1.0, 76_000, "title")] {
            let now = input(at + late);
            let prediction = motion.predict(now, part, true, [2560, 1440], &mut conditioning, part == 1.0);
            turned(&motion, now, 7, part, true, &prediction);
            shown(picture);
        }
        shown("title");
    }

    #[test]
    fn each_picture_shown_leaves_a_line_with_its_camera_and_its_turn() {
        if is_the_child() {
            two_pictures_and_one_untouched();
            std::thread::sleep(std::time::Duration::from_millis(200));
            return;
        }
        let path = std::env::temp_dir().join(format!("coroq-warp-trace-{}.csv", std::process::id()));
        let name = "each_picture_shown_leaves_a_line_with_its_camera_and_its_turn";
        let output = a_process_for(module_path!(), name, false).env(SWITCH, &path).output().expect("a process of its own");
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let text = std::fs::read_to_string(&path).expect("the trace");
        std::fs::remove_file(&path).expect("the trace gone");
        let rows: Vec<Vec<&str>> = text.lines().map(|line| line.split(',').collect()).collect();
        assert_eq!(rows.len(), 4, "{text}");
        assert!(rows.iter().all(|row| row.len() == rows[0].len()), "{text}");
        let at = |row: usize, name: &str| rows[row][rows[0].iter().position(|&column| column == name).expect("a column")];
        let angle = |row: usize, name: &str| at(row, name).parse::<f64>().expect("an angle");
        assert_eq!([1, 2, 3].map(|row| at(row, "picture")), ["generated", "title", "title"]);
        assert!((angle(2, "own_yaw") - angle(1, "own_yaw") - 1.0).abs() < 1e-3, "half of the image's two degrees: {text}");
        for row in [1, 2] {
            assert_eq!(["by", "even", "image", "round"].map(|name| at(row, name)), ["stick", "1", "7", "0"]);
            assert!(angle(row, "added_yaw").abs() > 0.0, "{text}");
            assert!((angle(row, "yaw") - angle(row, "own_yaw") - angle(row, "added_yaw")).abs() < 2e-4, "{text}");
        }
        assert!(at(3, "own_yaw").is_empty() && at(3, "shown_us").parse::<u64>().is_ok(), "{text}");
    }
}
