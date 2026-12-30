// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{CONTEXT_FLAGS, CONTEXT_RENDER, Context, DLSS, FFX_AUTO_EXPOSURE, FFX_HDR, Feature, Kind, NGX, Ngx, Order};
use super::{both, feature_quality, make_feature, start};
use crate::host::Host;
use crate::presentation::framegen::dlssfg;
use crate::presentation::upscale::ahead::{Ahead, LOOKS_EVERY, patience};
use crate::presentation::upscale::{first_picture, ngx_lock, recovery, reset, rr};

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

fn in_a_row() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_DLSS_IN_A_ROW").ok().as_deref());
        tracing::info!(
            on,
            "DLSS: the next of NVIDIA's parts is made {} (COROQ_DLSS_IN_A_ROW: on unless 0)",
            if on { "while the card still runs the list of the one before" } else { "once the card has run the list of the one before" }
        );
        on
    })
}

fn from_the_reset() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_DLSS_FROM_THE_RESET").ok().as_deref());
        tracing::info!(
            on,
            "DLSS: at a change of mode NVIDIA's new parts are begun {} (COROQ_DLSS_FROM_THE_RESET: on unless 0)",
            if on { "at the title's reset" } else { "once the title makes its upscaler again" }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    flags: u32,
    render: [u32; 2],
    output: [u32; 2],
}

struct Early<T>(Mutex<Option<(Asked, Ahead<T>)>>);

static EARLY: Early<Feature> = Early(Mutex::new(None));

impl<T: Send + 'static> Early<T> {
    fn replaced(&self, by: Option<(Asked, Ahead<T>)>) -> Option<(Asked, Ahead<T>)> {
        std::mem::replace(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner), by)
    }

    fn claimed(&self, asked: Asked) -> Option<Ahead<T>> {
        self.replaced(None).filter(|(of, _)| *of == asked).map(|(_, ahead)| ahead)
    }
}

pub(crate) fn unclaimed() {
    drop(EARLY.replaced(None));
}

pub(super) fn begin_at_the_reset(render: [u32; 2]) {
    let Some(output) = super::context_upscale().filter(|&former| former == super::output_size()) else { return };
    if super::upscaler() != DLSS || !reset::old_parts_go_last() || !from_the_reset() {
        return;
    }
    let asked = Asked { flags: CONTEXT_FLAGS.load(Relaxed), render, output };
    let ahead = Ahead::of("DLSS");
    if go(&ahead, asked) {
        CONTEXT_RENDER.store(both(render), Relaxed);
        drop(EARLY.replaced(Some((asked, ahead))));
    }
}

pub(crate) struct Through {
    _passing: Option<ngx_lock::Passing<'static>>,
}

pub(crate) fn passes() -> Option<Through> {
    if !used() {
        return Some(Through { _passing: None });
    }
    ngx_lock::passes_within(patience()).map(|passing| Through { _passing: Some(passing) })
}

pub(crate) fn making() -> bool {
    used() && (AWAITED.load(Relaxed) > 0 || ngx_lock::making())
}

static AWAITED: AtomicU32 = AtomicU32::new(0);

struct Awaited;

impl Awaited {
    fn new() -> Self {
        AWAITED.fetch_add(1, Relaxed);
        Self
    }
}

impl Drop for Awaited {
    fn drop(&mut self) {
        AWAITED.fetch_sub(1, Relaxed);
    }
}

pub(super) fn begin(ctx: &mut Context) -> bool {
    let asked = Asked { flags: ctx.flags, render: ctx.max_render, output: ctx.max_upscale };
    if let Some(early) = EARLY.claimed(asked) {
        tracing::info!(sooner_ms = early.age().as_millis() as u64, "DLSS: its features were begun at the title's reset");
        ctx.ahead = early;
        return true;
    }
    go(&ctx.ahead, asked)
}

fn go(ahead: &Ahead<Feature>, Asked { flags, render, output }: Asked) -> bool {
    let there = NGX.get().is_some();
    if !(there || start::expected()) || !used() || render.contains(&0) || output.contains(&0) {
        return false;
    }
    let order = Order {
        kind: Kind::Super,
        given: flags,
        render,
        output,
        quality: feature_quality(render, output),
        auto_exposure: flags & FFX_AUTO_EXPOSURE != 0,
        ahead: true,
        compiled_only: false,
    };
    let told = if there { Ok(ngx_lock::announce()) } else { Err(Awaited::new()) };
    ahead.begin(move |context| {
        let told = told.unwrap_or_else(|awaited| {
            start::settle();
            let told = ngx_lock::announce();
            drop(awaited);
            told
        });
        let Some(ngx) = NGX.get() else { return Vec::new() };
        let made = make(ngx, order, &told, context);
        drop(told);
        if context.strong_count() > 0 {
            dlssfg::make_for(render);
        }
        recovery::prepare();
        made.into_iter().filter_map(ended).collect()
    });
    true
}

fn make(ngx: &Ngx, order: Order, told: &ngx_lock::Told, context: &Weak<AtomicU64>) -> Vec<Sent<Feature>> {
    let Some(host) = crate::host::host() else { return Vec::new() };
    let took = Cell::new(Duration::ZERO);
    let one = |order: Order| {
        let inside = ngx_lock::enter().filter(|_| context.strong_count() > 0)?;
        let sent = on_own_list(host, inside, |list| {
            let _held = told.lock();
            let began = Instant::now();
            let made = make_feature(ngx, list.as_raw(), order);
            took.set(began.elapsed());
            made
        });
        let sent = if in_a_row() { sent } else { sent.and_then(Sent::settled) };
        sent.and_then(Sent::given).unwrap_or_else(|why| not_ahead(order.kind, &why))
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
                drop(ended(reconstruction));
                tracing::info!("DLSS: Ray Reconstruction is off; it was made once for the driver to compile it now and not in play");
            }
        }
        Then::Small => {
            let Some(small) = one(small) else { return made };
            drop(ended(small));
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

pub(super) fn there_within(ctx: &Context, patience: Duration, unseen: bool) -> Option<ngx_lock::Passing<'static>> {
    if !unseen {
        start::settle();
    }
    if !ctx.ahead.ends_within_from(start::over_at(), patience) {
        return None;
    }
    ngx_lock::passes_within(patience)
}

pub(super) fn goes(ctx: &Context, desc: *const u8) -> Option<Through> {
    let unseen = first_picture::goes_on_unseen();
    let patience = if unseen { Duration::ZERO } else { patience() };
    let show = |maker: &str| recovery::enabled() && ctx.recovery.meanwhile(desc, maker, !unseen);
    let with = Through { _passing: None };
    if let Some(xess) = &ctx.xess {
        return (!xess.goes_on_without(patience, || show("Intel"))).then_some(with);
    }
    if !used() || !ctx.by_dlss() {
        return Some(with);
    }
    if let Some(passing) = there_within(ctx, patience, unseen) {
        return Some(Through { _passing: Some(passing) });
    }
    if !show("NVIDIA") {
        return Some(with);
    }
    ctx.ahead.went_on_without();
    None
}

fn not_ahead<T>(kind: Kind, why: &str) -> Option<T> {
    tracing::warn!(kind = kind.name(), "DLSS: a feature is not made ahead: {why}");
    None
}

fn ended(sent: Sent<Feature>) -> Option<Feature> {
    let kind = sent.made.kind;
    sent.settled().map_or_else(|why| not_ahead(kind, &why), |sent| Some(sent.made))
}

struct Sent<T> {
    made: T,
    own: Option<(ID3D12CommandAllocator, ID3D12GraphicsCommandList, ID3D12Fence)>,
    inside: Option<ngx_lock::Inside<'static>>,
}

impl<T> Sent<T> {
    fn settled(mut self) -> Result<Self, String> {
        let began = Instant::now();
        while let Some((.., fence)) = &self.own
            && unsafe { fence.GetCompletedValue() } < 1
        {
            if began.elapsed() >= CARD_WAIT {
                self.inside = None;
                std::mem::forget(self);
                return Err(format!("its list did not end on the card in {CARD_WAIT:?}"));
            }
            std::thread::sleep(LOOKS_EVERY);
        }
        (self.own, self.inside) = (None, None);
        Ok(self)
    }
}

impl<T> Sent<Option<T>> {
    fn given(self) -> Result<Option<Sent<T>>, String> {
        let Self { made, own, inside } = self;
        match made {
            Some(made) => Ok(Some(Sent { made, own, inside })),
            None => Sent { made: (), own, inside }.settled().map(|_| None),
        }
    }
}

fn on_own_list<T>(
    host: &Host,
    inside: ngx_lock::Inside<'static>,
    make: impl FnOnce(&ID3D12GraphicsCommandList) -> T,
) -> Result<Sent<T>, String> {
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
    if let Err(e) = host.run_own(list, fence, 1) {
        std::mem::forget((own, made));
        return Err(format!("its list did not run ({e})"));
    }
    Ok(Sent { made, own: Some(own), inside: Some(inside) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn the_next_part_is_made_before_the_card_has_run_the_list_of_the_one_before() {
        if !is_the_child() {
            let name = "the_next_part_is_made_before_the_card_has_run_the_list_of_the_one_before";
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let held: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        assert!(host.wait_for_memory(&held, 1));
        let sent = |made| on_own_list(host, ngx_lock::enter().expect("NGX is open"), |_| made).expect("a list");
        let (first, second, refused) = (sent(Some(1)), sent(Some(2)), sent(None));
        let done = |sent: &Sent<Option<i32>>| unsafe { sent.own.as_ref().expect("its list").2.GetCompletedValue() };
        assert_eq!([&first, &second, &refused].map(done), [0; 3], "the card runs none of them yet");
        let [first, second] = [first, second].map(|sent| sent.given().expect("no wait").expect("made"));
        assert!(first.own.is_some() && second.inside.is_some(), "kept as long as the card may read them");
        unsafe { held.Signal(1) }.expect("a signal");
        assert!(refused.given().expect("its list ends").is_none());
        let made = [first, second].map(|sent| sent.settled().expect("its list ends"));
        assert!(made.iter().all(|sent| sent.own.is_none() && sent.inside.is_none()));
        assert_eq!(made.map(|sent| sent.made), [1, 2]);
    }

    #[test]
    fn what_is_begun_at_the_reset_goes_to_the_context_that_asks_the_same() {
        let quality = Asked { flags: FFX_HDR, render: [1712, 960], output: [2560, 1440] };
        let early = Early(Mutex::new(None));
        let begun = |asked: Asked| {
            let ahead = Ahead::of("DLSS");
            ahead.begin(|_| vec![7]);
            early.replaced(Some((asked, ahead))).is_some()
        };
        assert!(early.claimed(quality).is_none(), "nothing was begun");
        assert!(!begun(quality));
        assert_eq!(early.claimed(quality).expect("begun for it").take(), [7]);
        assert!(early.claimed(quality).is_none(), "taken once");
        for other in [
            Asked { flags: 0, ..quality },
            Asked { render: [848, 480], ..quality },
            Asked { output: [3840, 2160], ..quality },
        ] {
            assert!(!begun(other));
            assert!(early.claimed(quality).is_none(), "{other:?}");
            assert!(early.claimed(other).is_none(), "let go of since");
        }
        assert!(!begun(quality) && begun(quality), "the next reset puts its own in the place");
    }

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
