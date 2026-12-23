// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{OnceLock, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{Context, FFX_AUTO_EXPOSURE, FFX_HDR, Feature, Kind, NGX, Ngx, Order, feature_quality, make_feature};
use crate::host::Host;
use crate::presentation::framegen::dlssfg;
use crate::presentation::upscale::ahead::{LOOKS_EVERY, PATIENCE};
use crate::presentation::upscale::{first_picture, ngx_lock, recovery, rr};

#[cfg(test)]
mod on_card;

const COMPILED_WITHIN: Duration = Duration::from_secs(2);
const CARD_WAIT: Duration = Duration::from_secs(20);
const SMALL_LINES: u32 = 720;

static DRIVER_COMPILES: AtomicBool = AtomicBool::new(false);

pub(crate) fn used() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_DLSS_AHEAD").ok().as_deref());
        tracing::info!(
            on,
            "DLSS: {} (COROQ_DLSS_AHEAD: on unless 0)",
            if on {
                "its features are made in the loading, on a thread of their own, and no picture waits for NGX for more \
                 than half a second"
            } else {
                "its features are made on the title's thread, at the first picture that needs them"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(crate) fn busy() -> bool {
    busy_past(PATIENCE)
}

fn busy_past(patience: Duration) -> bool {
    used() && !ngx_lock::free_within(patience)
}

pub(crate) fn making() -> bool {
    used() && ngx_lock::making()
}

pub(super) fn begin(ctx: &Context) -> bool {
    let Some(ngx) = NGX.get().filter(|_| used()) else { return false };
    let (render, output) = (ctx.max_render, ctx.max_upscale);
    if render.contains(&0) || output.contains(&0) {
        return false;
    }
    let order = Order {
        kind: Kind::Super,
        given: ctx.flags,
        render,
        output,
        quality: feature_quality(render, output),
        auto_exposure: ctx.flags & FFX_AUTO_EXPOSURE != 0,
        ahead: true,
        compiled_only: false,
    };
    let told = ngx_lock::announce();
    ctx.ahead.begin(move |context| {
        let made = make(ngx, order, &told, context);
        drop(told);
        if context.strong_count() > 0 {
            dlssfg::make_for(render);
        }
        recovery::prepare();
        made
    });
    true
}

fn make(ngx: &Ngx, order: Order, told: &ngx_lock::Told, context: &Weak<AtomicU64>) -> Vec<Feature> {
    let Some(host) = crate::host::host() else { return Vec::new() };
    let took = Cell::new(Duration::ZERO);
    let one = |order: Order| {
        let _inside = ngx_lock::enter().filter(|_| context.strong_count() > 0)?;
        let made = on_own_list(host, |list| {
            let _held = told.lock();
            let began = Instant::now();
            let made = make_feature(ngx, list.as_raw(), order);
            took.set(began.elapsed());
            made
        });
        made.unwrap_or_else(|why| {
            tracing::warn!(kind = order.kind.name(), "DLSS: a feature is not made ahead: {why}");
            None
        })
    };
    let Some(super_resolution) = one(order) else { return Vec::new() };
    DRIVER_COMPILES.fetch_or(took.get() >= COMPILED_WITHIN, Relaxed);
    let mut made = vec![super_resolution];
    let asked = || rr::asked_ahead(order.given & FFX_HDR != 0);
    let reconstruction = Order { kind: Kind::Reconstruction, ..order };
    let small = small(reconstruction);
    let then = then(asked(), DRIVER_COMPILES.load(Relaxed), has_room(&order), || {
        small_ones() && rr::can_be_compiled(small.output)
    });
    match then {
        Then::Whole => {
            let Some(reconstruction) = one(reconstruction) else { return made };
            if asked() {
                made.push(reconstruction);
            } else {
                tracing::info!("DLSS: Ray Reconstruction is off; it was made once for the driver to compile it now and not in play");
            }
        }
        Then::Small => {
            if one(small).is_none() {
                return made;
            }
            tracing::info!(
                "DLSS: the card has no room for Ray Reconstruction; a small one was made once for the driver to compile it \
                 now and not in play (COROQ_DLSS_AHEAD_SMALL=0: left to the picture that needs it)"
            );
        }
        Then::Nothing => return made,
    }
    DRIVER_COMPILES.store(false, Relaxed);
    made
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Whole,
    Small,
    Nothing,
}

fn then(asked: bool, compiles: bool, room: bool, small_ones: impl FnOnce() -> bool) -> Then {
    match room {
        true if asked || compiles => Then::Whole,
        false if compiles && small_ones() => Then::Small,
        _ => Then::Nothing,
    }
}

fn small_ones() -> bool {
    on_of(std::env::var("COROQ_DLSS_AHEAD_SMALL").ok().as_deref())
}

fn has_room(order: &Order) -> bool {
    #[cfg(test)]
    if on_card::card_is_full() {
        return false;
    }
    rr::can_be_made(order.render, order.output)
}

fn small(order: Order) -> Order {
    let lines = order.output[1].max(1);
    let side = |side: u32| (u64::from(side) * u64::from(lines.min(SMALL_LINES)) / u64::from(lines)) as u32;
    Order { render: order.render.map(side), output: order.output.map(side), compiled_only: true, ..order }
}

pub(super) fn goes_on_without(ctx: &Context, desc: *const u8) -> bool {
    let unseen = first_picture::goes_on_unseen();
    let patience = if unseen { Duration::ZERO } else { PATIENCE };
    let show = |maker: &str| recovery::enabled() && ctx.recovery.meanwhile(desc, maker, !unseen);
    if let Some(xess) = &ctx.xess {
        return xess.goes_on_without(patience, || show("Intel"));
    }
    if !used() || !ctx.by_dlss() || (ctx.ahead.ends_within(patience) && !busy_past(patience)) {
        return false;
    }
    let shown = show("NVIDIA");
    if shown {
        ctx.ahead.went_on_without();
    }
    shown
}

fn on_own_list<T>(host: &Host, make: impl FnOnce(&ID3D12GraphicsCommandList) -> T) -> Result<T, String> {
    let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
    let own = unsafe {
        (|| -> windows::core::Result<_> {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None)?;
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok((allocator, list, fence))
        })()
    };
    let own = own.map_err(|e| format!("there is no list to make it on ({e})"))?;
    let (_, list, fence) = &own;
    let made = crate::memory::heaps::later::parts(|| make(list));
    unsafe { list.Close() }.map_err(|e| format!("its list was not recorded ({e})"))?;
    let ran = host.run_own(list, fence, 1);
    let began = Instant::now();
    while ran.is_ok() && unsafe { fence.GetCompletedValue() } < 1 && began.elapsed() < CARD_WAIT {
        std::thread::sleep(LOOKS_EVERY);
    }
    if ran.is_ok() && unsafe { fence.GetCompletedValue() } >= 1 {
        return Ok(made);
    }
    std::mem::forget((own, made));
    Err(match ran {
        Ok(()) => format!("its list did not end on the card in {CARD_WAIT:?}"),
        Err(e) => format!("its list did not run ({e})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_are_made_ahead_unless_turned_off() {
        assert!(on_of(None) && on_of(Some("1")) && on_of(Some("")));
        assert!(!on_of(Some("0")) && !on_of(Some(" 0 ")));
    }

    #[test]
    fn a_card_without_room_for_ray_reconstruction_has_the_driver_compile_a_small_one() {
        for (asked, compiles, room, small_ones, expected) in [
            (true, true, true, true, Then::Whole),
            (true, false, true, true, Then::Whole),
            (false, true, true, true, Then::Whole),
            (false, false, true, true, Then::Nothing),
            (true, true, false, true, Then::Small),
            (false, true, false, true, Then::Small),
            (false, true, false, false, Then::Nothing),
            (true, false, false, true, Then::Nothing),
        ] {
            assert_eq!(then(asked, compiles, room, || small_ones), expected, "{asked} {compiles} {room} {small_ones}");
        }
    }

    #[test]
    fn what_is_made_for_the_driver_alone_is_small_and_of_the_same_mode() {
        let order = |render, output| Order {
            kind: Kind::Reconstruction,
            given: 0,
            render,
            output,
            quality: feature_quality(render, output),
            auto_exposure: false,
            ahead: true,
            compiled_only: false,
        };
        for (render, output, less) in [
            ([1712, 960], [2560, 1440], ([856, 480], [1280, 720])),
            ([1920, 1080], [3840, 2160], ([640, 360], [1280, 720])),
            ([3440, 1440], [3440, 1440], ([1720, 720], [1720, 720])),
            ([1280, 720], [1280, 720], ([1280, 720], [1280, 720])),
        ] {
            let small = small(order(render, output));
            assert_eq!((small.render, small.output), less);
            assert_eq!(small.quality, feature_quality(small.render, small.output), "{output:?}: the same preset");
            assert!(small.compiled_only);
        }
    }
}
