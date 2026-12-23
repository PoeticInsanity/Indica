// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::OnceLock;

const FEW: usize = 256;
const OLD_FRAMES: u64 = 600;

pub(super) fn let_go() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_RT_SIZES_LET_GO").ok().is_none_or(|v| v.trim() != "0"))
}

pub(super) struct SizeAnswers<T> {
    by_address: BTreeMap<u64, (T, u64)>,
    swept: u64,
}

impl<T: Clone> SizeAnswers<T> {
    pub(super) const fn new() -> SizeAnswers<T> {
        SizeAnswers { by_address: BTreeMap::new(), swept: 0 }
    }

    pub(super) fn put(&mut self, at: u64, answer: T, frame: u64, let_go: bool) {
        if let_go && self.by_address.len() >= FEW && frame >= self.swept + OLD_FRAMES / 10 {
            self.swept = frame;
            self.by_address.retain(|_, (_, put)| *put + OLD_FRAMES > frame);
        }
        self.by_address.insert(at, (answer, frame));
    }

    pub(super) fn at(&self, from: u64) -> Option<T> {
        self.by_address.get(&from).map(|(answer, _)| answer.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const TWO_HOURS: u64 = 2 * 3600 * 60;

    fn a_game_that_asks_somewhere_else_each_time(let_go: bool) -> (usize, usize) {
        let mut answers = SizeAnswers::new();
        let (mut most, mut held) = (0, Vec::new());
        for frame in (0..TWO_HOURS).step_by(20) {
            let answer = Arc::new(frame);
            held.push(Arc::downgrade(&answer));
            answers.put(0x1_0000 + 8 * frame, answer, frame, let_go);
            most = most.max(answers.by_address.len());
            assert_eq!(answers.at(0x1_0000 + 8 * frame).as_deref(), Some(&frame));
            assert!(answers.at(0x1_0000 + 8 * frame.saturating_sub(500)).is_some(), "copied within 500 frames: {frame}");
        }
        (most, held.iter().filter(|w| w.strong_count() > 0).count())
    }

    #[test]
    fn sizes_asked_at_ever_new_addresses_do_not_pile_up() {
        let (most, held) = a_game_that_asks_somewhere_else_each_time(true);
        assert!(most <= FEW + 1 && held <= FEW, "{most} at most, {held} at the end");
        let (_, held) = a_game_that_asks_somewhere_else_each_time(false);
        assert_eq!(held as u64, TWO_HOURS / 20);
    }

    #[test]
    fn a_few_addresses_used_in_turn_keep_their_last_answer_however_old() {
        let mut answers = SizeAnswers::new();
        (0..200).for_each(|n| answers.put(n, n, 10, true));
        answers.put(5, 1000, TWO_HOURS, true);
        assert_eq!((answers.at(5), answers.at(6), answers.at(200)), (Some(1000), Some(6), None));
    }
}
