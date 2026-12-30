// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::{FailureKind, HostFailure};
use crate::memory::copy_back::buffers::{Case, item_block, item_source, texture_buffer};

static END: Mutex<Option<(FailureKind, u32, String)>> = Mutex::new(None);

fn the_run_ends(failure: &HostFailure) -> ! {
    *END.lock().unwrap() = Some((failure.kind, failure.code, failure.text.to_owned()));
    loop {
        std::thread::park();
    }
}

fn the_run_ends_as_a_loss(read: impl FnOnce() -> Result<usize, &'static str> + Send + 'static) {
    let reading = std::thread::spawn(read);
    let since = Instant::now();
    while END.lock().unwrap().is_none() {
        assert!(!reading.is_finished(), "the run went on: {:?}", reading.join());
        assert!(since.elapsed() < Duration::from_secs(20), "neither an answer nor an end");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (kind, code, text) = END.lock().unwrap().take().expect("an end");
    println!("{text}");
    assert_eq!((kind, code), (FailureKind::Removed, 0x887A_0005), "{text}");
    assert!(text.contains("found as a texture was read back"), "{text}");
}

#[test]
fn a_texture_read_back_from_a_card_that_is_gone_ends_the_run_as_its_loss() {
    if !is_the_child() {
        let name = "a_texture_read_back_from_a_card_that_is_gone_ends_the_run_as_its_loss";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    crate::host::on_failure(the_run_ends);
    let depth = texture(R32_TYPELESS, DEPTH, 0) as usize;
    assert_eq!(texture_buffer(depth, Case::ReadMap), Err("a depth or multisampled texture"));
    assert!(END.lock().unwrap().is_none(), "the card works");
    let [water, item] = [(); 2].map(|()| texture(R32_UINT, UNORDERED, 0) as usize);
    let source = item_source(item).expect("a texture the card writes");
    assert!(crate::host::remove_device_for_test());
    the_run_ends_as_a_loss(move || texture_buffer(water, Case::WaterTarget));
    the_run_ends_as_a_loss(move || item_block(source, 0, 0, 1024, 0));
}
