// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::reflex::flip_config::{self, for_test as driver};

const IN_A_ROW: usize = 8;
const COMPOSED_BY_WINDOWS: u32 = 1;
const NOT_ON_THIS_CARD: i32 = -104;

struct Played {
    title: Title,
    n: u32,
}

impl Played {
    fn series(&mut self) -> (Vec<u32>, Vec<bool>) {
        driver::told();
        let spaced = (0..IN_A_ROW).map(|_| {
            self.n += 1;
            assert!(self.title.frame(self.n, false), "picture {}", self.n);
            self.title.settled();
            let presenting = held(&PRESENTING);
            let card = presenting.as_ref().and_then(|p| p.card.as_ref()).expect("a present queue");
            card.spaced == Some(card.frame)
        });
        let spaced = spaced.collect();
        (driver::told(), spaced)
    }

    fn a_picture_of_the_title(&self) -> Vec<u32> {
        driver::told();
        assert!(unsafe { self.title.chain.present() }.is_ok());
        driver::told()
    }
}

fn plays() {
    driver::takes_the_place_of_the_driver();
    let mut played = Played { title: generating_with_a_stand_in(), n: 0 };
    played.series();
    let each = vec![2; IN_A_ROW];

    assert_eq!(played.series(), (each.clone(), vec![true; IN_A_ROW]), "the driver spaces each series");
    assert_eq!(played.a_picture_of_the_title(), [0], "taken back for a picture on its own");
    assert_eq!(played.a_picture_of_the_title(), [], "and only once");

    driver::answers(COMPOSED_BY_WINDOWS, 0);
    assert_eq!(played.series(), (each.clone(), vec![false; IN_A_ROW]), "Windows composes the window");
    driver::answers(0, 0);
    assert_eq!(played.series(), (each, vec![true; IN_A_ROW]), "and no longer");

    driver::answers(0, NOT_ON_THIS_CARD);
    assert_eq!(played.series(), (vec![2, 0], vec![false; IN_A_ROW]), "refused once and for the run");
    driver::answers(0, 0);
    assert_eq!(played.series(), (vec![], vec![false; IN_A_ROW]), "not asked again");
    played.title.ends();
}

#[test]
fn the_driver_is_asked_to_space_each_series_until_it_refuses() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (flip_config::SWITCH, "1")];
    assert!(in_a_process_of_its_own(module_path!(), "the_driver_is_asked_to_space_each_series_until_it_refuses", "0", &more).1);
}
