// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{Built, Job, Left, STUCK_EXIT, Step, Stop, Told, blobs, created, end_now, leave, leave_stuck, waiting_tests};
use crate::pipeline::guard;

const CHILD: &str = "COROQ_TEST_STUCK_IN";
const REST: &str = "COROQ_TEST_STUCK_REST";
const STOP: &str = "COROQ_TEST_STUCK_STOP";
const ENDS: &str = "COROQ_TEST_STUCK_ENDS";
const FLIGHT: &str = "pipelines-in-flight.txt";
const SUSPECTS: &str = "pipelines-suspect.txt";
const STOPPED: &str = "pipelines-stopped-alone.txt";
const ASIDE: &str = "aside.txt";
const LEFT: u32 = 7;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("coroq-stuck-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        Folder(folder)
    }

    fn holds(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn prepares(folder: &Path, rest: u64, stop: Option<u64>) -> (u32, String) {
    prepares_with(folder, rest, stop, false)
}

fn prepares_with(folder: &Path, rest: u64, stop: Option<u64>, ends: bool) -> (u32, String) {
    let test = format!("{}::a_program_that_never_ends_is_set_aside", module_path!().split_once("::").expect("a module").1);
    let mut child = Command::new(std::env::current_exe().expect("the tests' program"));
    child.args(["--exact", &test, "--nocapture", "--test-threads=1"]).env("COROQ_HOST_DEVICE", "0");
    child.env(CHILD, folder).env(guard::LIST_FOR_TEST, folder.join(ASIDE)).env(REST, rest.to_string());
    if let Some(stop) = stop {
        child.env(STOP, stop.to_string());
    }
    if ends {
        child.env(ENDS, "1");
    }
    let output = child.output().expect("a process");
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    (output.status.code().unwrap_or(-1) as u32, said)
}

fn the_child(folder: PathBuf) {
    let seconds = |name| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_secs);
    let plan = waiting_tests::plan(6, 0, 6, 0);
    let endless = plan.jobs[2].key.to_string();
    blobs::use_pipeline_cache(folder);
    guard::settle_last_end();
    guard::journal_start();
    let (stop, gone, began) = (AtomicBool::new(false), AtomicBool::new(false), Instant::now());
    let make = |job: &Job, _: &mut created::Resolution| {
        let name = job.key.to_string();
        if guard::listed(&name).is_none() {
            let _gate = guard::gate(&name);
            let _call = blobs::call("create", &name);
            while name == endless && std::env::var_os(ENDS).is_none() {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        Ok(Left::NoBlob)
    };
    std::thread::scope(|scope| {
        if let Some(after) = seconds(STOP) {
            let stop = &stop;
            scope.spawn(move || {
                std::thread::sleep(after);
                stop.store(true, Ordering::Release);
            });
        }
        let halt = Stop { asked: &stop, wait: Some(Duration::from_millis(200)), rest: seconds(REST).filter(|r| !r.is_zero()) };
        let mut built = Built::new(6, 2);
        plan.pass(&[0, 1, 2, 3, 4, 5], 2, "stuck", &halt, &gone, &make, |step| {
            let mut ends = |told: Told<'_>| -> std::io::Result<()> {
                match told {
                    Told::Stuck(built) => {
                        println!("made {}, left {}", built.done, built.left());
                        end_now(STUCK_EXIT)
                    }
                    _ => end_now(LEFT),
                }
            };
            match step {
                Step::Made(..) => built.done += 1,
                Step::Leaves(under_way) => leave(&mut built, under_way, began, &mut ends)?,
                Step::Stuck(found) => leave_stuck(&mut built, &found, began, &mut ends)?,
            }
            Ok(())
        })
        .expect("a pass");
        println!("made {}, left {}", built.done, built.left());
    });
    guard::journal_stop();
}

#[test]
fn a_program_that_never_ends_is_set_aside() {
    if let Some(folder) = std::env::var_os(CHILD) {
        return the_child(folder.into());
    }
    let folder = Folder::new("aside");
    let endless = waiting_tests::plan(6, 0, 6, 0).jobs[2].key.to_string();
    let (code, said) = prepares(&folder.0, 2, None);
    assert_eq!(code, STUCK_EXIT, "{said}");
    assert!(said.contains("made 5, left 1"), "{said}");
    assert!(folder.holds(FLIGHT).contains(&endless), "nothing remembers it");
    assert_eq!(folder.holds(ASIDE), "", "set aside at once");

    let (code, said) = prepares(&folder.0, 2, None);
    assert_eq!(code, STUCK_EXIT, "{said}");
    let aside = folder.holds(ASIDE);
    assert!(aside.contains(&endless) && aside.lines().filter(|l| !l.starts_with('#')).count() == 1, "{aside}");
    assert_eq!([FLIGHT, SUSPECTS, STOPPED].map(|file| folder.holds(file)), [const { String::new() }; 3]);

    let (code, said) = prepares(&folder.0, 2, None);
    assert!(code == 0 && said.contains("made 6, left 0"), "{code:#x}\n{said}");
}

#[test]
fn a_player_who_starts_again_does_not_meet_it_again_without_end() {
    let endless = waiting_tests::plan(6, 0, 6, 0).jobs[2].key.to_string();
    let folder = Folder::new("again");
    for turn in 1..=3 {
        let (code, said) = prepares(&folder.0, 20, Some(8));
        assert_eq!(code, LEFT, "{turn}: {said}");
        let held = [FLIGHT, SUSPECTS, STOPPED, ASIDE].map(|file| folder.holds(file).contains(&endless));
        let expected = [[true, false, false, false], [false, true, true, false], [false, false, false, true]];
        assert_eq!(held, expected[turn - 1], "{turn}: {said}");
    }
    let (code, said) = prepares(&folder.0, 20, None);
    assert!(code == 0 && said.contains("made 6, left 0"), "{code:#x}\n{said}");

    let folder = Folder::new("slow");
    for _ in 0..2 {
        assert_eq!(prepares(&folder.0, 20, Some(8)).0, LEFT);
    }
    assert!(folder.holds(STOPPED).contains(&endless));
    let (code, said) = prepares_with(&folder.0, 20, None, true);
    assert!(code == 0 && said.contains("made 6, left 0"), "{code:#x}\n{said}");
    assert_eq!([FLIGHT, SUSPECTS, STOPPED, ASIDE].map(|file| folder.holds(file)), [const { String::new() }; 4], "slow, not endless");

    let folder = Folder::new("no-suspect");
    std::fs::write(folder.0.join(STOPPED), format!("{endless}\n")).expect("a note");
    for turn in 1..=2 {
        assert_eq!(prepares(&folder.0, 20, Some(8)).0, LEFT);
        assert_eq!(folder.holds(ASIDE), "", "{turn}: a note left by another time counts for a stop");
    }

    let folder = Folder::new("as-before");
    for _ in 0..2 {
        assert_eq!(prepares(&folder.0, 0, Some(8)).0, LEFT);
        assert_eq!([FLIGHT, ASIDE].map(|file| folder.holds(file)), [const { String::new() }; 2]);
    }
}
