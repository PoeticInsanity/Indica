// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::card_pace::copies_ahead::SWITCH as AHEAD;
use super::*;

const BEFORE: u32 = 4;
const HELD_FOR: Duration = Duration::from_secs(2);

#[derive(Clone)]
struct Screen(ID3D12Fence);

unsafe impl Send for Screen {}

impl Screen {
    fn held(host: &Host) -> Screen {
        let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        unsafe { PresentQueue::for_test(host).queue.Wait(&fence, 1) }.expect("a wait");
        Screen(fence)
    }

    fn goes_on(&self) {
        std::thread::sleep(HELD_FOR);
        unsafe { self.0.Signal(1) }.expect("the present queue goes on");
    }

    fn goes_on_later(&self) {
        let screen = self.clone();
        std::thread::spawn(move || screen.goes_on());
    }

    fn still_held(&self) -> bool {
        unsafe { self.0.GetCompletedValue() == 0 }
    }
}

fn plays() {
    let host = card();
    let mut title = Title::new(host, SIZE, RENDER);
    title.starts();
    for n in 1..=BEFORE {
        assert!(title.frame(n, false), "frame {n}");
        title.settled();
    }
    let shown = || held(&PRESENTING).as_ref().and_then(|p| p.card.as_ref()).map(|card| card.shown_at);
    let (screen, before) = (Screen::held(host), shown());
    let mut held_after = |n: u32| {
        assert!(title.frame(n, false), "frame {n}");
        title.writes(&[]);
        title.landed();
        screen.still_held()
    };
    assert!(held_after(BEFORE + 1), "the pictures of the frame before last had all been shown");
    until("a picture for the screen that is held", || (shown() > before).then_some(()));
    let by_pictures = std::env::var(WAIT_SWITCH).is_ok_and(|on| on == "1");
    if by_pictures {
        assert!(held_after(BEFORE + 2), "nothing reads the pictures of the frame before last any more");
    }
    screen.goes_on_later();
    let last = BEFORE + 2 + u32::from(by_pictures);
    assert!(!held_after(last), "frame {last} did not wait for the screen");
    title.settled();
    title.ends();
}

#[test]
#[ignore = "makes pictures with the FidelityFX folder of COROQ_FSR_PATH on the software card, a minute"]
fn the_title_waits_only_for_the_pictures_it_writes_over() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let ended_well = [("0", "0"), ("1", "0"), ("0", "1"), ("1", "1")].map(|(on, ahead)| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (WAIT_SWITCH, on), (AHEAD, ahead)];
        in_a_process_of_its_own(module_path!(), "the_title_waits_only_for_the_pictures_it_writes_over", "0", &more).1
    });
    assert_eq!(ended_well, [true; 4]);
}
