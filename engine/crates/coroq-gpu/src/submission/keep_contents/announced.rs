// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use super::{Candidate, Known, apply, known, subresources};
use crate::host::HostList;
use crate::host::compute_queue::asynchronous;
use crate::submission::barriers::{LAYOUT_UNDEFINED, SYNC_SPLIT, TextureBarrier, compute_side};
use crate::textures::resource::HostTexture;

const TOLD: usize = 12;

struct Moved {
    texture: [u64; 3],
    layout: [u32; 2],
    times: u64,
}

static NOTED: AtomicU64 = AtomicU64::new(0);
static RIGHTED: AtomicU64 = AtomicU64::new(0);
static MOVED: Mutex<Vec<Moved>> = Mutex::new(Vec::new());

fn wanted(asked: Option<&str>) -> bool {
    asked.map(str::trim) != Some("0")
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    asynchronous()
        && *ON.get_or_init(|| {
            let on = wanted(std::env::var("COROQ_ANNOUNCED_LAYOUTS").ok().as_deref());
            tracing::info!(
                on,
                "async compute: a texture that is not in the layout a list of the title announces {} \
                 (COROQ_ANNOUNCED_LAYOUTS: on by default with the compute queue, 0 off)",
                if on { "is taken there ahead of that list" } else { "stays where it is" }
            );
            on
        })
}

#[derive(Debug, PartialEq, Eq)]
enum Announced {
    AtStart(Vec<[u32; 6]>),
    Righted(u32),
    AsStated,
}

fn read(shape: [u32; 3], sub: [u32; 6], layout: u32, stated: &[([u32; 6], u32)]) -> Announced {
    match known(shape, sub, stated) {
        Known::Nothing => Announced::AtStart(vec![sub]),
        Known::In(here) if here == layout || here == LAYOUT_UNDEFINED => Announced::AsStated,
        Known::In(here) => Announced::Righted(here),
        Known::Mixed => Announced::AtStart(
            subresources(shape, sub)
                .into_iter()
                .filter(|&index| !stated.iter().any(|&(earlier, _)| crate::host::range_names(earlier, shape, index)))
                .map(|index| [index, 0, 0, 0, 0, 0])
                .collect(),
        ),
    }
}

pub(crate) fn note(
    list: &HostList,
    textures: &mut [TextureBarrier],
    says: &[(usize, bool)],
    copies: &[Arc<HostTexture>],
    candidates: &[Candidate],
) {
    for i in 0..textures.len().min(says.len()) {
        let copy = &copies[says[i].0];
        let TextureBarrier { sync, sub, layout: [layout, _], .. } = textures[i];
        let [ends, begins] = sync.map(|sync| sync & SYNC_SPLIT != 0);
        let kept = candidates.get(i) == Some(&Candidate::Out);
        if ends || kept || layout == LAYOUT_UNDEFINED || copy.seat().is_some() {
            continue;
        }
        let mut stated = list.stated_of(copy);
        let call = textures[..i].iter().zip(says).filter(|(_, said)| Arc::ptr_eq(&copies[said.0], copy));
        stated.extend(call.map(|(t, _)| (t.sub, t.layout[1])));
        match read(copy.shape(), sub, layout, &stated) {
            Announced::AtStart(ranges) => {
                let layout = compute_side::starts_in(list, layout);
                NOTED.fetch_add(ranges.len() as u64, Relaxed);
                for range in ranges {
                    list.kept_from_start(copy, range, layout, 0);
                }
            }
            Announced::Righted(here) if !begins => {
                RIGHTED.fetch_add(1, Relaxed);
                apply(&mut textures[i], here, false);
            }
            Announced::Righted(_) | Announced::AsStated => {}
        }
    }
}

pub(super) fn moved(copy: &HostTexture, layout: [u32; 2]) {
    if !on() {
        return;
    }
    let desc = unsafe { copy.texture.GetDesc() };
    let texture = [desc.Width, desc.Height.into(), desc.Format.0 as u64];
    let mut moved = MOVED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = moved.iter_mut().find(|m| m.texture == texture && m.layout == layout) {
        known.times += 1;
    } else if moved.len() < TOLD {
        moved.push(Moved { texture, layout, times: 1 });
    }
}

pub(super) fn second() {
    if !on() {
        return;
    }
    let moved = MOVED.lock().unwrap_or_else(PoisonError::into_inner);
    let which: Vec<String> = moved
        .iter()
        .map(|Moved { texture: [width, height, format], layout: [from, to], times }| {
            format!("{width}x{height} f{format} from {from} to {to}: {times}")
        })
        .collect();
    tracing::info!(
        "async compute: layouts the title's lists announce (COROQ_ANNOUNCED_LAYOUTS), since the start: {} ranges first \
         named in a list; {} announced otherwise than an earlier barrier of their list, put right; taken to their layout \
         ahead of a list (the first {TOLD} kinds): {}",
        NOTED.load(Relaxed),
        RIGHTED.load(Relaxed),
        if which.is_empty() { "none".to_owned() } else { which.join(", ") },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::barriers::{LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS, WHOLE};

    const READ: u32 = 1;
    const GRAPHICS_READ: u32 = 19;

    fn one(index: u32) -> [u32; 6] {
        [index, 0, 0, 0, 0, 0]
    }

    #[test]
    fn a_range_is_announced_where_a_list_first_names_it() {
        let shape = [2, 1, 2];
        assert_eq!(read(shape, WHOLE, READ, &[]), Announced::AtStart(vec![WHOLE]));
        assert_eq!(read(shape, one(3), READ, &[(one(1), READ)]), Announced::AtStart(vec![one(3)]));
        let some = [(one(1), LAYOUT_UNORDERED_ACCESS), (one(2), READ)];
        assert_eq!(read(shape, WHOLE, READ, &some), Announced::AtStart(vec![one(0), one(3)]));
    }

    #[test]
    fn a_range_a_list_named_before_is_where_that_barrier_left_it() {
        let shape = [1, 1, 2];
        assert_eq!(read(shape, WHOLE, READ, &[(WHOLE, READ)]), Announced::AsStated);
        assert_eq!(read(shape, WHOLE, GRAPHICS_READ, &[(WHOLE, READ)]), Announced::Righted(READ));
        let later = [(WHOLE, READ), (WHOLE, LAYOUT_COMMON)];
        assert_eq!(read(shape, one(1), READ, &later), Announced::Righted(LAYOUT_COMMON));
        assert_eq!(read(shape, WHOLE, READ, &[(WHOLE, LAYOUT_UNDEFINED)]), Announced::AsStated);
        let apart = [(one(0), READ), (one(1), GRAPHICS_READ)];
        assert_eq!(read(shape, WHOLE, READ, &apart), Announced::AtStart(Vec::new()));
    }

    #[test]
    fn only_a_zero_turns_it_off() {
        assert_eq!([None, Some("1"), Some(" 0 "), Some("0")].map(wanted), [true, true, false, false]);
    }
}
