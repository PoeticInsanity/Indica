use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::live::{PLACE_PROBE, level_of};
use super::{Pictures, WIRING, Wiring};

const PROBE: &[u8] = b"coroq.ui.PromptFamily";

pub static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

type Lookup = unsafe extern "system" fn(usize, usize, *mut c_void, *const u8, u32);

pub(super) fn enabled() -> bool {
    ORIGINAL.load(Ordering::Acquire) != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    Family,
    Level(usize),
}

fn probe_of(name: &[u8]) -> Option<Probe> {
    if name == PROBE {
        return Some(Probe::Family);
    }
    let [letter] = name.strip_prefix(PLACE_PROBE)? else { return None };
    level_of(*letter).map(Probe::Level)
}

fn answer(probe: Probe, wiring: &Wiring) -> Option<&'static [u8]> {
    let branch = match probe {
        Probe::Family => match (wiring.pictures)() {
            Pictures::Title => 0,
            Pictures::Keyboard => 1,
            Pictures::PlayStation => 2,
        },
        Probe::Level(level) => (wiring.place)().branch(level),
    };
    [None, Some(b"String".as_slice()), Some(b"Number")][branch]
}

pub unsafe extern "system" fn definition(
    vm: usize,
    domain: usize,
    result: *mut c_void,
    name: *const u8,
    len: u32,
) {
    let original: Lookup = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    let asked = len as usize == PROBE.len() && !name.is_null() && !result.is_null();
    let probe = if asked { probe_of(unsafe { std::slice::from_raw_parts(name, PROBE.len()) }) } else { None };
    let replacement = probe.and_then(|probe| WIRING.get().and_then(|wiring| answer(probe, wiring)));
    let (name, len) = replacement.map_or((name, len), |s| (s.as_ptr(), s.len() as u32));
    unsafe { original(vm, domain, result, name, len) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_classes_of_the_live_icons_are_answered() {
        assert_eq!(PLACE_PROBE.len() + 1, PROBE.len());
        assert_eq!(probe_of(b"coroq.ui.PromptFamily"), Some(Probe::Family));
        assert_eq!([&b"coroq.ui.PromptPlaceB"[..], b"coroq.ui.PromptPlaceD"].map(probe_of), [Some(Probe::Level(0)), Some(Probe::Level(2))]);
        for other in [&b"coroq.ui.PromptPlaceE"[..], b"coroq.ui.PromptPlace", b"flash.system.Capabili"] {
            assert_eq!(probe_of(other), None);
        }
    }
}
