// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const EVERY: Duration = Duration::from_secs(60);
pub(super) const MOST_SAID: u32 = 1;

struct Once {
    images: u64,
    images_told: u64,
    read: u64,
    spent: Duration,
    told_at: Option<Instant>,
    last: Read,
}

static ONCE: Mutex<Once> = Mutex::new(Once {
    images: 0,
    images_told: 0,
    read: 0,
    spent: Duration::ZERO,
    told_at: None,
    last: Read { air: (0, None), lights: (0, None), eye: (0, None), sun: (0, None) },
});

fn told<const N: usize, const M: usize>(given: Given<N>, words: [usize; M]) -> String {
    some(given, words).1.map_or_else(|| "not read yet".to_owned(), |values| listed(&values))
}

impl Once {
    fn image(&mut self, open: card::Open, read: Read, now: Instant) -> Vec<String> {
        self.images += 1;
        self.read += u64::from(!open.none());
        let lines = card::image(self.images, read.marks());
        let Read { air, lights, eye, sun } = &mut self.last;
        *air = if read.air.1.is_some() { read.air } else { *air };
        *lights = if read.lights.1.is_some() { read.lights } else { *lights };
        *eye = if read.eye.1.is_some() { read.eye } else { *eye };
        *sun = if read.sun.1.is_some() { read.sun } else { *sun };
        card::opens_again(open, now);
        lines
    }

    fn line(&mut self) -> String {
        let images = self.images - std::mem::replace(&mut self.images_told, self.images);
        let each = std::mem::take(&mut self.spent).as_secs_f64() * 1e6 / images.max(1) as f64;
        let read = std::mem::take(&mut self.read);
        format!(
            "{images} images of the sky since the last line, {} now, {each:.2} us of the processor each, the title's numbers read in {read} \
             of them; the light of the sun and of the moon for it {}; the sun of the sky and its tints {}; the air {}; seen from {}",
            card::hour(),
            told(self.last.lights, LIGHTS),
            told(self.last.sun, SUN),
            told(self.last.air, AIR),
            told(self.last.eye, EYE)
        )
    }
}

pub(super) fn dispatched(list: &HostList, hash: &str, shared: u64, own: u64) {
    let open = card::Open::now();
    if open.none() && hash != LAST || crate::tape::replaying() {
        return;
    }
    let begun = Instant::now();
    if !open.none() {
        looks(list, hash, shared, own, open);
    }
    let mut once = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    if hash != LAST {
        once.spent += begun.elapsed();
        return;
    }
    let mut lines = once.image(open, Read::of(shared, own, open), begun);
    once.spent += begun.elapsed();
    if begun.duration_since(*once.told_at.get_or_insert(begun)) >= EVERY {
        once.told_at = Some(begun);
        lines.push(once.line() + &card::line(MOST_SAID));
    }
    drop(once);
    say(lines);
}

#[cfg(test)]
pub(super) fn line() -> (u64, String) {
    let mut once = ONCE.lock().unwrap_or_else(|e| e.into_inner());
    (once.read, once.line() + &card::line(MOST_SAID))
}
