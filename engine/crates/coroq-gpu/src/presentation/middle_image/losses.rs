// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_base::logging::title_log_dir;

use super::lock;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_LOSSES";
const SENT_SWITCH: &str = "COROQ_MIDDLE_IMAGE_LOSSES_SENT";
const MARK: &str = "extra-frames-lost.txt";
const LOSSES: u32 = 2;
const LATELY: Duration = Duration::from_secs(30);

static RAN: Mutex<Option<Instant>> = Mutex::new(None);

fn from_its_own_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(SENT_SWITCH).map_or(true, |said| said.trim() != "0"))
}

fn ran() {
    *lock(&RAN) = Some(Instant::now());
}

pub(super) fn comes() {
    this_pc();
    if !from_its_own_lists() {
        ran();
    }
}

pub(crate) fn sends() {
    ran();
}

pub(crate) fn still_in_it() {
    let (now, at_any_time) = (Instant::now(), !from_its_own_lists());
    lock(&RAN).iter_mut().filter(|at| at_any_time || lately(Some(**at), now)).for_each(|at| *at = now);
}

pub(crate) fn stopped_in_it() {
    ran();
    card_lost();
}

pub(super) fn last_sent() -> String {
    match RAN.try_lock().map(|at| *at) {
        Ok(Some(at)) => format!("its last list sent {:.1} ms before", at.elapsed().as_secs_f64() * 1e3),
        Ok(None) => "none of its lists sent yet".to_owned(),
        Err(_) => "when its last list was sent is not known".to_owned(),
    }
}

pub(crate) fn ran_lately() -> bool {
    lately(*lock(&RAN), Instant::now())
}

fn lately(ran: Option<Instant>, now: Instant) -> bool {
    ran.is_some_and(|at| now.saturating_duration_since(at) < LATELY)
}

pub(crate) fn this_pc() -> &'static str {
    static THIS: OnceLock<String> = OnceLock::new();
    THIS.get_or_init(|| of(crate::host::adapter::device_driver()))
}

fn of(driver: Option<u64>) -> String {
    let dotted = |driver: u64| [48, 32, 16, 0].map(|shift| (driver >> shift & 0xffff).to_string()).join(".");
    format!("coroq {}, driver {}", env!("CARGO_PKG_VERSION"), driver.map_or_else(|| "unknown".to_owned(), dotted))
}

fn count(mark: &str, pc: &str) -> u32 {
    mark.trim().strip_prefix(pc).and_then(|rest| rest.strip_prefix(", lost ")?.parse().ok()).unwrap_or(0)
}

fn before(dir: &Path, pc: impl FnOnce() -> &'static str) -> u32 {
    let path = dir.join(MARK);
    let Ok(mark) = std::fs::read_to_string(&path) else { return 0 };
    let lost = count(&mark, pc());
    if lost == 0 {
        let _ = std::fs::remove_file(path);
    }
    lost
}

fn leave(dir: &Path, pc: &'static str) -> io::Result<u32> {
    let lost = before(dir, || pc).saturating_add(1);
    let mut file = File::create(dir.join(MARK))?;
    writeln!(file, "{pc}, lost {lost}")?;
    file.sync_all().map(|()| lost)
}

fn least(asked: Option<&str>) -> Option<u32> {
    Some(asked.and_then(|said| said.trim().parse().ok()).unwrap_or(LOSSES)).filter(|&least| least > 0)
}

fn enough() -> Option<u32> {
    least(std::env::var(SWITCH).ok().as_deref())
}

pub(crate) fn too_many() -> Option<u32> {
    static LOST: OnceLock<Option<u32>> = OnceLock::new();
    *LOST.get_or_init(|| {
        let least = enough()?;
        Some(before(title_log_dir()?, this_pc)).filter(|&lost| lost >= least)
    })
}

pub(crate) fn card_lost() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    if !ran_lately() || TOLD.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(dir) = title_log_dir() else { return };
    match leave(dir, this_pc()) {
        Ok(lost) => tracing::warn!(
            target: "coroq_gpu::host",
            lost,
            enough = enough(),
            upscaler = crate::host::middle::last_upscaler(),
            when = last_sent(),
            "the image in the middle: the card was lost, or stopped, while it ran, that many times with this version and \
             this driver, the last time with this upscaler; it no longer comes once that is enough, until the version or \
             the driver changes ({SWITCH}: after how many, 0 for never)"
        ),
        Err(error) => tracing::warn!(
            target: "coroq_gpu::host",
            %error,
            "the image in the middle: the card was lost, or stopped, while it ran, and the mark that counts it was not written"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{self as middle_image, Stopped};
    use super::*;
    use crate::host::card_as::tests::{is_the_child, of_cards, that_are};

    const PC: &str = "coroq 1.5.2, driver 32.0.16.2114";

    #[test]
    fn losses_are_counted_for_one_version_with_one_driver() {
        let dir = std::env::temp_dir().join(format!("coroq-extra-frames-lost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let mark = || std::fs::read_to_string(dir.join(MARK)).ok();
        assert_eq!(before(&dir, || unreachable!("nothing was lost: the driver is not asked")), 0);
        for lost in 1..=3 {
            assert_eq!(leave(&dir, PC).expect("a mark"), lost);
            assert_eq!((before(&dir, || PC), mark()), (lost, Some(format!("{PC}, lost {lost}\n"))));
        }
        for other in ["coroq 1.5.3, driver 32.0.16.2114", "coroq 1.5.2, driver 32.0.16.211", "coroq 1.5.2, driver unknown"] {
            leave(&dir, PC).expect("a mark");
            assert_eq!((before(&dir, || other), mark()), (0, None), "{other} starts anew");
            assert_eq!(leave(&dir, other).expect("a mark"), 1);
            assert_eq!((before(&dir, || PC), mark()), (0, None), "after {other}");
        }
        for damaged in ["", "coroq", ", lost 2", "coroq 1.5.2, driver 32.0.16.2114, lost many", "coroq 1.5.2, driver 32.0.16.2114, lost -2"] {
            assert_eq!(count(damaged, PC), 0, "{damaged:?}");
        }
        std::fs::remove_dir(&dir).expect("nothing left in the folder");
    }

    #[test]
    fn a_wait_for_the_card_keeps_what_was_sent_and_accuses_nothing_else() {
        const NAME: &str = "a_wait_for_the_card_keeps_what_was_sent_and_accuses_nothing_else";
        if !is_the_child() {
            of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, &[]);
            return;
        }
        let ago = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds));
        still_in_it();
        assert!(!ran_lately() && last_sent().contains("none of its lists"), "it only waits");
        for (sent, counts) in [(29, true), (31, false)] {
            *lock(&RAN) = ago(sent);
            still_in_it();
            assert_eq!(ran_lately(), counts, "{sent} s before the wait");
            assert_eq!(lock(&RAN).expect("sent").elapsed() < Duration::from_secs(5), counts, "{sent} s");
        }
        sends();
        assert!(ran_lately() && last_sent().starts_with("its last list sent "));
    }

    #[test]
    fn a_driver_is_named_as_windows_names_it() {
        let version = concat!("coroq ", env!("CARGO_PKG_VERSION"), ", driver ");
        assert_eq!(of(Some(0x0020_0000_0010_0842)), format!("{version}32.0.16.2114"));
        assert_eq!(of(None), format!("{version}unknown"));
    }

    #[test]
    fn two_losses_are_enough_unless_told_otherwise() {
        for (asked, after) in [(None, Some(2)), (Some(""), Some(2)), (Some("many"), Some(2)), (Some(" 1 "), Some(1)), (Some("0"), None)] {
            assert_eq!(least(asked), after, "{asked:?}");
        }
    }

    #[test]
    fn a_loss_counts_while_the_image_ran_a_moment_before() {
        let ran = Instant::now();
        let after = |seconds| lately(Some(ran), ran + Duration::from_secs(seconds));
        assert_eq!([after(0), after(10), after(29), after(30), after(600)], [true, true, true, false, false]);
        assert!(!lately(None, ran), "it never ran");
    }

    const RUNS: &str = "COROQ_TEST_THE_IMAGE_RUNS";
    const COMES: &str = "COROQ_TEST_THE_IMAGE_COMES";
    const LOSES: &str = "COROQ_TEST_LOSES_THE_CARD";
    const LEFT_OUT: &str = "COROQ_TEST_LEFT_OUT";
    const STOPS: &str = "COROQ_TEST_STOPS_THE_CARD";
    const LONG_AGO: &str = "COROQ_TEST_THE_IMAGE_RAN_LONG_AGO";
    const ON: (&str, &str) = ("COROQ_MIDDLE_IMAGE", "auto");

    static ENDED: AtomicBool = AtomicBool::new(false);

    fn it_ends(_: &crate::host::HostFailure) -> ! {
        ENDED.store(true, Ordering::Release);
        loop {
            std::thread::park();
        }
    }

    fn a_session() {
        let asked = |what| std::env::var_os(what).is_some();
        coroq_base::logging::init_session().expect("a log");
        crate::host::install_warp();
        let left_out = asked(LEFT_OUT);
        assert_eq!(middle_image::kept_out(), left_out.then_some(Stopped::CardLost));
        assert_eq!(middle_image::word(), if left_out { "0" } else { "auto" });
        assert_eq!(middle_image::left_out_after_losses(), left_out, "what F10 and the launcher say");
        assert!(!left_out || too_many() == Some(2), "the reason the log gives");
        crate::host::host().expect("the software card");
        middle_image::may_follow(asked(RUNS) || asked(COMES));
        if asked(RUNS) {
            sends();
        }
        if asked(LOSES) {
            assert!(crate::host::remove_device_for_test());
            crate::host::log_removal_context();
            card_lost();
        }
        if asked(LONG_AGO) {
            *lock(&RAN) = Instant::now().checked_sub(LATELY);
        }
        if asked(STOPS) {
            crate::host::on_failure(it_ends);
            std::thread::spawn(crate::host::middle::waits_in_vain);
            while !ENDED.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        crate::diag::unclean_end::clean_exit();
        coroq_base::logging::shutdown();
        coroq_base::logging::flush();
    }

    #[test]
    fn a_card_that_stops_in_the_image_in_the_middle_counts_like_a_lost_one() {
        const NAME: &str = "a_card_that_stops_in_the_image_in_the_middle_counts_like_a_lost_one";
        if is_the_child() {
            return a_session();
        }
        let dir = std::env::temp_dir().join(format!("coroq-extra-frames-stopped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let play = |set: &[(&str, &str)]| {
            let set = [&[("COROQ_LOG_DIR", dir.to_str().expect("a path")), ("COROQ_ALIAS_SHARE", "0")], set].concat();
            of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, &set);
            std::fs::read_to_string(dir.join(MARK)).ok().map(|mark| mark.trim().rsplit_once(", ").expect("a mark").1.to_owned())
        };
        let stops = [(RUNS, "1"), (STOPS, "1"), ("COROQ_MIDDLE_IMAGE_FOR_TEST", "in vain")];
        assert_eq!(play(&stops).as_deref(), Some("lost 1"));
        let after_a_long_wait = [&stops[..], &[(LONG_AGO, "1")]].concat();
        assert_eq!(play(&after_a_long_wait).as_deref(), Some("lost 2"), "one waited for longer than the image is said to run");
        for _ in 0..2 {
            assert_eq!(play(&[(LEFT_OUT, "1")]).as_deref(), Some("lost 2"), "the sessions from then on go without it");
        }
        assert_eq!(play(&[ON]).as_deref(), Some("lost 2"), "whoever turns it on has it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn after_two_cards_lost_with_it_the_image_waits_for_another_version_or_another_driver() {
        const NAME: &str = "after_two_cards_lost_with_it_the_image_waits_for_another_version_or_another_driver";
        if is_the_child() {
            return a_session();
        }
        let dir = std::env::temp_dir().join(format!("coroq-extra-frames-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let mark = dir.join(MARK);
        let play = |set: &[(&str, &str)]| {
            let set = [&[("COROQ_LOG_DIR", dir.to_str().expect("a path")), ("COROQ_ALIAS_SHARE", "0")], set].concat();
            of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, &set);
            let _ = std::fs::remove_file(dir.join("dred-next-session.txt"));
            std::fs::read_to_string(&mark).ok()
        };
        let lost = |mark: Option<String>| mark.map(|mark| mark.trim().rsplit_once(", ").expect("a mark").1.to_owned());

        assert_eq!(play(&[(RUNS, "1")]), None, "nothing was lost");
        assert_eq!(play(&[(LOSES, "1")]), None, "a card lost while it did not run");
        assert_eq!(play(&[(COMES, "1"), (LOSES, "1")]), None, "a card lost while it was about to come: it had sent nothing");
        let as_before = play(&[(COMES, "1"), (LOSES, "1"), (SENT_SWITCH, "0")]);
        assert_eq!(lost(as_before).as_deref(), Some("lost 1"));
        std::fs::remove_file(&mark).expect("the mark");
        assert_eq!(lost(play(&[(RUNS, "1"), (LOSES, "1")])).as_deref(), Some("lost 1"));
        assert_eq!(lost(play(&[(RUNS, "1")])).as_deref(), Some("lost 1"), "one is not enough, and a session that ends well takes none back");
        let twice = play(&[(RUNS, "1"), (LOSES, "1")]).expect("the mark of two losses");
        assert!(twice.starts_with(concat!("coroq ", env!("CARGO_PKG_VERSION"), ", driver ")) && !twice.contains("unknown"), "{twice}");
        assert_eq!(lost(Some(twice.clone())).as_deref(), Some("lost 2"));

        for _ in 0..2 {
            assert_eq!(play(&[(LEFT_OUT, "1")]).as_ref(), Some(&twice), "each session from then on");
        }
        for asked in [ON, (SWITCH, "0"), (SWITCH, "3")] {
            assert_eq!(play(&[asked]).as_ref(), Some(&twice), "{asked:?}: it comes");
        }
        let (version, driver) = twice.split_once(", driver ").expect("a version and a driver");
        for other in [format!("coroq 0.9.0, driver {driver}"), format!("{version}, driver 9.9.9.9, lost 2\n")] {
            std::fs::write(&mark, &other).expect("a mark");
            assert_eq!(play(&[(RUNS, "1")]), None, "{other:?}: it comes again, and the count starts anew");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
