// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const MESSAGES: usize = 32;

pub(super) struct Said {
    messages: Vec<(String, u64)>,
    others: u64,
}

impl Said {
    pub(super) const fn new() -> Self {
        Self { messages: Vec::new(), others: 0 }
    }

    pub(super) fn count(&mut self, text: &str) -> u64 {
        let message = without_figures(text);
        if let Some((_, times)) = self.messages.iter_mut().find(|(known, _)| *known == message) {
            *times += 1;
            return *times;
        }
        if self.messages.len() == MESSAGES {
            self.others += 1;
            return self.others;
        }
        self.messages.push((message, 1));
        1
    }
}

fn without_figures(text: &str) -> String {
    let figure = |word: &str| word.contains(|c: char| c.is_ascii_digit());
    text.split_whitespace().map(|word| if figure(word) { "#" } else { word }).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::{MESSAGES, Said, without_figures};

    fn refused(frame: u32) -> String {
        format!("Sleep() called for frame: {frame} but expected frame: {}\n", frame - 1)
    }

    #[test]
    fn a_message_is_the_same_whatever_its_figures() {
        assert_eq!(without_figures(&refused(1084)), without_figures(&refused(91)));
        assert_eq!(without_figures("fence 0x7ff8a1b2 at 3.5 ms"), "fence # at # ms");
        assert_ne!(without_figures("the queue is full"), without_figures("the queue is lost"));
    }

    #[test]
    fn a_later_cause_is_said_after_thousands_of_an_earlier_one() {
        let mut said = Said::new();
        let lines = (1..=10_000).filter(|&n| said.count(&refused(n)).is_power_of_two()).count();
        assert_eq!(lines, 14);
        assert_eq!(said.count("The swap chain is lost"), 1);
        assert_eq!(said.count(&refused(20_000)), 10_001);
    }

    #[test]
    fn messages_that_never_repeat_stay_bounded_and_said() {
        let mut said = Said::new();
        let word = |n: usize| "x".repeat(n + 1);
        assert!((0..MESSAGES).all(|n| said.count(&word(n)) == 1));
        assert_eq!((MESSAGES..MESSAGES + 4).map(|n| said.count(&word(n))).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(said.messages.len(), MESSAGES);
        assert_eq!(said.count(&word(0)), 2);
    }
}
