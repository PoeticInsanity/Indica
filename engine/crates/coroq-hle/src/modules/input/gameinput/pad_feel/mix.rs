// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::PadMix;

use super::super::haptics::ring::{BLOCK, Ring, TITLE};

struct Placed {
    base: usize,
    mix: PadMix,
}

static PLACED: OnceLock<Placed> = OnceLock::new();
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

pub(super) unsafe fn code_at(at: usize, expected: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) == expected }
}

pub(super) unsafe fn place(base: usize, mix: PadMix) -> Result<(), String> {
    for pin in mix.pins {
        if !unsafe { code_at(base + pin.rva, pin.bytes) } {
            return Err(format!(
                "the code at title+{:#x}, which names title+{:#x}, is not the code expected",
                pin.rva, pin.names
            ));
        }
    }
    if PLACED.set(Placed { base, mix }).is_err() {
        return Err("placed twice".into());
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
    if TITLE.heard()
        && let Some(placed) = PLACED.get()
    {
        let _ = std::panic::catch_unwind(|| unsafe { copy(placed, group, &TITLE) });
    }
    let original: Output = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    unsafe { original(group) }
}

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

unsafe fn copy(&Placed { base, ref mix }: &Placed, group: usize, ring: &Ring) {
    unsafe {
        let manager: usize = read(base + mix.manager);
        if manager == 0 {
            return;
        }
        let index: u16 = read(base + mix.index);
        let count: u32 = read(manager + mix.count_at);
        let groups: usize = read(manager + mix.groups_at);
        if index == u16::MAX
            || u32::from(index) >= count
            || groups == 0
            || group != groups.wrapping_add(usize::from(index) * mix.group_size)
        {
            return;
        }
        let channels: u32 = read(group + mix.channels_at);
        if channels == 0 || channels as usize > mix.most_channels() {
            return;
        }
        let side = |channel: usize| -> *const [f32; BLOCK] {
            read(group + mix.buffers_at + channel * size_of::<usize>())
        };
        let left = side(0);
        let right = if channels > 1 { side(1) } else { left };
        if [left, right]
            .iter()
            .all(|side| !side.is_null() && side.is_aligned())
        {
            ring.push(&*left, &*right);
        }
    }
}

#[cfg(test)]
mod tests {
    use coroq_game::hooks::GuestFunction;
    use coroq_game::weather::Pin;

    use super::super::super::haptics::ring::Listener;
    use super::*;

    const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
    const MANAGER: usize = 0x200;
    const INDEX: usize = 0x208;
    const HAPTICS: u16 = 2;

    fn recorded() -> PadMix {
        coroq_game::hooks::find_build_hooks(IMAGE)
            .unwrap()
            .pad_feel
            .unwrap()
            .mix
    }

    struct Title {
        mix: PadMix,
        image: Vec<u64>,
        manager: Vec<u64>,
        groups: Vec<u64>,
        sides: [Box<[f32; BLOCK]>; 2],
    }

    fn put<T>(memory: &mut [u64], at: usize, value: T) {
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
        fn new() -> Title {
            let recorded = recorded();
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
                manager: vec![0; 8],
                groups: vec![0; 3 * mix.group_size / 8],
                sides: [Box::new([0.5; BLOCK]), Box::new([-0.25; BLOCK])],
            };
            let manager = title.manager.as_ptr().addr();
            put(&mut title.image, MANAGER, manager);
            put(&mut title.image, INDEX, HAPTICS);
            let groups = title.groups.as_ptr().addr();
            put(&mut title.manager, mix.count_at, 3u32);
            put(&mut title.manager, mix.groups_at, groups);
            let sides = title.sides.each_ref().map(|side| side.as_ptr().addr());
            title.group(mix.buffers_at, sides);
            title.group(mix.channels_at, 2u32);
            title
        }

        fn haptics(&self) -> usize {
            self.groups.as_ptr().addr() + usize::from(HAPTICS) * self.mix.group_size
        }

        fn group<T>(&mut self, at: usize, value: T) {
            let at = usize::from(HAPTICS) * self.mix.group_size + at;
            put(&mut self.groups, at, value);
        }

        fn copied(&self, group: usize) -> Option<[f32; 2]> {
            let ring = Ring::new();
            let mut listener = Listener::new(&ring);
            let placed = Placed {
                base: self.image.as_ptr().addr(),
                mix: self.mix,
            };
            for _ in 0..3 {
                unsafe { copy(&placed, group, &ring) };
            }
            let frames = listener.take(1);
            assert_eq!(frames, usize::from(ring.since_last().0 > 0.0));
            (frames == 1).then(|| listener.next())
        }
    }

    #[test]
    fn only_the_haptics_group_is_copied() {
        let title = Title::new();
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
    fn one_channel_plays_on_both_sides() {
        let mut title = Title::new();
        title.group(title.mix.channels_at, 1u32);
        title.group(title.mix.buffers_at + 8, 0usize);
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
            ("no channels", |t| t.group(t.mix.channels_at, 0u32)),
            ("too many channels", |t| t.group(t.mix.channels_at, 41u32)),
            ("no left side", |t| t.group(t.mix.buffers_at, 0usize)),
            ("no right side", |t| t.group(t.mix.buffers_at + 8, 0usize)),
            ("a side off its alignment", |t| {
                let side = t.sides[0].as_ptr().addr();
                t.group(t.mix.buffers_at, side + 2);
            }),
        ];
        for (what, change) in changes {
            let mut title = Title::new();
            change(&mut title);
            assert_eq!(title.copied(title.haptics()), None, "{what}");
        }
        let mut title = Title::new();
        title.group(title.mix.channels_at, 40u32);
        assert_eq!(title.copied(title.haptics()), Some([0.5, -0.25]));
    }

    #[test]
    fn the_hook_copies_and_the_titles_own_step_runs_after_it() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };
        const OTHER_CODE: [Pin; 1] = [Pin {
            rva: 0x300,
            bytes: &[0x48, 0x8B, 0x0D],
            disp_at: 3,
            names: MANAGER,
        }];
        const REST: [u8; 14] = [
            0x48, 0x89, 0xF0, 0x48, 0x81, 0xC4, 0xA0, 0x00, 0x00, 0x00, 0x5B, 0x5F, 0x5E, 0xC3,
        ];
        let mut title = Title::new();
        title.group(title.mix.output_at, 0x1234usize);
        let code = [title.mix.output.entry, &REST].concat();
        unsafe {
            let page = VirtualAlloc(
                std::ptr::null(),
                4096,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            );
            assert!(!page.is_null());
            let image: &mut [u64] = std::slice::from_raw_parts_mut(page.cast(), title.image.len());
            image.copy_from_slice(&title.image);
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
            let step: Output = std::mem::transmute(page);
            assert_eq!(step(title.haptics()), 0x1234);
            let unproven = PadMix {
                pins: &OTHER_CODE,
                ..title.mix
            };
            assert!(
                place(page.addr(), unproven)
                    .unwrap_err()
                    .contains("title+0x300")
            );
            place(page.addr(), title.mix).unwrap();
            assert!(place(page.addr(), title.mix).is_err());
            let mut listener = Listener::new(&TITLE);
            for _ in 0..3 {
                assert_eq!(step(title.haptics()), 0x1234);
                assert_eq!(step(title.haptics() - title.mix.group_size), 0);
            }
            assert_eq!(listener.take(BLOCK), BLOCK);
            assert_eq!(listener.next(), [0.5, -0.25]);
            assert_eq!(listener.take(3 * BLOCK), 2 * BLOCK + BLOCK - 1);
            assert_ne!(VirtualFree(page, 0, MEM_RELEASE), 0);
        }
    }
}
