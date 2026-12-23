// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plain {
    NotAsked,
    Menu,
    ReadNow,
    Placed,
}

pub fn generation_rect(rect: [u32; 4], own: [u32; 2], buffers: [u32; 2]) -> Option<[i32; 4]> {
    let fits = |start: u32, length: u32, limit: u32| {
        start.checked_add(length).is_some_and(|end| end <= limit)
    };
    let placed = rect[2..] == own[..] && own.iter().all(|&n| n > 0 && n <= i32::MAX as u32);
    (placed && fits(rect[0], rect[2], buffers[0]) && fits(rect[1], rect[3], buffers[1]))
        .then(|| rect.map(|v| v as i32))
}

pub fn hudless_fits(own: [u32; 2], buffers: [u32; 2]) -> bool {
    own == buffers
}

pub fn plan(
    asked: bool,
    title_menu: bool,
    read_now: bool,
    rect: [u32; 4],
    own: [u32; 2],
    buffers: [u32; 2],
) -> Result<[i32; 4], Plain> {
    if !asked {
        return Err(Plain::NotAsked);
    }
    if title_menu {
        return Err(Plain::Menu);
    }
    if read_now {
        return Err(Plain::ReadNow);
    }
    generation_rect(rect, own, buffers).ok_or(Plain::Placed)
}

#[cfg(test)]
mod tests {
    use super::{Plain, plan};

    #[test]
    fn a_frame_is_generated_from_unless_something_says_otherwise() {
        let whole = |asked, title_menu, read_now| plan(asked, title_menu, read_now, [0, 0, 1920, 1080], [1920, 1080], [1920, 1080]);
        assert_eq!(whole(true, false, false), Ok([0, 0, 1920, 1080]));
        assert_eq!(whole(false, false, false), Err(Plain::NotAsked));
        assert_eq!(whole(true, true, false), Err(Plain::Menu));
        assert_eq!(whole(true, false, true), Err(Plain::ReadNow));
        let banded = |rect| plan(true, false, false, rect, [1920, 1080], [1920, 1200]);
        assert_eq!(banded([0, 60, 1920, 1080]), Ok([0, 60, 1920, 1080]));
        assert_eq!(banded([0, 121, 1920, 1080]), Err(Plain::Placed));
        assert_eq!(banded([0, 0, 1920, 1200]), Err(Plain::Placed));
    }
}
