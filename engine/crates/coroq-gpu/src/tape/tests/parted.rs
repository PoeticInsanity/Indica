// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::*;
use crate::device::fence::value;
use crate::host::{Host, LEAST_IN_GROUPS_FOR_TEST, Ran, sent_in_groups_for_test};
use crate::submission::queue::host_queues::{COMPUTE, GRAPHICS};

const AS_ONE: &str = "send each call of the title as one";
const IN_TWO: &str = "send each call of the title in two groups";
const IN_THREE: &str = "send each call of the title in three groups";
const BEHIND_THE_CARD: &str = "send each call of the title in three groups, its waits given to the card";
const RECORDED_ON_ONE_QUEUE: &str = "record a scene whose lists all go to one queue";
const PLAYED_IN_GROUPS: &str = "play with each call sent in groups";
const ONE_QUEUE: &str = "COROQ_TEST_TAPE_ONE_QUEUE";
const LISTS: usize = 6;
const COMPUTES: u32 = 2;
const RENDER_TARGETS: u32 = 2;
const TARGET_VIEW: u64 = 128;
const SMALL: u32 = 8;
const HELD: Duration = Duration::from_millis(300);
const TOO_LONG: Duration = Duration::from_secs(20);

pub(super) fn switched(child: &mut Command, role: &str) {
    if [AS_ONE, RECORDED_ON_ONE_QUEUE].contains(&role) {
        child.env("COROQ_SEND_EARLY", "0");
    }
    if role == RECORDED_ON_ONE_QUEUE {
        child.env(ONE_QUEUE, "1");
    }
    if role == PLAYED_IN_GROUPS {
        child.env("COROQ_TURNS", "COROQ_SEND_EARLY:1f");
    }
    let groups = match role {
        IN_TWO => "2",
        IN_THREE | BEHIND_THE_CARD | PLAYED_IN_GROUPS => "3",
        _ => return,
    };
    child.env("COROQ_SEND_EARLY", "1").env("COROQ_SEND_EARLY_MAX_INFLIGHT", "0").env("COROQ_SEND_EARLY_GROUPS", groups);
    child
        .env(LEAST_IN_GROUPS_FOR_TEST, "1")
        .env("COROQ_QUEUE_WAIT_GPU", if role == BEHIND_THE_CARD { "1" } else { "0" });
}

pub(super) fn on_one_queue() -> bool {
    std::env::var_os(ONE_QUEUE).is_some()
}

struct Title {
    host: &'static Host,
    gate: ID3D12Fence,
    draws: This,
    computes: This,
    drawn: This,
    computed: This,
    lists: [[[This; 2]; LISTS]; 2],
    beside: [This; 2],
    pictures: [This; LISTS],
    targets: This,
    apart: This,
}

fn colour(call: u64, list: usize) -> [u8; 4] {
    [20 * (list as u8 + 1), 50 * call as u8, 0, 255]
}

fn cleared(list: This, target: u64, colour: [u8; 4]) {
    let colour = colour.map(|part| f32::from(part) / 255.0);
    call(list, 52, [target, at(&colour), 0, 0]);
}

impl Title {
    fn new() -> Title {
        a_card();
        let host = crate::host::host().expect("a card");
        let recorded = |kind: u32| {
            let from = allocator(kind);
            [from, list(kind, from)]
        };
        let targets = descriptor_heap(RENDER_TARGETS, LISTS as u32, false);
        let pictures = std::array::from_fn(|n| {
            let picture = committed(&plane(SMALL, SMALL, TARGET));
            drawn_view(picture, slots(targets) + n as u64 * TARGET_VIEW);
            picture
        });
        Title {
            host,
            gate: unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate"),
            draws: queue(DRAWS),
            computes: queue(COMPUTES),
            drawn: fence(),
            computed: fence(),
            lists: std::array::from_fn(|_| std::array::from_fn(|_| recorded(DRAWS))),
            beside: recorded(COMPUTES),
            pictures,
            targets,
            apart: committed(&plane(SMALL, SMALL, STORES)),
        }
    }

    fn draws_a_call(&self, nth: u64) {
        let lists = self.lists[nth as usize % 2];
        for (n, [from, list]) in lists.into_iter().enumerate() {
            call(list, 10, [from as u64, 0]);
            for picture in n..LISTS {
                turned(list, self.pictures[picture], COMMON, DRAWN);
                cleared(list, slots(self.targets) + picture as u64 * TARGET_VIEW, colour(nth, n));
                turned(list, self.pictures[picture], DRAWN, COMMON);
            }
            call(list, CLOSE, []);
        }
        call(self.draws, 10, [LISTS as u64, at(&lists.map(|[_, list]| list))]);
    }

    fn computes_a_call(&self) {
        let [from, list] = self.beside;
        call(list, 10, [from as u64, 0]);
        turned(list, self.apart, COMMON, STORED);
        turned(list, self.apart, STORED, COMMON);
        call(list, CLOSE, []);
        call(self.computes, 10, [1, at(&[list])]);
    }

    fn held_at(&self, queue: usize, value: u64) {
        self.host.ran_for_test();
        self.host.hold_queue(queue, &self.gate, value);
        let gate = self.gate.clone();
        std::thread::spawn(move || {
            std::thread::sleep(TOO_LONG);
            if unsafe { gate.GetCompletedValue() } < value {
                println!("the gate {value} was never opened");
                std::process::exit(3);
            }
        });
    }

    fn opened(&self, value: u64) {
        unsafe { self.gate.Signal(value) }.expect("the gate opens");
    }

    fn shows(&self, call: u64) {
        for (n, picture) in self.pictures.into_iter().enumerate() {
            let wanted = colour(call, n);
            let texels = texels(picture);
            assert!(
                texels.chunks_exact(4).all(|texel| texel == wanted),
                "picture {n} of call {call}: {:?}, not {wanted:?}",
                &texels[..4]
            );
        }
    }
}

fn sends(ran: &[Ran], queue: usize) -> Vec<(usize, u64)> {
    let mut sends = Vec::new();
    let mut lists = 0;
    for ran in ran {
        match *ran {
            Ran::Lists { on, lists: more } if on == queue => {
                assert_eq!(lists, 0, "a send before the last one was marked: {ran:?}");
                lists = more;
            }
            Ran::Signal { on, fence, value } if on == queue && fence == queue && lists > 0 => {
                sends.push((lists, value));
                lists = 0;
            }
            _ => {}
        }
    }
    assert_eq!(lists, 0, "the last send has no mark");
    assert!(sends.windows(2).all(|two| two[0].1 < two[1].1), "{sends:?}");
    sends
}

fn waits_before_its_lists(ran: &[Ran], queue: usize, least: u64) -> bool {
    let first = ran.iter().position(|ran| matches!(ran, Ran::Lists { on, .. } if *on == queue)).unwrap_or(ran.len());
    let other = GRAPHICS + COMPUTE - queue;
    ran[..first]
        .iter()
        .any(|ran| matches!(ran, Ran::Wait { on, fence, value } if (*on, *fence) == (queue, other) && *value >= least))
}

fn in_groups(role: &str) {
    let title = Title::new();
    let behind_the_card = role == BEHIND_THE_CARD;
    let ahead = match role {
        AS_ONE => 0,
        IN_TWO => 1,
        _ => 2,
    };
    let since = |before: [u64; 4]| {
        let now = sent_in_groups_for_test();
        assert_eq!(now[2..], [0, 0], "a group met what another writes, or went out of order");
        [now[0] - before[0], now[1] - before[1]]
    };

    let before = sent_in_groups_for_test();
    title.held_at(GRAPHICS, 1);
    title.draws_a_call(1);
    queued(title.draws, 14, [title.drawn as u64, 1]);
    queued(title.computes, 15, [title.drawn as u64, 1]);
    title.computes_a_call();
    queued(title.computes, 14, [title.computed as u64, 1]);
    std::thread::sleep(HELD);
    let ran = title.host.ran_for_test();
    println!("a call and one that waits for it: {ran:?}");
    assert_eq!(since(before), [u64::from(ahead > 0), ahead], "groups sent ahead of the last");
    assert_eq!([value(title.drawn), value(title.computed)], [0, 0], "told before the card drew it");
    let sent = sends(&ran, GRAPHICS);
    assert!(sent.len() as u64 > ahead, "{sent:?}");
    let last = sent.last().expect("a send").1;
    if behind_the_card {
        assert!(
            waits_before_its_lists(&ran, COMPUTE, last),
            "the call beside does not wait for the last group, {last}"
        );
        assert_eq!(sends(&ran, COMPUTE).len(), 1);
    } else {
        assert_eq!(sends(&ran, COMPUTE), [], "the call beside went before what it waits for");
    }
    title.opened(1);
    waited(title.drawn, 1);
    assert!(title.host.landed_for_test(GRAPHICS) >= last, "told with a group still to land");
    waited(title.computed, 1);
    title.shows(1);

    let before = sent_in_groups_for_test();
    title.held_at(COMPUTE, 2);
    title.computes_a_call();
    queued(title.computes, 14, [title.computed as u64, 2]);
    queued(title.draws, 15, [title.computed as u64, 2]);
    title.draws_a_call(2);
    queued(title.draws, 14, [title.drawn as u64, 2]);
    std::thread::sleep(HELD);
    let ran = title.host.ran_for_test();
    println!("a call that waits for another: {ran:?}");
    assert_eq!([value(title.drawn), value(title.computed)], [1, 1], "told before the card drew it");
    let last = sends(&ran, COMPUTE).last().expect("the call beside").1;
    if behind_the_card {
        assert!(waits_before_its_lists(&ran, GRAPHICS, last), "the call does not wait for the one beside, {last}");
    } else {
        assert_eq!(sends(&ran, GRAPHICS), [], "the call went before what it waits for");
    }
    title.opened(2);
    waited(title.drawn, 2);
    title.shows(2);
    println!("a call that waits for another went in {:?} groups", since(before));

    let before = sent_in_groups_for_test();
    title.held_at(GRAPHICS, 3);
    title.draws_a_call(3);
    title.draws_a_call(4);
    queued(title.draws, 14, [title.drawn as u64, 4]);
    std::thread::sleep(HELD);
    let ran = title.host.ran_for_test();
    println!("two calls, one behind the other: {ran:?}");
    assert_eq!(since(before), [2 * u64::from(ahead > 0), 2 * ahead], "groups sent ahead of the last");
    assert_eq!(value(title.drawn), 2, "told before the card drew it");
    let last = sends(&ran, GRAPHICS).last().expect("a send").1;
    title.opened(3);
    waited(title.drawn, 4);
    assert!(title.host.landed_for_test(GRAPHICS) >= last, "told with a group still to land");
    title.shows(4);
    title.host.log_messages();
}

#[test]
fn a_call_sent_in_groups_keeps_the_waits_of_the_title_in_order() {
    const TEST: &str = "parted::a_call_sent_in_groups_keeps_the_waits_of_the_title_in_order";
    if let Some((role, _)) = role() {
        return in_groups(&role);
    }
    let folder = std::env::temp_dir().join(format!("coroq-parted-{}", std::process::id()));
    for role in [AS_ONE, IN_TWO, IN_THREE, BEHIND_THE_CARD] {
        without_a_fault(&played_by_a_process_of_its_own(TEST, role, &folder));
    }
    std::fs::remove_dir_all(&folder).expect("the folder without replacements");
}

const SENT_AHEAD: &str = " groups sent ahead of their call's last";

fn recorded_whole_and_played_in_groups(test: &str, has: Has) {
    if let Some((role, folder)) = role() {
        if role == RECORDED_ON_ONE_QUEUE {
            return record(&folder, has, LEAST_MB);
        }
        let same = play(&folder, has, frames(has), true, 0..=0);
        let [calls, ahead, met, astray] = sent_in_groups_for_test();
        println!("{calls} calls in groups, {ahead}{SENT_AHEAD}: {}", crate::host::send_early_said());
        assert!(same.iter().all(|&same| same), "{same:?}");
        assert_eq!([met, astray], [0, 0], "a group met what another writes, or went out of order");
        assert!(ahead >= frames(has) / 2, "{ahead} groups sent ahead");
        return;
    }
    let folder = std::env::temp_dir().join(format!("coroq-parted-{}-{has:?}", std::process::id()));
    alike_once(has, || {
        assert!(!folder.exists() || std::fs::remove_dir_all(&folder).is_ok(), "the recording before is still there");
        std::fs::create_dir_all(&folder).expect("a folder for the recording");
        let told = played_by_a_process_of_its_own(test, RECORDED_ON_ONE_QUEUE, &folder);
        assert!(told.contains("everything is there") && told.contains("DONE"), "the recorder's own check");
        without_a_fault(&told);
        played_by_a_process_of_its_own(test, PLAYED_IN_GROUPS, &folder)
    });
    std::fs::remove_dir_all(&folder).expect("the recording's folder");
}

#[test]
fn a_scene_sent_in_groups_is_the_same_to_the_pixel() {
    recorded_whole_and_played_in_groups("parted::a_scene_sent_in_groups_is_the_same_to_the_pixel", Has::Nothing);
}

#[test]
fn a_scene_with_rays_sent_in_groups_is_the_same_to_the_pixel() {
    if the_card_traces() {
        recorded_whole_and_played_in_groups(
            "parted::a_scene_with_rays_sent_in_groups_is_the_same_to_the_pixel",
            Has::Rays,
        );
    }
}
