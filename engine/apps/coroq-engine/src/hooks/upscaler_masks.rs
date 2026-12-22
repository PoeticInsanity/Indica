// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_game::hooks::{PatchedLoad, UpscalerMasks};

static UPSCALE: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

unsafe fn ask(renderer: usize, at: usize, read: bool) {
    unsafe { ((renderer + at) as *mut u8).write_volatile(u8::from(read)) };
}

extern "system" fn upscale(renderer: usize, result: usize, frame: usize) -> usize {
    let original: extern "system" fn(usize, usize, usize) -> usize =
        unsafe { std::mem::transmute(UPSCALE.load(Ordering::Acquire)) };
    unsafe { ask(renderer, ASKED.load(Ordering::Relaxed), coroq_hle::dlss::masks_read()) };
    original(renderer, result, frame)
}

fn place(
    textures: &PatchedLoad,
    mut patch: impl FnMut(&[u8], &[u8]) -> Result<(), String>,
    hook: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    patch(textures.old, textures.new)?;
    hook().inspect_err(|_| {
        let _ = patch(textures.new, textures.old);
    })
}

pub(super) fn install(base: usize, masks: &UpscalerMasks) {
    if !wanted(std::env::var("COROQ_UPSCALER_MASKS").ok().as_deref()) {
        tracing::info!("upscaler: the title makes no reactive or transparency mask (COROQ_UPSCALER_MASKS=0)");
        return;
    }
    ASKED.store(masks.asked, Ordering::Relaxed);
    let at = |rva: usize, e: String| format!("title+{rva:#x}: {e}");
    let (rva, f) = (masks.textures.rva, &masks.upscale);
    let placed = place(
        &masks.textures,
        |old, new| unsafe { coroq_loader::patch(base + rva, old, new) }.map_err(|e| at(rva, e.to_string())),
        || {
            unsafe { coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, upscale as *const () as usize, &UPSCALE) }
                .map_err(|e| at(f.rva, e.to_string()))
        },
    );
    match placed {
        Ok(()) => tracing::info!(
            "upscaler: the title makes its reactive and transparency masks and gives them with each frame while the \
             upscaler in use reads them (COROQ_UPSCALER_MASKS=0: none, as the title is built)"
        ),
        Err(why) => tracing::warn!("upscaler: the title's reactive and transparency masks left off: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    fn table() -> UpscalerMasks {
        coroq_game::hooks::find_build_hooks(BUILD).and_then(|h| h.upscaler_mode).expect("the upscaler's table").masks
    }

    #[test]
    fn upscaler_masks_are_turned_off_only_explicitly() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("auto"), Some("2")] {
            assert!(wanted(on), "{on:?}");
        }
        for off in ["0", " OFF ", "False", "no"] {
            assert!(!wanted(Some(off)), "{off}");
        }
    }

    #[test]
    fn the_jump_over_the_mask_textures_becomes_one_that_does_nothing() {
        const JUMP_IF_OTHER: [u8; 2] = [0x0F, 0x85];
        const NOTHING: [u8; 6] = [0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00];
        let textures = table().textures;
        assert_eq!((textures.old.len(), &textures.old[..2]), (6, &JUMP_IF_OTHER[..]));
        assert_eq!(textures.new, NOTHING);
    }

    #[test]
    fn only_the_byte_of_the_masks_moves() {
        let mut renderer = [7u8; 0x100];
        let at = table().asked;
        for read in [true, false] {
            unsafe { ask(renderer.as_mut_ptr() as usize, at, read) };
            assert_eq!(renderer[at], u8::from(read));
            assert_eq!(renderer.iter().filter(|b| **b == 7).count(), 0xFF);
        }
    }

    #[test]
    fn the_mask_textures_are_made_only_when_the_pass_is_followed() {
        let textures = table().textures;
        let run = |patched: bool, hooked: bool| {
            let mut code = textures.old.to_vec();
            let refused = |on: bool| if on { Ok(()) } else { Err("refused".to_owned()) };
            let placed = place(
                &textures,
                |old, new| {
                    refused(patched)?;
                    assert_eq!(code, old);
                    code = new.to_vec();
                    Ok(())
                },
                || {
                    assert!(patched, "the pass is followed without its textures");
                    refused(hooked)
                },
            );
            (placed.is_ok(), code)
        };
        assert_eq!(run(true, true), (true, textures.new.to_vec()));
        assert_eq!(run(true, false), (false, textures.old.to_vec()));
        assert_eq!(run(false, true), (false, textures.old.to_vec()));
    }
}
