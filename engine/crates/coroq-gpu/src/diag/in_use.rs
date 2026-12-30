// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

type Chosen = BTreeMap<&'static str, String>;

static CHOSEN: Mutex<Chosen> = Mutex::new(Chosen::new());

fn all() -> MutexGuard<'static, Chosen> {
    CHOSEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn chose(setting: &'static str, value: impl ToString) {
    all().insert(setting, value.to_string());
}

pub fn chosen() -> BTreeMap<&'static str, String> {
    all().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_value_an_automatic_setting_took_is_the_one_told() {
        chose("a_test_of_the_values_in_use", 5);
        chose("a_test_of_the_values_in_use", "8");
        assert_eq!(chosen().get("a_test_of_the_values_in_use").map(String::as_str), Some("8"));
    }
}
