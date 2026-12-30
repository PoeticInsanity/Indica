// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{Awake, Why, nearly::WAYS};

pub(super) const TOLD_EVERY: Duration = Duration::from_secs(10);
const MOST_NAMED: usize = 4;

pub(super) struct Told {
    since: Instant,
    pictures: u32,
    rested: usize,
    spared: usize,
    pub(super) nearly: [usize; WAYS],
    whys: BTreeMap<&'static str, u32>,
    kinds: BTreeMap<String, u32>,
    fields: BTreeMap<String, u32>,
}

fn named(why: Why) -> &'static str {
    match why {
        Why::New => "new on its map",
        Why::Changed(_) => "changed itself",
        Why::Faces => "seen from another side",
        Why::Kept => "its still part drawn again",
        Why::Awake(Awake::Tree) => "a tree in its light",
        Why::Awake(Awake::Alive(_)) => "a living thing in its light",
        Why::Things => "other things in its light",
        Why::Again => "once more after a change",
        Why::Turn => "its turn",
        Why::First => "it draws for the others",
        Why::Unseen => "not looked at",
    }
}

fn most(of: &BTreeMap<String, u32>, pictures: f64) -> String {
    let mut most: Vec<_> = of.iter().collect();
    most.sort_by_key(|&(_, &count)| std::cmp::Reverse(count));
    let told = |&(name, &count): &(&String, &u32)| format!("{name} {:.2}", f64::from(count) / pictures);
    most.iter().take(MOST_NAMED).map(told).collect::<Vec<_>>().join(", ")
}

impl Told {
    pub(super) fn new(since: Instant) -> Told {
        let [kinds, fields] = [BTreeMap::new(), BTreeMap::new()];
        Told { since, pictures: 0, rested: 0, spared: 0, nearly: [0; WAYS], whys: BTreeMap::new(), kinds, fields }
    }

    pub(super) fn picture(&mut self, rested: usize, spared: usize, drawn: impl Iterator<Item = Why>) {
        self.pictures += 1;
        self.rested += rested;
        self.spared += spared;
        for why in drawn {
            *self.whys.entry(named(why)).or_default() += 1;
            match why {
                Why::Changed(at) => *self.fields.entry(format!("+{at:#x}")).or_default() += 1,
                Why::Awake(Awake::Alive(kind)) => *self.kinds.entry(format!("kind {kind:#x}")).or_default() += 1,
                _ => {}
            }
        }
    }

    pub(super) fn nearly(&mut self, more_would_rest: [usize; WAYS]) {
        self.nearly.iter_mut().zip(more_would_rest).for_each(|(all, more)| *all += more);
    }

    pub(super) fn when_due(&mut self, now: Instant, spent_ns: &AtomicU64) -> Option<String> {
        let passed = now.duration_since(self.since);
        if passed < TOLD_EVERY {
            return None;
        }
        let pictures = f64::from(self.pictures.max(1));
        let drawn: u32 = self.whys.values().sum();
        let mut whys: Vec<_> = self.whys.iter().collect();
        whys.sort_by_key(|&(_, &count)| std::cmp::Reverse(count));
        let whys: Vec<_> = whys.iter().map(|&(why, &count)| format!("{why} {:.2}", f64::from(count) / pictures)).collect();
        let mut line = format!(
            "still lamps: {:.2} shadow maps left as they were and {:.2} drawn a picture, in {} pictures at {:.1} a second; \
             {:.2} lamps a picture kept from going to another map",
            self.rested as f64 / pictures,
            f64::from(drawn) / pictures,
            self.pictures,
            pictures / passed.as_secs_f64(),
            self.spared as f64 / pictures,
        );
        for (what, list) in [
            ("; drawn because", whys.join(", ")),
            ("; living things", most(&self.kinds, pictures)),
            ("; fields that changed", most(&self.fields, pictures)),
        ] {
            if !list.is_empty() {
                line += &format!("{what}: {list}");
            }
        }
        line += &format!("; looking took {:.3} ms a picture", spent_ns.swap(0, Relaxed) as f64 / 1e6 / pictures);
        let [towards, and_the_fade] = self.nearly.map(|more| more as f64 / pictures);
        line += &format!(
            "; {towards:.2} more a picture would have been left but for the words at +0xf0 to +0xff alone, \
             {and_the_fade:.2} but for those and the fade at +0xe0"
        );
        *self = Told::new(now);
        Some(line)
    }
}
