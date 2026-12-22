// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;

use super::super::advisor::{self, Advice};
use super::super::curtain;
use super::super::limiter::Limit;
use super::Asked;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Gauge,
    Advice(Advice),
    World,
    Shaders,
    ShadersDone,
    Stall,
    Limit(Limit),
    Curtain,
    CurtainShaders,
}

impl Sign {
    const ALL: [(&'static str, Sign); 13] = [
        ("gauge", Sign::Gauge),
        ("vram", Sign::Advice(Advice::LowerTextures)),
        ("vram-shared", Sign::Advice(Advice::ClosePrograms)),
        ("vram-limit", Sign::Advice(Advice::RaiseLimit)),
        ("memory", Sign::Advice(Advice::FreeMemory)),
        ("page-file", Sign::Advice(Advice::PageFile)),
        ("world", Sign::World),
        ("shaders", Sign::Shaders),
        ("shaders-done", Sign::ShadersDone),
        ("stall", Sign::Stall),
        ("limit", Sign::Limit(Limit::Shaders)),
        ("curtain", Sign::Curtain),
        ("curtain-shaders", Sign::CurtainShaders),
    ];

    pub fn of_word(word: &str) -> Option<Sign> {
        Self::ALL.iter().find(|(known, _)| *known == word.trim()).map(|(_, sign)| *sign)
    }

    pub fn words() -> String {
        Self::ALL.map(|(word, _)| word).join("|")
    }
}

static GIVEN: Mutex<Option<Asked>> = Mutex::new(None);
static DPI: Mutex<Option<(u32, u32)>> = Mutex::new(None);

pub(super) fn given() -> Option<Asked> {
    GIVEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(super) fn dpi() -> Option<(u32, u32)> {
    *DPI.lock().unwrap_or_else(|e| e.into_inner())
}

pub(in crate::overlay) fn show(signs: &[Sign], notice: Option<String>, dpi: (u32, u32)) {
    let mut asked = Asked { notice: notice.map(|text| (String::new(), text)), ..Asked::default() };
    for sign in signs {
        match sign {
            Sign::Gauge => asked.gauge = Some(0.72),
            Sign::Advice(advice) => asked.notice = Some((advisor::PREFIX.to_owned(), advisor::text(*advice))),
            Sign::World => asked.world = Some(45),
            Sign::Shaders => asked.shaders = Some(1283),
            Sign::ShadersDone => asked.shaders = Some(0),
            Sign::Stall => asked.stall = true,
            Sign::Limit(limit) => asked.limit = Some(advisor::limit_text(*limit)),
            Sign::Curtain => curtain::capture(false),
            Sign::CurtainShaders => curtain::capture(true),
        }
    }
    *DPI.lock().unwrap_or_else(|e| e.into_inner()) = Some(dpi);
    *GIVEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(asked);
    super::show();
}
