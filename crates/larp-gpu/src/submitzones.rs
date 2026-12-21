//! The submit path's zones in the profiler (builds that are its client,
//! `larp_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".

use std::cell::RefCell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use larp_tracy::Zone;

/// A place or stage that has a zone.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
    /// Opt-in LARP_SLOW_SUBMIT_MS timing for the submission on this thread.
    static SLOW: RefCell<Option<SlowTrace>> = const { RefCell::new(None) };
}

const PLACE_COUNT: usize = 26;

fn place_index(place: Place) -> usize {
    place as usize
}


/// Parses LARP_SLOW_SUBMIT_MS: unset/empty/off/0 disables; positive whole ms logs slow submissions.
fn parse_threshold(raw: Option<&str>) -> Option<Duration> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("off") {
        return None;
    }
    match raw.parse::<u64>() {
        Ok(0) => None,
        Ok(ms) => Some(Duration::from_millis(ms)),
        Err(_) => None,
    }
}

fn slow_threshold() -> Option<Duration> {
    static LIMIT: OnceLock<Option<Duration>> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let raw = std::env::var("LARP_SLOW_SUBMIT_MS").ok();
        let parsed = parse_threshold(raw.as_deref());
        if raw.as_deref().is_some_and(|v| {
            let v = v.trim();
            !v.is_empty() && !v.eq_ignore_ascii_case("off") && v.parse::<u64>().is_err()
        }) {
            tracing::warn!("ignoring LARP_SLOW_SUBMIT_MS={raw:?}: expected whole milliseconds, 0, or off");
        }
        parsed
    })
}

struct SlowTrace {
    started: Instant,
    at: Instant,
    place: Place,
    spent: [Duration; PLACE_COUNT],
}

impl SlowTrace {
    fn new(now: Instant) -> Self {
        Self { started: now, at: now, place: Place::Lock, spent: [Duration::ZERO; PLACE_COUNT] }
    }

    fn to(&mut self, place: Place, now: Instant) {
        self.spent[place_index(self.place)] += now.saturating_duration_since(self.at);
        self.at = now;
        self.place = place;
    }

    fn finish(&mut self, now: Instant) -> Duration {
        self.to(self.place, now);
        now.saturating_duration_since(self.started)
    }

    fn breakdown(&self) -> String {
        let mut parts: Vec<(usize, Duration)> = self.spent.iter().copied().enumerate()
            .filter(|(_, d)| *d >= Duration::from_micros(100)).collect();
        parts.sort_by_key(|(_, d)| std::cmp::Reverse(*d));
        parts.into_iter().map(|(i, d)| {
            // Recover the Place name from the enum discriminant via the known table order.
            format!("{}={:.1}ms", PLACE_NAMES[i], d.as_secs_f64() * 1000.0)
        }).collect::<Vec<_>>().join(",")
    }
}

const PLACE_NAMES: [&str; PLACE_COUNT] = [
    "lock", "plan", "blocked", "sweep", "begin", "ask_once", "steps", "preludes", "flush",
    "snapshots", "pieces_send", "texture_send", "small_send", "card_before", "execute", "after",
    "sync", "queue", "join", "most", "land", "release", "present", "signal", "wait", "frame_wait",
];

fn of(place: Place) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    slow: bool,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None, slow: false };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, slow: false }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    let slow = slow_threshold().is_some();
    if slow {
        SLOW.with(|s| *s.borrow_mut() = Some(SlowTrace::new(Instant::now())));
    }
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None, slow };
    }
    let zone = larp_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, slow }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.slow {
            let trace = SLOW.with(|s| s.borrow_mut().take());
            if let (Some(mut trace), Some(limit)) = (trace, slow_threshold()) {
                let total = trace.finish(Instant::now());
                if total >= limit {
                    let stages = trace.breakdown();
                    tracing::info!(
                        total_ms = total.as_secs_f64() * 1000.0,
                        "slow submission: {}",
                        if stages.is_empty() { "no stage above 0.1 ms" } else { stages.as_str() }
                    );
                }
            }
        }
        if !larp_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    SLOW.with(|s| {
        if let Some(trace) = s.borrow_mut().as_mut() {
            trace.to(place, Instant::now());
        }
    });
    if !larp_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_submit_threshold_parses_strictly_and_defaults_off() {
        assert_eq!(parse_threshold(None), None);
        assert_eq!(parse_threshold(Some("")), None);
        assert_eq!(parse_threshold(Some(" off ")), None);
        assert_eq!(parse_threshold(Some("0")), None);
        assert_eq!(parse_threshold(Some("12")), Some(Duration::from_millis(12)));
        assert_eq!(parse_threshold(Some("bad")), None);
    }

    #[test]
    fn slow_submit_stage_names_follow_place_discriminants() {
        assert_eq!(PLACE_NAMES[place_index(Place::Lock)], "lock");
        assert_eq!(PLACE_NAMES[place_index(Place::Execute)], "execute");
        assert_eq!(PLACE_NAMES[place_index(Place::Sync)], "sync");
        assert_eq!(PLACE_NAMES[place_index(Place::FrameWait)], "frame_wait");
    }

    #[test]
    fn slow_submit_breakdown_accumulates_stages() {
        let start = Instant::now();
        let mut trace = SlowTrace::new(start);
        trace.to(Place::Plan, start + Duration::from_millis(2));
        trace.to(Place::Execute, start + Duration::from_millis(5));
        let total = trace.finish(start + Duration::from_millis(9));
        assert_eq!(total, Duration::from_millis(9));
        let text = trace.breakdown();
        assert!(text.contains("lock=2.0ms"), "{text}");
        assert!(text.contains("plan=3.0ms"), "{text}");
        assert!(text.contains("execute=4.0ms"), "{text}");
    }
}
