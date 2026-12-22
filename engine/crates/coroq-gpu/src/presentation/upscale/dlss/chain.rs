// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;

use super::{CUSTOM, DLSS, FSR, OWN, SPATIAL, XESS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Upscaler { upscaler: u32, mode: &'static str, custom: Option<u32>, held: Option<u32> },
    ForFrameGeneration { upscaler: u32 },
    ForConsole { upscaler: u32 },
    TitleAa { replaced: u32 },
    Player,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleScale {
    Held,
    Own,
    Player(u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain {
    pub output: [u32; 2],
    pub render: [u32; 2],
    pub by: By,
    pub spatial: bool,
    pub title: TitleScale,
    pub governors: Vec<&'static str>,
}

fn upscaler_word(upscaler: u32) -> &'static str {
    match upscaler {
        DLSS => "dlss",
        FSR => "fsr",
        XESS => "xess",
        _ => "off",
    }
}

fn upscaler_name(upscaler: u32) -> &'static str {
    match upscaler {
        DLSS => "DLSS",
        FSR => "FSR",
        XESS => "XeSS",
        _ => "the title's own",
    }
}

fn replaced_words(replaced: u32) -> &'static str {
    if replaced == DLSS { "DLAA" } else { "native AA" }
}

pub fn frame_generation_governs() -> bool {
    use crate::presentation::framegen::{automatic, dlssfg};
    dlssfg::requested() && (dlssfg::dynamic() || automatic::on())
}

fn governors(upscaling: bool, moving: bool) -> Vec<&'static str> {
    use crate::presentation::framegen::{automatic, dlssfg};
    let mut list = Vec::new();
    if dlssfg::requested() && dlssfg::dynamic() {
        list.push("fg-dynamic");
    }
    if dlssfg::requested() && automatic::on() {
        list.push("fg-auto");
    }
    if crate::memory::card_budget::small_profile::card_time_in_force() {
        list.push("card-time-textures");
    }
    if upscaling && moving {
        list.push("title-dynamic");
    }
    list
}

fn title_scale(in_place: bool) -> TitleScale {
    match if in_place { super::player_ratio() } else { super::own_ratio() } {
        Some((n, d)) => TitleScale::Player(n, d),
        None => TitleScale::Own,
    }
}

fn percent(part: f32) -> u32 {
    (part * 100.0).round() as u32
}

pub fn now() -> Chain {
    let upscaler = super::upscaler();
    let on = upscaler != OWN && super::NOT_USED.get().is_none();
    let sizes = super::last_sizes();
    let output = if on {
        sizes.map(|(s, _)| [s[2], s[3]]).or_else(crate::presentation::display::title_output)
    } else {
        crate::presentation::display::title_output().or_else(|| sizes.map(|(s, _)| [s[2], s[3]]))
    }
    .unwrap_or_else(super::output_size);
    let moving = sizes.is_some_and(|(_, moving)| moving);
    if let Some(replaced) = super::title_aa_in_place_of() {
        return Chain {
            output,
            render: super::own_render_for(output),
            by: By::TitleAa { replaced },
            spatial: false,
            title: title_scale(false),
            governors: governors(false, false),
        };
    }
    if on {
        let scale = super::scale_in_force();
        let computed = {
            let (w, h) = super::render_size_for(output[0] as i32, output[1] as i32, scale);
            [w.max(1) as u32, h.max(1) as u32]
        };
        let dispatched = sizes.filter(|(s, _)| [s[2], s[3]] == output).map(|(s, _)| [s[0], s[1]]);
        let render = if moving { computed } else { dispatched.unwrap_or(computed) };
        let for_console = super::in_the_consoles_place();
        if for_console || super::for_frame_generation() {
            return Chain {
                output,
                render,
                by: if for_console { By::ForConsole { upscaler } } else { By::ForFrameGeneration { upscaler } },
                spatial: false,
                title: title_scale(true),
                governors: governors(true, moving),
            };
        }
        let most = super::most_scale_for(output[0] as i32, output[1] as i32);
        let custom = CUSTOM.load(Relaxed).then(|| percent(scale));
        let mode = if custom.is_some() { "custom" } else { super::mode_word(super::perf_quality(scale)) };
        return Chain {
            output,
            render,
            by: By::Upscaler { upscaler, mode, custom, held: (scale > most + 1e-6).then(|| percent(most)) },
            spatial: false,
            title: TitleScale::Held,
            governors: governors(true, moving),
        };
    }
    let title = title_scale(false);
    Chain {
        output,
        render: super::own_render_for(output),
        by: if matches!(title, TitleScale::Player(..)) { By::Player } else { By::Title },
        spatial: SPATIAL.load(Relaxed),
        title,
        governors: governors(false, false),
    }
}

impl Chain {
    fn by_words(&self) -> String {
        match self.by {
            By::Upscaler { upscaler, mode, custom, held } => {
                let mut said = match custom {
                    Some(p) => format!("{} custom {p} %", upscaler_name(upscaler)),
                    None => format!("{} {mode}", upscaler_name(upscaler)),
                };
                if let Some(h) = held {
                    said.push_str(&format!(", held at {h} % (the title's tiled passes)"));
                }
                said
            }
            By::ForFrameGeneration { upscaler } => {
                format!("{} at the title's scale (for frame generation)", upscaler_name(upscaler))
            }
            By::ForConsole { upscaler } => {
                format!("{} at the title's scale (in the console's upscaler's place)", upscaler_name(upscaler))
            }
            By::TitleAa { replaced } => format!("the title's anti-aliasing in place of {}", replaced_words(replaced)),
            By::Player => "the player's render scale".to_owned(),
            By::Title => "the title's own scale".to_owned(),
        }
    }

    fn upscaler_words(&self) -> String {
        match self.by {
            By::Upscaler { upscaler, .. } => upscaler_word(upscaler).to_owned(),
            By::ForFrameGeneration { upscaler } => {
                format!("off ({} answers for frame generation)", upscaler_name(upscaler))
            }
            By::ForConsole { upscaler } => format!("off ({} answers on Series S)", upscaler_name(upscaler)),
            _ if self.spatial => "nis (Series S fallback)".to_owned(),
            _ => "off".to_owned(),
        }
    }

    fn title_words(&self) -> String {
        match self.title {
            TitleScale::Held => "1/1 (held: the upscaler decides)".to_owned(),
            TitleScale::Own => "2/3 (the title's own)".to_owned(),
            TitleScale::Player(n, d) => format!("{n}/{d} (the player's)"),
        }
    }

    fn governor_words(&self) -> String {
        if self.governors.is_empty() { "none".to_owned() } else { self.governors.join(", ") }
    }

    pub fn line(&self) -> String {
        let [ow, oh] = self.output;
        let [rw, rh] = self.render;
        format!(
            "scaling: output {ow}x{oh}, render {rw}x{rh} by {}, upscaler {}, title scale {}, governors {}",
            self.by_words(),
            self.upscaler_words(),
            self.title_words(),
            self.governor_words()
        )
    }

    pub fn panel(&self, title: &str, player: &str, title_aa: &str) -> String {
        let scale = match self.title {
            TitleScale::Held => "1/1".to_owned(),
            TitleScale::Own => "2/3".to_owned(),
            TitleScale::Player(n, d) => format!("{n}/{d}"),
        };
        let mut said = match self.by {
            By::Upscaler { upscaler, held, .. } => match held {
                Some(h) => format!("{} \u{2264}{h}% \u{b7} {title} {scale}", upscaler_name(upscaler)),
                None => format!("{} \u{b7} {title} {scale}", upscaler_name(upscaler)),
            },
            By::ForFrameGeneration { upscaler } => format!("{} FG \u{b7} {title} {scale}", upscaler_name(upscaler)),
            By::ForConsole { upscaler } => format!("{} \u{b7} {title} {scale}", upscaler_name(upscaler)),
            By::TitleAa { .. } => format!("{title_aa} \u{b7} {title} {scale}"),
            By::Player => format!("{player} {scale}"),
            By::Title => format!("{title} {scale}"),
        };
        if self.spatial {
            said.push_str(" \u{b7} NIS");
        }
        if !self.governors.is_empty() {
            said.push_str(" \u{b7} ");
            said.push_str(&self.governors.join(", "));
        }
        said
    }
}

static LAST: Mutex<Option<Chain>> = Mutex::new(None);

pub fn observe() {
    let chain = now();
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if last.as_ref() == Some(&chain) {
        return;
    }
    tracing::info!("{}", chain.line());
    *last = Some(chain);
}

#[cfg(test)]
mod tests {
    use super::{By, Chain, DLSS, FSR, TitleScale};

    fn chain(by: By, title: TitleScale) -> Chain {
        Chain { output: [3440, 1440], render: [2293, 960], by, spatial: false, title, governors: Vec::new() }
    }

    #[test]
    fn the_title_decides_with_the_upscaler_off() {
        let c = chain(By::Title, TitleScale::Own);
        assert_eq!(
            c.line(),
            "scaling: output 3440x1440, render 2293x960 by the title's own scale, upscaler off, title scale 2/3 \
             (the title's own), governors none"
        );
        assert_eq!(c.panel("title", "player", "TAA"), "title 2/3");
    }

    #[test]
    fn the_upscaler_decides_and_holds_the_title_at_one() {
        let mut c = chain(By::Upscaler { upscaler: DLSS, mode: "quality", custom: None, held: None }, TitleScale::Held);
        c.render = [2288, 960];
        assert_eq!(
            c.line(),
            "scaling: output 3440x1440, render 2288x960 by DLSS quality, upscaler dlss, title scale 1/1 (held: the \
             upscaler decides), governors none"
        );
        assert_eq!(c.panel("title", "player", "TAA"), "DLSS \u{b7} title 1/1");
        let c = chain(By::Upscaler { upscaler: FSR, mode: "custom", custom: Some(75), held: Some(97) }, TitleScale::Held);
        assert!(c.line().contains("by FSR custom 75 %, held at 97 % (the title's tiled passes), upscaler fsr"));
        assert_eq!(c.panel("t", "p", "TAA"), "FSR \u{2264}97% \u{b7} t 1/1");
    }

    #[test]
    fn governors_and_frame_generation_are_said() {
        let mut c = chain(By::ForFrameGeneration { upscaler: DLSS }, TitleScale::Player(3, 4));
        c.governors = vec!["fg-auto"];
        assert!(c.line().ends_with(
            "by DLSS at the title's scale (for frame generation), upscaler off (DLSS answers for frame generation), \
             title scale 3/4 (the player's), governors fg-auto"
        ));
        assert_eq!(c.panel("title", "player", "TAA"), "DLSS FG \u{b7} title 3/4 \u{b7} fg-auto");
    }

    #[test]
    fn the_stand_in_of_series_s_is_said() {
        let mut c = chain(By::ForConsole { upscaler: FSR }, TitleScale::Own);
        c.render = [2288, 960];
        assert!(c.line().ends_with(
            "by FSR at the title's scale (in the console's upscaler's place), upscaler off (FSR answers on Series S), \
             title scale 2/3 (the title's own), governors none"
        ));
        assert_eq!(c.panel("title", "player", "TAA"), "FSR \u{b7} title 2/3");
    }
}
