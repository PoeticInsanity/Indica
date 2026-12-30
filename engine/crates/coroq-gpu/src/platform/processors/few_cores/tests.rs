// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::process::CommandExt;
use std::process::Command;

use coroq_shader::emit::key::{effective_settings, hex, signature_of};

use super::*;
use crate::platform::thread_policy::count_by_speed;

const CHILD: &str = "COROQ_TEST_FORM_CHILD";
const WAYS: [&str; 4] = ["game", "preparation", "check", "worker"];
const IDLE: u32 = 0x40;
const BELOW_NORMAL: u32 = 0x4000;

#[test]
fn few_cores_take_lists_once_the_switch_says_how_many() {
    for (by_speed, cores, lists) in [
        (&[4][..], 4, true),
        (&[6], 6, true),
        (&[8], 8, true),
        (&[6, 4], 8, true),
        (&[6, 8], 10, false),
        (&[8, 4], 10, false),
        (&[8, 16], 16, false),
        (&[6, 8, 2], 11, false),
        (&[10], 10, false),
        (&[16], 16, false),
    ] {
        let of = |asked| Choice::of(asked, Some(by_speed), None);
        assert_eq!(of(Some(" 8 ")), Choice { lists, cores: Some(cores), under: LEAST_GIB }, "{by_speed:?}");
        assert!(of(Some(" 1 ")).lists);
        for none in [None, Some("0"), Some("yes")] {
            assert_eq!(of(none), Choice { lists: false, cores: Some(cores), under: LEAST_GIB }, "{none:?}");
        }
    }
    assert_eq!(Choice::of(None, None, None), Choice { lists: false, cores: None, under: LEAST_GIB });
    assert!(Choice::of(Some("1"), None, None).lists);
}

#[test]
fn the_switch_says_how_much_memory_goes_without_the_lists() {
    let under = |asked| Choice::of(None, None, asked).under;
    assert_eq!([Some(" 12 "), Some("0"), Some("1024")].map(under), [12, 0, 1024]);
    assert_eq!([None, Some("yes"), Some("-1"), Some("")].map(under), [LEAST_GIB; 4]);
}

#[test]
fn the_log_says_the_form_and_why() {
    let said = Choice::of(Some("8"), Some(&[6]), Some("12")).line(false);
    for part in ["read through lists", "counts as 6 cores", "under 12 GiB", "24 unless said", "0 unless said", SWITCH, UNDER] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let unasked = Choice::of(None, None, None).line(true);
    assert!(unasked.contains("given to them directly; this PC counts as an unknown number") && unasked.contains("under 24 GiB"));
}

#[test]
fn cores_are_counted_by_speed_in_every_group() {
    let record = |class: u8, group: u16| {
        let mut record = vec![0u8; 48];
        record[4] = 48;
        record[9] = class;
        record[30] = 1;
        record[40..42].copy_from_slice(&group.to_le_bytes());
        record
    };
    let hybrid: Vec<u8> = (0..14).flat_map(|n| record(u8::from(n % 7 < 3), 0)).collect();
    assert_eq!(count_by_speed(&hybrid), Some(vec![6, 8]));
    assert_eq!(count_by_speed(&(0..96).flat_map(|n| record(0, n / 64)).collect::<Vec<_>>()), Some(vec![96]));
    assert_eq!(count_by_speed(&hybrid[..100]), None);
    assert_eq!(count_by_speed(&[]), None);
    let said = this_pc().expect("Windows describes this PC");
    let (gib, cores) = said.split_once(' ').expect("two words");
    assert!(gib.parse::<u64>().unwrap() > 0 && cores.split('+').all(|n| n.parse::<usize>().unwrap() > 0), "{said}");
}

#[test]
fn the_game_and_all_that_prepares_it_choose_alike() {
    if let Ok(way) = std::env::var(CHILD) {
        return say_the_form(&way);
    }
    let four = |set: &[(&str, &str)]| {
        let said = WAYS.map(|way| child(way, set));
        assert!(said.iter().all(|one| *one == said[0]), "{set:?}: {said:#?}");
        said[0].clone()
    };
    let small = four(&[("COROQ_CPU_AS", "2c2t"), (SWITCH, "8")]);
    let lists = four(&[(SWITCH, "1")]);
    let whole = four(&[(SWITCH, "0")]);
    let [short, enough] = ["1048576", "0"].map(|gib| four(&[(UNDER, gib)]));
    let asked = four(&[("COROQ_PROMOTE_BINDINGS", "0")]);
    let here = four(&[]);
    assert!(small.starts_with("lists ") && asked.starts_with("lists "), "{small}, {asked}");
    assert_eq!([&small, &short], [&lists; 2]);
    let unlike = |(one, other): (&str, &str)| one != other;
    assert!(enough.starts_with("direct ") && lists.split(' ').zip(enough.split(' ')).all(unlike), "{lists}, {enough}");
    assert!([&lists, &enough].contains(&&whole), "{whole}");
    assert_eq!(four(&[(UNDER, "0"), (SWITCH, "1")]), lists, "the cores go before the memory");
    assert_eq!(four(&[(UNDER, "24")]), whole);
    for asked in [&[("COROQ_CPU_AS", "2c2t")][..], &[("COROQ_CPU_AS", "2c2t"), (SWITCH, "0")]] {
        assert_eq!(four(asked), whole);
    }
    assert!(four(&[("COROQ_CPU_AS", "2c2t"), (SWITCH, "8"), ("COROQ_PROMOTE_BINDINGS", "1")]).starts_with("direct "));
    assert!(here == lists || here == whole, "{here}");
}

fn child(way: &str, set: &[(&str, &str)]) -> String {
    let name = concat!(module_path!(), "::the_game_and_all_that_prepares_it_choose_alike");
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command.args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"]);
    for name in ["COROQ_CPU_AS", "COROQ_PROMOTE_BINDINGS", SWITCH, UNDER] {
        command.env_remove(name);
    }
    let priority = match way {
        "preparation" => BELOW_NORMAL,
        "worker" => IDLE,
        _ => 0,
    };
    let output = command.envs(set.iter().copied()).env(CHILD, way).creation_flags(priority).output().expect("a process");
    let said = String::from_utf8_lossy(&output.stdout);
    let form = said.lines().find_map(|line| line.split_once("the form is ")).map(|(_, form)| form.to_owned());
    form.unwrap_or_else(|| panic!("{way} {set:?}: {said}\n{}", String::from_utf8_lossy(&output.stderr)))
}

fn say_the_form(way: &str) {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessAffinityMask};
    cpu_as::pose().expect("two cores");
    if matches!(way, "check" | "worker") {
        assert_ne!(unsafe { SetProcessAffinityMask(GetCurrentProcess(), 1) }, 0);
    }
    choose();
    report();
    let form = if coroq_shader::emit::global_promote_bindings_enabled() { "direct" } else { "lists" };
    let signature = hex(&signature_of(&effective_settings()));
    println!("\nthe form is {form} {signature} {}", hex(&crate::pipeline::shader_cache::source_key()));
}
