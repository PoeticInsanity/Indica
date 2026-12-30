// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Image, Patch, Seen, Why};

pub(super) const BLOCK: u32 = 135;
pub(super) const LENGTH: usize = 0x60;
const LEN: usize = 4;

pub(super) fn patches(image: &Image<'_>, seen: &Seen, ahead: f32, since: f32, out: &mut Vec<Patch>) -> Result<bool, Why> {
    let blocks = seen.constants.iter().filter(|(name, block, _)| *name == BLOCK && block.len as usize >= LENGTH + LEN);
    let asked: Vec<(u64, usize)> = blocks.map(|(_, block, _)| (block.at + LENGTH as u64, LEN)).collect();
    if asked.is_empty() || ahead <= 0.0 {
        return Ok(false);
    }
    let mut bytes = vec![0; LEN * asked.len()];
    if !(image.read_all)(&asked, &mut bytes) {
        return Err(Why::Unread);
    }
    for (&(at, _), was) in asked.iter().zip(bytes.as_chunks::<LEN>().0) {
        let now = f32::from_le_bytes(*was) * (ahead / (since + ahead));
        out.push(Patch { at, was: was.into(), now: now.to_le_bytes().into() });
    }
    Ok(true)
}
