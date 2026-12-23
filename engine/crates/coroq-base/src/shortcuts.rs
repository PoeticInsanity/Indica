// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

const SWITCH: &str = "COROQ_STICKY_KEYS_GUARD";
const IN_USE: u32 = 1;
const SHORTCUT: u32 = 4 | 8;
const WORDS: usize = 6;
pub const BYTES: usize = FEATURES.len() * WORDS * size_of::<u32>();

struct Feature {
    name: &'static str,
    read: u32,
    write: u32,
    bytes: u32,
}

const FEATURES: [Feature; 3] = [
    Feature { name: "Sticky Keys", read: 0x3a, write: 0x3b, bytes: 8 },
    Feature { name: "Toggle Keys", read: 0x34, write: 0x35, bytes: 8 },
    Feature { name: "Filter Keys", read: 0x32, write: 0x33, bytes: 24 },
];

type Settings = [u32; WORDS];
type Held = [[AtomicU32; WORDS]; FEATURES.len()];

static HELD: Held = [const { [const { AtomicU32::new(0) }; WORDS] }; FEATURES.len()];
static TURN: Mutex<()> = Mutex::new(());

trait Keyboard {
    fn read(&self, feature: &Feature) -> Option<Settings>;
    fn write(&self, feature: &Feature, settings: Settings) -> bool;
}

pub fn address() -> usize {
    (&raw const HELD) as usize
}

pub fn window_in_front(front: bool) {
    if !guarded() {
        return;
    }
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    if !front {
        put_back(&system::Windows, &HELD);
        return;
    }
    let names = set_aside(&system::Windows, &HELD);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !names.is_empty() && !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "keyboard: the shortcuts of {} set aside while the game's window is in front, such as Shift pressed five \
             times ({SWITCH}=0: left to Windows)",
            names.join(", ")
        );
    }
}

pub fn put_back_from(held: &[u8; BYTES]) -> bool {
    let words: Vec<u32> = held.as_chunks::<4>().0.iter().map(|w| u32::from_ne_bytes(*w)).collect();
    let copy: Held = std::array::from_fn(|f| std::array::from_fn(|w| AtomicU32::new(words[f * WORDS + w])));
    !put_back(&system::Windows, &copy).is_empty()
}

fn guarded() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os(SWITCH).is_none_or(|v| v != "0"))
}

fn quiet(mut settings: Settings) -> Settings {
    settings[1] &= !SHORTCUT;
    settings
}

fn set_aside(keyboard: &impl Keyboard, held: &Held) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (feature, place) in FEATURES.iter().zip(held) {
        if place[0].load(Ordering::Acquire) != 0 {
            continue;
        }
        let Some(found) = keyboard.read(feature).filter(|s| s[1] & IN_USE == 0 && s[1] & SHORTCUT != 0) else {
            continue;
        };
        for (word, value) in place.iter().zip(found).rev() {
            word.store(value, Ordering::Release);
        }
        if keyboard.write(feature, quiet(found)) {
            names.push(feature.name);
        } else {
            place[0].store(0, Ordering::Release);
        }
    }
    names
}

fn put_back(keyboard: &impl Keyboard, held: &Held) -> Vec<&'static str> {
    let mut names = Vec::new();
    for (feature, place) in FEATURES.iter().zip(held) {
        let found: Settings = std::array::from_fn(|w| place[w].load(Ordering::Acquire));
        if found[0] == feature.bytes
            && keyboard.read(feature) == Some(quiet(found))
            && keyboard.write(feature, found)
        {
            names.push(feature.name);
        }
        place[0].store(0, Ordering::Release);
    }
    names
}

#[cfg(windows)]
mod system {
    use super::{Feature, Keyboard, Settings};
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    type Call = unsafe extern "system" fn(u32, u32, *mut c_void, u32) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    pub(super) struct Windows;

    fn system_parameters() -> Option<Call> {
        const SYSTEM32: u32 = 0x800;
        static CALL: OnceLock<Option<Call>> = OnceLock::new();
        *CALL.get_or_init(|| {
            let name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
            let found = unsafe {
                let module = LoadLibraryExW(name.as_ptr(), null_mut(), SYSTEM32);
                if module.is_null() { null_mut() } else { GetProcAddress(module, c"SystemParametersInfoW".as_ptr().cast()) }
            };
            (!found.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Call>(found) })
        })
    }

    impl Keyboard for Windows {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            let mut settings = [feature.bytes, 0, 0, 0, 0, 0];
            let done = unsafe { system_parameters()?(feature.read, feature.bytes, settings.as_mut_ptr().cast(), 0) };
            (done != 0).then_some(settings)
        }

        fn write(&self, feature: &Feature, mut settings: Settings) -> bool {
            system_parameters()
                .is_some_and(|call| unsafe { call(feature.write, feature.bytes, settings.as_mut_ptr().cast(), 0) } != 0)
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Feature, Keyboard, Settings};

    pub(super) struct Windows;

    impl Keyboard for Windows {
        fn read(&self, _: &Feature) -> Option<Settings> {
            None
        }

        fn write(&self, _: &Feature, _: Settings) -> bool {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Pc {
        settings: RefCell<[Settings; 3]>,
        writes: Cell<usize>,
        refuses: bool,
    }

    impl Keyboard for Pc {
        fn read(&self, feature: &Feature) -> Option<Settings> {
            let at = FEATURES.iter().position(|f| f.read == feature.read)?;
            Some(self.settings.borrow()[at])
        }

        fn write(&self, feature: &Feature, settings: Settings) -> bool {
            if self.refuses {
                return false;
            }
            let at = FEATURES.iter().position(|f| f.write == feature.write).unwrap();
            self.settings.borrow_mut()[at] = settings;
            self.writes.set(self.writes.get() + 1);
            true
        }
    }

    fn pc(flags: [u32; 3]) -> Pc {
        let [sticky, toggle, filter] = flags;
        let settings = [[8, sticky, 0, 0, 0, 0], [8, toggle, 0, 0, 0, 0], [24, filter, 1000, 1000, 500, 0]];
        Pc { settings: RefCell::new(settings), writes: Cell::new(0), refuses: false }
    }

    fn none() -> Held {
        std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0)))
    }

    fn flags(pc: &Pc) -> [u32; 3] {
        pc.settings.borrow().map(|s| s[1])
    }

    const NEW_PC: [u32; 3] = [510, 62, 126];
    const SET_ASIDE: [u32; 3] = [498, 50, 114];

    #[test]
    fn a_new_pc_loses_its_shortcuts_in_the_game_and_has_them_back_after() {
        let (pc, held) = (pc(NEW_PC), none());
        let before = *pc.settings.borrow();
        assert_eq!(set_aside(&pc, &held), ["Sticky Keys", "Toggle Keys", "Filter Keys"]);
        assert_eq!(flags(&pc), SET_ASIDE);
        assert_eq!(pc.settings.borrow()[2][2..], before[2][2..]);
        assert!(set_aside(&pc, &held).is_empty(), "told twice that the window is in front");
        assert_eq!(put_back(&pc, &held), ["Sticky Keys", "Toggle Keys", "Filter Keys"]);
        assert_eq!(*pc.settings.borrow(), before);
        assert!(put_back(&pc, &held).is_empty());
        assert_eq!(pc.writes.get(), 6);
    }

    #[test]
    fn what_a_player_uses_or_turned_off_is_left_alone() {
        let (pc, held) = (pc([510 | IN_USE, 50, 126 | IN_USE]), none());
        assert!(set_aside(&pc, &held).is_empty() && put_back(&pc, &held).is_empty());
        assert_eq!((flags(&pc), pc.writes.get()), ([511, 50, 127], 0));
    }

    #[test]
    fn a_change_made_meanwhile_is_kept() {
        let (pc, held) = (pc(NEW_PC), none());
        set_aside(&pc, &held);
        pc.settings.borrow_mut()[0][1] = 511;
        assert_eq!(put_back(&pc, &held), ["Toggle Keys", "Filter Keys"]);
        assert_eq!(flags(&pc), [511, 62, 126]);
    }

    #[test]
    fn a_refusal_of_windows_holds_nothing() {
        let (mut pc, held) = (pc(NEW_PC), none());
        pc.refuses = true;
        assert!(set_aside(&pc, &held).is_empty());
        assert!(held.iter().all(|place| place[0].load(Ordering::Relaxed) == 0));
    }

    #[test]
    fn windows_answers_for_the_three_with_the_sizes_asked() {
        assert_eq!(BYTES, 72);
        for feature in &FEATURES {
            let settings = system::Windows.read(feature).expect(feature.name);
            assert_eq!(settings[0], feature.bytes, "{}", feature.name);
            assert_ne!(settings[1], 0, "{}", feature.name);
        }
        assert!(!put_back_from(&[0; BYTES]));
    }
}
