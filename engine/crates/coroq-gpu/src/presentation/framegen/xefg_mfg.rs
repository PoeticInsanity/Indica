// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod builds;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::presentation::library::{Loaded, Module, Site, check_file, check_image, check_sites, version_text, write_all};

pub const MOST_GENERATED: u32 = 3;

const SHIPPED_MOST: u32 = 1;

static SETTING: AtomicU8 = AtomicU8::new(0);

pub fn set_setting(on: Option<bool>) {
    SETTING.store(
        match on {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Relaxed,
    );
}

pub fn setting() -> bool {
    SETTING.load(Relaxed) == 1
}

pub fn setting_given() -> Option<bool> {
    match SETTING.load(Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    AsTheyCome,
    Runtime,
    Screen,
    Card,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub unlocked: bool,
    pub reason_id: &'static str,
    pub reason: String,
    pub family: &'static str,
    pub runtime: Option<String>,
    pub ring: bool,
    pub pace: Pace,
}

impl Outcome {
    pub fn state(&self) -> &'static str {
        match self.reason_id {
            "unlocked" => "unlocked",
            "off_by_player" | "off_by_env" => "off",
            "intel_native" => "native",
            _ => "refused",
        }
    }

    pub fn most(&self) -> Option<u32> {
        bound(Some(self.family), self.unlocked)
    }
}

static DECIDED: OnceLock<Decision> = OnceLock::new();

pub fn outcome() -> Option<&'static Outcome> {
    DECIDED.get().map(|d| &d.outcome)
}

pub fn unlocked() -> bool {
    outcome().is_some_and(|o| o.unlocked)
}

pub(crate) fn pace() -> Option<Pace> {
    outcome().filter(|o| o.unlocked).map(|o| o.pace)
}

pub(crate) fn ceiling() -> Option<u32> {
    bound(outcome().map(|o| o.family), unlocked())
}

fn bound(family: Option<&str>, unlocked: bool) -> Option<u32> {
    match family {
        Some("intel") => None,
        _ if unlocked => Some(MOST_GENERATED),
        _ => Some(SHIPPED_MOST),
    }
}

fn env_choice() -> Option<bool> {
    let word = std::env::var("COROQ_XEFG_MFG").ok()?;
    let choice = word_choice(&word);
    if choice.is_none() {
        tracing::warn!(
            "XeSS frame generation unlock: COROQ_XEFG_MFG={word} is not 0 or 1: ignored"
        );
    }
    choice
}

fn word_choice(word: &str) -> Option<bool> {
    match word.trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Some(false),
        "1" | "on" | "true" | "yes" => Some(true),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
struct More {
    ring: bool,
    pace: Pace,
}

fn more_asked() -> More {
    let word = |name: &str| std::env::var(name).ok().and_then(|v| word_choice(&v));
    More {
        ring: word("COROQ_XEFG_MFG_RING").unwrap_or(false),
        pace: pace_of(std::env::var("COROQ_XEFG_MFG_PACE").ok().as_deref()),
    }
}

fn pace_of(word: Option<&str>) -> Pace {
    match word.map(|word| (word.trim(), word_choice(word))) {
        Some(("card", _)) => Pace::Card,
        Some((_, Some(true))) => Pace::Runtime,
        Some((_, Some(false))) => Pace::AsTheyCome,
        _ => Pace::Screen,
    }
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    player: bool,
    env: Option<bool>,
}

#[derive(Debug)]
struct Decision {
    outcome: Outcome,
    damaged: bool,
}

pub(crate) fn prepare(module: usize) -> Result<(), String> {
    if let Some(d) = DECIDED.get() {
        return if d.damaged {
            Err(d.outcome.reason.clone())
        } else {
            Ok(())
        };
    }
    let asked = Asked {
        player: setting(),
        env: env_choice(),
    };
    let family = super::offer::tier().word();
    let mut loaded = Loaded::new(module);
    let decided = decide(asked, family, &mut loaded, more_asked);
    let o = &decided.outcome;
    let runtime = o.runtime.as_deref().unwrap_or("?");
    if o.unlocked {
        tracing::info!(
            runtime,
            family,
            ring = o.ring,
            pace = ?o.pace,
            "XeSS frame generation unlock (unofficial, experimental): unlocked in memory, up to {}x",
            MOST_GENERATED + 1
        );
    } else if decided.damaged {
        tracing::error!(
            runtime,
            family,
            "XeSS frame generation unlock: {}",
            o.reason
        );
    } else {
        tracing::info!(
            runtime,
            family,
            reason_id = o.reason_id,
            "XeSS frame generation unlock: not applied, the runtime stays as shipped: {}",
            o.reason
        );
    }
    let damaged = decided.damaged.then(|| o.reason.clone());
    let _ = DECIDED.set(decided);
    damaged.map_or(Ok(()), Err)
}

fn decide(
    asked: Asked,
    family: &'static str,
    module: &mut impl Module,
    more: impl FnOnce() -> More,
) -> Decision {
    let mut runtime = None;
    let refuse = |reason_id: &'static str, reason: String, runtime: &Option<String>| Decision {
        outcome: Outcome {
            unlocked: false,
            reason_id,
            reason,
            family,
            runtime: runtime.clone(),
            ring: false,
            pace: Pace::AsTheyCome,
        },
        damaged: false,
    };
    if asked.env == Some(false) {
        return refuse("off_by_env", "COROQ_XEFG_MFG=0".into(), &runtime);
    }
    if family == "intel" {
        return refuse(
            "intel_native",
            "an Intel card runs XeSS multi-frame generation natively: nothing to unlock".into(),
            &runtime,
        );
    }
    if !asked.env.unwrap_or(asked.player) {
        return refuse(
            "off_by_player",
            "off until the player turns it on (graphics.json xefg_mfg true)".into(),
            &runtime,
        );
    }
    let Some(version) = module.version() else {
        return refuse(
            "runtime_version",
            "the runtime has no readable file version".into(),
            &runtime,
        );
    };
    runtime = Some(version_text(version));
    let Some(build) = builds::known(version) else {
        return refuse(
            "runtime_version",
            format!(
                "runtime {} is not a build the unlock knows ({})",
                version_text(version),
                builds::listed()
            ),
            &runtime,
        );
    };
    if let Err(why) = check_file(&*module, &build.identity) {
        return refuse("runtime_digest", why, &runtime);
    }
    if let Err(why) = check_image(&*module, &build.identity) {
        return refuse("runtime_image", why, &runtime);
    }
    let mut sites: Vec<&'static Site> = build.sites.iter().collect();
    let More { ring, pace } = more();
    if ring {
        sites.push(&build.ring);
    }
    if pace == Pace::Runtime {
        sites.extend(&build.paced);
    }
    if let Err((reason_id, why)) = check_sites(&*module, &sites) {
        return refuse(reason_id, why, &runtime);
    }
    match write_all(module, &sites) {
        Ok(()) => Decision {
            outcome: Outcome {
                unlocked: true,
                reason_id: "unlocked",
                reason: format!(
                    "{} sites of runtime {} rewritten in memory; the file is unchanged",
                    sites.len(),
                    version_text(build.identity.version)
                ),
                family,
                runtime,
                ring,
                pace,
            },
            damaged: false,
        },
        Err((why, undone)) => {
            let reason = if undone {
                format!("{why}; every site was put back as shipped")
            } else {
                format!("{why}; the runtime could not be put back and is not used in this run")
            };
            Decision {
                damaged: !undone,
                ..refuse("write_failed", reason, &runtime)
            }
        }
    }
}

pub fn report_line() -> String {
    match DECIDED.get() {
        Some(d) if d.damaged => format!(
            "runtime left part-written and not used ({}): {}",
            d.outcome.reason_id, d.outcome.reason
        ),
        Some(d) if d.outcome.unlocked => format!(
            "unlocked in memory (unofficial, experimental): runtime {} on this {}, up to {}x{}{}",
            d.outcome.runtime.as_deref().unwrap_or("?"),
            d.outcome.family,
            MOST_GENERATED + 1,
            if d.outcome.ring {
                ", ring two deep"
            } else {
                ""
            },
            match d.outcome.pace {
                Pace::Runtime => ", every picture shown in its turn by the runtime",
                Pace::Screen => ", every picture shown in its turn by the screen",
                Pace::Card => ", every picture shown in its turn by the card",
                Pace::AsTheyCome => ", the extra pictures shown as they come",
            }
        ),
        Some(d) => format!(
            "runtime as shipped ({}): {}",
            d.outcome.reason_id, d.outcome.reason
        ),
        None => "not decided (XeSS frame generation was not loaded in this run)".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::library::stand_in::Memory;

    fn lands(site: &Site, code: &[u8], at: usize) -> u32 {
        let by = i32::from_le_bytes(code[at..at + 4].try_into().unwrap());
        (site.rva + at as u32 + 4).wrapping_add_signed(by)
    }

    #[test]
    fn the_screen_keeps_the_extra_pictures_unless_the_variable_says_otherwise() {
        let paces = [None, Some("screen"), Some("nonsense"), Some(" card "), Some("1"), Some("off")].map(pace_of);
        assert_eq!(paces, [Pace::Screen, Pace::Screen, Pace::Screen, Pace::Card, Pace::Runtime, Pace::AsTheyCome]);
    }

    #[test]
    fn the_unlock_is_off_until_the_player_or_the_variable_asks_for_it() {
        for (family, player, env, reason) in [
            ("rtx50", false, None, "off_by_player"),
            ("amd", true, None, "runtime_version"),
            ("amd", false, Some(true), "runtime_version"),
            ("rtx30", true, Some(false), "off_by_env"),
            ("intel", false, None, "intel_native"),
            ("intel", true, Some(true), "intel_native"),
        ] {
            let mut library = Memory::holding(&[]);
            let decided = decide(Asked { player, env }, family, &mut library, || More { ring: false, pace: Pace::Runtime });
            assert_eq!((decided.outcome.reason_id, decided.outcome.unlocked), (reason, false), "{family}, {player}, {env:?}");
            assert_eq!(decided.outcome.most(), (family != "intel").then_some(SHIPPED_MOST), "{family}");
        }
    }

    #[test]
    fn no_two_places_of_a_build_share_a_byte() {
        for build in &builds::BUILDS {
            let mut places: Vec<&Site> = build.sites.iter().chain([&build.ring]).chain(&build.paced).collect();
            places.sort_by_key(|site| site.rva);
            for site in &places {
                assert_eq!(site.original.len(), site.patched.len(), "{}", site.role);
                let end = site.rva + site.original.len() as u32;
                assert!(build.identity.text.0 <= site.rva && end <= build.identity.text.1, "{}", site.role);
            }
            for pair in places.windows(2) {
                assert!(pair[0].rva + pair[0].original.len() as u32 <= pair[1].rva, "{} and {}", pair[0].role, pair[1].role);
            }
        }
    }

    #[test]
    fn an_extra_picture_goes_to_the_wait_and_back() {
        for build in &builds::BUILDS {
            let [wait, around, way] = &build.paced;
            assert_eq!(lands(way, way.patched, 1), wait.rva);
            assert_eq!(lands(wait, wait.patched, 32), way.rva + way.original.len() as u32);
            assert_eq!(wait.patched[24..31], way.original[..], "what the way replaced is done after the wait");
            let past = lands(around, around.patched, 1);
            assert_eq!(past, lands(around, around.original, 2));
            assert!(around.rva < wait.rva && wait.rva + wait.original.len() as u32 <= past, "the wait stands in what is gone around");
        }
    }
}
