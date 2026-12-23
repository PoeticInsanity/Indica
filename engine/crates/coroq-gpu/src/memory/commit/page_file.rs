// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};

use super::room::{self, Room};

const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOW_LEAST_MB: u64 = 5120;
const STEP_MB: u64 = 4096;
const STEP_LEAST_MB: u64 = 1024;
const FOR_OTHERS_MB: u64 = 4096;
const WINDOWS_KEEPS_PERCENT: u64 = 80;
const AFTER_REFUSAL: Duration = Duration::from_secs(60);
const AFTER_SHRINK: Duration = Duration::from_secs(5);
const SOON: Duration = Duration::from_secs(10);
const DOUBLED_MOST: u32 = 4;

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
    let step = goal.saturating_sub(room.margin_mb) >> setbacks.min(DOUBLED_MOST);
    let step = step.max(STEP_LEAST_MB).min(growth_mb.saturating_sub(FOR_OTHERS_MB));
    (step >= STEP_LEAST_MB).then_some(room.margin_mb + step)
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
                self.wait = Some((now + AFTER_REFUSAL, room.limit_mb));
                Look::Stuck { growth_mb }
            }
        }
    }

    fn grew(&mut self, now: Instant, room: Room) {
        self.grown = Some((now, room));
    }

    fn setback(&mut self, now: Instant, limit_mb: u64, wait: Duration) -> Duration {
        let wait = wait * (1 << self.setbacks.min(DOUBLED_MOST));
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

fn ask(mb: u64) -> Result<(), i32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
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
    if section.is_null() {
        return Err(super::last_code());
    }
    unsafe { CloseHandle(section) };
    Ok(())
}

pub(super) fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if !on() {
            return;
        }
        let made = std::thread::Builder::new().name("coroq-page-file".to_owned()).spawn(|| {
            let mut pace = Pace::default();
            loop {
                std::thread::sleep(LOOK_EVERY);
                look(&mut pace);
            }
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "page file: no thread to ask Windows for a larger one (COROQ_PAGE_FILE_AHEAD)");
        }
    });
}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
const GROWN: usize = 0;
const GROWN_MB: usize = 1;
const REFUSED: usize = 2;

fn look(pace: &mut Pace) {
    let room = super::caps::room_now();
    let Room { margin_mb, limit_mb, .. } = room;
    let mb = match pace.look(Instant::now(), &room, pc_limit_mb(), crate::pipeline::page_file_growth_mb) {
        Look::Nothing => return,
        Look::Ask { mb } => mb,
        Look::Stuck { growth_mb } => {
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::info!(
                    "page file: {margin_mb} MB left of a commit limit of {limit_mb} MB, and Windows is not asked for more: \
                     it may grow by {growth_mb} MB only (none, a fixed size, or a disk nearly full)"
                );
            });
            return;
        }
        Look::TakenBack { wait } => {
            tracing::info!(
                "page file: Windows made it small again at once: {margin_mb} MB left of a commit limit of {limit_mb} MB; \
                 asked again in {} s",
                wait.as_secs()
            );
            return;
        }
    };
    let began = Instant::now();
    let given = ask(mb);
    let ms = began.elapsed().as_millis() as u64;
    let after = super::caps::room_now();
    let now = Instant::now();
    if after.limit_mb > limit_mb {
        pace.grew(now, after);
        let grew_mb = after.limit_mb - limit_mb;
        COUNTS[GROWN_MB].fetch_add(grew_mb, Relaxed);
        if often(COUNTS[GROWN].fetch_add(1, Relaxed) + 1) {
            tracing::info!(
                ms,
                refused = given.is_err(),
                "page file: {margin_mb} MB were left of a commit limit of {limit_mb} MB, under {} MB: Windows, asked for \
                 {mb} MB given back at once, made it {grew_mb} MB larger; {} MB are left of {} MB",
                low_mb(&room),
                after.margin_mb,
                after.limit_mb
            );
        }
        return;
    }
    let wait = pace.setback(now, after.limit_mb, if given.is_ok() { AFTER_SHRINK } else { AFTER_REFUSAL });
    if let Err(code) = given
        && often(COUNTS[REFUSED].fetch_add(1, Relaxed) + 1)
    {
        tracing::warn!(
            ms,
            code,
            "page file: Windows does not make it larger: {margin_mb} MB left of a commit limit of {limit_mb} MB, {mb} MB \
             refused; asked again in {} s, or once the limit is larger",
            wait.as_secs()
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
    let [grown, grown_mb, refused] = COUNTS.each_ref().map(|c| c.load(Relaxed));
    format!("made larger {grown} times ahead of need, by {grown_mb} MB in all; refused {refused} times")
}

#[cfg(test)]
mod tests {
    use super::super::pcs::{CASES, Case};
    use super::*;

    const ROOMY_MB: u64 = 48 * 1024;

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
        assert_eq!(pace.setback(at(0), 90_532, AFTER_REFUSAL).as_secs(), 60);
        assert_eq!(look(&mut pace, 59), Look::Nothing);
        let Look::Ask { mb: less } = look(&mut pace, 60) else { panic!("not asked again") };
        assert_eq!(less - room.margin_mb, (mb - room.margin_mb) / 2);
        let waits: Vec<_> = (0..6).map(|n| pace.setback(at(60 + n), 90_532, AFTER_REFUSAL).as_secs()).collect();
        assert_eq!(waits, [120, 240, 480, 960, 960, 960]);
        assert_eq!(look(&mut pace, 1_000), Look::Nothing);
        assert!(matches!(look(&mut pace, 1_025), Look::Ask { .. }));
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

    struct Windows {
        least_mb: u64,
        limit_mb: u64,
        keeps_percent: u64,
    }

    impl Windows {
        fn holds(&mut self, used_mb: u64) -> Room {
            const TRIMMED_MB: u64 = 2_000;
            let kept_mb = (used_mb * 100 / self.keeps_percent).max(self.limit_mb - TRIMMED_MB).max(self.least_mb);
            self.limit_mb = self.limit_mb.min(kept_mb).max(used_mb);
            room_of(self.limit_mb, used_mb)
        }
    }

    #[derive(Debug)]
    struct Played {
        asks: u32,
        taken_back: u32,
        least_left_mb: u64,
        saving_looks: u32,
        left_mb: u64,
        limit_mb: u64,
    }

    fn played(least_mb: u64, keeps_percent: u64, uses: impl IntoIterator<Item = u64>) -> Played {
        const LATE_LOOKS: u32 = 3;
        let start = Instant::now();
        let mut windows = Windows { least_mb, limit_mb: least_mb, keeps_percent };
        let mut pace = Pace::default();
        let mut asked: Option<(u32, u64)> = None;
        let mut saving = 0;
        let mut played =
            Played { asks: 0, taken_back: 0, least_left_mb: u64::MAX, saving_looks: 0, left_mb: 0, limit_mb: 0 };
        for (n, used_mb) in uses.into_iter().enumerate() {
            let now = start + LOOK_EVERY * n as u32;
            let room = windows.holds(used_mb);
            played.least_left_mb = played.least_left_mb.min(room.margin_mb);
            saving = if room::margin_pressed(room.margin_mb, room.limit_mb, saving > 0) { saving + 1 } else { 0 };
            played.saving_looks = played.saving_looks.max(saving);
            (played.left_mb, played.limit_mb) = (room.margin_mb, room.limit_mb);
            match asked {
                Some((1, mb)) => {
                    windows.limit_mb = windows.limit_mb.max(used_mb + mb);
                    pace.grew(now, room_of(windows.limit_mb, used_mb));
                    asked = None;
                }
                Some((looks, mb)) => asked = Some((looks - 1, mb)),
                None => match pace.look(now, &room, windows.limit_mb, || ROOMY_MB) {
                    Look::Ask { mb } => {
                        played.asks += 1;
                        asked = Some((LATE_LOOKS, mb));
                    }
                    Look::TakenBack { .. } => played.taken_back += 1,
                    Look::Nothing | Look::Stuck { .. } => {}
                },
            }
        }
        played
    }

    fn a_game(at_rest_mb: u64, most_mb: u64) -> impl Iterator<Item = u64> {
        (at_rest_mb..most_mb).step_by(500).chain(std::iter::repeat_n(most_mb, 1_200))
    }

    const GAMES: [(u64, u64, u64); 4] =
        [(18_400, 8_000, 26_000), (24_000, 8_000, 28_000), (40_000, 12_000, 38_000), (90_532, 67_500, 94_300)];

    #[test]
    fn a_game_that_loads_past_the_limit_is_kept_from_saving() {
        for (least_mb, at_rest_mb, most_mb) in GAMES {
            let played = played(least_mb, WINDOWS_KEEPS_PERCENT, a_game(at_rest_mb, most_mb));
            assert!(played.least_left_mb > 0, "{least_mb}: the game waited for Windows, {played:?}");
            assert!(played.saving_looks <= 6, "{least_mb}: longer than the layer waits before it saves, {played:?}");
            assert!((1..=10).contains(&played.asks) && played.taken_back == 0, "{least_mb}: {played:?}");
            assert!(played.left_mb >= room::saving_mb(played.limit_mb).max(4_096), "{least_mb}: {played:?}");
        }
    }

    #[test]
    fn a_windows_that_keeps_less_is_not_asked_again_and_again() {
        for (least_mb, at_rest_mb, most_mb) in GAMES {
            for keeps_percent in [85, 90, 97] {
                let played = played(least_mb, keeps_percent, a_game(at_rest_mb, most_mb));
                assert!(played.taken_back > 0 && played.asks <= 20, "{least_mb}, {keeps_percent} %: {played:?}");
            }
        }
    }

    #[test]
    #[ignore = "asks this machine's Windows for all the commit it has left, for a moment"]
    fn windows_makes_it_larger_and_this_process_shows_no_peak() {
        let [_, peak] = super::super::private_and_peak();
        let at_rest_mb = pc_limit_mb();
        assert_eq!(ask(64), Ok(()));
        assert_eq!(pc_limit_mb(), at_rest_mb, "64 MB fitted already");
        let growth_mb = crate::pipeline::page_file_growth_mb();
        if growth_mb < FOR_OTHERS_MB {
            println!("the page file may grow by {growth_mb} MB only: not asked");
            return;
        }
        let mb = super::super::caps::room_now().margin_mb + STEP_LEAST_MB;
        let began = Instant::now();
        let given = ask(mb);
        println!("{mb} MB asked: {given:?}, {at_rest_mb} MB, then {} MB, in {:?}", pc_limit_mb(), began.elapsed());
        assert!(pc_limit_mb() >= at_rest_mb + STEP_LEAST_MB / 2);
        assert!(super::super::private_and_peak()[1] < peak + (32 << 20), "a section is no memory of this process");
    }
}
