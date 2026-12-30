// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use super::{COMPILED_WITHIN, Context, Kind, SMALL_LINES};
use crate::presentation::upscale::ahead::PATIENCE;
use crate::presentation::upscale::dlss::{self, FFX_AUTO_EXPOSURE, FFX_DEPTH_INVERTED, FFX_HDR, FFX_OK};

const PART: &str = "COROQ_TEST_DLSS_START";
const FULL: &str = "first, the card full";
const PROGRAM: &str = "coroq-dlss-start.exe";
const OUTPUT: [u32; 2] = [2560, 1440];
const QUALITY: [u32; 2] = [1712, 960];
const AT_ONCE: Duration = Duration::from_secs(1);
const MOST: Duration = Duration::from_secs(90);

fn native() -> PathBuf {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").expect("run by cargo");
    Path::new(&crate_folder).ancestors().nth(3).expect("the tree").join(r"bin\native")
}

fn kernels(folder: &Path) -> usize {
    let Ok(inside) = std::fs::read_dir(folder) else { return 0 };
    inside
        .flatten()
        .map(|entry| entry.path())
        .map(|path| if path.is_dir() { kernels(&path) } else { usize::from(path.extension().is_some_and(|e| e == "bin")) })
        .sum()
}

fn context([width, height]: [u32; 2]) -> *mut c_void {
    let flags = FFX_HDR | FFX_DEPTH_INVERTED | FFX_AUTO_EXPOSURE;
    let desc = [dlss::CREATE_UPSCALE as u32, 0, 0, 0, flags, width, height, OUTPUT[0], OUTPUT[1], 0];
    let mut context = null_mut();
    assert_eq!(dlss::create_context(&mut context, desc.as_ptr().cast(), null()), FFX_OK);
    context
}

pub(super) fn card_is_full() -> bool {
    std::env::var(PART).is_ok_and(|part| part == FULL)
}

fn start(part: &str) {
    let first = part != "second";
    let host = crate::host::host().expect("a Direct3D 12 device");
    let began = Instant::now();
    dlss::prepare().expect("NGX");
    println!("NGX started in {} ms", began.elapsed().as_millis());
    let began = Instant::now();
    let mut left = context(QUALITY);
    let mut kept = context(OUTPUT);
    let asked = began.elapsed();
    dlss::destroy_context(&mut left, null());
    let let_go = began.elapsed();
    let ctx = unsafe { &*kept.cast::<Context>() };
    let ready = ctx.ahead.ends_within(PATIENCE);
    let held = began.elapsed();
    println!("two contexts in {} ms, the end of one after {} ms", asked.as_millis(), let_go.as_millis());
    println!("a picture that comes at once is held {} ms, ready: {ready}", held.as_millis());
    assert!(ctx.ahead.ends_within(MOST));
    let whole = began.elapsed();
    let made = ctx.ahead.take();
    println!("the features of the other in {} ms, without holding any", whole.as_millis());
    let both = [(Kind::Super, OUTPUT), (Kind::Reconstruction, OUTPUT)];
    assert_eq!(made.iter().map(|f| (f.kind, f.render)).collect::<Vec<_>>(), both[..if card_is_full() { 1 } else { 2 }]);
    assert!(let_go < AT_ONCE && held < PATIENCE + AT_ONCE);
    assert_eq!(whole >= COMPILED_WITHIN, first);
    drop(made);
    dlss::destroy_context(&mut kept, null());
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
#[ignore = "makes DLSS's features on this machine's RTX 50 with an empty and then a kept cache of the driver, one minute"]
fn no_picture_waits_for_what_the_driver_compiles_at_the_first_start() {
    starts("no_picture_waits_for_what_the_driver_compiles_at_the_first_start", ["first", "second"]);
}

#[test]
#[ignore = "makes DLSS's features on this machine's RTX 50 with an empty and then a kept cache of the driver, one minute"]
fn a_full_card_has_the_driver_compile_at_the_first_start_too() {
    assert!(SMALL_LINES < OUTPUT[1]);
    starts("a_full_card_has_the_driver_compile_at_the_first_start_too", [FULL, "second"]);
}

fn starts(name: &str, parts: [&str; 2]) {
    if let Ok(part) = std::env::var(PART) {
        return start(&part);
    }
    let root = std::env::temp_dir().join(format!("coroq-dlss-start-{}", std::process::id()));
    let folders = [("APPDATA", root.join("Roaming")), ("LOCALAPPDATA", root.join("Local"))];
    for (_, folder) in &folders {
        std::fs::create_dir_all(folder).expect("a folder");
    }
    std::fs::copy(std::env::current_exe().expect("this program"), root.join(PROGRAM)).expect("its copy");
    let failed = parts.into_iter().find_map(|part| {
        let output = Command::new(root.join(PROGRAM))
            .args(["--exact", &format!("{}::{name}", module_path!().split_once("::").expect("a module").1)])
            .args(["--nocapture", "--test-threads=1", "--include-ignored"])
            .envs(folders.clone())
            .env(PART, part)
            .env("COROQ_DLSS_RR", "1")
            .env("COROQ_DLSS_PATH", native().join("streamline"))
            .output()
            .expect("a process of its own");
        let (said, wrong) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        println!("===== {part} start: {} compiled kernels kept by the driver", kernels(&root.join(r"Roaming\NVIDIA\ComputeCache")));
        said.lines().filter(|line| line.contains(" ms")).for_each(|line| println!("{line}"));
        let passed = output.status.success() && said.contains("1 passed");
        (!passed).then(|| format!("{}\n{said}\n{wrong}", output.status))
    });
    std::fs::remove_dir_all(root).expect("its folder");
    if let Some(why) = failed {
        panic!("{why}");
    }
}
