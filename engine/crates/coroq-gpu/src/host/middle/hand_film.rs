// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write;
use std::sync::{LazyLock, Mutex};

use super::{lock, next_camera};

const SWITCH: &str = "COROQ_SHOWN_HANDS";
const IMAGES: usize = 1 << 15;
const STILL_TOLD: usize = 8;
const COLUMNS: usize = 47;
const INSTANTS_FROM: f64 = 1e6;

static FILM: LazyLock<Option<Mutex<Film>>> = LazyLock::new(opened);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    Read,
    Foreseen,
    Wanted,
    Looked,
    NotTurned,
    Turned,
    Between,
    Drawn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    image: u32,
    cells: [f64; COLUMNS],
}

#[derive(Debug)]
struct Film {
    file: File,
    rows: Vec<Row>,
    most: usize,
    left_out: u32,
}

impl Told {
    const ALL: [Told; 8] =
        [Told::Read, Told::Foreseen, Told::Wanted, Told::Looked, Told::NotTurned, Told::Turned, Told::Between, Told::Drawn];

    const fn columns(self) -> &'static [&'static str] {
        match self {
            Told::Read => &["began", "read", "moved_x", "moved_y"],
            Told::Foreseen => {
                &["foreseen", "last_move", "step_ms", "after_ms", "count_x", "count_y", "so_far_x", "so_far_y", "will_x", "will_y"]
            }
            Told::Wanted => &["wants_left", "wants_right", "wants_up", "wants_down"],
            Told::Looked => &["looked", "looks_left", "looks_right", "looks_up", "looks_down"],
            Told::NotTurned => &["not_turned", "why"],
            Told::Turned => &["left", "stood_ms", "turned", "own_x", "own_y", "hand_x", "hand_y", "by_x", "by_y"],
            Told::Between => {
                &["placed", "between", "goes_x", "goes_y", "went_x", "went_y", "next_x", "next_y", "steps_x", "steps_y"]
            }
            Told::Drawn => &["drawn", "short_by", "held"],
        }
    }

    fn starts_at(self) -> usize {
        Told::ALL.into_iter().take_while(|told| *told != self).map(|told| told.columns().len()).sum()
    }
}

impl Row {
    fn line(&self) -> String {
        let mut line = self.image.to_string();
        for cell in self.cells {
            line.push(',');
            let _ = match cell {
                none if none.is_nan() => Ok(()),
                instant if instant.abs() >= INSTANTS_FROM => write!(line, "{instant:.0}"),
                other => write!(line, "{other:.4}"),
            };
        }
        line.push('\n');
        line
    }
}

fn names() -> String {
    let all = Told::ALL.into_iter().flat_map(|told| told.columns().iter().copied());
    std::iter::once("image").chain(all).collect::<Vec<_>>().join(",")
}

impl Film {
    fn new(file: File, most: usize) -> Film {
        Film { file, rows: Vec::with_capacity(most), most, left_out: 0 }
    }

    fn tells(&mut self, image: u32, told: Told, cells: &[f64]) {
        let known = self.rows.iter().rev().take(STILL_TOLD).position(|row| row.image == image);
        let place = match known {
            Some(back) => self.rows.len() - 1 - back,
            None if self.rows.last().is_some_and(|last| image.wrapping_sub(last.image) as i32 <= 0) => return,
            None if self.rows.len() == self.most => {
                self.left_out += u32::from(told == Told::Read);
                return;
            }
            None => {
                self.rows.push(Row { image, cells: [f64::NAN; COLUMNS] });
                self.rows.len() - 1
            }
        };
        let from = told.starts_at();
        self.rows[place].cells[from..from + cells.len()].copy_from_slice(cells);
    }

    fn is_written(&mut self) -> std::io::Result<Option<(usize, u32)>> {
        if self.rows.is_empty() {
            return Ok(None);
        }
        let images = self.rows.len();
        let lines: String = self.rows.drain(..).map(|row| row.line()).collect();
        self.file.write_all(lines.as_bytes())?;
        Ok(Some((images, std::mem::take(&mut self.left_out))))
    }
}

fn opened() -> Option<Mutex<Film>> {
    let path = std::env::var_os(SWITCH).filter(|path| !path.is_empty())?;
    let made = File::create(&path).and_then(|mut file| {
        writeln!(file, "counter,{}", next_camera::counters_a_second())?;
        writeln!(file, "{}", names())?;
        Ok(file)
    });
    match made {
        Ok(file) => {
            tracing::info!(
                target: "coroq_gpu::host",
                "what the mouse did in each image, how far the title looked for it and when each of it was known are kept in memory \
                 for {IMAGES} images, and go to a file of their own as the game ends ({SWITCH})"
            );
            Some(Mutex::new(Film::new(file, IMAGES)))
        }
        Err(e) => {
            tracing::warn!(target: "coroq_gpu::host", error = %e, "what the mouse did in each image is not written ({SWITCH})");
            None
        }
    }
}

pub(super) fn tells<const N: usize>(image: u32, told: Told, cells: impl FnOnce() -> [f64; N]) {
    if let Some(film) = &*FILM {
        let cells = cells();
        lock(film).tells(image, told, &cells);
    }
}

pub(crate) fn hands_are_written() {
    let Some(film) = &*FILM else { return };
    match lock(film).is_written() {
        Ok(None) => {}
        Ok(Some((images, left_out))) => tracing::info!(
            target: "coroq_gpu::host",
            images,
            left_out,
            "what the mouse did in each image is written ({SWITCH})"
        ),
        Err(e) => tracing::warn!(target: "coroq_gpu::host", error = %e, "what the mouse did in each image is not written ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(name: &str, most: usize) -> (Film, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("coroq-{name}-{}.csv", std::process::id()));
        (Film::new(File::create(&path).expect("a file"), most), path)
    }

    fn written((mut film, path): (Film, std::path::PathBuf)) -> (Option<(usize, u32)>, Vec<String>) {
        let told = film.is_written().expect("written");
        assert_eq!(film.is_written().expect("written"), None, "a second end writes nothing");
        drop(film);
        let lines = std::fs::read_to_string(&path).expect("the file").lines().map(str::to_owned).collect();
        std::fs::remove_file(&path).expect("removed");
        (told, lines)
    }

    #[test]
    fn each_thing_told_of_an_image_has_columns_of_its_own() {
        let names = names();
        let names: Vec<&str> = names.split(',').collect();
        assert_eq!(names.len(), 1 + COLUMNS);
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "{names:?}");
        for told in Told::ALL {
            assert_eq!(names[1 + told.starts_at()], told.columns()[0], "{told:?}");
        }
    }

    #[test]
    fn an_image_has_one_line_whatever_the_order_it_is_told_in() {
        let mut kept = film("hands-order", 8);
        kept.0.tells(7, Told::Read, &[1_000_000.0, 1_000_160.0, 12.0, -3.0]);
        kept.0.tells(8, Told::Read, &[1_000_250.0, 1_000_400.0, 15.0, -3.0]);
        kept.0.tells(7, Told::Drawn, &[1_000_500.0, 3.25, 1.0]);
        kept.0.tells(7, Told::Drawn, &[1_000_600.0, 0.5, 0.0]);
        kept.0.tells(6, Told::Drawn, &[1_000_600.0, 9.0, 0.0]);
        let (told, lines) = written(kept);
        assert_eq!((told, lines.len()), (Some((2, 0)), 2), "one that came before all those kept is not told");
        let cells: Vec<&str> = lines[0].split(',').collect();
        let at = |told: Told| 1 + told.starts_at();
        assert_eq!(cells.len(), 1 + COLUMNS);
        assert_eq!(cells[..5], ["7", "1000000", "1000160", "12.0000", "-3.0000"]);
        assert_eq!(cells[at(Told::Drawn)..], ["1000600", "0.5000", "0.0000"], "the last one told stands");
        assert_eq!(cells[at(Told::Turned)], "", "what was never told stays empty");
        assert!(lines[1].starts_with("8,1000250,1000400,15.0000,"));
    }

    #[test]
    fn a_full_memory_keeps_the_first_images_and_counts_the_others() {
        let mut kept = film("hands-full", 3);
        let room = kept.0.rows.capacity();
        for image in 1..=5 {
            kept.0.tells(image, Told::Read, &[1e6, 1e6, 0.0, 0.0]);
            kept.0.tells(image, Told::Drawn, &[1e6, 0.0, 0.0]);
        }
        assert_eq!(kept.0.rows.capacity(), room, "no memory is asked for while the game goes on");
        let (told, lines) = written(kept);
        assert_eq!((told, lines.len()), (Some((3, 2)), 3));
    }

    #[test]
    fn nothing_is_asked_nor_kept_without_the_switch() {
        tells(1, Told::Drawn, || -> [f64; 3] { panic!("asked without the switch") });
        hands_are_written();
        assert!(FILM.is_none());
    }
}
