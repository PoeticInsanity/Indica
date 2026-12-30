// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::channel;

use super::*;
use crate::diag::long_present::{Part, spent_in};

const BEFORE: u32 = 4;
const HELD_FOR: Duration = Duration::from_millis(300);

fn while_another_has<T>(taken: impl FnOnce() -> T + Send + 'static, part: Part, work: impl FnOnce()) -> Duration {
    let (tell, told) = channel();
    let other = std::thread::spawn(move || {
        let _taken = taken();
        tell.send(()).expect("somebody waits for it");
        std::thread::sleep(HELD_FOR);
    });
    told.recv().expect("it is held");
    let spent = spent_in(part, work);
    other.join().expect("it was held");
    spent
}

fn plays() {
    let mut title = generating_with_a_stand_in();
    let host = title.host;
    title.apart = true;
    title.settled();
    for n in 1..=BEFORE {
        assert!(title.frame(n, false), "frame {n}");
        title.settled();
    }
    let alone = spent_in(Part::Present, || assert!(title.frame(BEFORE + 1, false)));
    title.settled();
    println!("in Present, on the title's thread: {alone:?}");
    let next = BEFORE + 2;
    title.draws(next as usize % 2, None, next as i32, &vectors);
    *held(&SUBMITTED) = Some(Some(title.inputs()));
    let behind = while_another_has(|| held(&PRESENTING), Part::Generator, || assert!(title.presents(next)));
    assert!(behind >= HELD_FOR / 2, "the lock on the generated images: {behind:?}");
    title.landed();
    title.settled();
    let queue = PresentQueue::for_test(host);
    let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let signals = || queue.signal(&fence, 1).expect("a signal");
    let behind = while_another_has(|| queue.sent_for_test(), Part::PresentQueue, signals);
    assert!(behind >= HELD_FOR / 2, "the lock on the presenting queue: {behind:?}");
    title.ends();
}

#[test]
fn a_present_that_stands_behind_a_lock_is_told_which() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1")];
    let (_, ended_well) = in_a_process_of_its_own(module_path!(), "a_present_that_stands_behind_a_lock_is_told_which", "0", &more);
    assert!(ended_well);
}
