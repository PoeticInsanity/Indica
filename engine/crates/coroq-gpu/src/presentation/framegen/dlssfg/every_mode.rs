// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::{Generator, Made};

const SWITCH: &str = "COROQ_FG_EVERY_MODE";
const EVERY_MODE: u32 = 1;

static REFUSED: AtomicBool = AtomicBool::new(false);

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DLSS frame generation (NGX): {} ({SWITCH})",
            if on {
                "made once for the size of the picture, it serves every mode"
            } else {
                "made again for the render size of each mode"
            }
        );
        on
    })
}

pub(crate) fn stays() -> bool {
    on() && !REFUSED.load(Relaxed)
}

impl Made {
    pub(super) fn by_dlss(picture: (u32, u32, i32), render: [u32; 2]) -> Made {
        Self::dlss_of(picture, render, stays())
    }

    fn dlss_of(picture: (u32, u32, i32), render: [u32; 2], every_mode: bool) -> Made {
        let made = |render, flags| Made { generator: Generator::Dlss, picture, render, flags };
        if every_mode { made([picture.0, picture.1], EVERY_MODE) } else { made(render, 0) }
    }

    pub(super) fn serves_every_mode(self) -> bool {
        self.generator == Generator::Dlss && self.flags == EVERY_MODE
    }

    pub(super) fn for_size(self, render: [u32; 2]) -> Made {
        if self.serves_every_mode() { self } else { Made { render, ..self } }
    }

    pub(super) fn one_a_mode_instead(self, why: &dyn Display) -> bool {
        let every_mode = self.serves_every_mode();
        if every_mode && !REFUSED.swap(true, Relaxed) {
            tracing::warn!(
                "DLSS frame generation: the one for every mode does not work here ({why}); one is made for each mode from now on"
            );
        }
        every_mode
    }
}

#[test]
fn one_is_made_for_each_mode_unless_one_for_every_mode_is_asked_for() {
    assert_eq!([None, Some("0"), Some("yes"), Some(" 1 ")].map(asked), [false, false, false, true]);
}

#[test]
fn one_for_every_mode_changes_with_the_picture_and_not_with_the_mode() {
    let (picture, wide) = ((2560, 1440, 28), (3840, 2160, 28));
    let modes = [[848, 480], [1712, 960], [2560, 1440]];
    let every = modes.map(|render| Made::dlss_of(picture, render, true));
    assert!(every.iter().all(|made| *made == every[0] && made.serves_every_mode()));
    assert!(modes.into_iter().all(|render| every[0].for_size(render) == every[0]));
    assert_ne!(Made::dlss_of(wide, modes[1], true), every[1], "another picture asks for another one");
    let apart = modes.map(|render| Made::dlss_of(picture, render, false));
    assert!(apart.iter().zip(modes).all(|(made, render)| made.render == render && !made.serves_every_mode()));
    assert_eq!(apart[0].for_size(modes[1]), apart[1]);
    assert_ne!(apart[2], every[2], "one made for the mode of the picture's own size does not pass for the other");
}
