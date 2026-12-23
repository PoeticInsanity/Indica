// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;
use std::time::Instant;

use super::{Generator, Made, Presenting, make_ahead};
use crate::presentation::upscale::dlss;

fn on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = on(std::env::var("COROQ_FG_UNDER_MENU").ok().as_deref());
        tracing::info!(
            on,
            "DLSS frame generation: turned on in the settings menu, it is made {} (COROQ_FG_UNDER_MENU)",
            if on { "while the menu is open, at once or with the new mode" } else { "once the menu is closed" }
        );
        on
    });
    *ON
}

fn lacking(generator: Generator, there: Option<Generator>, picture: (u32, u32, i32), render: [u32; 2]) -> Option<Made> {
    (generator == Generator::Dlss && there != Some(generator)).then_some(Made { generator, picture, render, flags: 0 })
}

impl Presenting {
    pub(super) fn make_under_the_menu(
        &mut self,
        generator: Generator,
        picture: (u32, u32, i32),
        sent: Option<[u32; 2]>,
        now: Instant,
    ) {
        if !enabled() {
            return;
        }
        self.under_menu = Some(picture);
        if dlss::changing() {
            return;
        }
        let render = sent.or_else(dlss::context_render);
        if let Some(made) = render.and_then(|render| self.lacks(generator, render))
            && self.refused != Some(made)
            && self.ready_for(made, now)
        {
            make_ahead(made);
        }
    }

    pub(super) fn lacks(&self, generator: Generator, render: [u32; 2]) -> Option<Made> {
        lacking(generator, self.feature.as_ref().map(|f| f.made_for.generator), self.under_menu?, render)
    }
}

#[test]
fn a_generation_turned_on_in_the_menu_is_made_for_the_pictures_that_come_after_it() {
    let (picture, render) = ((2560, 1440, 28), [1712, 960]);
    let made = Made { generator: Generator::Dlss, picture, render, flags: 0 };
    assert_eq!(lacking(Generator::Dlss, None, picture, render), Some(made));
    let beside = |running| lacking(Generator::Dlss, Some(running), picture, render);
    assert_eq!(beside(Generator::Fsr), Some(made), "the one that runs is AMD's");
    assert_eq!(beside(Generator::Dlss), None, "it is there");
    for other in [Generator::Fsr, Generator::Xess] {
        assert_eq!(lacking(other, None, picture, render), None, "it goes on under the menu");
    }
}

#[test]
fn only_a_zero_leaves_it_for_when_the_menu_closes() {
    assert!([None, Some("1"), Some("")].into_iter().all(on));
    assert!(!on(Some("0")) && !on(Some(" 0 ")));
}
