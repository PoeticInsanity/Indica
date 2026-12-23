// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::D3D12_VIEWPORT;

const MOST_KEPT: u32 = 3;
const SAME_SIZE: u64 = u64::MAX;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FIRST_PICTURE_GUARD").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "upscaler: after a change of mode the picture on screen {} (COROQ_FIRST_PICTURE_GUARD)",
            if on {
                "stays until the title's first one made for its new size"
            } else {
                "makes way for the title's first one, even drawn at the former size"
            }
        );
        on
    })
}

fn goes_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FIRST_PICTURE_GOES_ON").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "upscaler: the first picture after a change of mode, which nobody sees, {} (COROQ_FIRST_PICTURE_GOES_ON: on \
             unless 0)",
            if on { "goes on without the upscaler while its parts are made" } else { "waits for the upscaler's parts" }
        );
        on
    })
}

fn packed([width, height]: [u32; 2]) -> u64 {
    u64::from(width) << 32 | u64::from(height)
}

struct Watch {
    former: AtomicU64,
    next: AtomicU64,
    drawn: AtomicU32,
    kept: AtomicU32,
    drawn_in_kept: AtomicU32,
    unseen: AtomicBool,
}

struct Over {
    former: [u32; 2],
    next: [u32; 2],
    kept: u32,
    drawn_in_kept: u32,
    drawn: u32,
}

impl Watch {
    const fn new() -> Self {
        Self {
            former: AtomicU64::new(0),
            next: AtomicU64::new(0),
            drawn: AtomicU32::new(0),
            kept: AtomicU32::new(0),
            drawn_in_kept: AtomicU32::new(0),
            unseen: AtomicBool::new(false),
        }
    }

    fn begins(&self, former: [u32; 2], next: [u32; 2]) {
        self.next.store(packed(next), Relaxed);
        for count in [&self.drawn, &self.kept, &self.drawn_in_kept] {
            count.store(0, Relaxed);
        }
        self.former.store(if former == next { SAME_SIZE } else { packed(former) }, Relaxed);
        self.unseen.store(true, Relaxed);
    }

    fn upscales_unseen(&self) -> bool {
        self.unseen.load(Relaxed) && self.unseen.swap(false, Relaxed)
    }

    #[inline]
    fn on(&self) -> bool {
        self.former.load(Relaxed) != 0
    }

    #[cold]
    fn draws(&self, viewport: Option<&D3D12_VIEWPORT>, target: impl FnOnce() -> Option<[u32; 2]>) {
        if viewport.is_some_and(|v| packed([v.Width as u32, v.Height as u32]) == self.former.load(Relaxed))
            && target().is_some_and(|size| packed(size) == self.next.load(Relaxed))
        {
            self.drawn.fetch_add(1, Relaxed);
        }
    }

    fn presents(&self) -> Result<(), Over> {
        self.unseen.store(false, Relaxed);
        let (kept, drawn) = (self.kept.load(Relaxed), self.drawn.swap(0, Relaxed));
        if kept < MOST_KEPT && (kept == 0 || drawn != 0) {
            self.kept.store(kept + 1, Relaxed);
            self.drawn_in_kept.fetch_add(drawn, Relaxed);
            return Ok(());
        }
        let sides = |size: u64| [(size >> 32) as u32, size as u32];
        let next = sides(self.next.load(Relaxed));
        let former = match self.former.swap(0, Relaxed) {
            SAME_SIZE => next,
            former => sides(former),
        };
        Err(Over { former, next, kept, drawn_in_kept: self.drawn_in_kept.load(Relaxed), drawn })
    }
}

static WATCH: Watch = Watch::new();

pub(super) fn begins(former: [u32; 2], next: [u32; 2]) {
    if on() {
        WATCH.begins(former, next);
    }
}

pub(super) fn goes_on_unseen() -> bool {
    WATCH.upscales_unseen() && goes_on()
}

#[inline]
pub(crate) fn watching() -> bool {
    WATCH.on()
}

pub(crate) fn draws(viewport: Option<&D3D12_VIEWPORT>, target: impl FnOnce() -> Option<[u32; 2]>) {
    WATCH.draws(viewport, target);
}

pub(crate) fn last_one_stays() -> bool {
    if !WATCH.on() {
        return false;
    }
    let Err(over) = WATCH.presents() else { return true };
    tracing::info!(
        pictures = over.kept,
        draws = over.drawn_in_kept,
        former = format_args!("{}x{}", over.former[0], over.former[1]),
        next = format_args!("{}x{}", over.next[0], over.next[1]),
        drawn_still = over.drawn,
        "upscaler: the picture on screen stayed until the title's first one made for its new size (pictures: those not \
         shown, {MOST_KEPT} at the most; draws: those of them made at the former size into targets of the new one; \
         drawn_still: the same in the first picture shown; COROQ_FIRST_PICTURE_GUARD=0 shows them all)"
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERFORMANCE: [u32; 2] = [1280, 720];
    const QUALITY: [u32; 2] = [1712, 960];
    const NATIVE: [u32; 2] = [2560, 1440];

    fn stays(watch: &Watch, drawn: &[([u32; 2], [u32; 2])]) -> bool {
        for &([width, height], target) in drawn {
            let viewport = D3D12_VIEWPORT { Width: width as f32, Height: height as f32, MaxDepth: 1.0, ..Default::default() };
            watch.draws(Some(&viewport), || Some(target));
        }
        watch.on() && watch.presents().is_ok()
    }

    #[test]
    fn the_picture_on_screen_stays_until_one_is_made_for_the_new_size() {
        let watch = Watch::new();
        assert!(!stays(&watch, &[(NATIVE, NATIVE)]), "no change of mode");

        watch.begins(NATIVE, PERFORMANCE);
        assert!(stays(&watch, &[(NATIVE, PERFORMANCE), (NATIVE, NATIVE)]), "the scene at the former size");
        assert!(stays(&watch, &[(PERFORMANCE, PERFORMANCE), (NATIVE, PERFORMANCE)]), "a second one like it");
        assert!(!stays(&watch, &[(PERFORMANCE, PERFORMANCE), (NATIVE, NATIVE)]), "the interface has the output's size");
        assert!(!watch.on() && !stays(&watch, &[(NATIVE, PERFORMANCE)]), "over until the next change");

        watch.begins(QUALITY, NATIVE);
        assert!(stays(&watch, &[(NATIVE, NATIVE)]), "the first is made of what the title had ready before its reset");
        assert!(!stays(&watch, &[(NATIVE, NATIVE)]));

        watch.begins(QUALITY, QUALITY);
        assert!(stays(&watch, &[(QUALITY, QUALITY)]), "another upscaler at the same size");
        assert!(!stays(&watch, &[(QUALITY, QUALITY)]));
    }

    #[test]
    fn only_the_picture_nobody_sees_goes_on_without_the_upscaler() {
        let watch = Watch::new();
        assert!(!watch.upscales_unseen(), "no change of mode");
        watch.begins(QUALITY, NATIVE);
        assert!(watch.upscales_unseen(), "the first after a change is never shown");
        assert!(!watch.upscales_unseen(), "the second may be recorded before the first is presented");
        watch.begins(NATIVE, QUALITY);
        assert!(stays(&watch, &[]));
        assert!(!watch.upscales_unseen(), "the first asked nothing of the upscaler: the next one is seen");
    }

    #[test]
    fn it_never_stays_for_more_than_a_few_pictures() {
        let watch = Watch::new();
        let shown = |next, drawn: &[_]| {
            watch.begins(QUALITY, next);
            [(); 5].map(|()| !stays(&watch, drawn))
        };
        assert_eq!(shown(NATIVE, &[(QUALITY, NATIVE)]), [false, false, false, true, true], "never drawn at the new size");
        assert_eq!(shown(NATIVE, &[]), [false, true, true, true, true], "nothing drawn any more, as in a pause");
        assert_eq!(shown(QUALITY, &[(QUALITY, QUALITY)]), [false, true, true, true, true], "the size asked for was refused");
        watch.begins(NATIVE, QUALITY);
        assert!(stays(&watch, &[(NATIVE, QUALITY)]), "the next change counts anew");
        let over = watch.presents().err().expect("the second one is right");
        assert_eq!((over.former, over.next, over.kept, over.drawn_in_kept, over.drawn), (NATIVE, QUALITY, 1, 1, 0));
    }
}
