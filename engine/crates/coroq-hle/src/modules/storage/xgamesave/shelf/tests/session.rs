// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::time::Instant;

use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};

use super::super::super::super::waits;
use super::super::super::slow;
use super::*;

const IMAGE: Duration = Duration::from_millis(16);
const LONG: Duration = Duration::from_millis(500);
const MOST_WRITTEN: u64 = 8 << 20;

fn written() -> u64 {
    let mut io: IO_COUNTERS = unsafe { std::mem::zeroed() };
    assert_ne!(unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) }, 0);
    io.WriteTransferCount
}

#[test]
#[ignore = "a trial that lasts as long as the disk is made to stand: COROQ_SAVE_DISK_STANDS_MS=300,3000,12000,30000"]
fn the_image_goes_on_and_each_save_is_whole_while_the_disk_stands() {
    let stands = slow::asked();
    assert!(!stands.is_empty(), "COROQ_SAVE_DISK_STANDS_MS says how long, or the trial says nothing");
    let before = written();
    let game = game("session");
    let root = game.root();
    let head = bytes(296, 9);
    let longest = Cell::new((Duration::ZERO, ""));
    let ask = |what: &'static str, call: &mut dyn FnMut()| {
        let began = Instant::now();
        call();
        longest.set(longest.get().max((began.elapsed(), what)));
    };
    let mut stood = Vec::new();
    for (nth, stands) in stands.iter().enumerate() {
        std::thread::sleep(slow::BETWEEN + LONG);
        let data = bytes(467_264 + nth, nth as u64 + 1);
        longest.set((Duration::ZERO, ""));
        let (began, mut sent, mut images) = (Instant::now(), None, 0_u32);
        ask("a save sent", &mut || {
            sent = Some(game.send("SARC0015", &nth.to_string(), &[(HEAD, Some(&head)), (DATA, Some(&data))]));
        });
        let mut sent = sent.unwrap();
        while sent.status() == PENDING {
            match images % 30 {
                0 => ask("the list of the saves", &mut || assert_eq!(list(&root)[0].1, nth.to_string())),
                10 => ask("the parts of a save", &mut || assert_eq!(blob_list(&root, "SARC0015").len(), 2)),
                20 => ask("a save read back", &mut || {
                    assert!(whole(&root, "SARC0015").unwrap() == owned(&[(DATA, &data), (HEAD, &head)]));
                }),
                _ => {}
            }
            images += 1;
            std::thread::sleep(IMAGE);
        }
        let took = began.elapsed();
        assert_eq!(sent.done(), S_OK);
        assert!(took >= *stands, "told as written after {took:?}, the disk stood {stands:?}");
        let (number, display, blobs) = on_the_disk(&root, "SARC0015").unwrap();
        assert_eq!((number, display), (nth as u64 + 1, nth.to_string()));
        assert!(blobs == owned(&[(DATA, &data), (HEAD, &head)]), "the disk holds what was sent, to the byte");
        let (call, what) = longest.get();
        println!("the disk stood {stands:?}: {images} images, longest call {call:?} ({what}), told as written after {took:?}");
        stood.push((*stands, call, what));
    }
    let bytes = written() - before;
    println!("{bytes} bytes written in all");
    assert!(bytes < MOST_WRITTEN, "{bytes} bytes written");
    let waited: Vec<_> = stood.iter().filter(|(_, call, _)| *call >= LONG).collect();
    assert!(waited.is_empty(), "the image waited for the disk: {waited:?}");
}

#[test]
#[ignore = "a trial of its own process: COROQ_DISK_STANDS=files:900@0,files:900@1,saves:900@2"]
fn the_title_s_files_and_the_saves_stand_when_the_disk_is_made_to() {
    let took = |what: &mut dyn FnMut()| {
        let began = Instant::now();
        what();
        began.elapsed()
    };
    let (held, began) = (Duration::from_millis(400), Instant::now());
    let mut open = || drop(waits::Asked::file(&[u16::from(b'a')]));
    assert!(took(&mut open) < held, "nothing stands before the world is shown");
    coroq_base::disk_stands::begins();
    let shown = Instant::now();
    assert!(took(&mut open) >= held);
    std::thread::sleep(Duration::from_millis(1_100).saturating_sub(shown.elapsed()));
    assert!(took(&mut || drop(waits::Asked::read(1))) >= held);
    assert!(took(&mut || drop(lock_storage())) < held, "another place goes on");
    std::thread::sleep(Duration::from_millis(2_100).saturating_sub(shown.elapsed()));
    assert!(took(&mut || drop(lock_storage())) >= held);
    assert!(took(&mut open) < held && began.elapsed() < Duration::from_secs(20));
}
