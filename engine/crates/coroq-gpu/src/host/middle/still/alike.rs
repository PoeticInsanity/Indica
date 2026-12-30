// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use super::kept::Of;
use super::shorter::SKY;
use super::unread::UNREAD;
use crate::diag::turns::Turns;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_ALIKE";
const PARTS: usize = 6;
const KINDS: usize = PARTS + 1;
const GOES_WITH_THEM: usize = PARTS;

const ALL: [(&str, &[u64], &str); PARTS] = [
    ("clouds", CLOUDS, "for the clouds and the air"),
    ("water", WATER, "for the water and the puddles"),
    ("colours", COLOURS, "for the tables of colours"),
    ("sky", SKY, "for the light of the sky"),
    ("unread", UNREAD, "whose results nothing reads in it"),
    ("network", NETWORK, "for what a network of the title works out"),
];

const CLOUDS: &[u64] = &[
    0x0908c3a85098c08c, 0x136986812880cead, 0x1f69e52b2cb228b9, 0x26b8bbb2e7ae4dc6, 0x3ba43788837929e2, 0x4ceef06fab7b49dc,
    0x53e3931a17a13ac5, 0x545138fdb1d94e1b, 0x5aaa5696da08522b, 0x5b2ce592c3a5dd09, 0x6336cb3769fc53d7, 0x73f5ecacf7b91cad,
    0x89106710b9d623ca, 0xc646797e77de849a, 0xef05293f6107fc99, 0xf42a5dca3107b08e,
];

const WATER: &[u64] = &[
    0x0b5f4364e06ab9c9, 0xa521527aeaccfb0e, 0xb75f06eeffbba0d3, 0xb774c4cd8f38d36a, 0xd06105cf021a905c, 0xe2945217ae6bb2de,
    0xfd8deb863c521eea,
];

const COLOURS: &[u64] = &[
    0x052a2316a03b9ba1, 0x0560ac646b358460, 0x0a7786dbdb402c02, 0x1a0a305c61e851fe, 0x1f4ca3208920a79e, 0x358af4aa959a170b,
    0x3edbb468dfb1d02b, 0x459e1091d35997d0, 0x474db64ab6b90210, 0x497f59fd986aaebb, 0x4c0ac499ad613809, 0x522f31b5b597066d,
    0x540d10a20f3e07ef, 0x5418e25533411a0a, 0x55daf2b13401e6ac, 0x56a4ccd7485ca6c1, 0x58ff7d703cd65090, 0x6a2b9ab638f6567e,
    0x705dcca53f3f0188, 0x71b5882621abb4a8, 0x7b50effc12fcd5b9, 0x9cf35ba02ea589f6, 0xa133bf0a24aff410, 0xa7d763b07d578624,
    0xb8640eab58432663, 0xc1802ff4fd0ec2e5, 0xc381deaed1adb29e, 0xd063d9204b96af62, 0xf5f3e7a4fd114860, 0xf76d0645aef65f3a,
    0xff4dec1a54f84c6a,
];

const NETWORK: &[u64] = &[
    0x0709e8356abd9082, 0x088735d999e0c9f4, 0x0aa7934094794dbf, 0x13c8daa0bad76f2a, 0x164a8fa92a2c699f, 0x17fba369586b4b79,
    0x1c149749f2e45123, 0x20888698baa6ea53, 0x21e30428bed8410d, 0x24a83bd1f400880f, 0x25c0eac2493ca478, 0x2666062bd7f4c95d,
    0x276807e09cc5ac96, 0x2d2bf473555f8dd5, 0x305809281f57812f, 0x38a65783327c30b6, 0x3931481a3e2ff49f, 0x3a738c1d82dd3fe3,
    0x3d65925d7cd4a39a, 0x3eed5349508763fb, 0x433e7b2c5496ceea, 0x44679bc29abcf17a, 0x52a3f6d2c90c9919, 0x5a07a7d6687e7087,
    0x5a8a378f351c86c3, 0x5b10547f431b1355, 0x5e5d98e4ff3a7cf9, 0x60c4f9d76c3aed89, 0x66177c4264e3c6bc, 0x6831220e1ed5878f,
    0x6a04b371a8e26853, 0x6b176df5514d9a3f, 0x6b1ec09dad51d662, 0x6b60e7642632c2b9, 0x6eea8cd13a310ddc, 0x7031554d409c394f,
    0x7519e7515cb3d703, 0x77c639e3289f168d, 0x7a38ed7f5205f384, 0x7de0f9db96ddd295, 0x7dfd9a07e164f011, 0x8184d60481fa0125,
    0x862579ca496e9d31, 0x918081d4df02c5bc, 0x94ed3044f86cc704, 0x95efe597345a9e17, 0xa06ef09446bd6e70, 0xa26a38d61f256901,
    0xaaf7da7a94dc72a9, 0xb22a16a178976e1b, 0xc41ee78453b1eed8, 0xd4bc666022520dfd, 0xd603b4c3b6505026, 0xe45172602f6280b6,
    0xe4576c6eca0f8ce3, 0xe4d850a7baf18270, 0xe52a6557e730c889, 0xe72489e94f2e167a, 0xe8820cb254b5c681, 0xeb109d093eb4ddbe,
    0xf3a16846866f61ab, 0xf42156fd1b46c292, 0xf8425d3c03df62a0, 0xfcbb2e25040a325b, 0xfd49b6d7aca608d3,
];

const LEVELS: &[u64] = &[
    0x13dfdd3b1136e407, 0x1bdddac2bd0b6ad8, 0x1d877ce3d6275b08, 0x1eebe60198db43ed, 0x25a22c5683e1d1e8, 0x3c2bb29e903fdb38,
    0x40f2f9ed6d702c11, 0x42dc3971291738cc, 0x567be080f5758afe, 0x598df1887bc9ef69, 0x59c954da37bd8ee7, 0x6ab847c8ba379833,
    0x6e4749fc291098b4, 0x6ef74cd68c18dc17, 0x739dabc239f1dfca, 0x754e38ca2378a43e, 0x79ad50d3044e9b2f, 0x7f6bccdca1b81e79,
    0x88994c3496045f51, 0x9c264b3402cfedba, 0x9f663c16f4ba7f37, 0xabf6be71893a9276, 0xac0c08c9f3f6e2b0, 0xad3385fef83fdf3c,
    0xb68f0931f1f47e61, 0xce9f02bd6f8ba5d9, 0xcedbff472d562f54, 0xcf221d361747421d, 0xd2232744ac33b9b2, 0xde525ef36ccc39a7,
    0xe11233923e92d901, 0xe726596d7b069af9,
];

static TURNS: Turns = Turns::of(SWITCH);
static IMAGES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static PASSES: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];
static FILLS_ANY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Asked([bool; PARTS]);

impl Asked {
    fn read(value: &str) -> (Asked, Vec<&str>) {
        let (mut asked, mut unknown) = ([false; PARTS], Vec::new());
        for word in value.split([',', '+', ' ']).map(str::trim).filter(|word| !word.is_empty()) {
            match (word, ALL.iter().position(|(name, ..)| *name == word)) {
                ("1" | "on" | "all", _) => asked = [true; PARTS],
                ("0" | "off", _) => {}
                (_, Some(part)) => asked[part] = true,
                _ => unknown.push(word),
            }
        }
        (Asked(asked), unknown)
    }

    #[cfg(test)]
    pub(super) fn whole() -> Asked {
        Asked([true; PARTS])
    }

    pub(super) fn any(self) -> bool {
        self.0.contains(&true)
    }

    pub(super) fn families(self) -> impl Iterator<Item = (&'static [u64], Of)> {
        let parts = ALL.iter().enumerate().filter(move |&(part, _)| self.0[part]);
        let levels = self.any().then_some((LEVELS, Of::Levels));
        parts.map(|(part, &(_, programs, _))| (programs, Of::Alike(part as u8))).chain(levels)
    }
}

pub(super) fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let value = middle_image::given(SWITCH).unwrap_or_default();
        let (asked, unknown) = Asked::read(&value);
        if asked.any() || !unknown.is_empty() {
            let parts: Vec<&str> = ALL.iter().zip(asked.0).filter(|(_, asked)| *asked).map(|((name, ..), _)| *name).collect();
            tracing::info!(
                target: "coroq_gpu::host",
                parts = parts.join(","),
                not_known = unknown.join(","),
                "the image in the middle goes without what comes out the same half a step on: the clouds, the ripples of the \
                 water, the tables of colours, the light of the sky, what a network of the title works out from the same numbers, \
                 and without what nothing reads in it: where the puddles are deep, whether the sun is seen, how bright the \
                 picture is ({SWITCH}=clouds,water,colours,sky,unread,network, or 1 for all of them; nothing by default)"
            );
        }
        asked
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::host) struct Alike {
    goes_again: bool,
    left_out: bool,
    cut: bool,
    passes: [u32; KINDS],
}

impl Alike {
    pub(in crate::host) fn is_left_out(&mut self) -> bool {
        if !self.goes_again && !self.left_out {
            self.left_out = TURNS.on_in_flight();
            self.goes_again = !self.left_out;
        }
        self.left_out
    }

    pub(in crate::host) fn note(&mut self, kind: usize) {
        self.passes[kind] += 1;
        if !fills_any() {
            FILLS_ANY.store(true, Relaxed);
        }
    }

    pub(in crate::host) fn is_cut(&mut self) {
        self.cut = true;
    }

    pub(in crate::host) fn with(self, more: Alike) -> Alike {
        Alike {
            goes_again: self.goes_again || more.goes_again,
            left_out: self.left_out || more.left_out,
            cut: self.cut || more.cut,
            passes: std::array::from_fn(|kind| self.passes[kind] + more.passes[kind]),
        }
    }

    pub(in crate::host) fn goes_both_ways(self) -> bool {
        self.cut || self.goes_again && self.left_out
    }

    pub(in crate::host) fn count(self) {
        if self.goes_again || self.left_out {
            IMAGES[usize::from(self.left_out)].fetch_add(1, Relaxed);
            PASSES.iter().zip(self.passes).for_each(|(all, passes)| _ = all.fetch_add(passes.into(), Relaxed));
        }
    }
}

pub(super) fn fills_any() -> bool {
    FILLS_ANY.load(Relaxed)
}

pub(super) fn kind_of(of: Of) -> Option<usize> {
    match of {
        Of::Alike(part) => Some(part.into()),
        Of::Levels => Some(GOES_WITH_THEM),
        _ => None,
    }
}

pub(super) fn clear() -> usize {
    GOES_WITH_THEM
}

pub(super) fn taken() -> String {
    let images = IMAGES.each_ref().map(|count| count.swap(0, Relaxed));
    let passes = PASSES.each_ref().map(|count| count.swap(0, Relaxed));
    said(images, passes)
}

fn said([again, left_out]: [u64; 2], passes: [u64; KINDS]) -> String {
    if again + left_out == 0 {
        return String::new();
    }
    let in_each = |passes: u64| passes as f64 / left_out.max(1) as f64;
    let names = ALL.iter().map(|(_, _, what)| *what).chain(["levels and clears that go with them"]);
    let kinds: Vec<String> =
        names.zip(passes).filter(|(_, passes)| *passes > 0).map(|(what, passes)| format!("{:.1} {what}", in_each(passes))).collect();
    format!(
        "; what comes out the same in both left out of {left_out} of {} images, {:.1} passes in each{}{} ({SWITCH})",
        again + left_out,
        in_each(passes.iter().sum()),
        if kinds.is_empty() { "" } else { ": " },
        kinds.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::middle::histories::WRITE_OVER_THEIR_LAST;
    use crate::host::middle::still::programs::ONLY_ONCE;

    #[test]
    fn what_comes_out_the_same_is_read_from_its_names() {
        let read = |value| Asked::read(value).0.0;
        assert_eq!([read(""), read("0"), read("rain")], [[false; PARTS]; 3], "nothing unless it is asked for");
        assert_eq!([read("1"), read("all"), read("sky,unread,colours network water+clouds")], [[true; PARTS]; 3]);
        assert_eq!(read("water, sky"), [false, true, false, true, false, false]);
        assert_eq!(Asked::read("clouds,rain,1").1, ["rain"]);
        assert!(!Asked::default().any() && Asked::default().families().count() == 0);
        assert_eq!(Asked::read("water").0.families().map(|(_, of)| of).collect::<Vec<_>>(), [Of::Alike(1), Of::Levels]);
    }

    #[test]
    fn what_comes_out_the_same_is_in_no_other_list() {
        let mut all: Vec<u64> = Asked::whole().families().flat_map(|(programs, _)| programs.iter().copied()).collect();
        assert!([CLOUDS, WATER, COLOURS, SKY, UNREAD, NETWORK, LEVELS].iter().all(|programs| programs.is_sorted_by(|a, b| a < b)));
        let others = || ONLY_ONCE.iter().copied().chain([&WRITE_OVER_THEIR_LAST[..]]);
        assert!(!all.iter().any(|program| others().any(|programs| programs.contains(program))));
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count, "a program in two parts");
    }

    #[test]
    fn a_list_goes_one_way_and_an_image_whose_lists_go_two_ways_is_told_apart() {
        let mut list = Alike::default();
        assert!(!list.goes_both_ways() && list.is_left_out() && list.is_left_out());
        list.note(1);
        list.note(GOES_WITH_THEM);
        let goes_again = Alike { goes_again: true, ..Alike::default() };
        assert!(!{ goes_again }.is_left_out(), "a list keeps to the way it began");
        let image = Alike::default().with(list).with(list);
        assert_eq!((image.passes, image.goes_both_ways()), ([0, 2, 0, 0, 0, 0, 2], false));
        assert!(image.with(Alike::default()) == image && image.with(goes_again).goes_both_ways());
        assert!(!goes_again.with(goes_again).goes_both_ways());
        list.is_cut();
        assert!(goes_again.with(list).goes_both_ways() && image.with(list).goes_both_ways(), "another program fills it too");
    }

    #[test]
    fn the_passes_left_out_are_said_for_each_image_and_each_part() {
        assert_eq!(said([0; 2], [0; KINDS]), "");
        let line = said([10, 4], [48, 20, 0, 12, 0, 0, 60]);
        assert!(line.contains(" left out of 4 of 14 images, 35.0 passes in each: 12.0 for the clouds and the air, 5.0 for the water"), "{line}");
        assert!(line.contains(", 3.0 for the light of the sky, 15.0 levels and clears that go with them"), "{line}");
        assert!(!line.contains("colours"), "{line}");
        assert!(said([3, 0], [0; KINDS]).contains(" left out of 0 of 3 images, 0.0 passes in each (COROQ_"));
    }
}
