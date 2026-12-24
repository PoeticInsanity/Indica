// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Try {
    Plain,
    Repair,
    Ignored,
    Pixels,
    Opposite,
    Double,
    Clip,
    NoJitter,
    PixelJitter,
    Dilated,
    WithoutCamera,
}

impl Try {
    const ALL: [(&'static str, Try); 11] = [
        ("plain", Try::Plain),
        ("repair", Try::Repair),
        ("ignored", Try::Ignored),
        ("pixels", Try::Pixels),
        ("opposite", Try::Opposite),
        ("double", Try::Double),
        ("clip", Try::Clip),
        ("nojitter", Try::NoJitter),
        ("pixeljitter", Try::PixelJitter),
        ("dilated", Try::Dilated),
        ("nocamera", Try::WithoutCamera),
    ];

    pub(super) fn name(self) -> &'static str {
        Self::ALL.into_iter().find(|&(_, t)| t == self).map_or("", |(name, _)| name)
    }

    pub(super) fn vectors(self, pixels: [f32; 2], normal: [f32; 2]) -> [f32; 2] {
        match self {
            Try::Ignored => normal.map(|v| v * 1e-6),
            Try::Pixels => pixels,
            Try::Opposite => normal.map(|v| -v),
            Try::Double => normal.map(|v| 2.0 * v),
            Try::Clip => [2.0 * normal[0], -2.0 * normal[1]],
            _ => normal,
        }
    }

    pub(super) fn jitter(self, pixels: [f32; 2], clip: [f32; 2]) -> [f32; 2] {
        match self {
            Try::NoJitter => [0.0; 2],
            Try::PixelJitter => pixels,
            _ => clip,
        }
    }
}

struct Round {
    tries: Vec<Try>,
    each: Duration,
    from: Instant,
}

fn asked(text: &str) -> Option<(Vec<Try>, Duration)> {
    let (names, ms) = text.trim().split_once(':').unwrap_or((text.trim(), "1000"));
    let ms = ms.parse::<u64>().ok().filter(|&ms| ms >= 100)?;
    let tries: Option<Vec<Try>> =
        names.split(',').map(|name| Try::ALL.into_iter().find(|&(known, _)| known == name.trim()).map(|(_, t)| t)).collect();
    tries.map(|tries| (tries, Duration::from_millis(ms)))
}

fn round() -> Option<&'static Round> {
    static ROUND: OnceLock<Option<Round>> = OnceLock::new();
    ROUND
        .get_or_init(|| {
            let text = std::env::var("COROQ_FG_DIRECT_TRIES").ok()?;
            let Some((tries, each)) = asked(&text) else {
                tracing::warn!(
                    text,
                    "DLSS frame generation (NGX): not a list of tries (COROQ_FG_DIRECT_TRIES=<name>,<name>...:<milliseconds>); none taken"
                );
                return None;
            };
            tracing::warn!(
                ?tries,
                each_ms = each.as_millis() as u64,
                "DLSS frame generation (NGX): what it is given changes by turns, for a comparison of its pictures (COROQ_FG_DIRECT_TRIES)"
            );
            Some(Round { tries, each, from: Instant::now() })
        })
        .as_ref()
}

pub(super) fn now() -> Option<Try> {
    let round = round()?;
    let turn = (round.from.elapsed().as_nanos() / round.each.as_nanos()) as u64;
    let of = round.tries[(turn % round.tries.len() as u64) as usize];
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.swap(turn + 1, Relaxed) != turn + 1 {
        tracing::info!("DLSS frame generation (NGX): tried now: {}", of.name());
    }
    Some(of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_tries_is_read_whole_or_not_at_all() {
        let second = Duration::from_secs(1);
        assert_eq!(asked("plain"), Some((vec![Try::Plain], second)));
        assert_eq!(asked(" repair, ignored,clip:250 "), Some((vec![Try::Repair, Try::Ignored, Try::Clip], second / 4)));
        for wrong in ["", "plain:", "plain:0", "plain:50", "plain,other", "plain,,clip"] {
            assert_eq!(asked(wrong), None, "{wrong}");
        }
        for (name, of) in Try::ALL {
            assert_eq!(of.name(), name);
        }
    }

    #[test]
    fn a_try_changes_only_what_its_name_says() {
        let (pixels, normal, clip) = ([1.0, 1.0], [0.5, 0.25], [0.01, -0.02]);
        for (name, of) in Try::ALL {
            let vectors = match name {
                "ignored" => [0.5e-6, 0.25e-6],
                "pixels" => pixels,
                "opposite" => [-0.5, -0.25],
                "double" => [1.0, 0.5],
                "clip" => [1.0, -0.5],
                _ => normal,
            };
            let jitter = match name {
                "nojitter" => [0.0; 2],
                "pixeljitter" => [0.3, 0.4],
                _ => clip,
            };
            assert_eq!(of.vectors(pixels, normal), vectors, "{name}");
            assert_eq!(of.jitter([0.3, 0.4], clip), jitter, "{name}");
        }
    }
}
