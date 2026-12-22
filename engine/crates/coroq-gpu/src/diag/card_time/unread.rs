// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use crate::host::HostList;
use crate::textures::resource::HostTexture;

const TARGET: u32 = 0x4;
const UNORDERED: u32 = 0x8;
const DEPTH_WRITE: u32 = 0x10;
const COPY_DEST: u32 = 0x400;
const RESOLVE_DEST: u32 = 0x1000;
const WRITES: u32 = TARGET | UNORDERED | DEPTH_WRITE | COPY_DEST | RESOLVE_DEST;

const MADE_TO_BE_WRITTEN: u32 = 0x1 | 0x2 | 0x4;

const LISTED: usize = 16;
const WRITERS_LISTED: usize = 4;
const LISTS_A_FRAME: f64 = 0.25;

#[derive(Clone, Debug, Default, PartialEq)]
struct Shape {
    width: u64,
    height: u32,
    slices: u16,
    mips: u16,
    format: i32,
}

impl Shape {
    fn of(texture: &HostTexture) -> Self {
        let d = unsafe { texture.texture.GetDesc() };
        Self { width: d.Width, height: d.Height, slices: d.DepthOrArraySize, mips: d.MipLevels, format: d.Format.0 }
    }

    fn texels(&self) -> u64 {
        self.width * u64::from(self.height) * u64::from(self.slices)
    }
}

#[derive(Default)]
struct Seen {
    shape: Shape,
    wrote: u32,
    read: bool,
    lists: u64,
    writers: BTreeMap<Cow<'static, str>, u64>,
}

impl Seen {
    fn note(&mut self, wanted: u32, writer: Option<Cow<'static, str>>) {
        let wrote = wanted & WRITES;
        self.wrote |= wrote;
        self.read |= wanted & !WRITES != 0;
        if wrote != 0 {
            self.lists += 1;
            *self.writers.entry(writer.unwrap_or(Cow::Borrowed("no pass"))).or_default() += 1;
        }
    }

    fn only_unordered(&self) -> bool {
        self.wrote == UNORDERED
    }

    fn text(&self, frames: f64) -> String {
        let s = &self.shape;
        let ways: Vec<&str> = [
            (TARGET, "target"),
            (DEPTH_WRITE, "depth"),
            (UNORDERED, "unordered"),
            (COPY_DEST, "copied into"),
            (RESOLVE_DEST, "resolved into"),
        ]
        .into_iter()
        .filter_map(|(bit, name)| (self.wrote & bit != 0).then_some(name))
        .collect();
        let mut writers: Vec<_> = self.writers.iter().collect();
        writers.sort_by_key(|&(_, &lists)| std::cmp::Reverse(lists));
        let more = writers.len().saturating_sub(WRITERS_LISTED);
        let writers: Vec<String> =
            writers.iter().take(WRITERS_LISTED).map(|(name, lists)| format!("{:.1} {name}", **lists as f64 / frames)).collect();
        format!(
            "{}x{}x{}, {} mips, format {}, {} < {}{} >",
            s.width,
            s.height,
            s.slices,
            s.mips,
            s.format,
            ways.join(" and "),
            writers.join(" ; "),
            if more == 0 { String::new() } else { format!(" ; {more} more") },
        )
    }
}

static SEEN: Mutex<Option<HashMap<usize, Seen>>> = Mutex::new(None);

#[inline(always)]
pub(crate) fn used(list: &HostList, texture: &Arc<HostTexture>, wanted: u32) {
    if super::read_profile_mode().is_some() && texture.flags() & MADE_TO_BE_WRITTEN != 0 {
        note(list, texture, wanted);
    }
}

#[cold]
fn note(list: &HostList, texture: &Arc<HostTexture>, wanted: u32) {
    let writer = if wanted & WRITES != 0 { super::last_name(list) } else { None };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.get_or_insert_with(Default::default)
        .entry(Arc::as_ptr(texture) as usize)
        .or_insert_with(|| Seen { shape: Shape::of(texture), ..Default::default() })
        .note(wanted, writer);
}

pub(super) fn line(frames: f64) -> String {
    let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    text(seen.into_values(), frames)
}

fn text(seen: impl Iterator<Item = Seen>, frames: f64) -> String {
    let written: Vec<Seen> = seen.filter(|t| t.lists as f64 >= frames * LISTS_A_FRAME).collect();
    let all = written.len();
    let (unordered, unread): (Vec<_>, Vec<_>) = written.into_iter().filter(|t| !t.read).partition(Seen::only_unordered);
    let told = |mut some: Vec<Seen>| {
        some.sort_by_key(|t| std::cmp::Reverse(t.shape.texels()));
        let more = some.len().saturating_sub(LISTED);
        let mut texts: Vec<String> = some.iter().take(LISTED).map(|t| t.text(frames)).collect();
        if more != 0 {
            texts.push(format!("{more} more"));
        }
        if texts.is_empty() { "none".to_owned() } else { texts.join(" | ") }
    };
    format!(
        "{all} written, of them {} never read => {}; {} only open to reads and writes at once, which their own programs may \
         read => {}",
        unread.len(),
        told(unread),
        unordered.len(),
        told(unordered),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER_READ: u32 = 0x40 | 0x80;

    fn seen(width: u64, uses: &[(u32, &'static str)]) -> Seen {
        let shape = Shape { width, height: 10, slices: 1, mips: 1, format: 26 };
        let mut seen = Seen { shape, ..Default::default() };
        uses.iter().for_each(|&(wanted, writer)| seen.note(wanted, Some(Cow::Borrowed(writer))));
        seen
    }

    #[test]
    fn a_target_nothing_reads_is_told_with_what_draws_into_it() {
        let textures = [
            seen(100, &[(TARGET, "draws a"), (SHADER_READ, "")]),
            seen(200, &[(TARGET, "draws b"), (TARGET, "draws b"), (TARGET, "draws c")]),
            seen(300, &[(DEPTH_WRITE, "draws d"), (COPY_DEST, "copies")]),
            seen(400, &[(UNORDERED, "program e")]),
        ];
        assert_eq!(
            text(textures.into_iter(), 1.0),
            "4 written, of them 2 never read => 300x10x1, 1 mips, format 26, depth and copied into < 1.0 copies ; 1.0 draws d > \
             | 200x10x1, 1 mips, format 26, target < 2.0 draws b ; 1.0 draws c >; 1 only open to reads and writes at once, which \
             their own programs may read => 400x10x1, 1 mips, format 26, unordered < 1.0 program e >"
        );
    }

    #[test]
    fn a_texture_written_now_and_then_is_left_out() {
        let now_and_then = || seen(200, &[(TARGET, "draws b")]);
        assert!(text([now_and_then()].into_iter(), 5.0).starts_with("0 written, of them 0 never read => none; 0 only"));
        assert!(text([now_and_then()].into_iter(), 4.0).starts_with("1 written, of them 1 never read => 200x10x1"));
    }

    #[test]
    fn a_depth_texture_tested_behind_its_pass_is_read() {
        const DEPTH_READ: u32 = 0x20;
        assert!(seen(100, &[(DEPTH_WRITE, "draws a"), (DEPTH_READ, "")]).read);
        assert!(!seen(100, &[(DEPTH_WRITE, "draws a")]).read);
    }
}
