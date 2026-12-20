// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use coroq_game::hooks::PatchedLoad;

static MOUSE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn active(on: bool) {
    MOUSE_ACTIVE.store(on, Ordering::Release);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    Lifted,
    MouseOnly,
    Kept,
}

fn limit_from(value: Option<&str>) -> Limit {
    match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("0" | "off" | "false" | "no" | "retail") => Limit::Kept,
        Some("mouse") => Limit::MouseOnly,
        _ => Limit::Lifted,
    }
}

fn turn_stub(active: usize, clamp: usize) -> Vec<u8> {
    let mut stub = Vec::with_capacity(44);
    stub.extend([0x9C, 0x50]);
    stub.extend([0x48, 0xB8]);
    stub.extend((active as u64).to_le_bytes());
    stub.extend([
        0x80, 0x38, 0x00, 0x75, 0x05, 0x58, 0x9D, 0x77, 0x04, 0xC3, 0x58, 0x9D, 0xC3,
    ]);
    stub.extend([0x48, 0x8D, 0x64, 0x24, 0x08, 0xFF, 0x25, 0, 0, 0, 0]);
    stub.extend((clamp as u64).to_le_bytes());
    stub
}

fn clamp_target(base: usize, site: &PatchedLoad) -> Option<usize> {
    if site.old.len() != 6 || site.old[..2] != [0x0F, 0x87] {
        return None;
    }
    let displacement = i32::from_le_bytes(site.old[2..6].try_into().ok()?);
    (base + site.rva + site.old.len()).checked_add_signed(displacement as isize)
}

pub(super) fn install(base: usize, site: Option<PatchedLoad>, mouse: bool) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| place(base, site, mouse));
}

fn place(base: usize, site: Option<PatchedLoad>, mouse: bool) {
    let limit = limit_from(std::env::var("COROQ_MOUSE_TURN_UNCLAMPED").ok().as_deref());
    if limit == Limit::Kept {
        tracing::info!("camera turn limit: the title's own stays in force (COROQ_MOUSE_TURN_UNCLAMPED=0)");
        return;
    }
    let Some(site) = site else {
        tracing::info!("camera turn limit: no site for this build");
        return;
    };
    let Some(clamp) = clamp_target(base, &site) else {
        tracing::warn!(
            at = format_args!("title+{:#x}", site.rva),
            "camera turn limit: unexpected branch; no patch"
        );
        return;
    };
    let at = base + site.rva;
    let placed = match limit {
        Limit::Lifted => unsafe { coroq_loader::patch(at, site.old, site.new) },
        Limit::MouseOnly if !mouse => {
            tracing::info!(
                "camera turn limit: lifted only for the mouse (COROQ_MOUSE_TURN_UNCLAMPED=mouse), and the mouse is \
                 off: the title's own stays in force"
            );
            return;
        }
        Limit::MouseOnly => {
            active(false);
            let stub = turn_stub(MOUSE_ACTIVE.as_ptr() as usize, clamp);
            unsafe { coroq_loader::call_stub(at, site.old, &stub) }
        }
        Limit::Kept => return,
    };
    match placed {
        Ok(()) => tracing::info!(
            at = format_args!("title+{:#x}", site.rva),
            "camera turn limit: lifted {} (COROQ_MOUSE_TURN_UNCLAMPED: mouse = only for the mouse, 0 = the title's)",
            if limit == Limit::Lifted { "for every input" } else { "only for mouse input" }
        ),
        Err(error) => tracing::warn!(
            at = format_args!("title+{:#x}", site.rva),
            error = %error,
            "camera turn limit: left unchanged"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Limit, limit_from};

    #[test]
    fn the_limit_is_lifted_for_every_input_unless_asked_otherwise() {
        for value in [None, Some(""), Some("1"), Some("on"), Some(" all ")] {
            assert_eq!(limit_from(value), Limit::Lifted, "{value:?}");
        }
        for value in ["0", "off", "False", "no", "retail"] {
            assert_eq!(limit_from(Some(value)), Limit::Kept, "{value}");
        }
        assert_eq!(limit_from(Some(" Mouse")), Limit::MouseOnly);
    }
}
