// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const SWITCH: &str = "COROQ_MODEL_INFO_GUARD";
const BLOCK: usize = 0xA2;

static LOOKUP: AtomicUsize = AtomicUsize::new(0);
static NO_MODEL_INFO: [u8; BLOCK] = [0; BLOCK];
static GIVEN: AtomicU32 = AtomicU32::new(0);

fn asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

extern "system" fn model_info_or_none(id: u32) -> usize {
    let lookup: extern "system" fn(u32) -> usize = unsafe { std::mem::transmute(LOOKUP.load(Ordering::Acquire)) };
    let found = lookup(id);
    if found != 0 {
        return found;
    }
    let times = GIVEN.fetch_add(1, Ordering::Relaxed).saturating_add(1);
    if times.is_power_of_two() {
        tracing::warn!(
            id,
            times,
            "model info: a person's second object has no model info; read as one with no flags (said at 1, 2, 4, ...)"
        );
    }
    NO_MODEL_INFO.as_ptr() as usize
}

pub fn install(blake3_hex: &str, base: usize) {
    let Some(m) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.model_info) else {
        tracing::debug!("hook: none for this build (model info)");
        return;
    };
    if !asked(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("model info: the unchecked lookup at title+{:#x} left as it is ({SWITCH}=0)", m.call.rva);
        return;
    }
    if m.read_to > BLOCK {
        tracing::warn!("model info: the title reads {:#x} bytes, more than the empty block's {BLOCK:#x}; not placed", m.read_to);
        return;
    }
    LOOKUP.store(base + m.lookup, Ordering::Release);
    match unsafe { coroq_loader::call_site(base + m.call.rva, &m.call.bytes, model_info_or_none as *const () as usize) } {
        Ok(()) => tracing::info!(
            "model info: a person's second object with no model info is read as one with no flags (title+{:#x}; \
             {SWITCH}=0: off)",
            m.call.rva
        ),
        Err(e) => tracing::warn!("model info: not placed at title+{:#x}: {e}", m.call.rva),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    static FOUND: [u8; BLOCK] = [0x20; BLOCK];

    extern "system" fn lookup_all_but_zero(id: u32) -> usize {
        if id == 0 { 0 } else { FOUND.as_ptr() as usize }
    }

    #[test]
    fn an_object_with_no_model_info_reads_as_one_with_no_flags() {
        LOOKUP.store(lookup_all_but_zero as *const () as usize, Ordering::Release);
        assert_eq!(model_info_or_none(7), FOUND.as_ptr() as usize);
        let none = model_info_or_none(0);
        assert_eq!(none, NO_MODEL_INFO.as_ptr() as usize);
        let flags = unsafe { [*(none as *const u8).add(0x15), *(none as *const u8).add(0xA1)] };
        assert_eq!(flags, [0, 0]);
    }

    #[test]
    fn the_hooked_call_is_the_lookup() {
        let m = coroq_game::hooks::find_build_hooks(BUILD).and_then(|h| h.model_info).expect("1.0.2.1 model info entry");
        let displacement = i32::from_le_bytes(m.call.bytes[1..].try_into().unwrap());
        assert_eq!(m.call.bytes[0], 0xE8);
        assert_eq!((m.call.rva + 5).wrapping_add_signed(displacement as isize), m.lookup);
        assert!(m.read_to <= BLOCK);
    }

    #[test]
    fn the_switch_reads_zero_as_off() {
        assert!(asked(None));
        assert!(!asked(Some("0")));
        assert!(!asked(Some(" 0 ")));
        assert!(asked(Some("1")));
    }
}
