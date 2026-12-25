// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12Pageable;
use windows::core::Interface;

use super::*;
use crate::memory::card_budget::Level;
use crate::memory::host_pools;

const READ: u8 = 1;
const TARGET: u8 = 2;

#[derive(Default)]
pub(super) struct Lowered(AtomicU8);

impl Lowered {
    fn is(&self) -> bool {
        self.0.load(Relaxed) != 0
    }

    fn taken(&self) -> u8 {
        if self.is() { self.0.swap(0, Relaxed) } else { 0 }
    }
}

static LOWERED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static TARGETS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static RESTING: AtomicU64 = AtomicU64::new(0);

pub(crate) fn lowered() -> [u64; 3] {
    LOWERED.each_ref().map(|n| n.load(Relaxed))
}

pub(crate) fn resting() -> u64 {
    RESTING.load(Relaxed)
}

fn targets_too() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_COLD_TARGETS").ok().as_deref());
        tracing::info!(
            on,
            "card memory: with the card nearly full, a texture the title draws or writes into and has not used for {} s {} \
             (COROQ_COLD_TARGETS: =1 on, unset or =0 off)",
            COLD_MS / 1000,
            if on {
                "is the first the system moves out, and takes its place back at its next use"
            } else {
                "is among the last the system moves out, as those in use"
            }
        );
        on
    })
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

pub(crate) fn pass(most: usize) -> [u64; 2] {
    let done = lower(most, targets_too(), |used| crate::host::long_ago(used, COLD_MS, COLD_FRAMES));
    say();
    done
}

fn lower(most: usize, targets: bool, cold: impl Fn(u64) -> bool) -> [u64; 2] {
    let mut picked: Vec<(Arc<HostTexture>, u8)> = Vec::new();
    {
        let all = textures();
        for &at in all.objects.iter() {
            if picked.len() >= most {
                break;
            }
            let r = unsafe { &*(at as *const Resource) };
            let kind = if r.desc.flags & 7 == 0 { READ } else { TARGET };
            if (kind == TARGET && !targets) || !cold(r.host.used.load(Relaxed)) {
                continue;
            }
            let Ok(made) = r.host.made.try_lock() else { continue };
            let Some((host, _)) = made.as_ref() else { continue };
            if host.own_priority && !host.lowered.is() && cold(last_used(r, host)) {
                picked.push((host.clone(), kind));
            }
        }
    }
    let pageables: Vec<Option<ID3D12Pageable>> = picked.iter().map(|(h, _)| h.texture.cast().ok()).collect();
    if picked.is_empty() || !host_pools::cold_priorities_of(&pageables, false) {
        return [0, 0];
    }
    let mut bytes = 0;
    for (host, kind) in &picked {
        bytes += host.bytes;
        if *kind == TARGET {
            TARGETS[0].fetch_add(1, Relaxed);
            TARGETS[1].fetch_add(host.bytes, Relaxed);
            RESTING.fetch_add(host.bytes, Relaxed);
        }
        host.lowered.0.store(*kind, Relaxed);
    }
    let count = picked.len() as u64;
    LOWERED[0].fetch_add(count, Relaxed);
    LOWERED[1].fetch_add(bytes, Relaxed);
    [count, bytes]
}

pub(super) fn gone(host: &HostTexture) {
    if host.lowered.taken() == TARGET {
        RESTING.fetch_sub(host.bytes, Relaxed);
    }
}

pub(super) fn raise_again(host: &HostTexture) {
    let took = match host.lowered.taken() {
        0 => return,
        TARGET => {
            RESTING.fetch_sub(host.bytes, Relaxed);
            TARGETS[2].fetch_add(1, Relaxed);
            host.texture.cast().is_ok_and(|texture| host_pools::set_level(&[Some(texture)], Level::Top))
        }
        _ => host_pools::cold_priority(&host.texture, true),
    };
    if took {
        LOWERED[2].fetch_add(1, Relaxed);
    }
}

fn say() {
    static SAID: Mutex<Option<(Instant, [u64; 3])>> = Mutex::new(None);
    let now = TARGETS.each_ref().map(|n| n.load(Relaxed));
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if now[0] == 0 || said.is_some_and(|(at, before)| before == now || at.elapsed() < Duration::from_secs(10)) {
        return;
    }
    *said = Some((Instant::now(), now));
    tracing::info!(
        "card memory: textures the title draws or writes into, unused for {} s and put first to leave the card, since the \
         start: {} ({} MB), {} of them back in their place at a use; {} MB first to leave now (COROQ_COLD_TARGETS)",
        COLD_MS / 1000,
        now[0],
        now[1] >> 20,
        now[2],
        resting() >> 20
    );
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    use super::*;
    use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

    fn made(flags: i32) -> This {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 128,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: if flags & 2 == 0 { DXGI_FORMAT_R8G8B8A8_UNORM } else { DXGI_FORMAT_D32_FLOAT },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAGS(flags),
            ..Default::default()
        };
        let mut out: This = std::ptr::null();
        let done = create_committed(
            std::ptr::null(),
            (&raw const heap).cast(),
            0,
            (&raw const desc).cast(),
            0,
            std::ptr::null(),
            &PAGEABLE_IIDS[0],
            &mut out,
        );
        assert!(done == 0 && !out.is_null() && host_copy(out).is_some(), "flags {flags}: {done:#x}");
        out
    }

    fn told(this: This) -> Option<u32> {
        host_pools::told_for_test(&made_side(this).expect("a host texture").0.texture)
    }

    #[test]
    fn targets_leave_first_only_when_asked() {
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some(" 1 ")].map(asked), [false, false, false, true, true]);
    }

    #[test]
    fn a_target_unused_for_long_goes_under_the_others_and_back_to_its_place_at_its_next_use() {
        const NAME: &str = "a_target_unused_for_long_goes_under_the_others_and_back_to_its_place_at_its_next_use";
        if !is_the_child() {
            let run = a_process_for(module_path!(), NAME, true).env("COROQ_CARD_RESIDENCY_LEVELS", "1").output().expect("a process");
            let said = String::from_utf8_lossy(&run.stdout);
            assert!(run.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&run.stderr));
            return;
        }
        crate::host::install_warp();
        let [read, drawn, depth, written] = [0, 1, 2, 4].map(made);
        let targets = [drawn, depth, written];
        let [top, least] = [Level::Top.priority(), Level::Minimum.priority()];
        assert_eq!(targets.map(told), [Some(top); 3]);
        assert_eq!(lower(64, false, |_| true)[0], 1);
        assert_eq!((told(read), targets.map(told)), (Some(least), [Some(top); 3]));
        assert_eq!(lower(64, true, |_| false), [0, 0], "nothing in use is lowered");
        let [count, bytes] = lower(64, true, |_| true);
        assert_eq!((count, targets.map(told)), (3, [Some(least); 3]));
        assert!(bytes >= 3 * 256 * 128 * 4 && resting() == bytes);
        assert_eq!(lower(64, true, |_| true), [0, 0], "told once");
        for this in targets {
            let copy = host_copy(this).expect("a host texture");
            assert_eq!(told(this), Some(top));
            shown_again(&copy);
            assert_eq!(told(this), Some(top));
        }
        assert_eq!(resting(), 0);
        assert_eq!(lower(2, true, |_| true)[0], 2, "no more at once than asked");
        for this in targets {
            shown_again(&made_side(this).expect("a host texture").0);
        }
        assert_eq!((told(read), targets.map(told), resting()), (Some(least), [Some(top); 3], 0));
        assert_eq!(TARGETS.each_ref().map(|n| n.load(Relaxed)).map(|n| n.min(5)), [5, 5, 5]);
        let alone = HostTexture::new(made_side(drawn).expect("a host texture").0.texture.clone(), 0);
        RESTING.fetch_add(alone.bytes, Relaxed);
        alone.lowered.0.store(TARGET, Relaxed);
        drop(alone);
        assert_eq!(resting(), 0, "one let go no longer counts");
    }
}
