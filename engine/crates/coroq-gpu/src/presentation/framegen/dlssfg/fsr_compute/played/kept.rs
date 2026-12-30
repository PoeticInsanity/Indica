// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::kept;
use super::*;
use crate::presentation::framegen::automatic::{self, Room};
use crate::presentation::middle_image::{self, Stopped};
use crate::presentation::upscale::ngx_for_test as ngx;

const ROOMY: Option<Room> = Some(Room { free_mb: 5000, reserve_mb: 950 });
const FULL: Option<Room> = Some(Room { free_mb: 900, reserve_mb: 950 });
const OTHER: [u32; 2] = [480, 270];

struct Played {
    title: Title,
    n: u32,
}

impl Played {
    fn frame(&mut self) -> bool {
        self.n += 1;
        self.title.frame(self.n, false)
    }

    fn generates(&mut self) {
        until("a generated picture", || self.frame().then_some(()));
        (0..3).for_each(|_| assert!(self.frame(), "picture {}", self.n));
        self.title.settled();
    }

    fn is_suspended(&mut self) {
        automatic::holds_for_test(true);
        until("the generator let go of", || {
            assert!(!self.frame(), "picture {}: generated while suspended", self.n);
            held(&PRESENTING).is_none().then_some(())
        });
        assert_eq!(running(), None);
    }

    fn goes_on(&mut self) -> bool {
        automatic::holds_for_test(false);
        ngx::eyes_told();
        assert!(!self.frame(), "what the title gave while it was suspended is not used");
        let from_the_next = self.frame();
        self.generates();
        assert!(ngx::eyes_told()[0].reset, "the first picture forgets those of before");
        from_the_next
    }

    fn lost_by(&mut self, why: &str, told: impl FnOnce(&mut Self)) {
        self.is_suspended();
        assert_eq!(features_alive(), 1, "{why}: kept until then");
        told(self);
        until(why, || (features_alive() == 0).then_some(()));
    }
}

fn plays() {
    let keeps = std::env::var(kept::SWITCH).as_deref() == Ok("1");
    let mut played = Played { title: asking_a_stand_in(), n: 0 };
    played.generates();
    let made = ngx::generators_made();
    for _ in 0..2 {
        played.is_suspended();
        assert_eq!(features_alive(), u64::from(keeps));
        kept::second(|| ROOMY);
        assert_eq!(features_alive(), u64::from(keeps), "the card has room");
        assert_eq!(played.goes_on(), keeps, "the second picture once it goes on");
    }
    assert_eq!(ngx::generators_made() - made, if keeps { 0 } else { 2 });
    if keeps {
        played.lost_by("the card is full", |_| kept::second(|| FULL));
        assert!(!played.goes_on(), "it is made again");
        played.lost_by("the image in the middle has no room", |_| {
            middle_image::missed(Stopped::NoneDrawn);
            kept::second(|| ROOMY);
            assert_eq!(features_alive(), 1, "it waits for something else");
            middle_image::missed(Stopped::NoRoom);
            kept::second(|| ROOMY);
            middle_image::answered(Ok(()));
        });
        assert!(!played.goes_on(), "it is made again");
        middle_image::missed(Stopped::NoRoom);
        played.is_suspended();
        kept::second(|| ROOMY);
        assert_eq!(features_alive(), 1, "the image in the middle had no room before the pause: it has not tried alone yet");
        assert!(played.goes_on(), "it is still there");
        middle_image::answered(Ok(()));
        played.lost_by("the player turns it off", |_| {
            ask(0);
            kept::second(|| ROOMY);
        });
        ask(1);
        assert!(!played.goes_on(), "it is made again");
        played.lost_by("nothing takes it back", |_| {
            automatic::holds_for_test(false);
            (0..2).for_each(|_| kept::second(|| ROOMY));
            assert_eq!(features_alive(), 1, "it may still go on");
            kept::second(|| ROOMY);
        });
        assert!(!played.goes_on(), "it is made again");
        played.lost_by("the picture has another size", |_| kept::shown_at((SIZE[0], SIZE[1] / 2, FORMAT.0)));
        assert!(!played.goes_on(), "it is made again");
        played.is_suspended();
        let guide = |format| texture(&flat(OTHER, format), INPUT_REST).expect("a texture");
        played.title.landed();
        played.title.render = OTHER;
        played.title.copies = copies_for_test(1, [guide(DXGI_FORMAT_R32_FLOAT), guide(DXGI_FORMAT_R16G16_FLOAT)]);
        assert!(!played.goes_on(), "it was made for another mode");
        assert_eq!(features_alive(), 1, "the former one is gone");
    }
    played.title.ends();
}

#[test]
fn dlss_goes_on_at_once_after_the_automatic_mode_suspended_it() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "dlss_goes_on_at_once_after_the_automatic_mode_suspended_it";
    let ended_well = ["1", "0"].map(|keeps| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (kept::SWITCH, keeps)];
        in_a_process_of_its_own(module_path!(), test, "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}

fn plays_with_the_card_late() {
    let mut played = Played { title: asking_a_stand_in(), n: 0 };
    played.generates();
    let queue = PresentQueue::for_test(played.title.host);
    let gate: ID3D12Fence = unsafe { played.title.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { queue.queue.Wait(&gate, 1) }.expect("the card is held");
    assert!(played.frame(), "its lists wait for the card");
    automatic::holds_for_test(true);
    assert!(!played.title.presents(played.n + 1), "suspended");
    let there = || (held(&PRESENTING).is_some(), kept::is_there(), features_alive());
    assert_eq!(there(), (true, false, 1), "the card still reads it: it stays with its lists");
    kept::second(|| FULL);
    ask_generator(Some(2));
    assert!(!played.title.presents(played.n + 2), "another generator is chosen, and suspended too");
    assert_eq!(there(), (true, false, 1), "nothing lets go of what the card reads");
    unsafe { gate.Signal(1) }.expect("the card goes on");
    until("the card done with it", || {
        assert!(!played.title.presents(played.n + 3));
        held(&PRESENTING).is_none().then_some(())
    });
    assert_eq!(there(), (false, true, 1));
    kept::second(|| ROOMY);
    assert_eq!(there(), (false, false, 0), "AMD's was chosen");
    played.title.ends();
}

#[test]
fn what_the_card_still_reads_is_not_let_go_of_when_dlss_is_suspended() {
    if std::env::var_os(CHILD).is_some() {
        return plays_with_the_card_late();
    }
    let test = "what_the_card_still_reads_is_not_let_go_of_when_dlss_is_suspended";
    let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (kept::SWITCH, "1")];
    assert!(in_a_process_of_its_own(module_path!(), test, "0", &more).1);
}
