// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::Mutex;

use crate::host::deferred::Stored;

const SAID_MOST: usize = 32;
const MOST_LISTS: usize = 4;
const GONE_AFTER: u64 = 600;

static LISTS: Mutex<Lists> = Mutex::new(Lists::NEW);

type Place = (u64, u64);

struct Lists {
    images: u64,
    known: Vec<(Place, u64)>,
}

pub(super) fn stores(stored: &mut Vec<Stored>) -> bool {
    super::lock(&LISTS).refuse(stored)
}

impl Lists {
    const NEW: Lists = Lists { images: 0, known: Vec::new() };

    fn refuse(&mut self, stored: &mut Vec<Stored>) -> bool {
        let marks = self.marks_taken_out(stored);
        is_refused(stored, &marks)
    }

    fn marks_taken_out(&mut self, stored: &mut Vec<Stored>) -> Vec<Stored> {
        self.images += 1;
        let now = self.images;
        self.known.retain(|&(_, last)| now - last <= GONE_AFTER);
        let place_of = |each: &Stored| (each.from, each.to);
        let begun: Vec<Place> = stored.iter().filter(|each| each.begins && each.sized).map(place_of).collect();
        let mut open: Vec<Place> = self.known.iter().map(|&(place, _)| place).filter(|place| !begun.contains(place)).collect();
        let mut marks = Vec::<Stored>::new();
        stored.retain(|each| {
            let place = place_of(each);
            if each.begins {
                if each.sized && !open.contains(&place) {
                    open.push(place);
                }
                return false;
            }
            let marked = each.sized && open.contains(&place);
            if marked && !marks.iter().any(|mark| place_of(mark) == place && mark.once == each.once) {
                marks.push(*each);
            }
            !marked
        });
        begun.into_iter().chain(marks.iter().map(place_of)).for_each(|place| self.saw(place));
        marks
    }

    fn saw(&mut self, place: Place) {
        self.known.retain(|&(known, _)| known != place);
        self.known.push((place, self.images));
        if self.known.len() > MOST_LISTS {
            self.known.remove(0);
        }
    }
}

fn is_refused(stored: &mut [Stored], marks: &[Stored]) -> bool {
    stored.sort_unstable_by_key(|stored| stored.from);
    let sized = || stored.iter().filter(|stored| stored.sized);
    let beside = |mark: &Stored| {
        let other = sized().find(|other| meet(mark, other))?;
        Some(if mark.once { [*mark, *other] } else { [*other, *mark] })
    };
    let refused = in_one_place(sized()).chain(marks.iter().filter_map(beside)).inspect(|&both| said(both)).count() != 0;
    if !refused {
        in_one_place(stored.iter()).take(SAID_MOST).for_each(said);
    }
    refused
}

fn meet(mark: &Stored, other: &Stored) -> bool {
    mark.once != other.once && mark.from < other.to && other.from < mark.to && other.from < other.to
}

fn said([once, again]: [Stored; 2]) {
    static SAID: Mutex<BTreeSet<(u64, u64)>> = Mutex::new(BTreeSet::new());
    let (from, to) = (once.from.max(again.from), once.to.min(again.to));
    let mut said = super::lock(&SAID);
    if said.len() < SAID_MOST && said.insert((from, once.program)) {
        tracing::info!(
            target: "coroq_gpu::host",
            range = format_args!("{from:#x}+{:#x}", to - from),
            once = format_args!("{:016x}", once.program),
            again = format_args!("{:016x}", again.program),
            "the image in the middle: a program that runs again {} (the first {SAID_MOST} places are said; 0: no program, a copy)",
            if once.sized && again.sized {
                "stores where one of the title's image only does"
            } else {
                "is given the same place as one of the title's image only, how much they store is not known, the image is drawn all the same"
            }
        );
    }
}

fn in_one_place<'a>(sorted: impl Iterator<Item = &'a Stored>) -> impl Iterator<Item = [Stored; 2]> {
    let mut furthest: [Option<Stored>; 2] = [None; 2];
    sorted.filter_map(move |&each| {
        let [mine, other] = [usize::from(each.once), usize::from(!each.once)];
        let there = furthest[other].filter(|there| there.to > each.from && each.to > each.from);
        if furthest[mine].is_none_or(|so_far| so_far.to < each.to) {
            furthest[mine] = Some(each);
        }
        there.map(|there| if each.once { [each, there] } else { [there, each] })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(from: u64, to: u64, once: bool) -> Stored {
        Stored { from, to, once, begins: false, sized: true, program: from }
    }

    #[test]
    fn a_place_both_kinds_of_programs_store_in_is_found() {
        let found = |mut stored: Vec<Stored>| {
            stored.sort_unstable_by_key(|stored| stored.from);
            in_one_place(stored.iter()).next().map(|both| both.map(|each| (each.from, each.once)))
        };
        assert_eq!(found(Vec::new()), None);
        assert_eq!(found(vec![at(0, 16, true), at(16, 32, false), at(32, 48, true)]), None);
        assert_eq!(found(vec![at(0, 64, false), at(8, 16, false), at(64, 80, true)]), None);
        assert_eq!(found(vec![at(40, 44, true), at(8, 16, false), at(0, 64, false)]), Some([(40, true), (0, false)]));
        assert_eq!(found(vec![at(16, 32, true), at(0, 17, false)]), Some([(16, true), (0, false)]));
        assert_eq!(found(vec![at(16, 32, false), at(0, 17, true)]), Some([(0, true), (16, false)]));
        assert_eq!(found(vec![at(0, 64, true), at(8, 8, false)]), None);
    }

    fn stores(stored: &mut Vec<Stored>) -> bool {
        let mut lists = Lists::NEW;
        lists.refuse(stored)
    }

    #[test]
    fn a_place_whose_size_is_not_known_refuses_nothing() {
        let unsized_at = |from: u64, once: bool| Stored { sized: false, ..at(from, from + 4, once) };
        assert!(stores(&mut vec![at(0, 16, true), at(8, 12, false)]));
        assert!(!stores(&mut vec![unsized_at(8, true), at(0, 16, false)]));
        assert!(!stores(&mut vec![unsized_at(8, true), unsized_at(8, false)]));
        assert!(stores(&mut vec![unsized_at(8, true), at(0, 10, true), at(9, 20, false)]));
        let all = [at(0, 16, false), unsized_at(8, true), unsized_at(32, false), unsized_at(32, true)];
        let pairs: Vec<_> = in_one_place(all.iter()).map(|both| both.map(|each| each.from)).collect();
        assert_eq!(pairs, [[8, 0], [32, 32]]);
    }

    #[test]
    fn marks_in_a_list_begun_in_the_titles_image_only_refuse_nothing() {
        let begins = |from: u64, to: u64| Stored { begins: true, ..at(from, to, false) };
        let refused = |stored: &[Stored]| stores(&mut stored.to_vec());
        let [once, again] = [at(64, 128, true), at(64, 128, false)];
        assert!(refused(&[once, again]), "nothing begins it");
        assert!(!refused(&[begins(64, 128), once, again]));
        assert!(!refused(&[begins(64, 128), again, once, once, again, at(128, 192, true), at(0, 64, false)]));
        assert!(refused(&[again, begins(64, 128), once]), "stored into before it begins");
        assert!(refused(&[once, begins(64, 128), again]), "stored into before it begins");
        assert!(refused(&[begins(64, 192), once, again]), "another place");
        for other in [at(96, 160, false), at(0, 65, false), at(80, 81, false), at(127, 128, false), at(64, 129, false)] {
            assert!(refused(&[begins(64, 128), once, again, other]), "{other:?} stores what is no mark");
            assert!(refused(&[begins(64, 128), other, again, once]), "{other:?} stores what is no mark");
            assert!(!refused(&[begins(64, 128), again, other]), "none of them runs once");
        }
        assert!(refused(&[begins(64, 128), again, at(80, 81, true)]));
        assert!(refused(&[begins(64, 128), once, again, at(256, 320, true), at(300, 301, false)]), "a place apart");
        let unsized_begins = Stored { sized: false, ..begins(64, 128) };
        assert!(refused(&[unsized_begins, once, again]), "how much it stores is not known");
        assert!(!refused(&[begins(64, 128), begins(0, 64), Stored { sized: false, ..at(64, 68, false) }, once]));
    }

    #[test]
    fn marks_go_on_in_a_list_begun_in_an_image_before() {
        let begins = |from: u64, to: u64| Stored { begins: true, ..at(from, to, false) };
        let marks = |from: u64, to: u64| [at(from, to, true), at(from, to, false)];
        let mut lists = Lists::NEW;
        let mut refused = |stored: &[Stored]| lists.refuse(&mut stored.to_vec());
        assert!(refused(&marks(64, 128)), "nothing ever began it");
        assert!(!refused(&[&[begins(64, 128)][..], &marks(64, 128)].concat()));
        assert!(!refused(&[&[begins(256, 320)][..], &marks(256, 320)].concat()));
        for image in 0..2 * GONE_AFTER {
            let from = [64, 256][image as usize % 2];
            assert!(!refused(&marks(from, from + 64)), "what begins it rests in this image");
        }
        for other in [at(80, 81, false), at(0, 65, false), at(64, 129, true)] {
            assert!(refused(&[&marks(64, 128)[..], &[other]].concat()), "{other:?} stores what is no mark");
        }
        assert!(refused(&[at(64, 128, true), begins(64, 128), at(64, 128, false)]), "stored into before it begins");
        assert!(refused(&marks(64, 192)), "another place");
        assert!(!refused(&marks(256, 320)));
    }

    #[test]
    fn a_list_nobody_marks_any_more_is_forgotten() {
        let begins = |from: u64| Stored { begins: true, ..at(from, from + 64, false) };
        let marks = |from: u64| vec![at(from, from + 64, true), at(from, from + 64, false)];
        for (images, refused) in [(GONE_AFTER - 1, false), (GONE_AFTER, true)] {
            let mut lists = Lists::NEW;
            assert!(!lists.refuse(&mut vec![begins(64)]));
            (0..images).for_each(|_| assert!(!lists.refuse(&mut Vec::new())));
            assert_eq!(lists.refuse(&mut marks(64)), refused, "after {images} images");
        }
        let mut lists = Lists::NEW;
        for from in (0..).step_by(64).take(MOST_LISTS + 1) {
            assert!(!lists.refuse(&mut vec![begins(from)]));
        }
        assert!(lists.refuse(&mut marks(0)), "more lists came than are remembered");
        assert!(!lists.refuse(&mut marks(64)));
    }
}
