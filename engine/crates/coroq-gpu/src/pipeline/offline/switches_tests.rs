// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;

use coroq_shader::SWITCHES;
use coroq_shader::emit::key::{LATER_SWITCHES, makers_switches};
use coroq_shader::emit::was;

use super::super::shader_cache::{TranslationProfile, build_with};
use super::{context_with, facts};

const CHILD: &str = "COROQ_TEST_SWITCHES_CHILD";

fn in_a_process_of_its_own(name: &str) {
    let folder = std::env::temp_dir().join(format!("coroq-{name}-{}", std::process::id()));
    let name = format!("{}::{name}", module_path!());
    std::fs::create_dir_all(&folder).expect("an empty folder");
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command.args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"]);
    for switch in SWITCHES.iter().chain(LATER_SWITCHES).copied().chain(makers_switches()) {
        command.env_remove(switch);
    }
    let output = command.env(CHILD, "1").env("COROQ_SHADER_REPLACE", &folder).output().expect("a process");
    let _ = std::fs::remove_dir(&folder);
    let said = String::from_utf8_lossy(&output.stdout);
    let passed = output.status.success() && said.contains("1 passed");
    assert!(passed, "{}\n{said}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
}

#[test]
fn two_values_of_a_switch_share_neither_a_program_nor_a_preparation() {
    if std::env::var_os(CHILD).is_none() {
        return in_a_process_of_its_own("two_values_of_a_switch_share_neither_a_program_nor_a_preparation");
    }
    facts::stand_in("coroq-engine.exe", TranslationProfile::Nvidia, true, 0x2484).expect("a card stands in");
    let with = |switch: &str, value: &str| {
        unsafe { std::env::set_var(switch, value) };
        let source = build_with(true);
        let context = context_with(b"no card", None, &source).expect("a context");
        unsafe { std::env::remove_var(switch) };
        (source, context)
    };
    let unset = build_with(true);
    for switch in SWITCHES.iter().copied().chain(makers_switches()) {
        let (off, on) = (with(switch, "0"), with(switch, "1"));
        assert_ne!(off.0, on.0, "{switch}: every program keeps its key");
        assert_ne!(off.1, on.1, "{switch}: the preparation keeps its key");
        assert!(off.0 != unset && on.0 != unset, "{switch}: set or not, every program keeps its key");
    }
}

#[test]
fn the_lists_of_the_programs_count_in_a_preparation_and_not_in_one_of_a_version_before_them() {
    if std::env::var_os(CHILD).is_none() {
        return in_a_process_of_its_own("the_lists_of_the_programs_count_in_a_preparation_and_not_in_one_of_a_version_before_them");
    }
    unsafe { std::env::set_var("COROQ_MESH_FOLD", "0") };
    facts::stand_in("coroq-engine.exe", TranslationProfile::AmdRdna3, true, 0x744c).expect("a card stands in");
    let source = build_with(true);
    let context = || context_with(b"no card", None, &source).expect("a context");
    assert_eq!(context(), context());
    assert_ne!(context(), was::before(context));
}
