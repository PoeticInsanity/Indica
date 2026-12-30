// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_base::logging::title_log_dir;

use super::dlssfg::Generator;
use super::swap_maker::{Picked, picked_now};
use crate::presentation::middle_image::this_pc;

const SWITCH: &str = "COROQ_FG_LOSSES";
const MARK: &str = "generation-lost.txt";
const LOSSES: u32 = 2;
const LATELY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lost {
    times: u32,
    by: Generator,
    with: Picked,
}

const MAKERS: [Generator; 3] = [Generator::Dlss, Generator::Fsr, Generator::Xess];

fn read(mark: &str, pc: &str) -> Option<Lost> {
    let (times, rest) = mark.trim().strip_prefix(pc)?.strip_prefix(", lost ")?.split_once(", by ")?;
    let (by, with) = rest.split_once(", with ")?;
    let times = times.parse().ok().filter(|&times| times > 0)?;
    Some(Lost { times, by: MAKERS.into_iter().find(|maker| maker.word() == by)?, with: Picked::of_word(with)? })
}

fn before(dir: &Path, pc: impl FnOnce() -> &'static str) -> Option<Lost> {
    let mark = std::fs::read_to_string(dir.join(MARK)).ok()?;
    let lost = read(&mark, pc());
    if lost.is_none() {
        forget(dir);
    }
    lost
}

fn leave(dir: &Path, pc: &'static str, by: Generator, with: Picked) -> io::Result<u32> {
    let times = before(dir, || pc).filter(|lost| lost.by == by && lost.with == with).map_or(0, |lost| lost.times).saturating_add(1);
    let mut file = File::create(dir.join(MARK))?;
    writeln!(file, "{pc}, lost {times}, by {}, with {}", by.word(), with.word())?;
    file.sync_all().map(|()| times)
}

fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARK));
}

fn least(asked: Option<&str>) -> Option<u32> {
    let least = asked.and_then(|said| said.trim().parse().ok()).unwrap_or(LOSSES);
    (least > 0).then_some(least.max(LOSSES))
}

fn enough() -> Option<u32> {
    static ENOUGH: OnceLock<Option<u32>> = OnceLock::new();
    *ENOUGH.get_or_init(|| least(std::env::var(SWITCH).ok().as_deref()))
}

static PAUSED: AtomicBool = AtomicBool::new(false);
static WITH: OnceLock<Picked> = OnceLock::new();
static GENERATES: AtomicU8 = AtomicU8::new(0);
static ENDED: Mutex<Option<(Instant, Generator)>> = Mutex::new(None);

fn maker_of(value: u8) -> Option<Generator> {
    MAKERS.into_iter().find(|&maker| maker as u8 + 1 == value)
}

fn ended() -> MutexGuard<'static, Option<(Instant, Generator)>> {
    ENDED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn paused() -> bool {
    PAUSED.load(Relaxed)
}

fn too_many(picked: Picked) -> Option<Lost> {
    let (least, dir) = enough().zip(title_log_dir())?;
    before(dir, this_pc).filter(|lost| lost.times >= least && lost.with == picked)
}

pub fn holds_at_start(picked: Picked) -> bool {
    too_many(picked).is_some()
}

pub(super) fn at_start(picked: Picked) {
    let Some(lost) = too_many(picked) else { return };
    let _ = WITH.set(picked);
    PAUSED.store(true, Relaxed);
    tracing::warn!(
        target: "coroq_gpu::host",
        lost = lost.times,
        by = lost.by.word(),
        chosen = picked.word(),
        "frame generation: paused, the card was lost that many times while it ran, with this version of Coroq, this driver and \
         this choice of generator; it comes back with another version, driver or generator, when the player turns it on again, \
         or once the card is lost without it ({SWITCH}: after how many, 2 at least, 0 for never)"
    );
}

pub(super) fn turned_on() {
    if PAUSED.swap(false, Relaxed) {
        title_log_dir().into_iter().for_each(forget);
        tracing::info!(target: "coroq_gpu::host", "frame generation: turned on again by the player, the count of the cards lost starts anew");
    }
}

pub(super) fn picked(generator: Picked) {
    if paused() && WITH.get() != Some(&generator) && PAUSED.swap(false, Relaxed) {
        tracing::info!(target: "coroq_gpu::host", generator = generator.word(), "frame generation: another generator is chosen, no longer paused");
    }
}

pub(super) fn generates(by: Option<Generator>) {
    let was = GENERATES.swap(by.map_or(0, |by| by as u8 + 1), Relaxed);
    if by.is_none() && let Some(was) = maker_of(was) {
        *ended() = Some((Instant::now(), was));
    }
}

fn ran_lately() -> Option<Generator> {
    maker_of(GENERATES.load(Relaxed)).or_else(|| ended().filter(|(at, _)| at.elapsed() < LATELY).map(|(_, by)| by))
}

pub(crate) fn card_lost() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    let Some((enough, dir)) = enough().zip(title_log_dir()) else { return };
    let (without, ran) = (paused(), ran_lately());
    if !without && ran.is_none() || TOLD.swap(true, Relaxed) {
        return;
    }
    let Some(by) = ran.filter(|_| !without) else {
        forget(dir);
        tracing::warn!(
            target: "coroq_gpu::host",
            "frame generation: the card was lost while it was paused, so it is not what loses it: it comes back at the next start ({SWITCH})"
        );
        return;
    };
    let with = picked_now();
    match leave(dir, this_pc(), by, with) {
        Ok(lost) => tracing::warn!(
            target: "coroq_gpu::host",
            lost,
            enough,
            by = by.word(),
            chosen = with.word(),
            "frame generation: the card was lost while it ran, that many times with this version of Coroq, this driver and this \
             choice of generator; it is paused once that is enough ({SWITCH}: after how many, 2 at least, 0 for never)"
        ),
        Err(error) => tracing::warn!(
            target: "coroq_gpu::host",
            %error,
            "frame generation: the card was lost while it ran, and the mark that counts it was not written"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{dlssfg, swap_maker, xefg};
    use super::*;
    use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
    use crate::presentation::middle_image::{self, Generates, GivesWay, Stopped};

    const PC: &str = "coroq 1.6.0, driver 32.0.16.2114";

    fn a_folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("coroq-generation-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn losses_are_counted_for_one_version_one_driver_and_one_generator() {
        let dir = a_folder("lost");
        let mark = || std::fs::read_to_string(dir.join(MARK)).ok();
        assert_eq!(before(&dir, || unreachable!("nothing was lost: the driver is not asked")), None);
        for times in 1..=3 {
            assert_eq!(leave(&dir, PC, Generator::Dlss, Picked::Auto).expect("a mark"), times);
            assert_eq!(before(&dir, || PC), Some(Lost { times, by: Generator::Dlss, with: Picked::Auto }));
            assert_eq!(mark(), Some(format!("{PC}, lost {times}, by dlss, with auto\n")));
        }
        for (by, with) in [(Generator::Fsr, Picked::Auto), (Generator::Fsr, Picked::Fsr), (Generator::Xess, Picked::Xess)] {
            assert_eq!(leave(&dir, PC, by, with).expect("a mark"), 1, "another generator, or another choice, starts its own count");
        }
        for other in ["coroq 1.6.1, driver 32.0.16.2114", "coroq 1.6.0, driver 32.0.16.211", "coroq 1.6.0, driver unknown"] {
            leave(&dir, PC, Generator::Dlss, Picked::Auto).expect("a mark");
            assert_eq!((before(&dir, || other), mark()), (None, None), "{other} starts anew");
        }
        std::fs::remove_dir(&dir).expect("nothing left in the folder");
    }

    #[test]
    fn a_damaged_mark_pauses_nothing() {
        for (by, with) in MAKERS.into_iter().zip([Picked::Dlss, Picked::Fsr, Picked::Xess]).chain(MAKERS.map(|by| (by, Picked::Auto))) {
            let mark = format!("{PC}, lost 2, by {}, with {}\r\n", by.word(), with.word());
            assert_eq!(read(&mark, PC), Some(Lost { times: 2, by, with }));
            assert_eq!(maker_of(by as u8 + 1), Some(by));
        }
        for rest in ["", " 2", " 2, by dlss", " 2, with dlss", " 2, by dlss, with", " 2, by nis, with dlss", " 2, by dlss, with nis"] {
            assert_eq!(read(&format!("{PC}, lost{rest}"), PC), None, "{rest:?}");
        }
        for times in ["many", "0", "-2", ""] {
            assert_eq!(read(&format!("{PC}, lost {times}, by dlss, with dlss"), PC), None, "{times:?}");
        }
        assert_eq!(read("", PC), None);
    }

    #[test]
    fn two_losses_are_enough_unless_told_otherwise() {
        for (asked, after) in [(None, Some(2)), (Some(""), Some(2)), (Some("many"), Some(2)), (Some("1"), Some(2)), (Some(" 5 "), Some(5)), (Some("0"), None)] {
            assert_eq!(least(asked), after, "{asked:?}");
        }
    }

    const DOES: &str = "COROQ_TEST_GENERATION_DOES";
    const PICKS: &str = "COROQ_TEST_GENERATION_PICKS";

    fn a_session(does: &str) {
        coroq_base::logging::init_session().expect("a log");
        crate::host::install_warp();
        let pick: Option<u32> = std::env::var(PICKS).ok().and_then(|pick| pick.parse().ok());
        let held = does.starts_with("held");
        let by = pick.and_then(|pick| maker_of(pick as u8));
        let xess = by == Some(Generator::Xess);
        xefg::choose(xess);
        middle_image::starts_with(middle_image::Start { generates: Some(Generates { by, twice: true }), ..Default::default() });
        let flow = || {
            let beside = ("0", Some(Stopped::HeldAtStart(GivesWay::Generation)));
            let decided = (middle_image::word(), middle_image::kept_out());
            assert_eq!(decided, if held { ("auto", None) } else { beside }, "{does}: Indica Flow, told to go with no generator");
        };
        if does.contains("Flow first") {
            flow();
        }
        assert_eq!(holds_at_start(by.into()), held, "{does}: read before the device");
        dlssfg::ask(1);
        dlssfg::ask_generator(pick);
        assert!(dlssfg::requested() && !dlssfg::paused_after_losses(), "the saved settings are read: nothing is lifted, nothing held yet");
        swap_maker::decide();
        assert_eq!((dlssfg::requested(), dlssfg::paused_after_losses()), (!held, held), "{does}");
        assert_eq!(dlssfg::asked_each(), u32::from(!held), "{does}");
        assert!(!held || !dlssfg::will_generate() && !dlssfg::dynamic(), "{does}");
        assert_eq!(xefg::asked(), xess && !held, "{does}: Intel's swap chain, with nothing to generate, would leave Indica Flow out");
        flow();
        match does {
            "held, then off and on" => {
                dlssfg::ask(3);
                assert!(!dlssfg::requested(), "another multiplier is not turning it on");
                dlssfg::ask(0);
                assert!(!dlssfg::requested() && !dlssfg::paused_after_losses(), "off: nothing to say");
                dlssfg::ask(1);
                assert!(dlssfg::requested() && !dlssfg::paused_after_losses());
                assert!(!xefg::asked(), "its swap chain comes at the next start");
            }
            "held, then another generator" => {
                dlssfg::ask_generator(pick);
                assert!(!dlssfg::requested(), "the same choice again");
                dlssfg::ask_generator(Some(2));
                assert!(dlssfg::requested() && !dlssfg::paused_after_losses());
            }
            "held, then XeSS" => {
                xefg::choose(xess);
                assert!(!dlssfg::requested(), "the same choice again");
                xefg::choose(!xess);
                assert!(dlssfg::requested() && !dlssfg::paused_after_losses());
            }
            _ => {}
        }
        if does.contains("generates") {
            generates(Some(if does.contains("FSR") { Generator::Fsr } else { Generator::Dlss }));
        }
        if does.contains("no more") {
            generates(None);
        }
        if does.contains("long ago") {
            *ended() = Instant::now().checked_sub(LATELY).map(|at| (at, Generator::Dlss));
        }
        if does.contains("loses") {
            assert!(crate::host::remove_device_for_test());
            crate::host::log_removal_context();
            card_lost();
        }
        crate::diag::unclean_end::clean_exit();
        coroq_base::logging::shutdown();
        coroq_base::logging::flush();
    }

    #[test]
    fn after_two_cards_lost_with_it_generation_waits_until_something_changes() {
        const NAME: &str = "after_two_cards_lost_with_it_generation_waits_until_something_changes";
        if is_the_child() {
            return a_session(&std::env::var(DOES).expect("what the session does"));
        }
        let dir = a_folder("sessions");
        let mark = dir.join(MARK);
        let play_with = |does: &str, set: &[(&str, &str)]| {
            let alone = (middle_image::GENERATED, "0");
            let set = [&[("COROQ_LOG_DIR", dir.to_str().expect("a path")), ("COROQ_ALIAS_SHARE", "0"), alone, (DOES, does)], set].concat();
            of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, &set);
            let _ = std::fs::remove_file(dir.join("dred-next-session.txt"));
            std::fs::read_to_string(&mark).ok()
        };
        let play = |does: &str| play_with(does, &[]);
        let lost = |mark: Option<String>| mark.map(|mark| mark.trim().rsplit_once(", lost ").expect("a mark").1.to_owned());

        assert_eq!(play("generates"), None, "nothing was lost");
        assert_eq!(play("loses"), None, "a card lost while nothing was generated");
        assert_eq!(play("generates, no more, long ago, loses"), None, "off for longer than the time that counts");
        assert_eq!(lost(play("generates, no more, loses")).as_deref(), Some("1, by dlss, with auto"));
        assert_eq!(lost(play("loses")).as_deref(), Some("1, by dlss, with auto"), "not paused yet: a card lost without it takes nothing back");
        assert_eq!(lost(play("generates FSR, loses")).as_deref(), Some("1, by fsr, with auto"), "another generator: its own count");
        assert_eq!(lost(play("generates, loses")).as_deref(), Some("1, by dlss, with auto"));
        let twice = play("generates, loses").expect("the mark of two losses");
        assert!(twice.starts_with(concat!("coroq ", env!("CARGO_PKG_VERSION"), ", driver ")) && !twice.contains("unknown"), "{twice}");
        assert_eq!(lost(Some(twice.clone())).as_deref(), Some("2, by dlss, with auto"));

        for does in ["held", "held, Flow first"] {
            assert_eq!(play(does).as_ref(), Some(&twice), "each session from then on");
        }
        for set in [(SWITCH, "0"), (SWITCH, "3"), (PICKS, "1"), (PICKS, "2")] {
            assert_eq!(play_with("comes", &[set]).as_ref(), Some(&twice), "{set:?}: it runs");
        }
        assert_eq!(play("held, then another generator").as_ref(), Some(&twice));
        assert_eq!(play("held, then XeSS").as_ref(), Some(&twice));
        assert_eq!(play("held, then off and on"), None, "whoever turns it on again has it");
        let with_xess = twice.replace("by dlss, with auto", "by xess, with xess");
        std::fs::write(&mark, &with_xess).expect("a mark");
        assert_eq!(play_with("held, Flow first", &[(PICKS, "3")]).as_ref(), Some(&with_xess));
        assert_eq!(play_with("held, then off and on", &[(PICKS, "3")]), None);
        assert_eq!(play_with("comes", &[(PICKS, "3")]), None, "XeSS again, and its swap chain");
        std::fs::write(&mark, &twice).expect("a mark");
        assert_eq!(play("held, loses"), None, "it is not what loses the card");
        assert_eq!(play("comes"), None);

        let (version, rest) = twice.split_once(", driver ").expect("a version and a driver");
        for other in [format!("coroq 0.9.0, driver {rest}"), format!("{version}, driver 9.9.9.9, lost 2, by dlss, with auto\n")] {
            std::fs::write(&mark, &other).expect("a mark");
            assert_eq!(play("comes"), None, "{other:?}: it comes again, and the count starts anew");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
