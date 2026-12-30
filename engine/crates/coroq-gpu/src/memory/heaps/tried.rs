// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Heap};

use super::Kind;
use super::allocation::desc;

const SWITCH: &str = "COROQ_HEAPS_TRIED";
const LARGE: u64 = 128 << 20;
const SMALL: u64 = 32 << 20;
const IN_A_ROW: usize = (LARGE / SMALL) as usize;
const AFTER: Duration = Duration::from_millis(40);
const LONGEST_WAIT: Duration = Duration::from_secs(3);
const KEPT: usize = 512;
const USUAL: usize = 32;
const UNEVEN: u32 = 3;
const LATE_US: u32 = 33_000;

type Images = VecDeque<(Instant, u32)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Nothing,
    AsNow(Kind, u64),
    Apart(Kind, u64),
    InARow(Kind, u64),
    InARowApart(Kind, u64),
}

const WAYS: [Way; 9] = [
    Way::Nothing,
    Way::AsNow(Kind::Upload, LARGE),
    Way::Apart(Kind::Upload, LARGE),
    Way::AsNow(Kind::Upload, SMALL),
    Way::InARow(Kind::Upload, SMALL),
    Way::InARowApart(Kind::Upload, SMALL),
    Way::AsNow(Kind::Card, LARGE),
    Way::Apart(Kind::Card, LARGE),
    Way::AsNow(Kind::Card, SMALL),
];

impl Way {
    fn said(self) -> String {
        let (kind, size, how) = match self {
            Way::Nothing => return "nothing made".to_owned(),
            Way::AsNow(kind, size) => (kind, size, "as now"),
            Way::Apart(kind, size) => (kind, size, "apart"),
            Way::InARow(kind, size) => (kind, size, "four in a row"),
            Way::InARowApart(kind, size) => (kind, size, "four in a row, apart"),
        };
        format!("{} MB {}, {how}", size >> 20, if kind == Kind::Card { "on the card" } else { "in the PC" })
    }

    fn make(self, device: &ID3D12Device) -> Option<Vec<ID3D12Heap>> {
        let as_now = |kind, size| {
            let mut heap: Option<ID3D12Heap> = None;
            unsafe { device.CreateHeap(&desc(device, kind, size)?, &mut heap) }.ok()?;
            heap
        };
        let apart = |kind, size| super::later::made_apart(device, &desc(device, kind, size)?);
        match self {
            Way::Nothing => Some(Vec::new()),
            Way::AsNow(kind, size) => Some(vec![as_now(kind, size)?]),
            Way::Apart(kind, size) => Some(vec![apart(kind, size)?]),
            Way::InARow(kind, size) => (0..IN_A_ROW).map(|_| as_now(kind, size)).collect(),
            Way::InARowApart(kind, size) => (0..IN_A_ROW).map(|_| apart(kind, size)).collect(),
        }
    }
}

fn asked(value: Option<&str>) -> Option<Duration> {
    value?.trim().parse::<f64>().ok().filter(|s| (0.5..=600.).contains(s)).map(Duration::from_secs_f64)
}

fn every() -> Option<Duration> {
    static EVERY: OnceLock<Option<Duration>> = OnceLock::new();
    *EVERY.get_or_init(|| asked(std::env::var(SWITCH).ok().as_deref()))
}

static IMAGES: Mutex<Images> = Mutex::new(Images::new());

fn images() -> std::sync::MutexGuard<'static, Images> {
    IMAGES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn image(ended: Instant, us: u32) {
    static START: Once = Once::new();
    let Some(every) = every() else { return };
    let mut images = images();
    if images.len() == KEPT {
        images.pop_front();
    }
    images.push_back((ended, us));
    drop(images);
    START.call_once(|| {
        tracing::info!(
            every_s = every.as_secs_f64(),
            "heaps tried: a large one is made and let go again and again, to see what it takes from the images ({SWITCH})"
        );
        if let Err(error) =
            std::thread::Builder::new().name("coroq-heap-tried".to_owned()).spawn(move || run(every))
        {
            tracing::warn!(%error, "heaps tried: no thread to make them");
        }
    });
}

fn usual(images: &Images, until: usize) -> Option<u32> {
    let mut before: Vec<u32> = images.iter().take(until).rev().take(USUAL).map(|i| i.1).collect();
    before.sort_unstable();
    let middle = *before.get(USUAL / 2)?;
    (before.len() == USUAL && *before.last()? <= middle * UNEVEN).then_some(middle)
}

fn steady(images: &Images, now: Instant) -> bool {
    images.back().is_some_and(|i| now.saturating_duration_since(i.0) < Duration::from_millis(100))
        && usual(images, images.len()).is_some()
}

#[derive(Debug, PartialEq)]
struct Taken {
    images: usize,
    longest: u32,
    usual: u32,
    lost: u32,
    late: usize,
}

impl Taken {
    fn said(&self) -> String {
        let ms = |us: u32| f64::from(us) / 1e3;
        format!(
            "{} images meanwhile, the longest {:.1} ms for {:.1} usually, {:.1} ms lost, {} past {} ms",
            self.images,
            ms(self.longest),
            ms(self.usual),
            ms(self.lost),
            self.late,
            LATE_US / 1_000
        )
    }
}

fn taken(images: &Images, usual: u32, from: Instant, to: Instant) -> Taken {
    let first = images.partition_point(|i| i.0 <= from);
    let meanwhile = images.iter().skip(first).take_while(|&&(ended, us)| ended - Duration::from_micros(us.into()) < to);
    meanwhile.fold(Taken { images: 0, longest: 0, usual, lost: 0, late: 0 }, |t, &(_, us)| Taken {
        images: t.images + 1,
        longest: t.longest.max(us),
        usual,
        lost: t.lost + us.saturating_sub(usual),
        late: t.late + usize::from(us > LATE_US),
    })
}

fn seen_until(end: Instant) -> bool {
    let started = Instant::now();
    let seen = || images().back().is_some_and(|i| i.0 >= end);
    while !seen() && started.elapsed() < LONGEST_WAIT {
        std::thread::sleep(Duration::from_millis(5));
    }
    seen()
}

fn during(usual: u32, act: impl FnOnce()) -> (Duration, Option<Taken>) {
    let from = Instant::now();
    act();
    let took = from.elapsed();
    let to = from + took + AFTER;
    (took, seen_until(to + AFTER).then(|| taken(&images(), usual, from, to)))
}

fn one(device: &ID3D12Device, way: Way) -> Option<String> {
    let before = usual(&images(), usize::MAX)?;
    let mut heaps = None;
    let (made, making) = during(before, || heaps = way.make(device));
    let heaps = heaps?;
    for heap in &heaps {
        crate::host::name(heap, || "a heap tried".into());
    }
    let (let_go, leaving) = during(before, || drop(heaps));
    let ms = |took: Duration| took.as_secs_f64() * 1e3;
    let (making, leaving) = (making?, leaving?);
    Some(format!(
        "heaps tried: {}: made in {:.1} ms, {}; let go in {:.1} ms, {}",
        way.said(),
        ms(made),
        making.said(),
        ms(let_go),
        leaving.said()
    ))
}

fn run(every: Duration) {
    crate::platform::ahead_pace::keep("heaps tried", "COROQ_HEAP_AHEAD_PACE");
    let mut ways = WAYS.iter().cycle();
    loop {
        std::thread::sleep(every);
        let Some(host) = crate::host::made() else { continue };
        if !steady(&images(), Instant::now()) {
            continue;
        }
        let Some(&way) = ways.next() else { return };
        match one(&host.device, way) {
            Some(line) => tracing::info!("{line}"),
            None => tracing::info!("heaps tried: {}: not made, or the images were uneven", way.said()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regular(from: Instant, count: u32, us: u32) -> Images {
        (1..=count).map(|i| (from + Duration::from_micros((i * us).into()), us)).collect()
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn the_time_lost_is_what_the_images_meanwhile_take_over_the_usual_one() {
        let start = Instant::now();
        let mut images = regular(start, 40, 16_000);
        let from = start + ms(645);
        images.push_back((start + ms(700), 60_000));
        images.push_back((start + ms(720), 20_000));
        images.push_back((start + ms(736), 16_000));
        images.push_back((start + ms(836), 100_000));
        let usual = usual(&images, 40).expect("regular images before");
        let one = |to| taken(&images, usual, from, to);
        assert_eq!(one(from + ms(40)), Taken { images: 1, longest: 60_000, usual: 16_000, lost: 44_000, late: 1 });
        assert_eq!(one(from + ms(60)), Taken { images: 2, longest: 60_000, usual: 16_000, lost: 48_000, late: 1 });
        assert_eq!(one(from + ms(80)), Taken { images: 3, longest: 60_000, usual: 16_000, lost: 48_000, late: 1 });
        assert_eq!(
            one(from + ms(40)).said(),
            "1 images meanwhile, the longest 60.0 ms for 16.0 usually, 44.0 ms lost, 1 past 33 ms"
        );
    }

    #[test]
    fn an_image_many_times_as_long_as_the_usual_one_leaves_a_whole_line() {
        let start = Instant::now();
        let mut images = regular(start, 40, 21_000);
        let (made, let_go) = (start + ms(845), start + ms(1_000));
        let before = usual(&images, usize::MAX).expect("regular images before");
        images.push_back((start + ms(911), 71_000));
        images.extend((1..=10).map(|i| (start + ms(911 + 21 * i), 21_000)));
        assert_eq!(usual(&images, usize::MAX), None, "after it the images are uneven");
        let making = taken(&images, before, made, made + ms(75));
        assert_eq!((making.longest, making.lost, making.late), (71_000, 50_000, 1));
        let leaving = taken(&images, before, let_go, let_go + ms(41));
        assert_eq!((leaving.longest, leaving.lost, leaving.late), (21_000, 0, 0));
    }

    #[test]
    fn nothing_is_tried_while_the_images_are_uneven_or_have_stopped() {
        let start = Instant::now();
        let end = start + ms(640);
        let mut images = regular(start, 40, 16_000);
        assert!(steady(&images, end + ms(20)) && !steady(&images, end + ms(200)));
        images[30].1 = 60_000;
        assert!(!steady(&images, end + ms(20)));
        assert!(!steady(&regular(start, 31, 16_000), start + ms(500)));
    }

    #[test]
    fn four_small_ones_in_a_row_hold_as_much_as_a_large_one() {
        let _one = crate::host::software_device_alone();
        let host = crate::host::host().expect("a device");
        let made = |way: Way| {
            let heaps = way.make(&host.device).expect("made");
            let bytes: u64 = heaps.iter().map(|h| unsafe { h.GetDesc() }.SizeInBytes).sum();
            (heaps.len(), bytes)
        };
        assert_eq!(made(Way::AsNow(Kind::Upload, LARGE)), (1, LARGE));
        assert_eq!(made(Way::InARow(Kind::Upload, SMALL)), (4, LARGE));
        assert_eq!(made(Way::InARowApart(Kind::Upload, SMALL)), (4, LARGE));
        assert_eq!(made(Way::Nothing), (0, 0));
    }

    #[test]
    fn it_is_asked_for_in_seconds() {
        assert!([None, Some(""), Some("0"), Some("no")].map(asked).iter().all(Option::is_none));
        assert_eq!([Some(" 3 "), Some("0.5")].map(asked), [Some(ms(3_000)), Some(ms(500))]);
    }

    #[test]
    fn each_way_makes_its_heap_and_says_what_the_images_lost() {
        let _one = crate::host::software_device_alone();
        let host = crate::host::host().expect("a device");
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::sleep(ms(4));
                    images().push_back((Instant::now(), 4_000));
                }
            });
            while images().len() < USUAL {
                std::thread::sleep(ms(10));
            }
            let lines: Vec<Option<String>> = WAYS.iter().map(|way| one(&host.device, *way)).collect();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            for (line, way) in lines.iter().zip(WAYS) {
                let line = line.as_deref().unwrap_or_else(|| panic!("{way:?}"));
                assert!(line.starts_with(&format!("heaps tried: {}: made in ", way.said())), "{line}");
                assert!(line.matches("ms lost").count() == 2 && line.contains("; let go in "), "{line}");
            }
        });
    }
}
