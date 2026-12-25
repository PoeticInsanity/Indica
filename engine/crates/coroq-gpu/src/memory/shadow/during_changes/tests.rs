// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, mpsc};
use std::time::Duration;

use super::super::tests::{LEN, a_buffer};
use super::super::{Cause, Found, Registered, Shadow, buffers_mut, found, held, insert, unregister, view_extent};
use super::{asked, asked_by_this_thread};

const RESOURCE: usize = 0x5E_A7ED;
const LONG: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(200);

fn asked_while_the_table_is_held<R: Send + 'static>(
    on: bool,
    wait: Duration,
    ask: impl FnOnce() -> R + Send + 'static,
) -> (bool, R) {
    let (told, answers) = mpsc::channel();
    let table = buffers_mut(Cause::Store);
    let asking = std::thread::spawn(move || {
        asked_by_this_thread(on);
        told.send(ask()).unwrap();
    });
    let early = answers.recv_timeout(wait).ok();
    drop(table);
    let answered = early.is_some();
    let answer = early.unwrap_or_else(|| answers.recv().unwrap());
    asking.join().unwrap();
    (answered, answer)
}

#[test]
fn the_switch_is_off_unless_one() {
    assert!(asked(Some("1")) && asked(Some(" 1 ")));
    assert!(!asked(None) && !asked(Some("0")) && !asked(Some("")) && !asked(Some("on")));
}

#[test]
fn a_buffer_is_known_while_another_thread_holds_the_table() {
    let start = 0x65_5A00_0000u64;
    insert(RESOURCE, start, 0x2_0008, Registered::Mirrored);
    let ask = move || [held(start + 64, 256), held(start + 0x2_0000, 64), held(start - 64, 32)];
    assert_eq!(asked_while_the_table_is_held(true, LONG, ask), (true, [true, false, false]));
    assert_eq!(asked_while_the_table_is_held(false, SHORT, ask), (false, [true, false, false]));
    let ask = move || [0x2_0010, 0x2_0020, 0x1_0000].map(|width| view_extent(start, width, start + 0x2_0008));
    let widths = [0x2_0008, 0x2_0020, 0x1_0000];
    assert_eq!(asked_while_the_table_is_held(true, LONG, ask), (cfg!(not(feature = "diagnostics")), widths));
    assert_eq!(asked_while_the_table_is_held(false, SHORT, ask), (false, widths));
    unregister(RESOURCE, start);
    assert!(!held(start + 64, 256));
}

#[test]
fn a_copy_is_found_while_another_thread_holds_the_table() {
    let _alone = crate::host::software_device_alone();
    for fed in [false, true] {
        let mut title = vec![0u8; LEN];
        let start = 0x66_5A00_1000u64;
        insert(RESOURCE, start, LEN as u64, Registered::Mirrored);
        let mut copy = Shadow::new(a_buffer(), title.as_mut_ptr(), 0, start, LEN as u64);
        copy.fed = fed;
        let copy = Arc::new(copy);
        drop(buffers_mut(Cause::Store).set_shadow((start, RESOURCE), copy.clone()));
        for (on, wait) in [(true, LONG), (false, SHORT)] {
            let expected = copy.clone();
            let ask = move || {
                let answers = [0, LEN as u64 - 256].map(|at| found(start + at, 256).expect("a copy"));
                (answers.each_ref().map(|a| Arc::ptr_eq(a, &expected)), answers.map(|a| matches!(a, Found::Kept(_))))
            };
            let (answered, (same, kept)) = asked_while_the_table_is_held(on, wait, ask);
            assert_eq!((answered, same), (on, [true; 2]), "fed: {fed}");
            assert!(!on || kept == [fed; 2], "fed: {fed}, {kept:?}");
        }
        unregister(RESOURCE, start);
    }
}
