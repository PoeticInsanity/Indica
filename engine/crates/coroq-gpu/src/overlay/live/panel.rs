// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use super::super::LARGE_RENDERED;
use super::super::panel::facts::{self, Beside, Level, Part, Rate, Step};
use super::super::panel::system::{self, Info, Sample};
use super::super::perf;
use super::{number, text, whole};

const ASKED_FOR: Duration = Duration::from_secs(5);
const LAST_MS: f32 = 2_500.0;

pub(super) struct Watch {
    file: PathBuf,
    times: Vec<f32>,
}

impl Watch {
    pub fn beside(live: &Path) -> Watch {
        Watch { file: live.with_file_name("watch"), times: Vec::new() }
    }

    pub fn panel(&mut self) -> Option<String> {
        let asked = asked(&self.file);
        system::watched(asked);
        let sample = system::latest().filter(|_| asked)?;
        let end = perf::recent(&mut self.times, LAST_MS);
        Some(json(&sample, system::info(), LARGE_RENDERED.load(Relaxed), end, &self.times))
    }
}

fn asked(file: &Path) -> bool {
    let touched = std::fs::metadata(file).and_then(|m| m.modified());
    touched.is_ok_and(|at| at.elapsed().map_or(true, |age| age < ASKED_FOR))
}

fn json(s: &Sample, info: Option<&Info>, large_rendered: bool, end: u64, times: &[f32]) -> String {
    let rate = Rate::of(s, false);
    let (displayed, rendered) = match rate.other {
        Some(Beside::Rendered(rendered)) => (rate.hero, Some(rendered)),
        _ => (None, rate.hero),
    };
    let (t, pace, scale) = (&s.timing, s.pacing.as_ref(), facts::time_scale(s));
    let held = facts::held_by(s).map(|part| match part {
        Part::Cpu => "cpu",
        Part::Gpu => "gpu",
    });
    let mut out = String::from("{");
    figures(
        &mut out,
        &[
            ("displayed_fps", displayed),
            ("rendered_fps", rendered),
            ("frame_ms", rate.frame_ms),
            ("latency_ms", t.latency.map(|latency| latency.ms)),
            ("low1_fps", pace.and_then(|p| p.low1)),
            ("low01_fps", pace.and_then(|p| p.low01)),
            ("longest_ms", pace.map(|p| p.max_ms)),
            ("hitches", pace.map(|p| p.hitches as f32)),
            ("limit_fps", rate.limit.and_then(|held| held.limit(&s.words)).map(|(_, fps)| fps as f32)),
            ("target_ms", scale.target_ms),
            ("full_ms", Some(scale.full_ms)),
        ],
    );
    let estimated = t.latency.is_some_and(|latency| latency.estimated);
    let _ = write!(
        out,
        ",\"latency_estimated\":{estimated},\"large_rendered\":{large_rendered},\"held_by\":{},\"cpu\":{{",
        text(held)
    );
    figures(&mut out, &[("ms", t.cpu_ms), ("load_percent", s.cpu_total), ("busiest_percent", s.cpu_busiest)]);
    out.push_str("},\"gpu\":{");
    let card = |v: Option<u32>| v.map(|v| v as f32);
    figures(
        &mut out,
        &[
            ("ms", t.gpu_ms),
            ("load_percent", card(s.gpu_busy)),
            ("temp_c", card(s.gpu_temp)),
            ("clock_mhz", card(s.gpu_clock)),
            ("power_w", s.gpu_power),
        ],
    );
    let _ = write!(out, "}},\"vram\":{},\"ram\":{},\"note\":", video_memory(s), pc_memory(s));
    match facts::note(s) {
        Some(note) => {
            let _ = write!(out, "{{\"text\":{},\"warning\":{}}}", text(Some(&note.text)), note.warning);
        }
        None => out.push_str("null"),
    }
    let release = std::env::var("COROQ_RELEASE").ok();
    let release = facts::release(release.as_deref());
    let foot = facts::foot(s, info, &release);
    let _ = write!(
        out,
        ",\"path\":{},\"extra_frames\":{},\"foot\":{},\"frames_end\":{end},\"frames_ms\":{}}}",
        list(facts::path(s).iter().map(step)),
        extra_frames(s),
        list(foot.iter().map(|part| text(Some(part)))),
        list(times.iter().map(|&ms| number(Some(ms))))
    );
    out
}

fn figures(out: &mut String, given: &[(&str, Option<f32>)]) {
    for (at, (key, value)) in given.iter().enumerate() {
        let _ = write!(out, "{}\"{key}\":{}", if at > 0 { "," } else { "" }, number(*value));
    }
}

fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(","))
}

fn mb(bytes: u64) -> String {
    whole(Some(bytes >> 20))
}

fn video_memory(s: &Sample) -> String {
    let Some(room) = facts::video_memory(s) else { return "null".to_owned() };
    let level = match room.level {
        Level::Fine => None,
        Level::High => Some("high"),
        Level::Full => Some("full"),
    };
    let uses = facts::memory_uses(s).into_iter().map(|(name, bytes)| format!("{{\"name\":{},\"mb\":{}}}", text(Some(&name)), mb(bytes)));
    format!("{{\"used_mb\":{},\"total_mb\":{},\"level\":{},\"uses\":{}}}", mb(room.used), mb(room.total), text(level), list(uses))
}

fn pc_memory(s: &Sample) -> String {
    let Some(room) = facts::pc_memory(s) else { return "null".to_owned() };
    format!("{{\"used_mb\":{},\"total_mb\":{},\"own_mb\":{}}}", mb(room.used), mb(room.total), whole(s.own_ram.map(|bytes| bytes >> 20)))
}

fn extra_frames(s: &Sample) -> String {
    let Some((name, said)) = facts::extra_frames(s, true) else { return "null".to_owned() };
    format!("{{\"name\":{},\"said\":{}}}", text(Some(name)), text(said.as_deref()))
}

fn step(step: &Step) -> String {
    let [value, name, cost] = [Some(&step.value), Some(&step.name), step.cost.as_ref()].map(|said| text(said.map(String::as_str)));
    format!("{{\"value\":{value},\"name\":{name},\"cost\":{cost},\"paused\":{}}}", step.paused)
}

#[cfg(test)]
mod tests {
    use super::super::super::panel::given::{self, State};
    use super::super::super::panel::words::Words;
    use super::*;

    fn block(state: State, large_rendered: bool) -> String {
        let sample = given::sample(state, Words::in_language("en"));
        json(&sample, Some(&given::info(state)), large_rendered, 5120, &[23.1, 22.95, 31.4])
    }

    #[test]
    fn the_block_says_what_the_panel_shows() {
        let mut expected = concat!(
            "{\"displayed_fps\":128,\"rendered_fps\":43,\"frame_ms\":23.2,\"latency_ms\":45,\"low1_fps\":32.25,\"low01_fps\":23.85,",
            "\"longest_ms\":31.4,\"hitches\":0,\"limit_fps\":null,\"target_ms\":20.83,\"full_ms\":23.2,",
            "\"latency_estimated\":false,\"large_rendered\":false,\"held_by\":\"gpu\",",
            "\"cpu\":{\"ms\":6.4,\"load_percent\":38,\"busiest_percent\":71},",
            "\"gpu\":{\"ms\":21.8,\"load_percent\":97,\"temp_c\":64,\"clock_mhz\":2760,\"power_w\":288},",
            "\"vram\":{\"used_mb\":9625,\"total_mb\":16384,\"level\":null,\"uses\":[{\"name\":\"textures\",\"mb\":5222},",
            "{\"name\":\"ray tracing\",\"mb\":1228},{\"name\":\"cached\",\"mb\":1024}]},",
            "\"ram\":{\"used_mb\":22118,\"total_mb\":31744,\"own_mb\":12083},\"note\":null,",
            "\"path\":[{\"value\":\"1280 \u{d7} 720\",\"name\":\"game render\",\"cost\":null,\"paused\":false},",
            "{\"value\":\"DLSS Performance\",\"name\":\"upscaling\",\"cost\":null,\"paused\":false},{\"value\":\"75%\",\"name\":\"DLSS 5\",\"cost\":\"3.4 ms\",\"paused\":false},",
            "{\"value\":\"2560 \u{d7} 1440\",\"name\":\"output\",\"cost\":null,\"paused\":false},{\"value\":\"DLSS \u{d7}3\",\"name\":\"generation\",\"cost\":\"2.6 ms\",\"paused\":false},",
            "{\"value\":\"144 Hz\",\"name\":\"screen\",\"cost\":null,\"paused\":false}],\"extra_frames\":null,",
            "\"foot\":[\"Indica "
        )
        .to_owned();
        expected.push_str(coroq_base::DISPLAY_VERSION);
        expected.push_str(concat!(
            "\",\"Series X\",\"Ryzen 7 7800X3D\",\"GeForce RTX 5070 Ti\",\"driver 621.14\",\"low latency\"],",
            "\"frames_end\":5120,\"frames_ms\":[23.1,22.95,31.4]}"
        ));
        assert_eq!(block(State::Generation, false), expected);
    }

    #[test]
    fn without_generation_only_the_rendered_rate_is_said() {
        let said = block(State::Processor, true);
        assert!(said.starts_with("{\"displayed_fps\":null,\"rendered_fps\":47,"), "{said}");
        assert!(said.contains("\"large_rendered\":true,\"held_by\":\"cpu\""), "{said}");
        assert!(said.contains("\"level\":\"high\"") && said.contains("\"warning\":true"), "{said}");
        assert!(block(State::Limit, false).contains("\"limit_fps\":60,"));
        assert!(block(State::Shaders, false).contains("\"note\":{\"text\":\"Compiling 12 shaders\",\"warning\":false}"));
        assert!(block(State::Wide, false).contains("\"latency_ms\":128,") && block(State::Wide, false).contains("\"latency_estimated\":true,"));
    }

    #[test]
    fn the_extra_frames_are_told_with_the_words_of_the_panel() {
        let named = |said: &str| format!("\"extra_frames\":{{\"name\":\"Indica Flow\",\"said\":{said}}},");
        assert!(block(State::Extra, false).contains(&named("null")), "its line keeps its place, empty");
        assert!(block(State::Extra, false).starts_with("{\"displayed_fps\":null,\"rendered_fps\":132,"));
        assert!(block(State::ExtraKept, false).contains(&named("\"Paused: the game is in the background\"")));
        let step = |adds: &str, paused: bool| format!("{{\"value\":\"{adds}\",\"name\":\"Indica Flow\",\"cost\":null,\"paused\":{paused}}}");
        assert!(block(State::Extra, false).contains(&step("+66 FPS", false)));
        assert!(block(State::ExtraKept, false).contains(&step("paused", true)));
    }

    #[test]
    fn what_is_not_known_is_null() {
        let said = json(&Sample::default(), None, false, 0, &[]);
        assert!(said.contains("\"rendered_fps\":null") && said.contains("\"vram\":null,\"ram\":null,\"note\":null,\"path\":[]"), "{said}");
        assert!(said.contains("\"latency_ms\":null") && said.contains("\"latency_estimated\":false"), "{said}");
        assert!(said.ends_with("\"frames_end\":0,\"frames_ms\":[]}"), "{said}");
    }

    #[test]
    fn a_launcher_that_stopped_asking_is_no_longer_answered() {
        let folder = std::env::temp_dir().join(format!("coroq-live-watch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = Watch::beside(&folder.join("live.json")).file;
        assert_eq!(file, folder.join("watch"));
        assert!(!asked(&file));
        let touched = |age: Duration| {
            let at = std::time::SystemTime::now() - age;
            std::fs::File::create(&file).unwrap().set_modified(at).unwrap();
            asked(&file)
        };
        assert!(touched(Duration::ZERO) && touched(ASKED_FOR / 2) && !touched(ASKED_FOR * 2));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
