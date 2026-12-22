// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::memory::card_budget::Figures;

#[derive(Clone, Debug)]
pub(super) struct Policy {
    pub(super) own: Vec<i32>,
    whole: Vec<i32>,
    min: f64,
    alike: bool,
    pub(super) automatic: bool,
}

impl Policy {
    fn new(own: Option<&str>, whole: Option<&str>, min: Option<&str>) -> Self {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R11G11B10_FLOAT;
        let formats = |text: &str| {
            text.split(|c: char| c == ',' || c.is_whitespace())
                .filter_map(|v| v.parse::<i32>().ok())
                .collect()
        };
        Self {
            own: own.map_or_else(|| vec![DXGI_FORMAT_R11G11B10_FLOAT.0], formats),
            whole: whole.map_or_else(Vec::new, formats),
            min: min
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
                .clamp(0.0, 1.0),
            alike: false,
            automatic: own.is_none(),
        }
    }

    pub(super) fn current() -> &'static Self {
        static POLICY: OnceLock<Policy> = OnceLock::new();
        POLICY.get_or_init(|| {
            let policy = Policy::new(
                std::env::var("COROQ_ALIAS_OWN").ok().as_deref(),
                std::env::var("COROQ_ALIAS_WHOLE").ok().as_deref(),
                std::env::var("COROQ_ALIAS_SHARE_MIN").ok().as_deref(),
            );
            tracing::info!(
                own_formats = ?policy.own,
                whole_formats = ?policy.whole,
                minimum = policy.min,
                automatic = policy.automatic,
                alike_when_short = alike_when_short(),
                "alias pool formats: members of the own formats never share memory with another member, while the card \
                 has room for them (COROQ_ALIAS_OWN, COROQ_ALIAS_WHOLE, COROQ_ALIAS_SHARE_MIN); short of room, they \
                 share with those of the same format only (COROQ_ALIAS_OWN_ALIKE=0: with every other)"
            );
            policy
        })
    }

    pub(super) fn without_own(&self) -> Self {
        Self {
            own: Vec::new(),
            automatic: false,
            ..self.clone()
        }
    }

    fn with_alike(&self) -> Self {
        Self {
            alike: true,
            automatic: false,
            ..self.clone()
        }
    }

    pub(super) fn short_of_room(&self, alike: bool) -> Vec<(Self, &'static str)> {
        let alike = alike.then(|| (self.with_alike(), "sharing with those of the same format only"));
        alike.into_iter().chain([(self.without_own(), "sharing with every other")]).collect()
    }

    pub(super) fn isolates(&self, format: i32) -> bool {
        self.own.contains(&format)
    }

    pub(super) fn restrict(&self, formats: &[i32], pages: &[Vec<[usize; 2]>], shares: &mut [Vec<bool>]) -> u64 {
        let n = formats.len();
        let own: Vec<bool> = formats.iter().map(|f| self.own.contains(f)).collect();
        let whole: Vec<bool> = formats.iter().map(|f| self.whole.contains(f)).collect();
        let fractions = self.min > 0.0 || whole.iter().any(|&w| w);
        let mut kept_apart = 0;
        for i in 0..n {
            for j in i + 1..n {
                if !shares[i][j] {
                    continue;
                }
                let apart = ((own[i] || own[j]) && !(self.alike && formats[i] == formats[j]))
                    || (fractions && {
                        let smaller = if pages[i].len() <= pages[j].len() { i } else { j };
                        let fraction = common(&pages[i], &pages[j]) as f64 / pages[smaller].len().max(1) as f64;
                        let min = if whole[i] || whole[j] { 1.0 } else { self.min };
                        fraction < min
                    });
                if apart {
                    shares[i][j] = false;
                    shares[j][i] = false;
                    kept_apart += 1;
                }
            }
        }
        kept_apart
    }

    pub(super) fn protected_bytes(&self, members: impl Iterator<Item = (i32, u64)>) -> u64 {
        members
            .filter_map(|(format, size)| self.own.contains(&format).then_some(size))
            .sum()
    }

    pub(super) fn fits(&self, memory: Option<Figures>, bytes: u64) -> bool {
        !self.automatic
            || memory.is_some_and(|f| bytes <= f.optional_target().saturating_sub(f.used).saturating_sub(f.reserve()))
    }
}

pub(super) fn alike_when_short() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_ALIAS_OWN_ALIKE").as_deref().map(str::trim) != Ok("0"))
}

fn common(a: &[[usize; 2]], b: &[[usize; 2]]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKED: i32 = 26;
    const HALF_FLOAT: i32 = 10;

    fn sharing(policy: &Policy) -> Vec<(usize, usize)> {
        let formats = [PACKED, HALF_FLOAT, PACKED, HALF_FLOAT];
        let mut shares: Vec<Vec<bool>> = (0..4).map(|i| (0..4).map(|j| i != j).collect()).collect();
        let kept_apart = policy.restrict(&formats, &vec![Vec::new(); 4], &mut shares);
        let pairs: Vec<(usize, usize)> =
            (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).filter(|&(i, j)| shares[i][j] && shares[j][i]).collect();
        assert_eq!(kept_apart as usize + pairs.len(), 6);
        pairs
    }

    #[test]
    fn members_of_the_own_formats_share_with_none_then_with_their_like_then_with_all() {
        let policy = Policy::new(None, None, None);
        assert_eq!(sharing(&policy), [(1, 3)]);
        assert_eq!(sharing(&policy.with_alike()), [(0, 2), (1, 3)]);
        assert_eq!(sharing(&policy.without_own()).len(), 6);
    }

    #[test]
    fn short_of_room_the_same_format_comes_before_every_other() {
        let policy = Policy::new(None, None, None);
        let tries = |alike| -> Vec<usize> { policy.short_of_room(alike).iter().map(|(p, _)| sharing(p).len()).collect() };
        assert_eq!(tries(true), [2, 6]);
        assert_eq!(tries(false), [6]);
        assert!(!policy.fits(None, 1));
        assert!(policy.short_of_room(true).iter().all(|(p, _)| !p.automatic && p.fits(None, u64::MAX)));
    }
}
