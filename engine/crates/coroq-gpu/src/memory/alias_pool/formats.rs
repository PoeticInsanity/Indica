// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::memory::card_budget::Figures;

#[derive(Clone, Debug)]
pub(super) struct Policy {
    pub(super) own: Vec<i32>,
    whole: Vec<i32>,
    min: f64,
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
                "alias pool formats: members of the own formats never share memory with another member, while the card \
                 has room for them (COROQ_ALIAS_OWN, COROQ_ALIAS_WHOLE, COROQ_ALIAS_SHARE_MIN)"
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
                let apart = own[i]
                    || own[j]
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
