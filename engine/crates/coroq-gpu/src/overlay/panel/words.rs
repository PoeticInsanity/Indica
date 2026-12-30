// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::perf::translated;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Words {
    pub comma: bool,
    percent: String,
    pub key: String,
    pub fps: String,
    pub rendered: String,
    pub displayed: String,
    pub limit: String,
    pub limit_of_vrr: String,
    pub frame: String,
    pub latency: String,
    pub latency_estimated: String,
    pub lows: [String; 2],
    pub longest: String,
    pub hitches: String,
    pub load: String,
    pub busiest: String,
    pub vram: String,
    pub ram: String,
    pub own_ram: String,
    pub memory_unit: String,
    pub units: Units,
    pub uses: Uses,
    pub path: Path,
    pub extra: Extra,
    modes: [String; 5],
    short_modes: [String; 5],
    pub native_aa: String,
    pub title_aa: String,
    pub consoles: [String; 2],
    pub driver: String,
    pub rays_off: String,
    pub low_latency: String,
    pub played: String,
    pub notes: Notes,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Units {
    pub ms: String,
    pub hertz: String,
    pub gigahertz: String,
    pub watts: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Uses {
    pub textures: String,
    pub kept: String,
    pub ray_tracing: String,
    pub generation: String,
    pub buffers: String,
    pub surfaces: String,
    pub other: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Path {
    pub render: String,
    pub upscaling: String,
    pub for_generation: String,
    pub output: String,
    pub generation: String,
    pub screen: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Extra {
    pub name: String,
    pub game: String,
    pub part: String,
    pub paused: String,
    pub soon: String,
    pub unseen: String,
    pub none_drawn: String,
}

impl Extra {
    pub fn names(&self) -> [&str; 2] {
        [&self.name, &self.part]
    }
}

pub(super) fn flow_words([name, part]: [&str; 2], flow: u32) -> [String; 4] {
    let (said, least) = (part.replace("{0}", &flow.to_string()), short(name));
    [said.clone(), said.replace(name, least), format!("{flow} {least}"), least.to_owned()]
}

pub(super) fn short(name: &str) -> &str {
    name.rsplit(' ').next().unwrap_or_default()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Notes {
    pub vram: String,
    pub vram_full: String,
    pub vram_limit: String,
    pub vram_shared: String,
    pub memory: String,
    pub rays: String,
    pub rays_failed: String,
    pub arc: String,
    pub making: String,
    pub making_one: String,
    pub low_base: String,
    pub no_room: String,
    pub paused: String,
    pub flow_costs: String,
    pub fewer: String,
    pub traced: String,
    pub after_loss: String,
    pub paused_after_loss: String,
    pub flow: String,
    pub our_shaders: String,
    pub between: String,
}

impl Words {
    pub fn load() -> Words {
        Self::from_translator(translated)
    }

    fn from_translator(t: impl Fn(&str) -> String) -> Words {
        Words {
            comma: t("comma") == ",",
            percent: t("panel.percent"),
            key: t("cycle_key"),
            fps: t("panel.fps_unit"),
            rendered: t("panel.rendered"),
            displayed: t("panel.displayed"),
            limit: t("panel.capped"),
            limit_of_vrr: t("panel.capped_vrr"),
            frame: t("panel.frame"),
            latency: t("panel.latency"),
            latency_estimated: t("panel.latency_estimated"),
            lows: [t("panel.adv.pacing.1"), t("panel.adv.pacing.2")],
            longest: t("panel.longest"),
            hitches: t("panel.hitches"),
            load: t("panel.load"),
            busiest: t("panel.busiest"),
            vram: t("panel.row.vram"),
            ram: t("panel.row.ram"),
            own_ram: t("panel.own_ram"),
            memory_unit: t("panel.memory_unit"),
            units: Units {
                ms: t("panel.unit.ms"),
                hertz: t("panel.unit.hertz"),
                gigahertz: t("panel.unit.gigahertz"),
                watts: t("panel.unit.watts"),
            },
            uses: Uses {
                textures: t("panel.uses.textures"),
                kept: t("panel.uses.kept"),
                ray_tracing: t("panel.uses.ray_tracing"),
                generation: t("panel.uses.generation"),
                buffers: t("panel.uses.buffers"),
                surfaces: t("panel.uses.surfaces"),
                other: t("panel.uses.other"),
            },
            path: Path {
                render: t("panel.path.render"),
                upscaling: t("panel.path.upscaling"),
                for_generation: t("panel.path.for_generation"),
                output: t("panel.path.output"),
                generation: t("panel.path.generation"),
                screen: t("panel.path.screen"),
            },
            extra: Extra {
                name: t("menu.sw.middle_image"),
                game: t("panel.extra.game"),
                part: t("panel.extra.part"),
                paused: t("panel.extra.paused"),
                soon: t("menu.sw.middle_image.state.soon"),
                unseen: t("menu.sw.middle_image.state.unseen"),
                none_drawn: t("menu.sw.middle_image.state.none_drawn"),
            },
            modes: ["choice.quality", "choice.balanced", "choice.performance", "choice.ultra_performance", "choice.custom"].map(&t),
            short_modes: std::array::from_fn(|i| t(&format!("panel.dlss_modes.{}", i + 1))),
            native_aa: t("choice.native_aa"),
            title_aa: t("panel.title_aa"),
            consoles: [t("panel.consoles.0"), t("panel.consoles.1")],
            driver: t("panel.driver"),
            rays_off: t("panel.rays_off"),
            low_latency: t("panel.low_latency"),
            played: t("panel.played"),
            notes: Notes {
                vram: t("panel.note.vram").replace("{0}", &t("ui.texture")),
                vram_full: t("panel.note.vram_full").replace("{0}", &t("ui.texture")),
                vram_limit: t("panel.note.vram_limit"),
                vram_shared: t("panel.note.vram_shared"),
                memory: t("panel.note.memory"),
                rays: t("panel.note.rays").replace("{0}", &t("panel.rt_levels.0")),
                rays_failed: t("menu.rt.failed"),
                arc: t("panel.note.arc"),
                making: t("panel.note.making"),
                making_one: t("panel.note.making_one"),
                low_base: t("panel.note.low_base"),
                no_room: t("panel.note.no_room"),
                paused: t("panel.note.paused"),
                flow_costs: t("panel.note.flow_costs").replace("{0}", &t("menu.sw.middle_image")),
                fewer: t("panel.note.fewer"),
                traced: t("panel.note.traced"),
                after_loss: t("panel.note.after_loss"),
                paused_after_loss: t("panel.note.paused_after_loss"),
                flow: t("menu.sw.middle_image"),
                our_shaders: t("panel.note.our_shaders"),
                between: t("panel.note.between"),
            },
        }
    }

    pub fn number(&self, value: f32, digits: usize) -> String {
        let text = format!("{:.digits$}", value.max(0.0));
        if self.comma { text.replace('.', ",") } else { text }
    }

    pub fn percent(&self, value: f32) -> String {
        self.percent.replace("{0}", &self.number(value, 0))
    }

    pub fn mode(&self, mode: usize, short: bool) -> &str {
        let names = if short { &self.short_modes } else { &self.modes };
        mode.checked_sub(1).and_then(|i| names.get(i)).map_or("", String::as_str)
    }
}

#[cfg(test)]
pub(in crate::overlay) const LOCALES: [(&str, &str); 9] = [
    ("en", include_str!("../../../../coroq-hle/src/settings/locales/en.json")),
    ("fr", include_str!("../../../../coroq-hle/src/settings/locales/fr.json")),
    ("es", include_str!("../../../../coroq-hle/src/settings/locales/es.json")),
    ("de", include_str!("../../../../coroq-hle/src/settings/locales/de.json")),
    ("it", include_str!("../../../../coroq-hle/src/settings/locales/it.json")),
    ("pt-BR", include_str!("../../../../coroq-hle/src/settings/locales/pt-BR.json")),
    ("ru", include_str!("../../../../coroq-hle/src/settings/locales/ru.json")),
    ("pl", include_str!("../../../../coroq-hle/src/settings/locales/pl.json")),
    ("zh-CN", include_str!("../../../../coroq-hle/src/settings/locales/zh-CN.json")),
];

#[cfg(test)]
pub(in crate::overlay) fn text(code: &str, key: &str) -> String {
    match key {
        "comma" => (if matches!(code, "en" | "zh-CN") { "." } else { "," }).to_owned(),
        "cycle_key" => "F9".to_owned(),
        _ => LOCALES
            .into_iter()
            .find(|(name, _)| *name == code)
            .and_then(|(_, file)| file.split_once(&format!("\"{key}\": \"")))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map_or_else(String::new, |(value, _)| value.to_owned()),
    }
}

#[cfg(test)]
impl Words {
    pub(in crate::overlay) fn in_language(code: &str) -> Words {
        Self::from_translator(|key| text(code, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_word_of_the_panel() {
        let asked = std::cell::RefCell::new(Vec::new());
        Words::from_translator(|key| {
            asked.borrow_mut().push(key.to_owned());
            String::new()
        });
        for (code, file) in LOCALES {
            for key in asked.borrow().iter().filter(|key| !matches!(key.as_str(), "comma" | "cycle_key")) {
                assert!(file.contains(&format!("\"{key}\": \"")) && !file.contains(&format!("\"{key}\": \"\"")), "{code}: {key}");
            }
        }
    }

    #[test]
    fn figures_follow_the_language() {
        let [en, fr] = ["en", "fr"].map(Words::in_language);
        assert_eq!((en.number(9.44, 1), fr.number(9.44, 1)), ("9.4".to_owned(), "9,4".to_owned()));
        assert_eq!((en.percent(71.4), fr.percent(71.4)), ("71%".to_owned(), "71\u{202f}%".to_owned()));
        assert_eq!(en.number(-0.04, 1), "0.0");
        assert_eq!((en.mode(3, false), en.mode(3, true), en.mode(0, false)), ("Performance", "Perf.", ""));
    }
}
