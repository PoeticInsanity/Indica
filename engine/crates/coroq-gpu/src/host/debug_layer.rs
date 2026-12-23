// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{LazyLock, Mutex};

const EACH: u64 = 4;

static SAID: LazyLock<Mutex<HashMap<(i32, u64), u64>>> = LazyLock::new(Default::default);

fn without_numbers(text: &str) -> u64 {
    let mut kind = DefaultHasher::new();
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        let word = if word.starts_with(|c: char| c.is_ascii_digit()) { "0" } else { word };
        word.hash(&mut kind);
    }
    kind.finish()
}

pub(super) fn worth_a_line(id: i32, text: &str) -> Option<u64> {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let times = said.entry((id, without_numbers(text))).or_insert(0);
    *times += 1;
    (*times <= EACH || times.is_power_of_two()).then_some(*times)
}

#[cfg(test)]
pub(crate) fn messages() -> u64 {
    SAID.lock().unwrap_or_else(|e| e.into_inner()).values().sum()
}

#[test]
fn a_message_said_again_with_other_numbers_gets_fewer_and_fewer_lines() {
    let one = |i: u32| format!("Resource 0x{i:016X} (ID3D12Resource) of list {i}: Layout 3 where 5 was expected");
    let lines: Vec<u64> = (0..100).filter_map(|i| worth_a_line(i32::MIN, &one(i))).collect();
    assert_eq!(lines, [1, 2, 3, 4, 8, 16, 32, 64]);
    assert_eq!(worth_a_line(i32::MIN, "Resource of another kind"), Some(1));
    assert_eq!(worth_a_line(i32::MIN + 1, &one(0)), Some(1));
}
