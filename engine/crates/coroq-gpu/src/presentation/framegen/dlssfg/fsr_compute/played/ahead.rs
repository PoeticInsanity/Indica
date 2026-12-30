// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::card_pace::copies_ahead::{SWITCH as AHEAD, counted, stands};
use super::*;

const ONE_AT_A_TIME: u32 = 4;
const PRESSED: u32 = 8;
const BUFFERS: u32 = 3;
const APART: Duration = Duration::from_millis(100);
const SEEN_WITHIN: Duration = Duration::from_secs(1);

struct Played {
    title: Title,
    n: u32,
}

impl Played {
    fn frame(&mut self) {
        self.n += 1;
        assert!(self.title.frame(self.n, false), "picture {}", self.n);
    }

    fn slowly(&mut self) {
        std::thread::sleep(APART);
        self.frame();
    }

    fn on_screen(&mut self, both: bool) {
        self.title.settled();
        PresentQueue::for_test(self.title.host).idle();
        let pictures = held(&PRESENTING).as_ref().and_then(|p| p.pictures.clone()).expect("the pictures");
        let chain = &self.title.chain.raw;
        let shown = |ago: u32| unsafe {
            chain.GetBuffer::<ID3D12Resource>((chain.GetCurrentBackBufferIndex() + BUFFERS - ago) % BUFFERS).expect("a buffer")
        };
        let read = [&pictures.kept, &shown(1), &pictures.generated[0], &shown(2)].map(Clone::clone);
        let [kept, last, generated, before] = self.title.reads(&read);
        assert!(kept == last, "picture {}: the last one shown is not the title's", self.n);
        assert!(!both || generated == before, "picture {}: the one shown before is not the generated one", self.n);
        assert!(kept != generated, "picture {}: nothing tells the two apart", self.n);
    }

    fn seen_standing(&self) -> bool {
        let since = Instant::now();
        while since.elapsed() < SEEN_WITHIN {
            if held(&PRESENTING).as_ref().and_then(|p| p.card.as_ref()).is_some_and(stands) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    fn stands(&mut self) {
        until("a copy made ahead", || {
            let seen = self.seen_standing();
            if !seen {
                self.slowly();
            }
            seen.then_some(())
        });
    }
}

fn plays() {
    let ahead = std::env::var(AHEAD).as_deref() == Ok("1");
    let mut played = Played { title: generating_with_a_stand_in(), n: 0 };
    let host = played.title.host;
    for _ in 0..ONE_AT_A_TIME {
        played.slowly();
        played.on_screen(true);
    }
    assert_eq!(counted().map(|n| n > 0), [ahead, ahead, ahead, false], "{:?}", counted());
    for _ in 0..PRESSED {
        played.frame();
    }
    played.on_screen(false);
    if ahead {
        let again = counted()[3];
        until("a copy made a second time", || {
            played.slowly();
            played.stands();
            PresentQueue::for_test(host).idle();
            played.on_screen(true);
            (counted()[3] > again).then_some(())
        });
        played.slowly();
        played.stands();
    }
    before_resize();
    PresentQueue::for_test(host).idle();
    let [width, height] = SIZE;
    unsafe { played.title.chain.raw.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)) }
        .expect("nothing holds its buffers");
    played.slowly();
    played.on_screen(false);
    for _ in 0..ONE_AT_A_TIME {
        played.slowly();
        played.on_screen(true);
    }
    println!("copied: {:?}", counted());
    played.title.ends();
}

#[test]
fn a_copy_made_ahead_shows_the_same_pictures_in_the_same_order() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let ended_well = ["1", "0"].map(|on| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (AHEAD, on)];
        in_a_process_of_its_own(module_path!(), "a_copy_made_ahead_shows_the_same_pictures_in_the_same_order", "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}
