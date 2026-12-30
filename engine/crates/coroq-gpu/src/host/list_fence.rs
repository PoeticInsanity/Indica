// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-only

mod bytes;
mod ledger;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use super::compute_queue::work;
use super::lists::HostList;

pub(crate) struct Kept(Box<dyn std::any::Any>, u64, &'static str);

unsafe impl Send for Kept {}

impl Kept {
    pub(super) fn into_inner(self) -> (Box<dyn std::any::Any>, &'static str) {
        (self.0, self.2)
    }

    pub(super) fn since(&self) -> u64 {
        self.1
    }
}

#[derive(Default)]
pub(crate) struct FenceNumber(AtomicU64);

#[cfg(test)]
impl FenceNumber {
    pub(crate) fn given_up_for_test(&self) {
        self.0.store(u64::MAX, Ordering::Release);
    }
}

impl Drop for FenceNumber {
    fn drop(&mut self) {
        let old = self.0.swap(0, Ordering::AcqRel);
        LIST_FENCE.lists.closed(old);
    }
}

pub(super) fn held_bytes(object: &dyn std::any::Any) -> u64 {
    bytes::held_bytes(object)
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_LIST_FENCE").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "list fence: what is retired while title lists are open and not yet submitted {} (COROQ_LIST_FENCE=0: only the \
             submissions already started are waited for)",
            if on { "waits until the submission that carries the last of those lists" } else { "is let go as before" }
        );
        on
    })
}

static LIST_FENCE: ListFence = ListFence::new();

struct ListFence {
    lists: ledger::Lists,
    waiting: Mutex<ledger::Waiting<Kept>>,
    waiting_n: AtomicU64,
    given_up: AtomicU64,
    given_up_sent: AtomicU64,
    waiting_bytes: AtomicU64,
    given_up_early: AtomicU64,
    given_up_early_sent: AtomicU64,
    early_tokens: Mutex<Vec<u64>>,
    late_skipped: AtomicU64,
}

const EARLY_TOKENS_KEPT: usize = 4096;

impl ListFence {
    const fn new() -> Self {
        Self {
            lists: ledger::Lists::new(),
            waiting: Mutex::new(ledger::Waiting::new()),
            waiting_n: AtomicU64::new(0),
            given_up: AtomicU64::new(0),
            given_up_sent: AtomicU64::new(0),
            waiting_bytes: AtomicU64::new(0),
            given_up_early: AtomicU64::new(0),
            given_up_early_sent: AtomicU64::new(0),
            early_tokens: Mutex::new(Vec::new()),
            late_skipped: AtomicU64::new(0),
        }
    }

    fn with_waiting<R>(&self, f: impl FnOnce(&mut ledger::Waiting<Kept>) -> R) -> R {
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        let r = f(&mut waiting);
        self.waiting_n.store(waiting.counts()[0], Ordering::Release);
        self.waiting_bytes.store(waiting.bytes(), Ordering::Release);
        r
    }

    fn closed_sent(&self, token: u64) {
        if !self.lists.closed(token) {
            self.given_up_sent.fetch_add(1, Ordering::Relaxed);
            let mut early = self.early_tokens.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(at) = early.iter().position(|&t| t == token) {
                early.swap_remove(at);
                self.given_up_early_sent.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn any_out(&self) -> bool {
        self.lists.out() != 0
    }

    fn any_waiting(&self) -> bool {
        self.waiting_n.load(Ordering::Acquire) != 0
    }

    fn counts(&self) -> [u64; 4] {
        let [waiting, held, long] = self.with_waiting(|w| w.counts());
        [self.lists.out(), waiting, held, long]
    }
}

pub(super) fn take<T: 'static>(object: T) -> Result<(), T> {
    if !LIST_FENCE.any_out() {
        return Err(object);
    }
    let bytes = bytes::held_bytes(&object as &dyn std::any::Any);
    let kept = Kept(Box::new(object), super::now_ms(), std::any::type_name::<T>());
    match LIST_FENCE.with_waiting(|waiting| waiting.hold(&LIST_FENCE.lists, kept, bytes)) {
        None => Ok(()),
        Some(Kept(back, ..)) => match back.downcast::<T>() {
            Ok(object) => Err(*object),
            Err(other) => {
                std::mem::forget(other);
                Ok(())
            }
        },
    }
}

pub(crate) fn title_lists_open() -> u64 {
    LIST_FENCE.lists.out()
}

pub(crate) fn title_list_opened(list: &HostList, part: bool) {
    if !on() {
        return;
    }
    let opening = if part { ledger::Opening::Part } else { ledger::Opening::Recording };
    let number = LIST_FENCE.lists.opened(ledger::this_opener(), opening, super::submit::started());
    let old = list.fence_number().0.swap(number, Ordering::AcqRel);
    LIST_FENCE.lists.closed(old);
}

pub(crate) fn title_list_discarded(list: &HostList) {
    let old = list.fence_number().0.swap(0, Ordering::AcqRel);
    LIST_FENCE.lists.closed(old);
}

pub(crate) fn title_list_closed_empty(list: &HostList) {
    let work = list.list.work_bits();
    if (work == 0 || work == work::MARKS && marks_hold_nothing()) && list.untouched() {
        title_list_discarded(list);
    }
}

fn marks_hold_nothing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_LIST_FENCE_MARKS").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "list fence: a title list closed with nothing in it but the layer's own marks (GPU markers, times) {} \
             (COROQ_LIST_FENCE_MARKS)",
            if on { "holds nothing back" } else { "holds back what is retired after it, until it is opened again or sent" }
        );
        on
    })
}

fn late_skip_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = late_skip_on_for(std::env::var("COROQ_LIST_FENCE_LATE_SKIP").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "list fence: a title list given up and then submitted after all is {} (COROQ_LIST_FENCE_LATE_SKIP=0 sends it)",
            if on { "dropped from its submission, never sent to the card" } else { "sent, only counted" }
        );
        on
    })
}

fn late_skip_on_for(raw: Option<&str>) -> bool {
    raw.map(str::trim) != Some("0")
}

pub(crate) fn title_lists_claim<'a>(parts: impl Iterator<Item = &'a HostList> + Clone) -> bool {
    if !on() || !late_skip_on() {
        return true;
    }
    claim_in(&LIST_FENCE, parts.map(|p| &p.fence_number().0))
}

fn claim_in<'a>(fence: &ListFence, numbers: impl Iterator<Item = &'a AtomicU64> + Clone) -> bool {
    let given_up = numbers.clone().find(|n| !fence.lists.pin(n.load(Ordering::Acquire)));
    let Some(given_up) = given_up else {
        return true;
    };
    let token = given_up.load(Ordering::Acquire);
    numbers.for_each(|n| {
        let old = n.swap(0, Ordering::AcqRel);
        fence.lists.closed(old);
    });
    let n = fence.late_skipped.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 16 || n.is_power_of_two() {
        tracing::error!(
            target: "coroq_gpu::host",
            list = token,
            skipped = n,
            "list fence: the title submitted list {token} after it had been given up as abandoned; what it names may \
             already be freed, so it is dropped from the submission and never sent to the card. Skipped so far: {n} \
             (COROQ_LIST_FENCE_LATE_SKIP=0 sends it anyway; COROQ_LIST_FENCE_EARLY=0 turns the early give-up off)"
        );
    }
    false
}

pub(super) fn submitted(runs: &[&HostList], this: u64) {
    let mut numbers = runs.iter().map(|r| r.fence_number().0.swap(0, Ordering::AcqRel)).filter(|&n| n != 0);
    let (due, long) = close_in(&LIST_FENCE, &mut numbers, this);
    if let Some((list, submissions, waiting)) = long {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            tracing::info!(
                target: "coroq_gpu::host",
                list,
                submissions,
                waiting,
                "list fence: title list {list} has been open, unsubmitted, for {submissions} submissions; what was retired \
                 since keeps waiting for it (said once; the count is in the removal report)"
            );
        }
    }
    if LIST_FENCE.given_up_sent.load(Ordering::Relaxed) != 0 {
        static SAID_SENT: AtomicBool = AtomicBool::new(false);
        if !SAID_SENT.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                target: "coroq_gpu::host",
                early = LIST_FENCE.given_up_early_sent.load(Ordering::Relaxed),
                "list fence: a title list given up was submitted after all; what it names may have been let go (said once)"
            );
        }
    }
    hand(this, due);
}

fn close_in(fence: &ListFence, numbers: &mut dyn Iterator<Item = u64>, this: u64) -> (Vec<Kept>, Option<(u64, u64, u64)>) {
    numbers.for_each(|n| fence.closed_sent(n));
    if !fence.any_waiting() {
        return (Vec::new(), None);
    }
    fence.with_waiting(|waiting| {
        if waiting.is_empty() {
            return (Vec::new(), None);
        }
        let oldest = fence.lists.oldest();
        let mut due = Vec::new();
        waiting.due_at_most(oldest, &mut due, release_batch());
        let long = waiting.long_open(oldest, this).map(|(list, age)| (list, age, waiting.counts()[0]));
        (due, long)
    })
}

type Routing = Mutex<Vec<(u64, Vec<Kept>)>>;
static ROUTING: Routing = Mutex::new(Vec::new());
static ROUTING_N: AtomicU64 = AtomicU64::new(0);
static ROUTER: OnceLock<Option<std::thread::Thread>> = OnceLock::new();
static ROUTER_GONE: AtomicBool = AtomicBool::new(false);

fn hand(this: u64, due: Vec<Kept>) {
    let router = ROUTER.get_or_init(|| {
        if !on() {
            return None;
        }
        std::thread::Builder::new()
            .name("coroq-list-fence".into())
            .spawn(router)
            .map_err(|error| {
                tracing::warn!(target: "coroq_gpu::host", %error, "list fence: no router thread; the submitting thread queues what it lets go")
            })
            .ok()
            .map(|thread| thread.thread().clone())
    });
    if due.is_empty() {
        return;
    }
    ROUTING_N.fetch_add(due.len() as u64, Ordering::Relaxed);
    ROUTING.lock().unwrap_or_else(|e| e.into_inner()).push((this, due));
    match router {
        Some(router) if !ROUTER_GONE.load(Ordering::Acquire) => router.unpark(),
        _ => route_now(&mut Vec::new()),
    }
}

fn route_now(batch: &mut Vec<(u64, Vec<Kept>)>) {
    std::mem::swap(batch, &mut *ROUTING.lock().unwrap_or_else(|e| e.into_inner()));
    for i in 0..batch.len() {
        let (this, due) = (batch[i].0, std::mem::take(&mut batch[i].1));
        let n = due.len() as u64;
        super::objects::queue_behind(this, due);
        ROUTING_N.fetch_sub(n, Ordering::Relaxed);
    }
    batch.clear();
}

const SAY_MS: u64 = 5_000;

fn router() {
    struct Unwound(Vec<(u64, Vec<Kept>)>);
    impl Drop for Unwound {
        fn drop(&mut self) {
            if std::thread::panicking() {
                ROUTER_GONE.store(true, Ordering::Release);
                std::mem::forget(std::mem::take(&mut self.0));
            }
        }
    }
    let mut batch = Unwound(Vec::new());
    loop {
        std::thread::park_timeout(std::time::Duration::from_millis(SAY_MS));
        route_now(&mut batch.0);
        give_up();
        say();
    }
}

fn pressure_level() -> u32 {
    crate::memory::card_budget::trim::tier() as u32
}

fn give_up_after() -> u64 {
    static AFTER: OnceLock<u64> = OnceLock::new();
    *AFTER.get_or_init(|| {
        let after = std::env::var("COROQ_LIST_FENCE_GIVE_UP")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(ledger::GIVE_UP_SUBMISSIONS);
        tracing::info!(
            target: "coroq_gpu::host",
            after,
            pressure = ledger::GIVE_UP_PRESSURE,
            "list fence: a title list kept open and unsent for more than {after} submissions, with objects waiting for it and \
             the card's memory pressure at level {} or more, is given up (COROQ_LIST_FENCE_GIVE_UP; 0 = never)",
            ledger::GIVE_UP_PRESSURE
        );
        after
    })
}

fn give_up() {
    if !LIST_FENCE.any_waiting() {
        return;
    }
    let (started, pressure) = (super::submit::started(), pressure_level());
    let early = early();
    if early.after != 0 {
        give_up_early_in(&LIST_FENCE, started, pressure, early);
    }
    let after = give_up_after();
    if after != 0 {
        give_up_in(&LIST_FENCE, started, pressure, after);
    }
}

fn release_batch() -> usize {
    static BATCH: OnceLock<usize> = OnceLock::new();
    *BATCH.get_or_init(|| {
        let batch = parse_release_batch(std::env::var("COROQ_LIST_FENCE_RELEASE_BATCH").ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            batch,
            "list fence: what is due is let go at most {batch} objects per submission (0: all at once), the rest at the next \
             submissions (COROQ_LIST_FENCE_RELEASE_BATCH)"
        );
        batch
    })
}

fn parse_release_batch(raw: Option<&str>) -> usize {
    raw.map(str::trim).and_then(|v| v.parse::<usize>().ok()).unwrap_or(ledger::RELEASE_BATCH)
}

fn parse_early_stale(raw: Option<&str>, default: u64) -> u64 {
    raw.map(str::trim).and_then(|v| v.parse::<u64>().ok()).unwrap_or(default)
}

fn early() -> ledger::Early {
    static EARLY: OnceLock<ledger::Early> = OnceLock::new();
    *EARLY.get_or_init(|| {
        let early = parse_early(
            std::env::var("COROQ_LIST_FENCE_EARLY").ok().as_deref(),
            std::env::var("COROQ_LIST_FENCE_ALARM_MB").ok().as_deref(),
            std::env::var("COROQ_LIST_FENCE_EARLY_PRESSURE").ok().as_deref(),
        );
        let early = ledger::Early {
            stale: parse_early_stale(std::env::var("COROQ_LIST_FENCE_EARLY_STALE").ok().as_deref(), early.stale),
            deep: parse_early_stale(std::env::var("COROQ_LIST_FENCE_EARLY_DEEP").ok().as_deref(), early.deep),
            ..early
        };
        if early.after == 0 {
            tracing::info!(
                target: "coroq_gpu::host",
                "list fence: the early path is off (COROQ_LIST_FENCE_EARLY=0): only the last resort gives a list up"
            );
        } else {
            let alarm = if early.alarm_bytes == u64::MAX { "off".to_owned() } else { format!("{} MB", early.alarm_bytes >> 20) };
            tracing::info!(
                target: "coroq_gpu::host",
                after = early.after,
                moved_on = early.moved_on,
                stale = early.stale,
                pressure = early.pressure,
                deep = early.deep,
                alarm = %alarm,
                "list fence: early path on - a title list out for more than {} submissions whose own recording thread has \
                 started {} recordings since (or out for more than {} submissions), with objects waiting for it and not \
                 claimed by a submission, is given up once the card's memory pressure is at level {} (bytes alarm {alarm}), \
                 or at any pressure once its thread has started {} recordings since (0: never); a given-up list submitted \
                 later is dropped, never sent (COROQ_LIST_FENCE_EARLY=0 off, COROQ_LIST_FENCE_EARLY_PRESSURE, \
                 COROQ_LIST_FENCE_EARLY_STALE, COROQ_LIST_FENCE_EARLY_DEEP, COROQ_LIST_FENCE_ALARM_MB)",
                early.after,
                early.moved_on,
                early.stale,
                early.pressure,
                early.deep,
            );
        }
        early
    })
}

fn parse_early(raw: Option<&str>, alarm_mb: Option<&str>, pressure: Option<&str>) -> ledger::Early {
    let mut early = ledger::Early::DEFAULT;
    match raw.map(str::trim).and_then(|v| v.parse::<u64>().ok()) {
        Some(0) => early.after = 0,
        Some(n) if n > 1 => early.after = n,
        _ => {}
    }
    if let Some(mb) = alarm_mb.map(str::trim).and_then(|v| v.parse::<u64>().ok()).filter(|&mb| mb >= 64) {
        early.alarm_bytes = mb << 20;
    }
    if let Some(level) = pressure.map(str::trim).and_then(|v| v.parse::<u32>().ok()).filter(|l| (1..=4).contains(l)) {
        early.pressure = level;
    }
    early
}

fn give_up_early_in(fence: &ListFence, started: u64, pressure: u32, early: ledger::Early) -> u64 {
    let mut gave = 0;
    let mut first = None;
    loop {
        let oldest = fence.lists.oldest();
        let bytes = fence.waiting_bytes.load(Ordering::Acquire);
        let Some(token) = ledger::give_up_early(oldest, started, fence.any_waiting(), bytes, pressure, early) else {
            break;
        };
        if !fence.lists.give_up_close(token) {
            continue;
        }
        {
            let mut tokens = fence.early_tokens.lock().unwrap_or_else(|e| e.into_inner());
            if tokens.len() < EARLY_TOKENS_KEPT {
                tokens.push(token);
            }
        }
        gave += 1;
        first = first.or(oldest.map(|o| (o, bytes >> 20)));
        crate::diag::hitch::once(crate::diag::hitch::Activity::ListGiveUps);
        if gave >= ledger::SHARDS as u64 * 64 {
            break;
        }
    }
    if let Some((first, waiting_mb)) = first
        && fence.given_up_early.fetch_add(gave, Ordering::Relaxed) < 8
    {
        let (list, age, moved_on) = (first.token(), first.age(started), first.moved_on());
        tracing::info!(
            target: "coroq_gpu::host",
            lists = gave,
            list,
            age,
            moved_on,
            pressure,
            waiting = fence.waiting_n.load(Ordering::Acquire),
            waiting_mb,
            "list fence: {gave} title lists look abandoned, the oldest, {list}, open, unsent, for {age} submissions while its \
             thread opened {moved_on} lists since; {waiting_mb} MB waiting for them, card memory pressure {pressure}: given up \
             early, what waited only for them goes (COROQ_LIST_FENCE_EARLY=0 turns this off; said until 8 were)"
        );
    }
    gave
}

fn give_up_in(fence: &ListFence, started: u64, pressure: u32, after: u64) -> u64 {
    let mut gave = 0;
    while let Some(token) = ledger::give_up(fence.lists.oldest(), started, fence.any_waiting(), pressure, after) {
        if !fence.lists.give_up_close(token) {
            continue;
        }
        gave += 1;
        crate::diag::hitch::once(crate::diag::hitch::Activity::ListGiveUps);
        let n = fence.given_up.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 {
            tracing::warn!(
                target: "coroq_gpu::host",
                list = token,
                pressure,
                waiting = fence.waiting_n.load(Ordering::Acquire),
                "list fence: title list {token} has been open, unsent, for more than {after} submissions with the card's memory \
                 pressure at level {pressure}: given up, what waited only for it goes (the last resort, \
                 COROQ_LIST_FENCE_GIVE_UP; said for the first 8)"
            );
        }
    }
    gave
}

fn say() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = super::now_ms();
    let last = LAST.load(Ordering::Relaxed);
    if now < last.saturating_add(SAY_MS) || LAST.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    let [out, waiting, ..] = LIST_FENCE.counts();
    let routing = ROUTING_N.load(Ordering::Relaxed);
    let oldest = LIST_FENCE.lists.oldest();
    let oldest_token = oldest.map_or(0, |o| o.token());
    let oldest_age = oldest.map_or(0, |o| o.age(super::submit::started()));
    let given_up = LIST_FENCE.given_up.load(Ordering::Relaxed);
    let given_up_early = LIST_FENCE.given_up_early.load(Ordering::Relaxed);
    let waiting_mb = LIST_FENCE.waiting_bytes.load(Ordering::Acquire) >> 20;
    tracing::debug!(
        target: "coroq_gpu::host",
        lists_out = out,
        waiting,
        waiting_mb,
        given_up_early,
        routing,
        pressure = pressure_level(),
        oldest = oldest_token,
        oldest_age,
        given_up,
        "list fence: {out} title lists out (the oldest, {oldest_token}, out for {oldest_age} submissions), {waiting} objects \
         waiting for them (~{waiting_mb} MB), {routing} on their way to the retired queue; card memory pressure level {}; \
         lists given up {given_up}, early {given_up_early}",
        pressure_level(),
    );
}

pub(super) fn append_to(text: &mut String) {
    use std::fmt::Write;
    if !on() {
        return;
    }
    let [out, waiting, held, long] = match LIST_FENCE.waiting.try_lock() {
        Ok(w) => {
            let [waiting, held, long] = w.counts();
            [LIST_FENCE.lists.out(), waiting, held, long]
        }
        Err(_) => [LIST_FENCE.lists.out(), LIST_FENCE.waiting_n.load(Ordering::Relaxed), 0, 0],
    };
    let _ = write!(
        text,
        "; list fence: {out} title lists out, {waiting} objects waiting for them (~{} MB, {held} held since the start, {} on \
         their way), lists found open for long {long}, given up {} (early {}), given up and sent after all {}, dropped from \
         their submission {}",
        LIST_FENCE.waiting_bytes.load(Ordering::Relaxed) >> 20,
        ROUTING_N.load(Ordering::Relaxed),
        LIST_FENCE.given_up.load(Ordering::Relaxed),
        LIST_FENCE.given_up_early.load(Ordering::Relaxed),
        LIST_FENCE.given_up_sent.load(Ordering::Relaxed),
        LIST_FENCE.late_skipped.load(Ordering::Relaxed),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_parse_the_early_path_switches() {
        assert_eq!(parse_early(None, None, None), ledger::Early::DEFAULT);
        assert_eq!(parse_early(Some("0"), None, None).after, 0);
        assert_eq!(parse_early(Some("1"), None, None).after, ledger::EARLY_SUBMISSIONS);
        assert_eq!(parse_early(Some("900"), None, None).after, 900);
        assert_eq!(parse_early(None, Some("32"), None).alarm_bytes, u64::MAX);
        assert_eq!(parse_early(None, Some("512"), None).alarm_bytes, 512 << 20);
        assert_eq!(parse_early(None, None, Some("5")).pressure, ledger::EARLY_PRESSURE);
        assert_eq!(parse_early(None, None, Some("3")).pressure, 3);
        assert_eq!(parse_release_batch(None), ledger::RELEASE_BATCH);
        assert_eq!(parse_release_batch(Some(" 0 ")), 0);
        assert_eq!(parse_early_stale(Some("x"), 7), 7);
        assert!(late_skip_on_for(None) && late_skip_on_for(Some("1")) && !late_skip_on_for(Some(" 0")));
    }

    #[test]
    fn should_drop_every_part_of_a_given_up_list_from_its_submission() {
        let fence = ListFence::new();
        let opener = ledger::this_opener();
        let first = fence.lists.opened(opener, ledger::Opening::Recording, 0);
        let second = fence.lists.opened(opener, ledger::Opening::Part, 0);
        let numbers = [AtomicU64::new(first), AtomicU64::new(second)];
        assert!(claim_in(&fence, numbers.iter()), "both out: claimed");
        assert!(!fence.lists.give_up_close(first), "claimed: never given up");
        fence.lists.closed(first);
        fence.lists.closed(second);
        let kept = fence.lists.opened(opener, ledger::Opening::Recording, 0);
        let gone = fence.lists.opened(opener, ledger::Opening::Part, 0);
        assert!(fence.lists.give_up_close(gone));
        let numbers = [AtomicU64::new(kept), AtomicU64::new(gone)];
        assert!(!claim_in(&fence, numbers.iter()), "a part given up: dropped");
        assert!(numbers.iter().all(|n| n.load(Ordering::Relaxed) == 0));
        assert_eq!(fence.lists.out(), 0);
        assert_eq!(fence.late_skipped.load(Ordering::Relaxed), 1);
    }
}
