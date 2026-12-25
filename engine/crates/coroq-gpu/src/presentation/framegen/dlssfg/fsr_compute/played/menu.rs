// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::overlay::{self, menu::Sheet};
use crate::presentation::upscale::{dlss, ngx_for_test as ngx};

const UNDER: &str = "COROQ_FG_UNDER_MENU";
const OTHER: [u32; 2] = [480, 270];
const LOOKED_AT: u32 = 6;

struct Played {
    title: Title,
    n: u32,
}

impl Played {
    fn frame(&mut self) -> bool {
        self.n += 1;
        self.title.frame(self.n, false)
    }

    fn under_the_menu(&mut self) {
        for _ in 0..LOOKED_AT {
            assert!(!self.frame(), "picture {}: generated under the menu", self.n);
        }
    }

    fn menu_closes(&mut self) -> bool {
        overlay::hide();
        let at_once = self.frame();
        until("a generated picture", || self.frame().then_some(()));
        self.title.settled();
        at_once
    }

    fn renders(&mut self, render: [u32; 2]) {
        self.title.landed();
        let guide = |format| texture(&flat(render, format), INPUT_REST).expect("a texture");
        self.title.render = render;
        self.title.copies = copies_for_test(1, [guide(DXGI_FORMAT_R32_FLOAT), guide(DXGI_FORMAT_R16G16_FLOAT)]);
    }
}

fn asked(render: [u32; 2]) -> Made {
    Made::by_dlss((SIZE[0], SIZE[1], FORMAT.0), render)
}

fn begun() -> Option<Made> {
    match &*held(&AHEAD) {
        Some(Ahead::Making(made)) => Some(*made),
        Some(Ahead::Made(feature)) => Some(feature.made_for),
        Some(Ahead::Refused(made, _)) => panic!("{made:?} was refused"),
        Some(Ahead::Cancelled) | None => None,
    }
}

fn ready(render: [u32; 2]) -> bool {
    matches!(&*held(&AHEAD), Some(Ahead::Made(feature)) if feature.made_for == asked(render))
}

fn plays() {
    crate::platform::scheduled_for_test();
    ngx::takes_the_place_of_nvidias();
    let host = card();
    set_camera_source(|| None);
    dlss::ask_upscaler(Some(dlss::DLSS));
    dlss::taken_for_test(dlss::DLSS);
    ask_generator(Some(1));
    prepare().iter().for_each(|line| println!("{line}"));
    assert!(can(Generator::Dlss), "{:?}", offered_by(Generator::Dlss));
    let at_once = std::env::var(UNDER).as_deref() != Ok("0");
    let mut played = Played { title: Title::new(host, SIZE, RENDER), n: 0 };

    overlay::show_menu(Sheet::default());
    ask(1);
    played.under_the_menu();
    assert_eq!(begun(), at_once.then(|| asked(RENDER)), "turned on in the menu");
    if at_once {
        until("the feature made under the menu", || ready(RENDER).then_some(()));
    }
    assert_eq!(played.menu_closes(), at_once, "the first picture after the menu");

    overlay::show_menu(Sheet::default());
    ask(0);
    until("frame generation off", || {
        assert!(!played.frame());
        (held(&PRESENTING).is_none() && features_alive() == 0).then_some(())
    });
    dlss::render_thread_hooked();
    dlss::reset_hooked(1);
    ask(1);
    played.under_the_menu();
    assert_eq!(begun(), None, "the title has not taken the new mode yet");
    make_for(OTHER);
    assert_eq!(begun(), at_once.then(|| asked(OTHER)), "in the title's reset");
    if at_once {
        until("the feature made in the reset", || ready(OTHER).then_some(()));
    }
    dlss::reset_hooked(0);
    played.renders(OTHER);
    played.under_the_menu();
    assert_eq!(begun(), at_once.then(|| asked(OTHER)), "the new mode is in use");
    assert_eq!(played.menu_closes(), at_once, "the first picture after the menu, in the new mode");
    played.title.ends();
}

#[test]
fn dlss_turned_on_in_the_menu_generates_from_the_first_picture_after_it() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "dlss_turned_on_in_the_menu_generates_from_the_first_picture_after_it";
    let ended_well = [("1", "1"), ("0", "1"), ("1", "0")].map(|(on, every_mode)| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (UNDER, on), ("COROQ_FG_EVERY_MODE", every_mode)];
        in_a_process_of_its_own(module_path!(), test, "0", &more).1
    });
    assert_eq!(ended_well, [true; 3]);
}
