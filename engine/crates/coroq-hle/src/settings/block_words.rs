// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::OsStr;
use std::sync::{LazyLock, Mutex};

use coroq_game::settings::SETTINGS_BLOCK_LEN;

const SWITCH: &str = "COROQ_SETTINGS_CALLS";
const WORDS: usize = SETTINGS_BLOCK_LEN / 4;
const A_LINE: usize = 32;

static ON: LazyLock<bool> = LazyLock::new(|| asked(std::env::var_os(SWITCH).as_deref()));
static SEEN: Mutex<Seen> = Mutex::new(Seen { applies: 0, given: Vec::new(), put: Vec::new() });

struct Seen {
    applies: u32,
    given: Vec<u32>,
    put: Vec<u32>,
}

fn asked(value: Option<&OsStr>) -> bool {
    value == Some(OsStr::new("1"))
}

unsafe fn words(block: *const u8) -> Vec<u32> {
    (0..WORDS).map(|i| unsafe { block.cast::<u32>().add(i).read_unaligned() }).collect()
}

fn all(words: &[u32]) -> Vec<String> {
    words.iter().enumerate().filter(|(_, v)| **v != 0).map(|(i, v)| format!("+{:x} {v:x}", 4 * i)).collect()
}

fn changed(from: &[u32], to: &[u32]) -> String {
    let each = from.iter().zip(to).enumerate().filter(|(_, (a, b))| a != b);
    let said: Vec<String> = each.map(|(i, (a, b))| format!("+{:x} {a:x}>{b:x}", 4 * i)).collect();
    if said.is_empty() { "nothing".into() } else { said.join(" ") }
}

pub(super) unsafe fn given(block: *const u8) {
    if !*ON {
        return;
    }
    let now = unsafe { words(block) };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.applies += 1;
    if seen.put.is_empty() {
        tracing::info!("title settings: each apply is said ({SWITCH}=1); the first one, words that are not 0:");
        for line in all(&now).chunks(A_LINE) {
            tracing::info!("title settings: {}", line.join(" "));
        }
    } else {
        tracing::info!("title settings: apply {}, changed by the title: {}", seen.applies, changed(&seen.put, &now));
    }
    seen.given = now;
}

pub(super) unsafe fn put(block: *const u8) {
    if !*ON {
        return;
    }
    let now = unsafe { words(block) };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    tracing::info!("title settings: apply {}, changed by Indica: {}", seen.applies, changed(&seen.given, &now));
    seen.put = now;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gives_each_word_that_changed_and_where() {
        assert_eq!(changed(&[1, 2, 3], &[1, 2, 3]), "nothing");
        assert_eq!(changed(&[1, 2, 3, 0], &[1, 0x20, 3, 7]), "+4 2>20 +c 0>7");
        assert_eq!(all(&[0, 5, 0, 0xFF]), ["+4 5", "+c ff"]);
    }

    #[test]
    fn the_applies_are_said_only_on_request() {
        for off in [None, Some("0"), Some(""), Some("on")] {
            assert!(!asked(off.map(OsStr::new)), "{off:?}");
        }
        assert!(asked(Some(OsStr::new("1"))));
    }

    #[test]
    fn a_whole_block_is_read() {
        let block: Vec<u32> = (0..WORDS as u32).collect();
        assert_eq!(unsafe { words(block.as_ptr().cast()) }, block);
    }
}
