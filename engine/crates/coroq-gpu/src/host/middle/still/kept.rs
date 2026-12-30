// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::{above, far, panes};
use super::alike::{self, Asked};
use super::Wait;
use super::programs::{BEGINS_MARKS, ONLY_ONCE, PROBES, STRANDS_GROWN};
use super::shorter::{FAR, FOG, LASERS, LIGHT, PANES, RAYS, SHADOWS, SKINS, SKY};
use crate::diag::turns::Turns;
use crate::host::{FastMap, FastSet};
use crate::presentation::middle_image;
use crate::presentation::upscale::rr::beer;
use crate::raytracing::absent;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_KEEPS";
pub(super) const SLICES_OF_THE_SUN: u32 = 4;

const FAMILIES: [&str; 9] = [
    "launches for the shapes the rays meet",
    "for the bodies' skins",
    "for the sky's reflection map",
    "for the sun's shadows",
    "for the lamps' shadows",
    "for the light the rays bring",
    "for the fog",
    "for what the water and the panes mirror",
    "for the shadows the rays find far away",
];

static TURNS: Turns = Turns::of(SWITCH);
static LEFT_OUT: [AtomicU64; FAMILIES.len()] = [const { AtomicU64::new(0) }; FAMILIES.len()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    Image,
    Probes,
    Rays,
    Skins,
    Sky,
    Shadows,
    Light,
    Fog,
    Panes,
    Far,
    Alike(u8),
    Levels,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Keeps {
    pub(super) rays: bool,
    pub(super) skins: bool,
    pub(super) sky: bool,
    pub(super) sun: bool,
    pub(super) lamps: bool,
    pub(super) light: bool,
    pub(super) fog: bool,
    pub(super) panes: bool,
    pub(super) far: bool,
    pub(super) lasers: bool,
    pub(super) moving: bool,
}

impl Keeps {
    fn read(value: &str) -> (Keeps, Vec<&str>) {
        let (mut keeps, mut unknown) = (Keeps::default(), Vec::new());
        for word in value.split([',', '+', ' ']).map(str::trim).filter(|word| !word.is_empty() && *word != "0") {
            match word {
                "rays" => keeps.rays = true,
                "skins" => keeps.skins = true,
                "sky" => keeps.sky = true,
                "sun" => keeps.sun = true,
                "lamps" => keeps.lamps = true,
                "light" => keeps.light = true,
                "fog" => keeps.fog = true,
                "moving" => keeps.moving = true,
                _ => unknown.push(word),
            }
        }
        (keeps, unknown)
    }

    fn with_rays_of_its_own(self) -> Keeps {
        Keeps { light: false, panes: false, ..self }
    }

    pub(super) fn any(self) -> bool {
        self.poses() || self.sky || self.shadows() || self.light || self.fog || self.far
    }

    pub(super) fn poses(self) -> bool {
        self.rays || self.skins
    }

    pub(super) fn shadows(self) -> bool {
        self.sun || self.lamps
    }

    pub(super) fn shadows_onto(self, map: [u32; 2]) -> bool {
        self.sun && is_the_suns(map) || self.lamps && is_a_lamps(map)
    }
}

pub(super) fn is_the_suns([width, height]: [u32; 2]) -> bool {
    height == SLICES_OF_THE_SUN * width
}

pub(super) fn is_a_lamps([width, height]: [u32; 2]) -> bool {
    width == height
}

pub(super) fn keeps() -> Keeps {
    static KEEPS: OnceLock<Keeps> = OnceLock::new();
    *KEEPS.get_or_init(|| {
        let asked = middle_image::given(SWITCH).unwrap_or_default();
        let (keeps, unknown) = Keeps::read(&asked);
        let keeps = Keeps { panes: keeps.light && panes::asked(), far: far::asked(), lasers: far::asked() && above::asked(), ..keeps };
        let traced_again = keeps.light && beer::armed();
        if traced_again {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the light the rays bring and what the water and the panes mirror are traced again in it, and \
                 not carried over, while beer's reflections are on ({})",
                beer::SWITCH
            );
        }
        let keeps = if traced_again { keeps.with_rays_of_its_own() } else { keeps };
        if keeps.any() || !unknown.is_empty() {
            tracing::info!(
                target: "coroq_gpu::host",
                ?keeps,
                not_known = unknown.join(","),
                "the image in the middle also takes these from the title's image, the shapes and the skins only when no body goes \
                 on, the shadows only when nothing moves by a millimetre either, or always with \"moving\"; the light the rays \
                 bring is carried to where its points are seen from the image in the middle, and the shapes are then kept \
                 whatever goes on, unless the skins are asked for too; the fog is carried over the same way \
                 ({SWITCH}=rays,skins,sky,sun,lamps,light,fog[,moving]; 0: none of them)"
            );
        }
        keeps
    })
}

fn programs(keeps: Keeps, alike: Asked) -> FastMap<u64, Of> {
    let mut all = FastMap::default();
    let mut put = |programs: &[u64], of: Of| programs.iter().for_each(|&program| _ = all.insert(program, of));
    let families = [
        (keeps.shadows(), SHADOWS, Of::Shadows),
        (keeps.rays, RAYS, Of::Rays),
        (keeps.skins, SKINS, Of::Skins),
        (keeps.sky, SKY, Of::Sky),
        (keeps.light, LIGHT, Of::Light),
        (keeps.fog, FOG, Of::Fog),
        (keeps.panes, PANES, Of::Panes),
        (keeps.far, FAR, Of::Far),
        (keeps.lasers, LASERS, Of::Far),
        (keeps.panes, absent::shades_what_is_hit(), Of::Panes),
    ];
    for (asked, programs, of) in families {
        if asked {
            put(programs, of);
        }
    }
    alike.families().for_each(|(programs, of)| put(programs, of));
    ONLY_ONCE.iter().for_each(|programs| put(programs, Of::Image));
    put(PROBES, Of::Probes);
    all
}

pub(super) fn has_its_turn() -> bool {
    TURNS.on_in_flight()
}

pub(super) fn of(program: u64) -> Option<Of> {
    #[cfg(test)]
    if let Some(of) = for_test::of(program) {
        return Some(of);
    }
    #[cfg(test)]
    let program = for_test::stood_for(program);
    static ALL: OnceLock<FastMap<u64, Of>> = OnceLock::new();
    ALL.get_or_init(|| programs(keeps(), alike::asked())).get(&program).copied()
}

pub(super) fn is_of_the_fog(program: u64) -> bool {
    #[cfg(test)]
    if for_test::of(program) == Some(Of::Fog) {
        return true;
    }
    static ALL: OnceLock<FastSet<u64>> = OnceLock::new();
    ALL.get_or_init(|| FOG.iter().copied().collect()).contains(&program)
}

pub(super) fn grows_hair(program: u64) -> bool {
    #[cfg(test)]
    if for_test::grows_hair(program) {
        return true;
    }
    static ALL: OnceLock<FastSet<u64>> = OnceLock::new();
    ALL.get_or_init(|| STRANDS_GROWN.iter().copied().collect()).contains(&program)
}

pub(super) fn carried_with(of: Of) -> Option<Wait> {
    match of {
        Of::Light => Some(Wait::Light),
        Of::Fog => Some(Wait::Fog),
        Of::Panes => Some(Wait::Panes),
        Of::Far => Some(Wait::Far),
        _ => None,
    }
}

pub(super) fn begins_marks(program: u64) -> bool {
    program == BEGINS_MARKS
}

pub(super) fn note(of: Of, map: Option<[u32; 2]>) {
    let family = match of {
        Of::Image | Of::Probes | Of::Alike(_) | Of::Levels => return,
        Of::Rays => 0,
        Of::Skins => 1,
        Of::Sky => 2,
        Of::Shadows => 3 + usize::from(!map.is_some_and(is_the_suns)),
        Of::Light => 5,
        Of::Fog => 6,
        Of::Panes => 7,
        Of::Far => 8,
    };
    LEFT_OUT[family].fetch_add(1, Ordering::Relaxed);
}

pub(super) fn noted() -> String {
    let each = FAMILIES.iter().zip(&LEFT_OUT).map(|(family, count)| (family, count.load(Ordering::Relaxed)));
    let said: Vec<String> = each.filter(|(_, count)| *count > 0).map(|(family, count)| format!("{count} {family}")).collect();
    if said.is_empty() { String::new() } else { format!(" (recorded since the start: {})", said.join(", ")) }
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{Keeps, Of};
    use std::sync::Mutex;

    static PROGRAMS: Mutex<Vec<(u64, Of)>> = Mutex::new(Vec::new());
    static GROWS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    static STAND_FOR: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

    pub(super) fn of(program: u64) -> Option<Of> {
        super::super::super::lock(&PROGRAMS).iter().find(|(known, _)| *known == program).map(|&(_, of)| of)
    }

    pub(super) fn grows_hair(program: u64) -> bool {
        super::super::super::lock(&GROWS).contains(&program)
    }

    pub(in crate::host::middle) fn stood_for(program: u64) -> u64 {
        super::super::super::lock(&STAND_FOR).iter().find(|(known, _)| *known == program).map_or(program, |&(_, of)| of)
    }

    pub(crate) fn stands_for(program: &str, title_s: u64) {
        let program = u64::from_str_radix(program, 16).expect("the hash of a program");
        super::super::super::lock(&STAND_FOR).push((program, title_s));
    }

    pub(crate) fn stands(program: &str) {
        put(program, Of::Image);
    }

    pub(crate) fn grows(program: &str) {
        stands(program);
        super::super::super::lock(&GROWS).push(u64::from_str_radix(program, 16).expect("the hash of a program"));
    }

    pub(crate) fn kept(program: &str, family: &str) {
        let of = match family {
            "shadows" => Of::Shadows,
            "light" => Of::Light,
            "fog" => Of::Fog,
            "panes" => Of::Panes,
            "far" => Of::Far,
            "clouds" => Of::Alike(0),
            "levels" => Of::Levels,
            _ => Of::Rays,
        };
        put(program, of);
    }

    fn put(program: &str, of: Of) {
        let program = u64::from_str_radix(program, 16).expect("the hash of a program");
        super::super::super::lock(&PROGRAMS).push((program, of));
    }

    #[test]
    fn what_is_kept_is_read_from_its_names() {
        let read = |value| Keeps::read(value).0;
        assert_eq!([read(""), read("0"), read("shadows")], [Keeps::default(); 3]);
        assert_eq!(read("rays, sky"), Keeps { rays: true, sky: true, ..Keeps::default() });
        assert_eq!(read("lamps+moving"), Keeps { lamps: true, moving: true, ..Keeps::default() });
        assert_eq!(read("light"), Keeps { light: true, ..Keeps::default() });
        assert_eq!(read("light,rays,fog"), Keeps { rays: true, light: true, fog: true, ..Keeps::default() });
        assert_eq!(Keeps::read("sun,clouds,sky").1, ["clouds"]);
        assert!(read("sun").any() && read("rays").any() && read("light").any() && read("fog").any() && !read("moving").any());
    }

    #[test]
    fn beers_reflections_leave_no_ray_of_the_image_in_the_middle_out() {
        use super::{Asked, FAR, LASERS, beer, programs};
        let asked = Keeps { panes: true, far: true, lasers: true, ..Keeps::read("light,rays,fog").0 };
        let own = asked.with_rays_of_its_own();
        assert_eq!(own, Keeps { rays: true, fog: true, far: true, lasers: true, ..Keeps::default() });
        let [carried, traced] = [asked, own].map(|keeps| programs(keeps, Asked::default()));
        let of = |all: &super::FastMap<u64, Of>, wanted: Of| all.iter().filter(|(_, of)| **of == wanted).count();
        assert!([Of::Light, Of::Panes].into_iter().all(|family| of(&carried, family) > 0 && of(&traced, family) == 0));
        assert!([Of::Rays, Of::Fog, Of::Far].into_iter().all(|family| of(&carried, family) == of(&traced, family)));
        assert_eq!(of(&traced, Of::Far), FAR.len() + LASERS.len(), "the far shadows and the lasers' are carried over all the same");
        let followed = || carried.keys().filter(|&&program| beer::follows(program).is_some());
        assert!(followed().count() > 0 && followed().all(|program| !traced.contains_key(program)));
        let ends = || super::super::super::light::for_test::programs();
        assert!(ends().count() > 6 && ends().all(|program| carried.contains_key(&program) && !traced.contains_key(&program)));
        let left_out = |program: &u64| super::ONLY_ONCE.iter().any(|once| once.contains(program));
        assert!(super::LIGHT.iter().chain(super::PANES).all(|program| !traced.contains_key(program) || left_out(program)));
        let still = Keeps { sun: true, lamps: true, skins: true, sky: true, ..own };
        let most = programs(still, Asked::whole());
        assert!(super::LIGHT.iter().chain(super::PANES).all(|program| !most.contains_key(program) || left_out(program)));
        assert!(followed().chain(&ends().collect::<Vec<_>>()).all(|program| !most.contains_key(program)), "whatever else is kept");
    }

    #[test]
    fn beers_rays_are_traced_again_whatever_is_said_of_the_other_mirrors() {
        use super::super::super::light::for_test::{follows, programs};
        use super::{beer, keeps};
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        const ARMED: &str = "COROQ_TEST_BEER_IS_ARMED";
        const EVERY_MIRROR: &str = "COROQ_MIDDLE_IMAGE_EVERY_MIRROR";
        if !is_the_child() {
            for [armed, every_mirror] in [["0", "0"], ["0", "1"], ["1", "0"], ["1", "1"]] {
                let set = [(super::SWITCH, "light"), (ARMED, armed), (EVERY_MIRROR, every_mirror)];
                in_a_process_with(module_path!(), "beers_rays_are_traced_again_whatever_is_said_of_the_other_mirrors", false, &set);
            }
            return;
        }
        let [armed, every_mirror] = [ARMED, EVERY_MIRROR].map(|name| std::env::var(name).is_ok_and(|said| said == "1"));
        if armed {
            beer::arm(Ok(()));
        }
        let (followed, all) = (programs().filter(|&program| follows(program)).count(), programs().count());
        assert!(followed > 0 && (followed == all) == every_mirror, "{followed} of {all}");
        assert_eq!([keeps().light, keeps().panes].contains(&true), !armed);
        assert!(programs().all(|program| super::of(program) == (!armed).then_some(Of::Light)));
    }

    #[test]
    fn the_shadows_of_the_sun_and_of_the_lamps_are_told_apart_by_their_map() {
        let sun = Keeps { sun: true, ..Keeps::default() };
        let lamps = Keeps { lamps: true, ..Keeps::default() };
        for map in [[2048, 8192], [1024, 4096]] {
            assert!(sun.shadows_onto(map) && !lamps.shadows_onto(map), "{map:?}");
        }
        for map in [[512, 512], [1024, 1024], [2048, 2048]] {
            assert!(!sun.shadows_onto(map) && lamps.shadows_onto(map), "{map:?}");
        }
        let both = Keeps { sun: true, ..lamps };
        for picture in [[1920, 1080], [2560, 1440], [3440, 1440], [1080, 1920]] {
            assert!(!both.shadows_onto(picture), "{picture:?} is no shadow map");
        }
    }

    #[test]
    fn a_family_is_kept_only_where_it_is_asked_for() {
        use super::{Asked, FAR, FOG, LASERS, LIGHT, PANES, RAYS, SHADOWS, SKINS, SKY, absent, programs};
        let more = Keeps { fog: true, panes: true, far: true, lasers: true, ..Keeps::default() };
        let asked = Keeps { rays: true, skins: true, sky: true, lamps: true, light: true, ..more };
        let [whole, all] = [Keeps::default(), asked].map(|keeps| programs(keeps, Asked::default()));
        let families = [
            (RAYS, Of::Rays),
            (SKINS, Of::Skins),
            (SHADOWS, Of::Shadows),
            (SKY, Of::Sky),
            (LIGHT, Of::Light),
            (FOG, Of::Fog),
            (PANES, Of::Panes),
            (FAR, Of::Far),
            (LASERS, Of::Far),
            (absent::shades_what_is_hit(), Of::Panes),
        ];
        for (family, of) in families {
            assert!(family.is_sorted_by(|a, b| a < b));
            assert!(family.iter().all(|program| all[program] == whole.get(program).copied().unwrap_or(of)), "{of:?}");
            assert!(family.iter().any(|program| !whole.contains_key(program)), "{of:?}");
        }
        assert!(whole.iter().all(|(program, of)| all[program] == *of));
        let mut carried = super::super::super::light::for_test::programs();
        assert!(carried.all(|program| all[&program] == Of::Light), "what is carried over would be made again over it");
        let every_point: [u64; 9] = [
            0x2cc4_c197_ee29_e291,
            0xfd83_93c7_f4e0_e3da,
            0x7168_dd78_1ca7_efb9,
            0xb1ef_93ea_4cf2_4e66,
            0xc2e7_9432_ea3a_a5fe,
            0xc6e2_5bcb_f786_246b,
            0x5bd8_c98d_531f_1ffb,
            0xdce0_85c0_7b94_14b6,
            0x6fad_2980_c277_4c90,
        ];
        assert!(every_point.iter().all(|program| all[program] == Of::Light), "made again for what is carried over");
        let blurs_and_keeps_at_once = 0x2d16_a9b3_0ad8_b6bb;
        assert!(!all.contains_key(&blurs_and_keeps_at_once), "left out, it would leave the title's own reflections");
        let far = super::far::for_test::programs();
        assert!(FAR.iter().all(|program| far.contains(program)), "nothing else is left out and not carried over");
        assert!(far.iter().all(|program| all[program] == Of::Far), "what is followed is left out");
        let [tiles, ends] = super::panes::for_test::tiles_and_ends();
        assert!(ends.iter().all(|program| all[program] == Of::Panes), "what stands in for the ends would run beside them");
        assert!(tiles.iter().all(|program| !all.contains_key(program)), "the image in the middle has tiles of its own");
        assert!(super::super::super::histories::WRITE_OVER_THEIR_LAST.iter().all(|program| !all.contains_key(program)));
        let alike = programs(asked, Asked::whole());
        for (family, of) in Asked::whole().families() {
            assert!(family.iter().all(|program| alike[program] == of), "{of:?}: left out whatever else is kept");
        }
        let others = || all.iter().filter(|(program, _)| !SKY.contains(program));
        assert!(others().all(|(program, of)| alike[program] == *of));
    }
}
