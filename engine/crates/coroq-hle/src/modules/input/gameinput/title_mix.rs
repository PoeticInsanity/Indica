// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::PadMix;

use super::haptics::ring::{BLOCK, Ring, TITLE};
use super::{pad_effects, pad_feel, pins, speaker};

#[derive(Clone, Copy)]
pub(super) struct Mixer {
    pub base: usize,
    pub mix: PadMix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Group {
    pub manager: usize,
    pub index: usize,
}

static PLACED: OnceLock<Mixer> = OnceLock::new();
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

pub(super) unsafe fn place(base: usize, mix: PadMix) -> Result<(), String> {
    unsafe { pins::held(base, mix.pins) }?;
    if ORIGINAL.load(Ordering::Acquire) != 0 {
        return Ok(());
    }
    if PLACED.set(Mixer { base, mix }).is_err() {
        return Err("its hook did not go in the first time".into());
    }
    let output = &mix.output;
    unsafe {
        coroq_loader::detour(
            base + output.rva,
            output.entry,
            output.rip_relative,
            copy_then_output as *const () as usize,
            &ORIGINAL,
        )
    }
    .map_err(|e| e.to_string())
}

type Output = unsafe extern "system" fn(usize) -> usize;

unsafe extern "system" fn copy_then_output(group: usize) -> usize {
    let haptics = TITLE.placed() && (TITLE.heard() || pad_effects::logged());
    let choice = speaker::playing();
    if (haptics || choice.is_some())
        && let Some(mixer) = PLACED.get()
    {
        let _ = std::panic::catch_unwind(|| unsafe {
            if haptics && mixer.copy_haptics(group, &TITLE) {
                pad_feel::the_mix_sounds();
            }
            if let Some(choice) = choice {
                speaker::hear(mixer, group, choice);
            }
        });
    }
    let original: Output = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    unsafe { original(group) }
}

pub(super) unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

impl Mixer {
    pub unsafe fn group(&self, at: usize) -> Option<Group> {
        let Mixer { base, mix } = self;
        unsafe {
            let manager: usize = read(base + mix.manager);
            if manager == 0 {
                return None;
            }
            let count: u32 = read(manager + mix.count_at);
            let groups: usize = read(manager + mix.groups_at);
            let into = at.checked_sub(groups).filter(|_| groups != 0)?;
            let index = into / mix.group_size;
            (into.is_multiple_of(mix.group_size) && index < count as usize).then_some(Group { manager, index })
        }
    }

    pub unsafe fn channels(&self, group: usize) -> usize {
        let channels = unsafe { read::<u32>(group + self.mix.channels_at) } as usize;
        if channels <= self.mix.most_channels() { channels } else { 0 }
    }

    pub unsafe fn channel(&self, group: usize, channel: usize) -> Option<*mut [f32; BLOCK]> {
        let side: *mut [f32; BLOCK] = unsafe { read(group + self.mix.buffers_at + channel * size_of::<usize>()) };
        (!side.is_null() && side.is_aligned()).then_some(side)
    }

    unsafe fn copy_haptics(&self, at: usize, ring: &Ring) -> bool {
        unsafe {
            let Some(group) = self.group(at) else {
                return false;
            };
            let haptics: u16 = read(self.base + self.mix.index);
            if haptics == u16::MAX || group.index != usize::from(haptics) {
                return false;
            }
            let channels = self.channels(at);
            if channels != 0
                && let Some(left) = self.channel(at, 0)
                && let Some(right) = self.channel(at, usize::from(channels > 1))
            {
                ring.push(&*left, &*right);
                return ring.sounds();
            }
        }
        false
    }
}

#[cfg(test)]
pub(super) mod fake {
    use coroq_game::hooks::GuestFunction;

    use super::*;

    pub const MANAGER: usize = 0x200;
    pub const INDEX: usize = 0x208;
    pub const HAPTICS: usize = 2;

    pub struct Title {
        pub mix: PadMix,
        pub image: Vec<u64>,
        pub manager: Vec<u64>,
        pub groups: Vec<u64>,
        pub sides: Vec<[Box<[f32; BLOCK]>; 2]>,
    }

    pub fn put<T>(memory: &mut [u64], at: usize, value: T) {
        assert!(at + size_of::<T>() <= size_of_val(memory));
        unsafe {
            memory
                .as_mut_ptr()
                .byte_add(at)
                .cast::<T>()
                .write_unaligned(value)
        };
    }

    impl Title {
        pub fn new(count: usize) -> Title {
            let recorded = coroq_game::hooks::find_build_hooks(pins::file::TITLE)
                .unwrap()
                .pad_feel
                .unwrap()
                .mix;
            let mix = PadMix {
                output: GuestFunction {
                    rva: 0,
                    ..recorded.output
                },
                manager: MANAGER,
                index: INDEX,
                pins: &[],
                ..recorded
            };
            let mut title = Title {
                mix,
                image: vec![0; 128],
                manager: vec![0; 0x1560 / 8],
                groups: vec![0; count * mix.group_size / 8],
                sides: (0..count)
                    .map(|_| [Box::new([0.5; BLOCK]), Box::new([-0.25; BLOCK])])
                    .collect(),
            };
            let manager = title.manager.as_ptr().addr();
            put(&mut title.image, MANAGER, manager);
            put(&mut title.image, INDEX, HAPTICS as u16);
            let groups = title.groups.as_ptr().addr();
            put(&mut title.manager, mix.count_at, count as u32);
            put(&mut title.manager, mix.groups_at, groups);
            for index in 0..count {
                let sides = title.sides[index].each_mut().map(|side| side.as_mut_ptr().addr());
                title.set(index, mix.buffers_at, sides);
                title.set(index, mix.channels_at, 2u32);
            }
            title
        }

        pub fn mixer(&self) -> Mixer {
            Mixer {
                base: self.image.as_ptr().addr(),
                mix: self.mix,
            }
        }

        pub fn at(&self, index: usize) -> usize {
            self.groups.as_ptr().addr() + index * self.mix.group_size
        }

        pub fn set<T>(&mut self, index: usize, at: usize, value: T) {
            put(&mut self.groups, index * self.mix.group_size + at, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use coroq_game::weather::Pin;

    use super::super::haptics::ring::Listener;
    use super::super::pins::page::Page;
    use super::fake::{HAPTICS, INDEX, MANAGER, Title, put};
    use super::*;

    impl Title {
        fn haptics(&self) -> usize {
            self.at(HAPTICS)
        }

        fn copied(&self, group: usize) -> Option<[f32; 2]> {
            let ring = Ring::new();
            let mut listener = Listener::new(&ring);
            for _ in 0..3 {
                unsafe { self.mixer().copy_haptics(group, &ring) };
            }
            let frames = listener.take(1);
            assert_eq!(frames, usize::from(ring.since_last().0 > 0.0));
            (frames == 1).then(|| listener.next())
        }
    }

    #[test]
    fn only_the_haptics_group_is_copied() {
        let title = Title::new(3);
        let haptics = title.haptics();
        assert_eq!(title.copied(haptics), Some([0.5, -0.25]));
        for other in [
            haptics - title.mix.group_size,
            haptics - 2 * title.mix.group_size,
            haptics + title.mix.group_size,
            haptics + 8,
            0,
        ] {
            assert_eq!(title.copied(other), None);
        }
    }

    #[test]
    fn a_group_is_known_by_its_place_in_the_titles_list() {
        let title = Title::new(3);
        let manager = title.manager.as_ptr().addr();
        for index in 0..3 {
            assert_eq!(unsafe { title.mixer().group(title.at(index)) }, Some(Group { manager, index }));
            assert_eq!(unsafe { title.mixer().group(title.at(index) + 8) }, None);
        }
        assert_eq!(unsafe { title.mixer().group(title.at(3)) }, None);
    }

    #[test]
    fn one_channel_plays_on_both_sides() {
        let mut title = Title::new(3);
        title.set(HAPTICS, title.mix.channels_at, 1u32);
        title.set(HAPTICS, title.mix.buffers_at + 8, 0usize);
        assert_eq!(title.copied(title.haptics()), Some([0.5, 0.5]));
    }

    #[test]
    fn a_title_that_is_not_ready_or_not_the_one_expected_gives_nothing() {
        type Change = fn(&mut Title);
        let changes: [(&str, Change); 11] = [
            ("no manager", |t| put(&mut t.image, MANAGER, 0usize)),
            ("no haptics group", |t| put(&mut t.image, INDEX, u16::MAX)),
            ("no such group", |t| put(&mut t.image, INDEX, 3u16)),
            ("another group", |t| put(&mut t.image, INDEX, 1u16)),
            ("fewer groups", |t| {
                put(&mut t.manager, t.mix.count_at, 2u32)
            }),
            ("no groups", |t| {
                put(&mut t.manager, t.mix.groups_at, 0usize)
            }),
            ("no channels", |t| t.set(HAPTICS, t.mix.channels_at, 0u32)),
            ("too many channels", |t| {
                t.set(HAPTICS, t.mix.channels_at, 41u32)
            }),
            ("no left side", |t| t.set(HAPTICS, t.mix.buffers_at, 0usize)),
            ("no right side", |t| {
                t.set(HAPTICS, t.mix.buffers_at + 8, 0usize)
            }),
            ("a side off its alignment", |t| {
                let side = t.sides[HAPTICS][0].as_ptr().addr();
                t.set(HAPTICS, t.mix.buffers_at, side + 2);
            }),
        ];
        for (what, change) in changes {
            let mut title = Title::new(3);
            change(&mut title);
            assert_eq!(title.copied(title.haptics()), None, "{what}");
        }
        let mut title = Title::new(3);
        title.set(HAPTICS, title.mix.channels_at, 40u32);
        assert_eq!(title.copied(title.haptics()), Some([0.5, -0.25]));
    }

    #[test]
    fn the_hook_copies_and_the_titles_own_step_runs_after_it() {
        const OTHER_CODE: [Pin; 1] = [Pin {
            rva: 0x300,
            bytes: &[0x48, 0x8B, 0x0D],
            disp_at: 3,
            names: MANAGER,
        }];
        const REST: [u8; 14] = [
            0x48, 0x89, 0xF0, 0x48, 0x81, 0xC4, 0xA0, 0x00, 0x00, 0x00, 0x5B, 0x5F, 0x5E, 0xC3,
        ];
        let _turn = pad_feel::one_pad_at_a_time();
        let mut title = Title::new(3);
        title.set(HAPTICS, title.mix.output_at, 0x1234usize);
        let image: Vec<u8> = title.image.iter().flat_map(|word| word.to_ne_bytes()).collect();
        let entry = title.mix.output.entry;
        let page = Page::new(&[(0, &image), (0, entry), (entry.len(), &REST)]);
        unsafe {
            let step: Output = std::mem::transmute(page.base());
            assert_eq!(step(title.haptics()), 0x1234);
            let unproven = PadMix {
                pins: &OTHER_CODE,
                ..title.mix
            };
            let refused = place(page.base(), unproven).unwrap_err();
            assert!(refused.contains("title+0x300,"), "{refused}");
            place(page.base(), title.mix).unwrap();
            place(page.base(), title.mix).unwrap();
            let mut listener = Listener::new(&TITLE);
            for _ in 0..3 {
                assert_eq!(step(title.haptics()), 0x1234);
            }
            assert_eq!(listener.take(1), 0, "without PS5 haptics, the speaker's hook leaves the actuators alone");
            TITLE.place();
            for _ in 0..3 {
                assert_eq!(step(title.haptics()), 0x1234);
                assert_eq!(step(title.at(HAPTICS - 1)), 0);
            }
            assert_eq!(listener.take(BLOCK), BLOCK);
            assert_eq!(listener.next(), [0.5, -0.25]);
            assert_eq!(listener.take(3 * BLOCK), 2 * BLOCK + BLOCK - 1);
        }
    }
}
