// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::own_queue::own_copy;
use crate::memory::copy_back::beside::{
    Fault, SWITCH, held_for_test, leaves_out, reached_for_test, takes_a_place_and_drops_it,
};
use crate::memory::copy_back::buffers::{Case, texture_buffer};

const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const SIZES: [[u16; 3]; 3] = [[256, 128, 1], [100, 60, 1], [64, 33, 1]];
const LONG_ENOUGH: Duration = Duration::from_millis(150);
const BEFORE_IT_GIVES_UP: Duration = Duration::from_millis(1500);

struct Read {
    drawn: This,
    from: This,
    at: usize,
    size: [usize; 2],
}

impl Read {
    fn new([width, height, slices]: [u16; 3]) -> Self {
        let [drawn, from] = [(); 2].map(|()| texture_of([width, height, slices], R32_UINT, UNORDERED, 0));
        let at = texture_buffer(drawn as usize, Case::WaterTarget).expect("a buffer the processor reads");
        Read { drawn, from, at, size: [width.into(), height.into()] }
    }

    fn draws(&self, list: This) {
        moves(list, &[entry(self.from, [0, 7], [ACCESS_COMMON, 0x800]), entry(self.drawn, [0, 8], [ACCESS_COMMON, 0x400])]);
        copy_resource(list, self.drawn, self.from);
        moves(list, &[entry(self.from, [7, 0], [0x800, ACCESS_COMMON]), entry(self.drawn, [8, 0], [0x400, ACCESS_COMMON])]);
    }

    fn holds(&self, word: u32) -> bool {
        let pitch = (self.size[0] * size_of::<u32>()).next_multiple_of(256);
        (0..self.size[1]).all(|row| {
            let texels = unsafe { std::slice::from_raw_parts((self.at + row * pitch) as *const u32, self.size[0]) };
            texels.iter().all(|&texel| texel == word)
        })
    }
}

struct Stand {
    host: &'static crate::host::Host,
    card: Card,
    reads: [Read; 3],
    gate: ID3D12Fence,
    word: u32,
}

impl Stand {
    fn new() -> Self {
        let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
        let gate = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
        Stand { host, card: Card::new(host), reads: SIZES.map(Read::new), gate, word: 0x1111_0000 }
    }

    fn sends(&mut self) -> u64 {
        self.fills();
        self.draws()
    }

    fn fills(&mut self) {
        self.word += 1;
        crate::diag::turns::of_a_replay(self.word);
        for read in &self.reads {
            let from = resource::host_side(read.from).expect("a host texture").0;
            self.card.filled_in(self.host, (&from.texture, 0), COMMON, self.word);
        }
    }

    fn draws(&self) -> u64 {
        let list = list_of(0);
        self.reads.iter().for_each(|read| read.draws(list));
        sent(list, GRAPHICS, "textures the processor reads")
    }

    fn right(&self) -> bool {
        self.reads.iter().all(|read| read.holds(self.word))
    }

    fn opens(&self, value: u64) {
        unsafe { self.gate.Signal(value) }.expect("the gate");
    }

    fn lands(&self, number: u64) {
        landed(number, "textures the processor reads");
        let since = Instant::now();
        while let [done, asked] = reached_for_test()
            && done < asked
        {
            assert!(since.elapsed() < Duration::from_secs(20), "the copies beside are not over");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn looked_for(too_soon: bool) -> Duration {
    if too_soon { BEFORE_IT_GIVES_UP } else { LONG_ENOUGH }
}

fn within(most: Duration, seen: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    while since.elapsed() < most {
        if seen() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

#[test]
fn what_the_processor_reads_is_the_same_whether_it_is_copied_beside_or_behind_the_lists() {
    const NAME: &str = "what_the_processor_reads_is_the_same_whether_it_is_copied_beside_or_behind_the_lists";
    const TURNS: &str = "COROQ_TURNS";
    if !is_the_child() {
        for more in [&[(SWITCH, "1")][..], &[(SWITCH, "0")], &[(SWITCH, "1"), (TURNS, "COROQ_READBACKS_BESIDE:2f")]] {
            in_a_process_with(module_path!(), NAME, true, more);
        }
        return;
    }
    let mut stand = Stand::new();
    for _ in 0..12 {
        let number = stand.sends();
        landed(number, "one image");
        assert!(stand.right(), "the bytes are there once the title hears of it");
    }
    for round in 0..4 {
        let last = (0..10).map(|_| stand.sends()).last().expect("ten images");
        landed(last, "ten images sent at once");
        assert!(stand.right(), "round {round}: the bytes of the last image");
    }
    let beside = std::env::var(SWITCH).as_deref() == Ok("1");
    let ([_, asked], held) = (reached_for_test(), held_for_test());
    println!("{asked} sends beside, {held} bytes held");
    let by_turns = std::env::var_os(TURNS).is_some();
    assert!(!by_turns || asked < 52, "both ways in one run");
    assert_eq!(asked > 0, beside);
    assert_eq!(held > 0, beside);
}

#[test]
fn copies_beside_wait_for_what_draws_them_and_the_title_waits_for_them() {
    const NAME: &str = "copies_beside_wait_for_what_draws_them_and_the_title_waits_for_them";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[(SWITCH, "1")]);
    }
    let mut stand = Stand::new();
    let first = stand.sends();
    stand.lands(first);
    let mut door = 0;
    for (fault, too_soon) in [(Fault::None, false), (Fault::Queue, true), (Fault::None, false)] {
        leaves_out(fault);
        door += 1;
        stand.fills();
        assert!(stand.host.queue_after(GRAPHICS, &stand.gate, door), "the graphics queue stands");
        let number = stand.draws();
        let copied = within(looked_for(too_soon), || matches!(reached_for_test(), [done, asked] if done == asked));
        assert_eq!(copied, too_soon, "{fault:?}: copied before it was drawn");
        stand.opens(door);
        stand.lands(number);
        assert!(too_soon || stand.right(), "{fault:?}: the bytes of this image");
    }
    for (fault, too_soon) in [(Fault::None, false), (Fault::Landing, true), (Fault::None, false)] {
        leaves_out(fault);
        door += 1;
        own_copy(stand.host).expect("a copy queue").holds_until(&stand.gate, door);
        let number = stand.sends();
        let heard = within(looked_for(too_soon), || crate::host::finished() >= number);
        assert_eq!(heard, too_soon, "{fault:?}: the title heard before the bytes were there");
        assert!(!stand.right(), "the copy queue stands");
        stand.opens(door);
        stand.lands(number);
        assert!(stand.right(), "{fault:?}: the bytes of this image");
    }
}

#[test]
fn copies_given_up_too_late_or_refused_never_pass_for_those_that_follow() {
    const NAME: &str = "copies_given_up_too_late_or_refused_never_pass_for_those_that_follow";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[(SWITCH, "1")]);
    }
    let mut stand = Stand::new();
    let first = stand.sends();
    stand.lands(first);
    assert!((0..20).all(|_| takes_a_place_and_drops_it(stand.host)), "a place given up comes back");
    let mut door = 0;
    for (fault, too_soon) in [(Fault::None, false), (Fault::Event, true), (Fault::None, false)] {
        leaves_out(Fault::None);
        door += 1;
        own_copy(stand.host).expect("a copy queue").holds_until(&stand.gate, door);
        let late = stand.sends();
        assert!(within(Duration::from_secs(10), || crate::host::finished() >= late), "given up after 2 s");
        stand.opens(door);
        stand.lands(late);
        leaves_out(fault);
        door += 1;
        own_copy(stand.host).expect("a copy queue").holds_until(&stand.gate, door);
        let number = stand.sends();
        let heard = within(looked_for(too_soon), || crate::host::finished() >= number);
        assert_eq!(heard, too_soon, "{fault:?}: the end of the copies before passed for that of these");
        stand.opens(door);
        stand.lands(number);
        assert!(stand.right(), "{fault:?}: the bytes of this image");
    }
    let [_, before] = reached_for_test();
    leaves_out(Fault::Refused);
    let refused = stand.sends();
    landed(refused, "copies the card did not take");
    leaves_out(Fault::None);
    let number = stand.sends();
    landed(number, "the image after");
    assert!(stand.right(), "copied behind the lists from then on");
    assert_eq!(reached_for_test()[1], before, "nothing waits for what was never sent");
}
