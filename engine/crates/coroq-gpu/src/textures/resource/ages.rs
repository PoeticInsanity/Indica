// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::Relaxed;

use super::*;

const SECONDS: [u64; 3] = [1, 10, 60];
const NEVER: usize = SECONDS.len();
const LARGEST: usize = 24;

struct Alike {
    count: u32,
    bytes: u64,
    age: usize,
}

#[derive(Default)]
struct Ages {
    bytes: [[u64; NEVER + 1]; 2],
    twins: [u64; NEVER + 1],
    alike: BTreeMap<[u64; 6], Alike>,
    places: Vec<(usize, usize, u64)>,
}

impl Ages {
    fn add(&mut self, shape: [u64; 6], bytes: u64, age: usize) {
        self.bytes[usize::from(shape[5] & 7 != 0)][age] += bytes;
        let alike = self.alike.entry(shape).or_insert(Alike { count: 0, bytes: 0, age: NEVER });
        alike.count += 1;
        alike.bytes += bytes;
        alike.age = alike.age.min(age);
    }

    fn text(mut self) -> String {
        let [over, held, title] = over_one_another(&mut self.places);
        let [sampled, targets, twins] = [self.bytes[0], self.bytes[1], self.twins].map(|row| row.map(|bytes| bytes >> 20));
        let mut largest: Vec<_> = self.alike.into_iter().collect();
        largest.sort_unstable_by_key(|(_, alike)| Reverse(alike.bytes));
        let largest: Vec<String> = largest
            .iter()
            .take(LARGEST)
            .map(|([width, height, depth, mips, format, flags], alike)| {
                let age = match SECONDS.get(alike.age) {
                    Some(seconds) => format!("under {seconds} s"),
                    None => "longer".to_owned(),
                };
                format!(
                    "{width}x{height}x{depth} {mips} mips f{format} flags {flags:#x}: {}, {} MB, {age}",
                    alike.count,
                    alike.bytes >> 20
                )
            })
            .collect();
        format!(
            "texture objects by the time since their last use, MB under {SECONDS:?} s and over: those drawn or written \
             into {targets:?}, the depth textures' twins {twins:?}, those only read {sampled:?}; outside the alias \
             pool, {over} lie over one another's addresses: {} MB on the card for {} MB of the title's memory; the \
             largest of one shape, how many, their memory and the last use of any: {}",
            held >> 20,
            title >> 20,
            largest.join("; ")
        )
    }
}

fn over_one_another(places: &mut [(usize, usize, u64)]) -> [u64; 3] {
    places.sort_unstable();
    let mut all = [0; 3];
    let mut places = places.iter().copied().peekable();
    while let Some((start, mut end, mut bytes)) = places.next() {
        let mut count = 1;
        while let Some((_, next, more)) = places.next_if(|&(at, ..)| at < end) {
            end = end.max(next);
            bytes += more;
            count += 1;
        }
        if count > 1 {
            all = [all[0] + count, all[1] + bytes, all[2] + (end - start) as u64];
        }
    }
    all
}

fn age(used: u64) -> usize {
    SECONDS.iter().filter(|&&seconds| crate::host::long_ago(used, seconds * 1000, 1)).count()
}

pub(crate) fn text() -> String {
    let mut ages = Ages::default();
    for &at in &textures().objects {
        let r = unsafe { &*(at as *const Resource) };
        let Ok(made) = r.host.made.try_lock() else { continue };
        let Some((host, twin)) = made.as_ref() else { continue };
        let twins = twin.as_ref().map_or(0, |twin| twin.bytes());
        if let Some(twin) = twin {
            ages.twins[age(twin.used.load(Relaxed))] += twins;
        }
        if let Backing::Address(at) = r.backing
            && crate::memory::regions::pool_range_of(at as usize).is_none()
        {
            let end = at as usize + footprint(&r.desc).map_or(0, |all| all.size) as usize;
            ages.places.push((at as usize, end, host.bytes + twins));
        }
        if !host.own_priority {
            continue;
        }
        let d = &r.desc;
        let shape = [
            d.width,
            u64::from(d.height),
            u64::from(d.depth_or_array_size),
            u64::from(d.mip_levels),
            u64::from(d.format),
            u64::from(d.flags),
        ];
        ages.add(shape, host.bytes, age(last_used(r, host)));
    }
    ages.text()
}

#[test]
fn targets_and_read_textures_are_told_apart_and_the_largest_shapes_come_first() {
    let mut ages = Ages::default();
    ages.add([3840, 2160, 1, 1, 28, 0x5], 32 << 20, 0);
    ages.add([256, 256, 1, 9, 98, 0], 1 << 20, 1);
    ages.twins[2] = 5 << 20;
    for age in [NEVER, 2] {
        ages.add([1024, 1024, 1, 1, 42, 0x30_0004], 8 << 20, age);
    }
    let said = ages.text();
    assert!(said.contains("into [32, 0, 8, 8], the depth textures' twins [0, 0, 5, 0], those only read [0, 1, 0, 0]"), "{said}");
    let order = [
        "3840x2160x1 1 mips f28 flags 0x5: 1, 32 MB, under 1 s",
        "1024x1024x1 1 mips f42 flags 0x300004: 2, 16 MB, under 60 s",
        "256x256x1 9 mips f98 flags 0x0: 1, 1 MB, under 10 s",
    ];
    let at = order.map(|one| said.find(one).unwrap_or_else(|| panic!("{one} in {said}")));
    assert!(at.is_sorted(), "{said}");
}

#[test]
fn textures_over_one_anothers_addresses_are_counted_with_the_memory_they_would_share() {
    let mut places = vec![(300, 340, 40), (100, 160, 60), (0, 100, 100), (320, 420, 100), (330, 335, 5), (500, 600, 100)];
    assert_eq!(over_one_another(&mut places), [3, 145, 120]);
    assert_eq!(over_one_another(&mut places[..1]), [0; 3]);
}
