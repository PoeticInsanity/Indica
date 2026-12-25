// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use super::room::{self, Room};

const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOK_WHILE_HELD: Duration = Duration::from_millis(100);
const LOW_LEAST_MB: u64 = 5120;
const STEP_MB: u64 = 4096;
const STEP_LEAST_MB: u64 = 1024;
const FOR_OTHERS_MB: u64 = 4096;
const WINDOWS_KEEPS_PERCENT: u64 = 80;
const AFTER_REFUSAL: Duration = Duration::from_secs(2);
const AFTER_SHRINK: Duration = Duration::from_secs(5);
const WAIT_MOST: Duration = Duration::from_secs(16 * 60);
const WHILE_STUCK: Duration = Duration::from_secs(60);
const SOON: Duration = Duration::from_secs(10);
const DOUBLED_MOST: u32 = 9;
const HALVED_MOST: u32 = 4;
const START_LEAST_MB: u64 = 16 * 1024;
const START_MOST_MB: u64 = 28 * 1024;
const START_TRIES: u32 = 3;
const PART_MB: u64 = 1024;
const ASIDE_FOR: Duration = Duration::from_millis(20);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("COROQ_PAGE_FILE_AHEAD").ok();
        let simulated = crate::platform::ram::emulated().is_some();
        let on = on_for(asked.as_deref(), simulated);
        tracing::info!(
            on,
            simulated,
            "page file: Windows {} (COROQ_PAGE_FILE_AHEAD=0: never asked; never on a simulated PC)",
            if on {
                "is asked for a larger one before the commit left runs low, as far as it may grow"
            } else {
                "makes it larger only once the commit left is used up"
            }
        );
        on
    })
}

fn on_for(asked: Option<&str>, simulated: bool) -> bool {
    !simulated && asked.is_none_or(|v| v.trim() != "0")
}

fn aside_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PAGE_FILE_ASIDE").ok().is_none_or(|v| v.trim() != "0"))
}

fn keep_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_PAGE_FILE_KEEP").ok().is_none_or(|v| v.trim() != "0"))
}

fn aside_mb_for(on: bool, margin_mb: u64) -> u64 {
    if on { (margin_mb + PART_MB) / (2 * PART_MB) * PART_MB } else { 0 }
}

fn start_mb_for(asked: Option<&str>, ram_mb: u64) -> u64 {
    asked.and_then(|v| v.trim().parse().ok()).unwrap_or(ram_mb.clamp(START_LEAST_MB, START_MOST_MB))
}

fn kept_mb(room: &Room) -> u64 {
    room.committed_mb * (100 - WINDOWS_KEEPS_PERCENT) / WINDOWS_KEEPS_PERCENT
}

fn low_mb(room: &Room) -> u64 {
    let saving = room::saving_mb(room.limit_mb);
    (saving + saving / 2).max(LOW_LEAST_MB).min(kept_mb(room).saturating_sub(STEP_LEAST_MB))
}

fn low(room: &Room, pc_limit_mb: u64) -> bool {
    room.limit_mb != 0 && room.limit_mb == pc_limit_mb && room.margin_mb < low_mb(room)
}

fn ask_mb(room: &Room, growth_mb: u64, setbacks: u32) -> Option<u64> {
    let goal = (low_mb(room) + STEP_MB).min(kept_mb(room));
    let step = goal.saturating_sub(room.margin_mb) >> setbacks.min(HALVED_MOST);
    let step = step.max(STEP_LEAST_MB).min(growth_mb.saturating_sub(FOR_OTHERS_MB));
    (step >= STEP_LEAST_MB).then_some(room.margin_mb + step)
}

fn holding(room: &Room, mb: u64) -> Room {
    let committed_mb = room.committed_mb + mb;
    let limit_mb = room.limit_mb.max(committed_mb);
    Room { margin_mb: limit_mb - committed_mb, committed_mb, limit_mb, ..*room }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Opening {
    ask_mb: u64,
    hold_mb: u64,
}

fn opening(room: &Room, growth_mb: u64, start_mb: u64) -> Option<Opening> {
    (1..=start_mb / PART_MB)
        .rev()
        .map(|parts| (parts * PART_MB, holding(room, parts * PART_MB)))
        .take_while(|(_, then)| then.margin_mb < low_mb(then))
        .find_map(|(hold_mb, then)| {
            let growth_mb = growth_mb.checked_sub(then.limit_mb - room.limit_mb)?;
            ask_mb(&then, growth_mb, 0).map(|mb| Opening { ask_mb: hold_mb + mb, hold_mb })
        })
}

fn fitting_mb(room: &Room, hold_mb: u64) -> u64 {
    let fits = |&mb: &u64| {
        let then = holding(room, mb);
        then.margin_mb >= low_mb(&then)
    };
    (0..=hold_mb / PART_MB).rev().map(|parts| parts * PART_MB).find(fits).unwrap_or(0)
}

fn lacking_mb(room: &Room) -> u64 {
    match low_mb(room).saturating_sub(room.margin_mb) {
        0 => 0,
        lacking => (lacking / PART_MB + 1) * PART_MB,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Nothing,
    Ask { mb: u64 },
    Stuck { growth_mb: u64 },
    TakenBack { wait: Duration },
}

#[derive(Default)]
struct Pace {
    wait: Option<(Instant, u64)>,
    grown: Option<(Instant, Room)>,
    setbacks: u32,
}

impl Pace {
    fn look(&mut self, now: Instant, room: &Room, pc_limit_mb: u64, growth_mb: impl FnOnce() -> u64) -> Look {
        let waits = self.wait.is_some_and(|(until, limit_mb)| now < until && room.limit_mb <= limit_mb);
        if waits || !low(room, pc_limit_mb) {
            return Look::Nothing;
        }
        self.wait = None;
        if let Some((at, then)) = self.grown.take() {
            let limit_lost_mb = then.limit_mb.saturating_sub(room.limit_mb);
            let left_lost_mb = then.margin_mb.saturating_sub(room.margin_mb);
            if now.duration_since(at) < SOON && 2 * limit_lost_mb > left_lost_mb {
                return Look::TakenBack { wait: self.setback(now, room.limit_mb, AFTER_SHRINK) };
            }
            self.setbacks = 0;
        }
        let growth_mb = growth_mb();
        match ask_mb(room, growth_mb, self.setbacks) {
            Some(mb) => Look::Ask { mb },
            None => {
                self.wait = Some((now + WHILE_STUCK, room.limit_mb));
                Look::Stuck { growth_mb }
            }
        }
    }

    fn grew(&mut self, now: Instant, room: Room) {
        self.grown = Some((now, room));
    }

    fn setback(&mut self, now: Instant, limit_mb: u64, wait: Duration) -> Duration {
        let wait = (wait * (1 << self.setbacks.min(DOUBLED_MOST))).min(WAIT_MOST);
        self.setbacks += 1;
        self.wait = Some((now + wait, limit_mb));
        wait
    }
}

fn pc_limit_mb() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
    let mut p = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    if unsafe { K32GetPerformanceInfo(&mut p, p.cb) } == 0 { 0 } else { (p.CommitLimit * p.PageSize) as u64 >> 20 }
}

fn section(mb: u64) -> Result<usize, i32> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, PAGE_READWRITE, SEC_COMMIT};
    let bytes = mb << 20;
    let section = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE | SEC_COMMIT,
            (bytes >> 32) as u32,
            bytes as u32,
            std::ptr::null(),
        )
    };
    if section.is_null() { Err(super::last_code()) } else { Ok(section as usize) }
}

fn close(section: usize) {
    unsafe { windows_sys::Win32::Foundation::CloseHandle(section as *mut _) };
}

fn ask(mb: u64, aside_mb: u64) -> Result<(), i32> {
    let aside_mb = hold(aside_mb);
    if aside_mb == 0 {
        return section(mb).map(close);
    }
    std::thread::scope(|threads| {
        let giving = std::thread::Builder::new().name("coroq-page-file-give".to_owned()).spawn_scoped(threads, || {
            std::thread::sleep(ASIDE_FOR);
            give(aside_mb);
        });
        if giving.is_err() {
            give(aside_mb);
            return section(mb).map(close);
        }
        section(mb - aside_mb).map(close)
    })
}

static HELD: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static HELD_MB: AtomicU64 = AtomicU64::new(0);

fn held() -> MutexGuard<'static, Vec<usize>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn held_mb() -> u64 {
    HELD_MB.load(Relaxed)
}

pub(crate) fn hold(mb: u64) -> u64 {
    let mut held = held();
    let before = held.len();
    held.extend((0..mb / PART_MB).map_while(|_| section(PART_MB).ok()));
    HELD_MB.store(held.len() as u64 * PART_MB, Relaxed);
    (held.len() - before) as u64 * PART_MB
}

pub(crate) fn give(mb: u64) {
    let mut held = held();
    let left = held.len().saturating_sub(mb.div_ceil(PART_MB) as usize);
    held.drain(left..).for_each(close);
    HELD_MB.store(left as u64 * PART_MB, Relaxed);
}

pub(super) fn let_go() -> bool {
    let held_mb = held_mb();
    if held_mb == 0 {
        return false;
    }
    give(held_mb);
    if often(COUNTS[LET_GO].fetch_add(1, Relaxed) + 1) {
        tracing::info!("page file: the {held_mb} MB held for the title given back at once, for a request refused");
    }
    true
}

fn now() -> Room {
    let room = super::caps::room_now();
    let held_mb = held_mb();
    Room {
        margin_mb: room.margin_mb.saturating_sub(held_mb),
        committed_mb: room.committed_mb + held_mb,
        ..room
    }
}

pub fn for_session() {
    start_for(true);
}

pub(super) fn start() {
    start_for(false);
}

fn start_for(session: bool) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !on() {
            return;
        }
        let made = std::thread::Builder::new().name("coroq-page-file".to_owned()).spawn(move || {
            let mut pace = Pace::default();
            if session {
                open(&mut pace);
            }
            loop {
                let keeps = keep_on() && COUNTS[GROWN].load(Relaxed) != 0;
                std::thread::sleep(if keeps || held_mb() != 0 { LOOK_WHILE_HELD } else { LOOK_EVERY });
                if held_mb() != 0 {
                    give_what_is_taken();
                }
                if held_mb() == 0 {
                    look(&mut pace);
                }
                if keeps {
                    hold_what_comes_back();
                }
            }
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "page file: no thread to ask Windows for a larger one (COROQ_PAGE_FILE_AHEAD)");
        }
    });
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const GROWN: usize = 0;
const GROWN_MB: usize = 1;
const REFUSED: usize = 2;
const LET_GO: usize = 3;

fn open(pace: &mut Pace) {
    let asked = std::env::var("COROQ_PAGE_FILE_HOLD_MB").ok();
    let known = |room: &Room| room.limit_mb != 0 && room.limit_mb == pc_limit_mb();
    for _ in 0..START_TRIES {
        let Some(room) = (0..5).map(|_| now()).find(known) else {
            return;
        };
        let start_mb = start_mb_for(asked.as_deref(), room.total_mb);
        let growth_mb = crate::pipeline::page_file_growth_mb();
        let Some(Opening { ask_mb, hold_mb }) = opening(&room, growth_mb, start_mb) else {
            tracing::info!(
                "page file: {} MB left of a commit limit of {} MB at the start, and it may grow by {growth_mb} MB: \
                 nothing is asked for the {start_mb} MB the title takes as it starts (COROQ_PAGE_FILE_HOLD_MB)",
                room.margin_mb,
                room.limit_mb
            );
            return;
        };
        ask_windows(pace, &room, ask_mb, hold_mb);
        if held_mb() != 0 {
            return;
        }
    }
}

fn give_what_is_taken() {
    let room = now();
    let lacking_mb = lacking_mb(&room);
    if lacking_mb == 0 {
        return;
    }
    give(lacking_mb);
    if held_mb() == 0 {
        static SAID: Once = Once::new();
        SAID.call_once(|| {
            tracing::info!(
                "page file: the title has taken what was held for its start: {} MB left of a commit limit of {} MB",
                now().margin_mb,
                room.limit_mb
            );
        });
    }
}

fn hold_what_comes_back() {
    let room = now();
    let mb = fitting_mb(&room, room.margin_mb);
    if mb != 0 {
        hold(mb);
    }
}

fn look(pace: &mut Pace) {
    let room = now();
    let Room { margin_mb, limit_mb, .. } = room;
    match pace.look(Instant::now(), &room, pc_limit_mb(), crate::pipeline::page_file_growth_mb) {
        Look::Nothing => {}
        Look::Ask { mb } => ask_windows(pace, &room, mb, 0),
        Look::Stuck { growth_mb } => {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::info!(
                    "page file: {margin_mb} MB left of a commit limit of {limit_mb} MB, and Windows is not asked for \
                     more: it may grow by {growth_mb} MB only (none, a fixed size, or a disk nearly full)"
                );
            });
        }
        Look::TakenBack { wait } => tracing::info!(
            "page file: Windows made it small again at once: {margin_mb} MB left of a commit limit of {limit_mb} MB; \
             asked again in {wait:?}"
        ),
    }
}

fn ask_windows(pace: &mut Pace, room: &Room, mb: u64, hold_mb: u64) {
    let Room { margin_mb, limit_mb, .. } = *room;
    let began = Instant::now();
    let aside_mb = aside_mb_for(aside_on(), margin_mb);
    let mut refused = ask(mb, aside_mb).err();
    let mut after = now();
    if aside_mb != 0 && refused.is_none() && after.limit_mb <= limit_mb {
        refused = ask(mb, 0).err();
        after = now();
    }
    let ms = began.elapsed().as_millis() as u64;
    if refused.is_some() && after.limit_mb <= limit_mb {
        std::thread::sleep(LOOK_EVERY);
        after = now();
    }
    if after.limit_mb <= limit_mb {
        let wait = match (hold_mb, refused) {
            (0, None) => pace.setback(Instant::now(), limit_mb, AFTER_SHRINK),
            (0, Some(_)) => pace.setback(Instant::now(), limit_mb, AFTER_REFUSAL),
            _ => LOOK_EVERY,
        };
        if refused.is_some() && often(COUNTS[REFUSED].fetch_add(1, Relaxed) + 1) {
            tracing::warn!(
                ms,
                code = refused,
                "page file: Windows does not make it larger: {margin_mb} MB left of a commit limit of {limit_mb} MB, \
                 {mb} MB refused; asked again in {wait:?} at the earliest, or once the limit is larger"
            );
        }
        return;
    }
    hold(fitting_mb(&after, hold_mb));
    let grew_mb = after.limit_mb - limit_mb;
    let after = now();
    pace.grew(Instant::now(), after);
    COUNTS[GROWN_MB].fetch_add(grew_mb, Relaxed);
    if often(COUNTS[GROWN].fetch_add(1, Relaxed) + 1) {
        let why = if hold_mb == 0 {
            format!("under {} MB", low_mb(room))
        } else {
            format!("and the title takes {hold_mb} MB as it starts")
        };
        tracing::info!(
            ms,
            refused = refused.is_some(),
            aside_mb,
            held_mb = held_mb(),
            "page file: {margin_mb} MB were left of a commit limit of {limit_mb} MB, {why}: Windows, asked for {mb} MB \
             given back at once, made it {grew_mb} MB larger; {} MB are left of {} MB",
            after.margin_mb,
            after.limit_mb
        );
    }
}

fn often(n: u64) -> bool {
    n <= 16 || n.is_power_of_two()
}

pub(super) fn said() -> String {
    if !on() {
        return "not asked for ahead of need (COROQ_PAGE_FILE_AHEAD)".to_owned();
    }
    let [grown, grown_mb, refused, let_go] = COUNTS.each_ref().map(|c| c.load(Relaxed));
    format!(
        "made larger {grown} times ahead of need, by {grown_mb} MB in all; refused {refused} times; {} MB held for \
         what the title takes next, given back at once {let_go} times",
        held_mb()
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::super::pcs::{CASES, Case};
    use super::*;

    const ROOMY_MB: u64 = 48 * 1024;
    const START_MB: u64 = START_LEAST_MB;

    fn room_of(limit_mb: u64, committed_mb: u64) -> Room {
        Room { margin_mb: limit_mb.saturating_sub(committed_mb), committed_mb, limit_mb, ..Room::UNKNOWN }
    }

    fn asked_of(room: &Room) -> Option<u64> {
        low(room, room.limit_mb).then(|| ask_mb(room, ROOMY_MB, 0)).flatten()
    }

    #[test]
    fn a_pc_near_its_limit_asks_and_a_healthy_one_never_does() {
        let asked = CASES.map(|Case { name, room, .. }| (name, asked_of(&room)));
        let asking: Vec<_> = asked.iter().filter_map(|&(name, mb)| mb.map(|mb| (name, mb))).collect();
        assert_eq!(
            asking,
            [
                ("16 GB, small page file nearly full", 4_250),
                ("16 GB, page file growing", 5_737),
                ("32 GB, commit nearly full", 8_187),
                ("64 GB, commit nearly full", 17_677),
                ("64 GB, page file growing", 17_677),
                ("64 GB, other programs hold most of a large limit", 27_025),
            ]
        );
        assert!(!low(&Room::UNKNOWN, 0), "a PC that tells nothing is not asked");
    }

    #[test]
    fn it_is_asked_before_the_layer_saves_and_never_for_more_than_windows_keeps() {
        for Case { name, room, .. } in &CASES {
            for committed_mb in (room.limit_mb / 2..room.limit_mb).step_by(100) {
                let room = room_of(room.limit_mb, committed_mb);
                let saving = room::margin_pressed(room.margin_mb, room.limit_mb, false);
                let Some(mb) = asked_of(&room) else {
                    assert!(!saving, "{name}: {} MB left", room.margin_mb);
                    continue;
                };
                assert!(mb > low_mb(&room) && mb - room.margin_mb >= STEP_LEAST_MB, "{name}: {mb} MB asked");
                assert!(committed_mb * 100 >= (committed_mb + mb) * WINDOWS_KEEPS_PERCENT, "{name}: {mb} MB asked");
            }
        }
    }

    #[test]
    fn a_limit_of_its_job_a_fixed_size_and_a_full_disk_ask_nothing() {
        let room = room_of(24_000, 22_949);
        assert!(low(&room, 24_000));
        assert!(!low(&room, 90_532), "the tight limit is the job's: a larger page file would not raise it");
        assert_eq!(ask_mb(&room, 0, 0), None);
        assert_eq!(ask_mb(&room, FOR_OTHERS_MB + STEP_LEAST_MB - 1, 0), None, "the last of the disk stays to others");
        assert_eq!(ask_mb(&room, FOR_OTHERS_MB + 2_000, 0), Some(1_051 + 2_000));
        assert!(!on_for(None, true) && !on_for(Some("1"), true), "never on a simulated PC");
        assert!(on_for(None, false) && on_for(Some("1"), false) && !on_for(Some(" 0 "), false));
    }

    #[test]
    fn this_process_has_the_limit_of_the_pc_unless_its_job_sets_one() {
        let room = super::super::caps::room_now;
        assert!(pc_limit_mb() > 0);
        assert!(room().job_limit_mb > 0 || (0..5).any(|_| room().limit_mb == pc_limit_mb()));
    }

    #[test]
    fn a_refusal_is_not_asked_again_at_once_and_then_for_less() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let room = room_of(90_532, 87_532);
        let mut pace = Pace::default();
        let look = |pace: &mut Pace, s| pace.look(at(s), &room, 90_532, || ROOMY_MB);
        let Look::Ask { mb } = look(&mut pace, 0) else { panic!("not asked") };
        assert_eq!(pace.setback(at(0), 90_532, AFTER_REFUSAL).as_secs(), 2);
        assert_eq!(look(&mut pace, 1), Look::Nothing);
        let Look::Ask { mb: less } = look(&mut pace, 2) else { panic!("not asked again") };
        assert_eq!(less - room.margin_mb, (mb - room.margin_mb) / 2);
        let waits: Vec<_> = (0..10).map(|n| pace.setback(at(2 + n), 90_532, AFTER_REFUSAL).as_secs()).collect();
        assert_eq!(waits, [4, 8, 16, 32, 64, 128, 256, 512, 960, 960]);
        assert_eq!(look(&mut pace, 970), Look::Nothing);
        assert!(matches!(look(&mut pace, 971), Look::Ask { .. }));
    }

    #[test]
    fn a_page_file_made_larger_after_the_refusal_ends_the_wait() {
        let start = Instant::now();
        let mut pace = Pace::default();
        pace.setback(start, 90_532, AFTER_REFUSAL);
        let soon = start + LOOK_EVERY;
        assert_eq!(pace.look(soon, &room_of(90_532, 88_000), 90_532, || ROOMY_MB), Look::Nothing);
        assert!(matches!(pace.look(soon, &room_of(92_584, 88_000), 92_584, || ROOMY_MB), Look::Ask { .. }));
    }

    #[test]
    fn a_page_file_that_cannot_grow_is_looked_at_once_a_minute() {
        let start = Instant::now();
        let room = room_of(18_400, 17_000);
        let mut pace = Pace::default();
        let mut reads = 0;
        let mut looks = Vec::new();
        for half_seconds in 0..240 {
            let now = start + LOOK_EVERY * half_seconds;
            looks.push(pace.look(now, &room, 18_400, || {
                reads += 1;
                0
            }));
        }
        assert_eq!(reads, 2);
        assert_eq!(looks.iter().filter(|&&look| look == Look::Stuck { growth_mb: 0 }).count(), 2);
        assert!(!looks.iter().any(|look| matches!(look, Look::Ask { .. })));
    }

    #[test]
    fn a_pc_without_room_for_the_start_of_a_game_is_asked_to_hold_it() {
        let at = |limit_mb, committed_mb, growth_mb, start_mb| {
            let opening = opening(&room_of(limit_mb, committed_mb), growth_mb, start_mb)?;
            Some((opening.ask_mb, opening.hold_mb))
        };
        assert_eq!(at(18_400, 8_000, ROOMY_MB, START_MB), Some((22_480, START_MB)));
        assert_eq!(at(90_532, 61_736, ROOMY_MB, START_MB), Some((34_061, START_MB)));
        assert_eq!(at(40_000, 12_000, ROOMY_MB, START_MB), None, "28 GB left are enough");
        assert_eq!(at(18_400, 8_000, 12_000, START_MB), Some((18_304, START_MB)), "4 GB of the disk stay to others");
        assert_eq!(at(18_400, 8_000, 6_000, START_MB), Some((12_304, 11 * PART_MB)));
        assert_eq!(at(18_400, 8_000, 5_000, START_MB), None);
        assert_eq!(at(18_400, 8_000, ROOMY_MB, 0), None);
        let asked = [None, Some("0"), Some(" 8192 "), Some("on")].map(|asked| start_mb_for(asked, 15_800));
        assert_eq!(asked, [START_MB, 0, 8_192, START_MB]);
        assert_eq!([0, 24_000, 32_600, 62_884].map(|ram| start_mb_for(None, ram)), [START_MB, 24_000, 28_672, 28_672]);
    }

    #[test]
    fn half_of_what_is_left_is_set_aside_while_windows_is_asked() {
        let aside = [22_564, 13_500, 3_500, 2_047, 1_023].map(|margin_mb| aside_mb_for(true, margin_mb) / PART_MB);
        assert_eq!(aside, [11, 7, 2, 1, 0]);
        assert_eq!(aside_mb_for(false, 22_564), 0);
    }

    #[test]
    fn what_is_held_leaves_the_commit_the_layer_wants_and_is_given_as_it_is_taken() {
        let room = room_of(30_480, 8_000);
        assert_eq!(fitting_mb(&room, START_MB), START_MB);
        assert_eq!(fitting_mb(&room_of(30_480, 16_000), START_MB), 9 * PART_MB, "the title took 8 GB meanwhile");
        assert_eq!(fitting_mb(&room_of(18_400, 17_000), START_MB), 0);
        let held = holding(&room, START_MB);
        assert_eq!(lacking_mb(&held), 0);
        let taken = |mb| lacking_mb(&room_of(held.limit_mb, held.committed_mb + mb));
        assert_eq!([900, 1_200, 3_000, 5_000].map(taken), [0, PART_MB, 2 * PART_MB, 4 * PART_MB]);
    }

    struct Windows {
        least_mb: u64,
        limit_mb: u64,
        keeps_percent: u64,
        waited_ms: u64,
    }

    impl Windows {
        fn counts(&mut self, used_mb: u64) -> Room {
            const TRIMMED_MB: u64 = 400;
            let kept_mb = (used_mb * 100 / self.keeps_percent).max(self.limit_mb - TRIMMED_MB).max(self.least_mb);
            self.limit_mb = self.limit_mb.min(kept_mb);
            if used_mb > self.limit_mb {
                self.limit_mb = used_mb;
                self.waited_ms += TICK_MS;
            }
            room_of(self.limit_mb, used_mb)
        }
    }

    const TICK_MS: u64 = 100;

    #[derive(Clone, Copy)]
    struct Pc {
        least_mb: u64,
        others_mb: u64,
        keeps_percent: u64,
        start_mb: u64,
        ask_ms: u64,
        holds_again: bool,
    }

    impl Pc {
        fn new((least_mb, others_mb): (u64, u64)) -> Pc {
            Pc {
                least_mb,
                others_mb,
                keeps_percent: WINDOWS_KEEPS_PERCENT,
                start_mb: START_MB,
                ask_ms: 1_500,
                holds_again: true,
            }
        }
    }

    #[derive(Debug, Default)]
    struct Played {
        asks: u32,
        taken_back: u32,
        waited_ms: u64,
        saving_ms: u64,
        least_left_mb: u64,
        left_mb: u64,
        limit_mb: u64,
        held_mb: u64,
    }

    fn played(pc: Pc, taken_mb: impl Fn(u64) -> u64, lasts_ms: u64) -> Played {
        let start = Instant::now();
        let mut windows =
            Windows { least_mb: pc.least_mb, limit_mb: pc.least_mb, keeps_percent: pc.keeps_percent, waited_ms: 0 };
        let mut pace = Pace::default();
        let mut asked: Option<(u64, u64, u64)> = None;
        let (mut held_mb, mut look_at, mut saving_ms, mut grown) = (0, 0, 0, false);
        let mut played = Played { least_left_mb: u64::MAX, ..Played::default() };
        for ms in (0..lasts_ms).step_by(TICK_MS as usize) {
            let now = start + Duration::from_millis(ms);
            let used_mb = pc.others_mb + taken_mb(ms);
            let room = windows.counts(used_mb + held_mb);
            let left_mb = room.margin_mb + held_mb;
            let saving = room::margin_pressed(left_mb, room.limit_mb, saving_ms > 0);
            saving_ms = if saving { saving_ms + TICK_MS } else { 0 };
            played = Played {
                waited_ms: windows.waited_ms,
                saving_ms: played.saving_ms.max(saving_ms),
                least_left_mb: played.least_left_mb.min(left_mb),
                left_mb,
                limit_mb: room.limit_mb,
                held_mb,
                ..played
            };
            if let Some((until, mb, hold_mb)) = asked {
                if ms >= until {
                    windows.limit_mb = windows.limit_mb.max(used_mb + held_mb + mb);
                    let after = room_of(windows.limit_mb, used_mb);
                    held_mb = fitting_mb(&after, hold_mb);
                    pace.grew(now, holding(&after, held_mb));
                    (asked, grown) = (None, true);
                }
                continue;
            }
            if ms == 0
                && let Some(Opening { ask_mb, hold_mb }) = opening(&room, ROOMY_MB, pc.start_mb)
            {
                played.asks += 1;
                asked = Some((pc.ask_ms, ask_mb, hold_mb));
                continue;
            }
            held_mb -= lacking_mb(&room).min(held_mb);
            if pc.holds_again && grown {
                held_mb += fitting_mb(&room_of(windows.limit_mb, used_mb + held_mb), windows.limit_mb);
            }
            if held_mb > 0 || ms < look_at {
                continue;
            }
            look_at = ms + LOOK_EVERY.as_millis() as u64;
            match pace.look(now, &room_of(windows.limit_mb, used_mb), windows.limit_mb, || ROOMY_MB) {
                Look::Ask { mb } => {
                    played.asks += 1;
                    asked = Some((ms + pc.ask_ms, mb, 0));
                }
                Look::TakenBack { .. } => played.taken_back += 1,
                Look::Nothing | Look::Stuck { .. } => {}
            }
        }
        played
    }

    const TAKEN: [(u64, u64); 10] = [
        (0, 0),
        (2_100, 4_420),
        (2_900, 7_927),
        (3_100, 9_548),
        (5_000, 14_379),
        (8_000, 15_976),
        (11_600, 20_541),
        (14_000, 21_250),
        (18_000, 26_067),
        (38_500, 28_159),
    ];

    fn as_measured(ms: u64) -> u64 {
        let next = TAKEN.iter().position(|&(at, _)| ms < at).unwrap_or(TAKEN.len() - 1);
        let ((from, had_mb), (to, has_mb)) = (TAKEN[next - 1], TAKEN[next]);
        had_mb + (has_mb - had_mb) * (ms.min(to) - from) / (to - from)
    }

    #[test]
    fn a_game_does_not_wait_for_windows_in_its_first_seconds() {
        const TWO_MINUTES: u64 = 120_000;
        for pc in [(18_400, 8_000), (24_000, 8_000), (40_000, 12_000), (90_532, 61_736)].map(Pc::new) {
            for ask_ms in [400, 1_500, 3_000] {
                let Pc { least_mb, .. } = pc;
                let played = played(Pc { ask_ms, ..pc }, as_measured, TWO_MINUTES);
                assert_eq!((played.waited_ms, played.taken_back), (0, 0), "{least_mb}, {ask_ms} ms: {played:?}");
                assert!(played.saving_ms <= 2_000 && played.asks <= 6, "{least_mb}, {ask_ms} ms: {played:?}");
                assert!(played.left_mb >= room::saving_mb(played.limit_mb).max(4_096), "{least_mb}: {played:?}");
            }
        }
        for pc in [(40_000, 12_000), (90_532, 62_672)].map(Pc::new) {
            for ask_ms in [400, 1_500, 3_000] {
                let whole = played(Pc { start_mb: START_MOST_MB, ask_ms, ..pc }, as_measured, TWO_MINUTES);
                assert!(whole.asks == 1 && whole.saving_ms == 0, "all asked for before the world: {whole:?}");
            }
        }
        let small = Pc::new((18_400, 8_000));
        let without = played(Pc { start_mb: 0, ..small }, as_measured, TWO_MINUTES);
        assert!(without.waited_ms > 0 && without.least_left_mb == 0, "asked for once little is left: {without:?}");
        let less = played(small, |ms| as_measured(ms).min(12_000), TWO_MINUTES);
        assert!(less.asks == 1 && less.held_mb > 0, "what a smaller game leaves stays held: {less:?}");
    }

    const GAMES: [(u64, u64, u64); 4] =
        [(18_400, 8_000, 26_000), (24_000, 8_000, 28_000), (40_000, 12_000, 38_000), (90_532, 67_500, 94_300)];

    fn at_one_gb_a_second(pc: Pc, most_mb: u64) -> Played {
        played(pc, |ms| ms.min(most_mb - pc.others_mb), 600_000)
    }

    #[test]
    fn a_game_that_loads_past_the_limit_is_kept_from_saving() {
        for (least_mb, others_mb, most_mb) in GAMES {
            for start_mb in [0, START_MB] {
                let played = at_one_gb_a_second(Pc { start_mb, ..Pc::new((least_mb, others_mb)) }, most_mb);
                assert!(played.waited_ms == 0 && played.saving_ms <= 3_000, "{least_mb}: {played:?}");
                assert!((1..=10).contains(&played.asks) && played.taken_back == 0, "{least_mb}: {played:?}");
                assert!(played.left_mb >= room::saving_mb(played.limit_mb).max(4_096), "{least_mb}: {played:?}");
            }
        }
    }

    #[test]
    fn what_a_game_gives_back_is_held_and_windows_is_not_asked_again() {
        const TEN_MINUTES: u64 = 600_000;
        let swings = |most_mb: u64, by_mb: u64| {
            move |ms: u64| as_measured(ms) * most_mb / 28_159 + (ms % 30_000).abs_diff(15_000) * by_mb / 15_000
        };
        for (pc, start_mb, most_mb) in [
            ((18_400, 8_000), START_MB, 12_000),
            ((24_000, 8_000), START_MB, 13_500),
            ((40_000, 12_000), START_MOST_MB, 25_500),
            ((90_532, 62_672), START_MOST_MB, 27_500),
        ] {
            let pc = Pc { start_mb, ask_ms: 400, ..Pc::new(pc) };
            for by_mb in [2_000, 4_000] {
                let played = played(pc, swings(most_mb, by_mb), TEN_MINUTES);
                assert!(played.asks == 1 && played.taken_back == 0, "{}, {by_mb} MB: {played:?}", pc.least_mb);
                assert!(played.waited_ms == 0 && played.saving_ms == 0, "{}, {by_mb} MB: {played:?}", pc.least_mb);
            }
        }
        let used_up = Pc { ask_ms: 400, holds_again: false, ..Pc::new((18_400, 8_000)) };
        let used_up = played(used_up, swings(12_000, 2_000), TEN_MINUTES);
        assert!(used_up.asks > 10 && used_up.held_mb == 0, "each swing uses up what is held: {used_up:?}");
    }

    #[test]
    fn a_windows_that_keeps_less_is_not_asked_again_and_again() {
        for (least_mb, others_mb, most_mb) in GAMES {
            for keeps_percent in [85, 90, 97] {
                let played = at_one_gb_a_second(Pc { keeps_percent, ..Pc::new((least_mb, others_mb)) }, most_mb);
                assert!(played.taken_back > 0 && played.asks <= 20, "{least_mb}, {keeps_percent} %: {played:?}");
            }
        }
    }

    fn left_and_limit_mb() -> (u64, u64) {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        assert_ne!(unsafe { GlobalMemoryStatusEx(&mut m) }, 0);
        (m.ullAvailPageFile >> 20, m.ullTotalPageFile >> 20)
    }

    fn at_rest_mb() -> u64 {
        let_go();
        let (began, mut limit_mb, mut since) = (Instant::now(), pc_limit_mb(), Instant::now());
        while since.elapsed() < Duration::from_secs(2) && began.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(LOOK_WHILE_HELD);
            let now_mb = pc_limit_mb();
            if now_mb != limit_mb {
                (limit_mb, since) = (now_mb, Instant::now());
            }
        }
        limit_mb
    }

    #[test]
    #[ignore = "asks this machine's Windows for all the commit it has left, for a moment"]
    fn windows_makes_it_larger_and_this_process_shows_no_peak() {
        let [_, peak] = super::super::private_and_peak();
        let at_rest_mb = at_rest_mb();
        assert_eq!(ask(64, 0), Ok(()));
        assert_eq!(pc_limit_mb(), at_rest_mb, "64 MB fitted already");
        let growth_mb = crate::pipeline::page_file_growth_mb();
        if growth_mb < FOR_OTHERS_MB {
            println!("the page file may grow by {growth_mb} MB only: not asked");
            return;
        }
        let margin_mb = now().margin_mb;
        let (mb, aside_mb) = (margin_mb + STEP_MB, aside_mb_for(true, margin_mb));
        let (began, done) = (Instant::now(), AtomicBool::new(false));
        let (given, (least_mb, most_mb)) = std::thread::scope(|threads| {
            let watching = threads.spawn(|| {
                let (mut least_mb, mut most_mb) = left_and_limit_mb();
                while !done.load(Relaxed) {
                    let (left_mb, limit_mb) = left_and_limit_mb();
                    (least_mb, most_mb) = (least_mb.min(left_mb), most_mb.max(limit_mb));
                }
                (least_mb, most_mb)
            });
            let given = ask(mb, aside_mb);
            done.store(true, Relaxed);
            (given, watching.join().unwrap())
        });
        let took = began.elapsed();
        println!(
            "{mb} MB asked, {aside_mb} set aside: {given:?}, {at_rest_mb} MB, {most_mb} MB at the most, \
             in {took:?}; {least_mb} MB at the least for the others"
        );
        assert!(most_mb >= at_rest_mb + STEP_MB / 2);
        let answered_at_once = took < 3 * ASIDE_FOR;
        assert!(answered_at_once || least_mb >= aside_mb / 2, "{least_mb} MB for the others while Windows was asked");
        let committed_mb = now().committed_mb;
        hold(2 * PART_MB);
        let (counted_mb, seen_mb) = (now().committed_mb, super::super::caps::room_now().committed_mb);
        println!("{} MB held: {committed_mb} MB committed, then {counted_mb}, {seen_mb} for the engine", held_mb());
        assert_eq!(held_mb(), 2 * PART_MB);
        assert!(counted_mb.abs_diff(committed_mb + held_mb()) < 256, "Windows counts what is held");
        assert!(seen_mb.abs_diff(committed_mb) < 256, "the engine counts it as free");
        assert!(let_go() && held_mb() == 0 && !let_go());
        assert!(super::super::private_and_peak()[1] < peak + (32 << 20), "a section is no memory of this process");
    }

    #[test]
    #[ignore = "holds 16 to 28 GB of this machine's commit for some seconds, as at the start of a game"]
    fn windows_keeps_the_page_file_while_the_start_is_held() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        };
        const HALF_GB: usize = 512 << 20;
        at_rest_mb();
        let (before, began, mut pace) = (now(), Instant::now(), Pace::default());
        let start_mb = start_mb_for(None, before.total_mb) / PART_MB * PART_MB;
        open(&mut pace);
        println!("{} MB left of {} MB", before.margin_mb, before.limit_mb);
        let Some((_, opened)) = pace.grown else {
            println!("nothing asked");
            return;
        };
        let line = |room: Room| format!("{} MB left of {} MB, {} MB held", room.margin_mb, room.limit_mb, held_mb());
        println!("{:?} later: {}", began.elapsed(), line(opened));
        std::thread::sleep(Duration::from_secs(3));
        println!("three seconds later: {}", line(now()));
        let all_that_fits = |room: Room| room.margin_mb < low_mb(&room) + 2 * PART_MB;
        let held_enough = held_mb() + 2 * PART_MB >= start_mb || all_that_fits(opened);
        assert!(held_enough, "what is held is what the title takes as it starts");
        assert!(now().limit_mb + PART_MB > opened.limit_mb, "Windows took it back");
        let others_mb = |room: &Room, taken: usize| room.committed_mb.saturating_sub(held_mb() + taken as u64 * 512);
        let (mut title, mut least_mb, at_first_mb) = (Vec::new(), u64::MAX, others_mb(&now(), 0));
        while held_mb() > 0 && title.len() < 96 {
            let taken = unsafe { VirtualAlloc(std::ptr::null(), HALF_GB, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
            assert!(!taken.is_null());
            title.push(taken);
            std::thread::sleep(LOOK_WHILE_HELD);
            let room = now();
            let others_more_mb = others_mb(&room, title.len()).saturating_sub(at_first_mb);
            least_mb = least_mb.min(room.margin_mb + others_more_mb);
            give_what_is_taken();
        }
        println!(
            "{} MB taken at 5 GB a second: {}, {least_mb} MB at the least but for what other programs took",
            title.len() * 512,
            line(now())
        );
        assert!(held_mb() == 0 && least_mb + 2 * PART_MB >= low_mb(&opened));
        let free = |taken| assert_ne!(unsafe { VirtualFree(taken, 0, MEM_RELEASE) }, 0);
        let taken_mb = pc_limit_mb();
        title.drain(title.len().saturating_sub(8)..).for_each(free);
        hold_what_comes_back();
        let back = now();
        std::thread::sleep(Duration::from_secs(1));
        println!("4096 MB given back by the title, a second later: {}", line(now()));
        assert!(held_mb() >= 2 * PART_MB || all_that_fits(back), "what the title gives back is held");
        assert!(pc_limit_mb() + PART_MB / 2 > taken_mb, "Windows made it small again");
        let_go();
        title.into_iter().for_each(free);
    }
}
