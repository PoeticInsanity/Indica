// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};

use coroq_hle::diag::turns::Turns;

use super::card::picture_seen;
use super::lens::{Lens, Margins};
use super::turning::axes;
use super::{Call, Picture, title_has};

const A_JUMP: u8 = 0xE9;

pub(super) struct Given {
    turns: Turns,
    asked: AtomicBool,
    times: [AtomicU64; 4],
    widest: AtomicU32,
}

#[derive(Clone, Copy)]
enum Did {
    Wider,
    AsAnotherPicture,
    WithoutAMargin,
    Refused,
}

pub(super) struct Looks {
    pub(super) own: Lens,
    pub(super) wider: Lens,
    pub(super) picture: Picture,
}

impl Given {
    pub(super) const fn by(switch: &'static str) -> Given {
        Given {
            turns: Turns::of(switch),
            asked: AtomicBool::new(false),
            times: [const { AtomicU64::new(0) }; 4],
            widest: AtomicU32::new(0),
        }
    }

    pub(super) fn is_asked(&self) -> bool {
        self.asked.load(Acquire)
    }

    pub(super) fn is_on(&self) -> bool {
        self.is_asked() && self.turns.on()
    }

    pub(super) fn takes_after(&self, placed: &Result<(), String>) {
        self.asked.store(placed.is_ok(), Release);
    }

    pub(super) fn as_placed(&self, placed: Result<(), String>, does: &str) {
        self.takes_after(&placed);
        let switch = self.turns.switch();
        match placed {
            Ok(()) => tracing::info!("view margin: {does} ({switch}; =0: as before)"),
            Err(why) => tracing::warn!("view margin: {why}: {switch} does nothing"),
        }
    }

    pub(super) unsafe fn looks(&self, view: usize) -> Option<Looks> {
        if !self.is_on() {
            return None;
        }
        let (picture, its_own) = picture_seen(&unsafe { axes(view) });
        if picture.margins == Margins::NONE {
            self.counts(Did::WithoutAMargin);
            return None;
        }
        let Some((own, wider)) = unsafe { Lens::of(view) }.and_then(|own| Some((own, own.wider(picture.margins)?))) else {
            self.counts(Did::Refused);
            return None;
        };
        self.counts(if its_own { Did::Wider } else { Did::AsAnotherPicture });
        let widest = picture.margins.sides().into_iter().fold(0.0, f32::max);
        self.widest.fetch_max(widest.to_bits(), Relaxed);
        Some(Looks { own, wider, picture })
    }

    fn counts(&self, did: Did) {
        self.times[did as usize].fetch_add(1, Relaxed);
    }

    pub(super) fn since_the_last_line(&self) -> Since {
        Since { times: self.times.each_ref().map(|count| count.swap(0, Relaxed)), widest: f32::from_bits(self.widest.swap(0, Relaxed)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Since {
    pub(super) times: [u64; 4],
    pub(super) widest: f32,
}

impl fmt::Display for Since {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Since { times: [own, another, without, refused], widest } = *self;
        write!(
            f,
            "{} times wider, {widest:.1} degrees beyond the picture on the widest side, {another} of them with the margin of another \
             picture; {without} times as the title has it, without a margin; {refused} refused",
            own + another
        )
    }
}

pub(super) unsafe fn place(base: usize, calls: &[(Call, usize)]) -> Result<(), String> {
    let known: Vec<_> = calls.iter().map(|(call, _)| (call.at, &call.bytes[..])).collect();
    unsafe { title_has(base, &known)? };
    for (Call { at, bytes, .. }, ours) in calls {
        let placed = match bytes[0] {
            A_JUMP => unsafe { coroq_loader::jmp_site(base + at, bytes, *ours) },
            _ => unsafe { coroq_loader::call_site(base + at, bytes, *ours) },
        };
        placed.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}
