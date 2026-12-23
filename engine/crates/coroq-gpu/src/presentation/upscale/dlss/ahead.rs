// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{Context, FFX_AUTO_EXPOSURE, FFX_HDR, Feature, Kind, NGX, Ngx, Order, feature_quality, make_feature};
use crate::host::Host;
use crate::presentation::upscale::{ngx_lock, recovery, rr};

#[cfg(test)]
mod on_card;

const PATIENCE: Duration = Duration::from_millis(500);
const LOOKS_EVERY: Duration = Duration::from_millis(1);
const COMPILED_WITHIN: Duration = Duration::from_secs(2);
const CARD_WAIT: Duration = Duration::from_secs(20);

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
    used() && !ngx_lock::free_within(PATIENCE)
}

pub(crate) fn making() -> bool {
    used() && ngx_lock::making()
}

struct Maker<T> {
    began: Instant,
    thread: JoinHandle<Vec<T>>,
}

pub(super) struct Ahead<T> {
    maker: Mutex<Option<Maker<T>>>,
    without: Arc<AtomicU64>,
}

impl<T> Default for Ahead<T> {
    fn default() -> Self {
        Self { maker: Mutex::new(None), without: Arc::default() }
    }
}

impl<T: Send + 'static> Ahead<T> {
    fn maker(&self) -> MutexGuard<'_, Option<Maker<T>>> {
        self.maker.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, make: impl FnOnce(&Weak<AtomicU64>) -> Vec<T> + Send + 'static) {
        let context = Arc::downgrade(&self.without);
        let thread = std::thread::Builder::new().name("coroq-dlss-make".into()).spawn(move || make(&context));
        match thread {
            Ok(thread) => *self.maker() = Some(Maker { began: Instant::now(), thread }),
            Err(e) => tracing::warn!("DLSS: its features are made at the first picture that needs them, for want of a thread ({e})"),
        }
    }

    fn ends_within(&self, patience: Duration) -> bool {
        loop {
            match &*self.maker() {
                Some(maker) if !maker.thread.is_finished() => {
                    if maker.began.elapsed() >= patience {
                        return false;
                    }
                }
                _ => return true,
            }
            std::thread::sleep(LOOKS_EVERY);
        }
    }

    pub(super) fn take(&self) -> Vec<T> {
        let Some(maker) = self.maker().take() else { return Vec::new() };
        let made = maker.thread.join().unwrap_or_default();
        tracing::info!(
            features = made.len(),
            pictures_without = self.without.load(Relaxed),
            "DLSS: the features made ahead are there for the title's pictures"
        );
        made
    }
}

pub(super) fn begin(ctx: &Context) {
    let Some(ngx) = NGX.get().filter(|_| used()) else { return };
    let (render, output) = (ctx.max_render, ctx.max_upscale);
    if render.contains(&0) || output.contains(&0) {
        return;
    }
    let order = Order {
        kind: Kind::Super,
        given: ctx.flags,
        render,
        output,
        quality: feature_quality(render, output),
        auto_exposure: ctx.flags & FFX_AUTO_EXPOSURE != 0,
        ahead: true,
    };
    let told = ngx_lock::announce();
    ctx.ahead.begin(move |context| make(ngx, order, &told, context));
}

fn make(ngx: &Ngx, order: Order, told: &ngx_lock::Told, context: &Weak<AtomicU64>) -> Vec<Feature> {
    let Some(host) = crate::host::host() else { return Vec::new() };
    let took = Cell::new(Duration::ZERO);
    let one = |kind: Kind| {
        let _inside = ngx_lock::enter().filter(|_| context.strong_count() > 0)?;
        let made = on_own_list(host, |list| {
            let _held = told.lock();
            let began = Instant::now();
            let made = make_feature(ngx, list.as_raw(), Order { kind, ..order });
            took.set(began.elapsed());
            made
        });
        made.unwrap_or_else(|why| {
            tracing::warn!(kind = kind.name(), "DLSS: a feature is not made ahead: {why}");
            None
        })
    };
    let Some(super_resolution) = one(Kind::Super) else { return Vec::new() };
    DRIVER_COMPILES.fetch_or(took.get() >= COMPILED_WITHIN, Relaxed);
    let mut made = vec![super_resolution];
    let asked = || rr::asked_ahead(order.given & FFX_HDR != 0);
    if (asked() || DRIVER_COMPILES.load(Relaxed))
        && rr::can_be_made(order.render, order.output)
        && let Some(reconstruction) = one(Kind::Reconstruction)
    {
        DRIVER_COMPILES.store(false, Relaxed);
        if asked() {
            made.push(reconstruction);
        } else {
            tracing::info!("DLSS: Ray Reconstruction is off; it was made once for the driver to compile it now and not in play");
        }
    }
    made
}

pub(super) fn goes_on_without(ctx: &Context, desc: *const u8) -> bool {
    if !used() || !ctx.by_dlss() || (ctx.ahead.ends_within(PATIENCE) && !busy()) {
        return false;
    }
    let shown = recovery::enabled() && ctx.recovery.meanwhile(desc);
    ctx.ahead.without.fetch_add(u64::from(shown), Relaxed);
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
    let made = make(list);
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
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc::channel;

    const LONG: Duration = Duration::from_secs(60);

    #[test]
    fn a_picture_waits_a_moment_for_what_is_made_ahead_and_then_goes_on_without() {
        let ahead = Ahead::default();
        assert!(ahead.ends_within(Duration::ZERO), "nothing is being made");
        let (end, ended) = channel::<()>();
        ahead.begin(move |_| ended.recv().map(|()| vec![1, 2]).unwrap());
        assert!(!ahead.ends_within(Duration::from_millis(5)));
        assert!(!ahead.ends_within(Duration::from_millis(5)), "the patience counts from the start of the making");
        end.send(()).unwrap();
        assert!(ahead.ends_within(LONG));
        assert_eq!(ahead.take(), [1, 2]);
        assert_eq!(ahead.take(), [], "taken once");
    }

    #[test]
    fn a_picture_that_cannot_go_on_without_gets_what_is_made_at_its_end() {
        let ahead = Ahead::default();
        ahead.begin(|_| {
            std::thread::sleep(Duration::from_millis(20));
            vec![7]
        });
        assert_eq!(ahead.take(), [7]);
        ahead.begin(|_| -> Vec<i32> { std::panic::resume_unwind(Box::new("the maker")) });
        assert_eq!(ahead.take(), [], "one that ended in an error of ours leaves the picture to make its own");
    }

    struct Counted(Arc<AtomicU32>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn the_end_of_the_context_waits_for_nothing_and_what_is_made_after_it_is_let_go() {
        let (go, gone) = channel::<()>();
        let (tell, told) = channel();
        let released = Arc::new(AtomicU32::new(0));
        let (ahead, made) = (Ahead::default(), Counted(released.clone()));
        ahead.begin(move |context| {
            tell.send(context.strong_count()).unwrap();
            gone.recv().unwrap();
            tell.send(context.strong_count()).unwrap();
            vec![made]
        });
        assert_eq!(told.recv(), Ok(1));
        drop(ahead);
        assert_eq!(released.load(Relaxed), 0);
        go.send(()).unwrap();
        assert_eq!(told.recv(), Ok(0), "the maker makes no more for it");
        let began = Instant::now();
        while released.load(Relaxed) == 0 {
            assert!(began.elapsed() < LONG);
            std::thread::yield_now();
        }
        assert_eq!(released.load(Relaxed), 1);
    }

    #[test]
    fn features_are_made_ahead_unless_turned_off() {
        assert!(on_of(None) && on_of(Some("1")) && on_of(Some("")));
        assert!(!on_of(Some("0")) && !on_of(Some(" 0 ")));
    }
}
