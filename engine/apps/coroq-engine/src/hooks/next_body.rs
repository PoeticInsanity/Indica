// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::_mm_sfence;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use coroq_hle::modules::input::gameinput::driving;
use coroq_hle::{TitleBody, TitleLimb};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NEXT_BODY";

const PLAYER: usize = 0xAB5_6E38;
const POSED: usize = 0x4E2_58A0;
const POSED_BYTES: [u8; 13] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0xE8, 0x43, 0x00, 0x00, 0x00];
const FILL: usize = 0x534_DBA0;
const FILL_BYTES: [u8; 19] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xD8, 0x00, 0x00, 0x00];
const DRAWN_BY: usize = 0x35B_3F4C;
const DRAWN_BY_BYTES: [u8; 5] = [0xE8, 0x2F, 0xD7, 0xDF, 0xFC];
const DRAW: usize = 0x3B_1680;
const POSED_BY: [(usize, [u8; 5]); 3] = [
    (0x4DA_4781, [0xE8, 0xDA, 0x04, 0x00, 0x00]),
    (0x48B_49DB, [0xE8, 0x80, 0x02, 0x4F, 0x00]),
    (0x48B_45C4, [0xE8, 0x97, 0x06, 0x4F, 0x00]),
];
const PLAY: usize = 0x4DA_4C60;
const PEOPLE: usize = 0x646_E7E0;
const DRAWS: [usize; 2] = [0x10, 0x35B_3B30];

const CARD: usize = 0x28;
const KIND: usize = 0x30;
const PERSON: u8 = 3;
const AXES: usize = 0x40;
const PLACE: usize = 0x70;
const TILE: usize = 0x7C;
const TILE_LONG: f64 = 32.0;
const APART: usize = 0xD8;

const SHAPE: usize = 0x150;
const GROUP: usize = 0x248;
const OTHERS: usize = 0x268;
const DRAWN: usize = 0x2E8;
const LEVEL: usize = 0x2EC;
const LEVELS: usize = 4;
const MOST_OTHERS: usize = 4;

const LIST: usize = 0xB0;
const COUNTS: usize = 0xB8;
const OTHER_LISTS: usize = 0x178;
const OTHER_COUNT: usize = 0x198;

const NAMES: usize = 0x18;
const BONES: usize = 0x1D4;
const AT_REST: usize = 0x30;
const AT_REST_COUNT: usize = 0x1D0;
const OTHERS_AT_REST: usize = 0x1A0;
const REST: usize = 64;
const MOST_BONES: usize = 1024;

const HEAD: u32 = 0x34C5_3E77;
const HANDS: [u32; 2] = [0x81D2_D8BE, 0x3331_F5D7];
const CHEST: u32 = 0x2B3F_A955;
const WAIST: u32 = 0xA102_C66A;
const HIPS: u32 = 0x8133_DE19;
const THIGHS: [u32; 2] = [0x364E_7F26, 0x3314_F242];
const FOREARMS: [u32; 2] = [0xB409_B89D, 0x052E_A8FA];
const SHOULDER: u32 = 0x6CAA_DF4D;
const UPPER_ARMS: [u32; 2] = [0x0295_D8F8, 0x3363_E579];
const CALVES: [u32; 2] = [0xD1BD_2D01, 0xAF6F_89C0];
const FEET: [u32; 2] = [0xAFCE_3373, 0x3EC3_BB37];
const CARRIERS: [u32; 17] = [
    HANDS[0],
    HANDS[1],
    HEAD,
    CHEST,
    WAIST,
    HIPS,
    THIGHS[0],
    THIGHS[1],
    FOREARMS[0],
    FOREARMS[1],
    SHOULDER,
    UPPER_ARMS[0],
    UPPER_ARMS[1],
    CALVES[0],
    CALVES[1],
    FEET[0],
    FEET[1],
];
const LIMBS: [([u32; 2], f32); 13] = [
    ([HEAD, HEAD], 0.12),
    ([CHEST, CHEST], 0.16),
    ([HIPS, HIPS], 0.16),
    ([UPPER_ARMS[0], FOREARMS[0]], 0.06),
    ([UPPER_ARMS[1], FOREARMS[1]], 0.06),
    ([FOREARMS[0], HANDS[0]], 0.05),
    ([FOREARMS[1], HANDS[1]], 0.05),
    ([HANDS[0], HANDS[0]], 0.06),
    ([HANDS[1], HANDS[1]], 0.06),
    ([THIGHS[0], CALVES[0]], 0.09),
    ([THIGHS[1], CALVES[1]], 0.09),
    ([CALVES[0], FEET[0]], 0.06),
    ([CALVES[1], FEET[1]], 0.06),
];

type Posed = unsafe extern "system" fn(usize) -> usize;
type Fill = unsafe extern "system" fn(usize, *mut Bone, u32, *const u16);
type Play = unsafe extern "system" fn(usize, usize, usize) -> usize;
type Draw = unsafe extern "system" fn(usize, usize, u32, u32, u8, u8, usize) -> usize;

static TITLE: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
#[repr(C, align(16))]
struct Bone([f32; 12]);

unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

unsafe fn pointer(at: usize) -> Option<usize> {
    let to: usize = unsafe { read(at) };
    (0x1_0000..0x7FFF_FFFF_0000).contains(&to).then_some(to)
}

struct Group {
    first: u32,
    list: *const u16,
    many: u32,
}

unsafe fn group(at: usize, list: usize, many: u32) -> Option<Group> {
    let [drawn, first]: [u32; 2] = unsafe { read(at + 8) };
    (drawn == many && many != 0).then_some(Group { first, list: list as *const u16, many })
}

unsafe fn groups(card: usize) -> Option<Vec<Group>> {
    unsafe {
        let (shape, level) = (pointer(card + SHAPE)?, usize::from(read::<u8>(card + LEVEL)));
        if level >= LEVELS {
            return None;
        }
        let mut groups = vec![group(card + GROUP, pointer(shape + LIST)?, read(shape + COUNTS + 4 * level))?];
        let others = read::<u32>(shape + OTHER_COUNT) as usize;
        if others > MOST_OTHERS {
            return None;
        }
        for n in 0..others {
            let list = pointer(shape + OTHER_LISTS + 8 * n)?;
            groups.push(group(card + OTHERS + 16 * n, list + 2, read::<u16>(list).into())?);
        }
        Some(groups)
    }
}

unsafe fn numbers(groups: &[Group]) -> Option<Vec<u16>> {
    let many: usize = groups.iter().map(|group| group.many as usize).sum();
    let each = |group: &Group| -> Vec<u16> {
        (0..group.many as usize).map(|n| unsafe { group.list.add(n).read_unaligned() }).collect()
    };
    (many <= MOST_BONES).then(|| groups.iter().flat_map(each).collect())
}

unsafe fn named(names: usize, bones: u32, name: u32) -> Option<u16> {
    let ([size, _], entries) = unsafe { (read::<[u32; 2]>(names + 0x18), pointer(names + 0x20)?) };
    let first = name.checked_rem(size)?;
    for n in 0..size {
        let [hash, bone]: [u32; 2] = unsafe { read(entries + 8 * ((first + n) % size) as usize) };
        if hash == name {
            return u16::try_from(bone).ok().filter(|_| bone < bones);
        }
        if hash == u32::MAX {
            return None;
        }
    }
    None
}

unsafe fn joint(skeleton: usize, names: usize, bone: u16, drawn: &Bone) -> Option<[f32; 3]> {
    let (bone, count) = (usize::from(bone), unsafe { read::<u32>(skeleton + AT_REST_COUNT) } as usize);
    let rest = match bone.checked_sub(count) {
        None => unsafe { pointer(names + AT_REST)? + REST * bone },
        Some(bone) => unsafe { pointer(skeleton + OTHERS_AT_REST)? + REST * bone },
    };
    let rows: [[f32; 4]; 4] = unsafe { read(rest) };
    let at: [f32; 3] = std::array::from_fn(|n| -(0..3).map(|k| rows[3][k] * rows[n][k]).sum::<f32>());
    Some(std::array::from_fn(|row| (0..3).map(|n| drawn.0[4 * row + n] * at[n]).sum::<f32>() + drawn.0[4 * row + 3]))
}

unsafe fn without_bones(person: usize, card: usize) -> Option<TitleBody> {
    let groups = unsafe { groups(card)? };
    let names = unsafe { numbers(&groups)? };
    let groups = groups.iter().map(|group| [group.first, group.many]).collect();
    Some(TitleBody { drawn: unsafe { read(card + DRAWN) }, groups, names, ..unsafe { standing(person) } })
}

unsafe fn body(
    person: usize,
    card: usize,
    skeleton: usize,
    fill: impl Fn(usize, *mut Bone, u32, *const u16),
) -> Option<TitleBody> {
    unsafe {
        let groups = groups(card)?;
        let (names, bones) = (pointer(skeleton + NAMES)?, read(skeleton + BONES));
        let known = CARRIERS.iter().filter_map(|&name| Some((name, named(names, bones, name)?)));
        let (names_of, carriers): (Vec<u32>, Vec<u16>) = known.unzip();
        let of = |name: u32| names_of.iter().position(|&known| known == name);
        let head = of(HEAD)?;
        let of_groups: usize = groups.iter().map(|group| group.many as usize).sum();
        if of_groups > MOST_BONES {
            return None;
        }
        let mut all = vec![Bone([0.0; 12]); of_groups + carriers.len()];
        let mut from = 0;
        for Group { list, many, .. } in &groups {
            fill(skeleton, all[from..].as_mut_ptr(), *many, *list);
            from += *many as usize;
        }
        fill(skeleton, all[from..].as_mut_ptr(), carriers.len() as u32, carriers.as_ptr());
        _mm_sfence();
        let drawn = carriers.iter().zip(&all[of_groups..]);
        let joints = drawn.map(|(&bone, drawn)| joint(skeleton, names, bone, drawn)).collect::<Option<Vec<_>>>()?;
        Some(TitleBody {
            bones: all.iter().map(|bone| bone.0).collect(),
            joints,
            limbs: LIMBS
                .iter()
                .filter_map(|&([from, to], wide)| Some(TitleLimb { joints: [of(from)?, of(to)?], wide }))
                .collect(),
            head: of_groups + head,
            drawn: read(card + DRAWN),
            groups: groups.iter().map(|group| [group.first, group.many]).collect(),
            names: numbers(&groups)?,
            ..standing(person)
        })
    }
}

unsafe fn standing(person: usize) -> TitleBody {
    let (place, tile): ([f32; 3], [i16; 2]) = unsafe { (read(person + PLACE), read(person + TILE)) };
    let tiles = [f64::from(tile[0]) * TILE_LONG, f64::from(tile[1]) * TILE_LONG, 0.0];
    let rows: [[f32; 4]; 3] = unsafe { read(person + AXES) };
    let [across, up] = [1, 2].map(|row| 1.0 + rows[row][3]);
    TitleBody {
        who: person,
        axes: rows.map(|[x, y, z, _]| [x * across, y * across, z * up]),
        place: [0, 1, 2].map(|n| tiles[n] + f64::from(place[n])),
        ..TitleBody::default()
    }
}

unsafe fn player(title: usize) -> Option<[usize; 2]> {
    unsafe {
        let person = pointer(title + PLAYER)?;
        let card = pointer(person + CARD)?;
        (read::<u8>(person + KIND) == PERSON && read::<usize>(card) == title + PEOPLE).then_some([person, card])
    }
}

pub(super) unsafe fn stands() -> Option<TitleBody> {
    let title = TITLE.load(Acquire);
    if title == 0 || !driving::is_on_foot() {
        return None;
    }
    unsafe { player(title).map(|[person, _]| standing(person)) }
}

unsafe extern "system" fn play(of: usize, graph: usize, how: usize) -> usize {
    let title = TITLE.load(Acquire);
    let original: Play = unsafe { std::mem::transmute(title + PLAY) };
    let played = unsafe { original(of, graph, how) };
    let person: usize = unsafe { read(title + PLAYER) };
    if person != 0 && of == unsafe { read::<usize>(person + APART) } {
        coroq_hle::title_posed_its_body(|| {
            let told = unsafe { told(title) }?;
            Some(TitleBody { drawn: told.drawn.wrapping_add(1), ..told })
        });
    }
    played
}

unsafe extern "system" fn draw(
    to: usize,
    person: usize,
    level: u32,
    image: u32,
    renewed: u8,
    skins: u8,
    skeleton: usize,
) -> usize {
    let title = TITLE.load(Acquire);
    let original: Draw = unsafe { std::mem::transmute(title + DRAW) };
    let drawn = unsafe { original(to, person, level, image, renewed, skins, skeleton) };
    if person == unsafe { read::<usize>(title + PLAYER) } {
        coroq_hle::title_drew_its_body(|whole| unsafe { if whole { told(title) } else { drawn_as_posed(title) } });
    }
    drawn
}

unsafe fn drawn_as_posed(title: usize) -> Option<TitleBody> {
    unsafe { player(title).and_then(|[person, card]| without_bones(person, card)) }
}

unsafe fn told(title: usize) -> Option<TitleBody> {
    unsafe {
        let [person, card] = player(title)?;
        let skeleton = match pointer(person + APART) {
            Some(apart) => pointer(pointer(apart + 0x80)? + 0x40)?,
            None => {
                let posed: Posed = std::mem::transmute(title + POSED);
                Some(posed(person)).filter(|&skeleton| skeleton != 0)?
            }
        };
        let fill: Fill = std::mem::transmute(title + FILL);
        body(person, card, skeleton, |skeleton, to, many, list| fill(skeleton, to, many, list))
    }
}

unsafe fn known(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(POSED, &POSED_BYTES[..]), (FILL, &FILL_BYTES[..])])? };
    let [entry, draws] = DRAWS;
    if unsafe { read::<usize>(base + PEOPLE + entry) } != base + draws {
        return Err(format!("other functions at title+{PEOPLE:#x}"));
    }
    TITLE.store(base, Relaxed);
    let (drawn, posed) = (draw as *const () as usize, play as *const () as usize);
    let posed_by = POSED_BY.map(|(at, bytes)| (at, bytes, posed));
    for (at, bytes, by) in posed_by.into_iter().chain([(DRAWN_BY, DRAWN_BY_BYTES, drawn)]) {
        unsafe { coroq_loader::call_site(base + at, &bytes, by) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the player's body goes on in the image in the middle as it went";
    if !coroq_hle::middle_image_takes_the_next_body() {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        return tracing::warn!("next body: not known for this build: {AS_BEFORE} ({SWITCH})");
    }
    match unsafe { known(base) } {
        Ok(()) => {
            TITLE.store(base, Release);
            tracing::info!(
                "next body: the player's place and bones are read as the title poses and draws him, on foot ({SWITCH}=1)"
            );
        }
        Err(why) => tracing::warn!("next body: {why}: {AS_BEFORE} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_title_has_these_functions() {
        title_image::assert_holds(POSED, &POSED_BYTES);
        title_image::assert_holds(FILL, &FILL_BYTES);
        let posed_by = POSED_BY.map(|(at, bytes)| (at, bytes, PLAY));
        for (at, bytes, calls) in posed_by.into_iter().chain([(DRAWN_BY, DRAWN_BY_BYTES, DRAW)]) {
            title_image::assert_holds(at, &bytes);
            let to = i32::from_le_bytes(std::array::from_fn(|n| bytes[1 + n]));
            assert_eq!((at + 5).wrapping_add_signed(to as isize), calls);
        }
        title_image::assert_holds(PEOPLE + DRAWS[0], &(0x1_4000_0000 + DRAWS[1] as u64).to_le_bytes());
        assert_eq!(title_image::BUILD, IMAGE);
    }

    struct Made {
        person: Vec<u64>,
        card: Vec<u64>,
        skeleton: Vec<u64>,
        _kept: Vec<Vec<u64>>,
    }

    fn put<T: Copy>(to: &mut [u64], at: usize, value: T) {
        assert!(at + size_of::<T>() <= size_of_val(to));
        unsafe { to.as_mut_ptr().cast::<u8>().add(at).cast::<T>().write_unaligned(value) };
    }

    fn at(of: &[u64]) -> usize {
        of.as_ptr() as usize
    }

    fn made(level: u8, drawn: u32) -> Made {
        let mut person = vec![0; 64];
        for (row, axis) in [[0.0f32, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]].into_iter().enumerate() {
            put(&mut person, AXES + 16 * row, axis);
        }
        put(&mut person, PLACE, [15.57f32, 9.31, 3.39]);
        put(&mut person, TILE, [-25i16, -22]);
        let mut list = vec![0; 1];
        put(&mut list, 0, [5u16, 6, 7]);
        let mut other = vec![0; 1];
        put(&mut other, 0, [2u16, 8, 9]);
        let mut shape = vec![0; 64];
        put(&mut shape, LIST, at(&list));
        put(&mut shape, COUNTS, [3u32, 2, 1, 1]);
        put(&mut shape, OTHER_LISTS, at(&other));
        put(&mut shape, OTHER_COUNT, 1u32);
        let mut card = vec![0; 128];
        put(&mut card, SHAPE, at(&shape));
        put(&mut card, GROUP + 8, [drawn, 100]);
        put(&mut card, OTHERS + 8, [2u32, 200]);
        put(&mut card, DRAWN, 640u32);
        put(&mut card, LEVEL, level);
        let mut table = vec![u64::MAX; 4];
        for (slot, name, bone) in [(2, 0x1236, 50u32), (3, HEAD, 40), (0, CARRIERS[0], 41), (1, CARRIERS[3], 4000)] {
            put(&mut table, 8 * slot, [name, bone]);
        }
        let rest = |bones: usize| {
            let mut rest = vec![0; bones * REST / 8];
            for bone in 0..bones {
                let rows = [[1.0f32, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 1.0, 1.0, 1.0]];
                put(&mut rest, REST * bone, rows);
            }
            rest
        };
        let [first, others] = [41, 1].map(rest);
        let mut names = vec![0; 8];
        put(&mut names, 0x18, [4u32, 3]);
        put(&mut names, 0x20, at(&table));
        put(&mut names, AT_REST, at(&first));
        let mut skeleton = vec![0; 64];
        put(&mut skeleton, NAMES, at(&names));
        put(&mut skeleton, BONES, 812u32);
        put(&mut skeleton, AT_REST_COUNT, 41u32);
        put(&mut skeleton, OTHERS_AT_REST, at(&others));
        Made { person, card, skeleton, _kept: vec![list, other, shape, table, names, first, others] }
    }

    fn told(made: &Made) -> Option<TitleBody> {
        let fill = |skeleton: usize, to: *mut Bone, many: u32, list: *const u16| {
            assert_eq!(skeleton, at(&made.skeleton));
            assert_eq!(to as usize % 16, 0);
            for n in 0..many as usize {
                unsafe { to.add(n).write(Bone([f32::from(*list.add(n)); 12])) };
            }
        };
        unsafe { body(at(&made.person), at(&made.card), at(&made.skeleton), fill) }
    }

    #[test]
    fn the_whole_body_is_told_with_what_carries_its_things() {
        let made = made(0, 3);
        let TitleBody { who, axes, place, bones, joints, limbs, head, drawn, groups, names } = told(&made).unwrap();
        assert_eq!(who, at(&made.person));
        assert_eq!(joints, [[41.0 * -2.0; 3], [40.0 * -2.0; 3]], "each where its bone has it");
        assert_eq!(axes, [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        for (told, real) in place.into_iter().zip([-784.43, -694.69, 3.39]) {
            assert!((told - real).abs() < 1e-5, "{told} {real}");
        }
        assert_eq!(bones.iter().map(|bone| bone[0]).collect::<Vec<_>>(), [5.0, 6.0, 7.0, 8.0, 9.0, 41.0, 40.0]);
        assert_eq!((head, drawn, groups), (6, 640, vec![[100, 3], [200, 2]]));
        assert_eq!(names, [5, 6, 7, 8, 9], "the bone of the skeleton each of his is");
        let [hand, skull] = [(0, 0.06), (1, 0.12)].map(|(at, wide)| TitleLimb { joints: [at; 2], wide });
        assert_eq!(limbs, [skull, hand], "only those whose bones he has");
    }

    #[test]
    fn a_body_drawn_as_it_was_posed_is_told_without_its_bones() {
        let made = made(0, 3);
        let whole = told(&made).unwrap();
        let light = unsafe { without_bones(at(&made.person), at(&made.card)) }.unwrap();
        let wanted = TitleBody { bones: Vec::new(), joints: Vec::new(), limbs: Vec::new(), head: 0, ..whole };
        assert_eq!(light, wanted);
    }

    #[test]
    fn a_body_is_told_at_the_size_he_is_drawn_at() {
        let mut made = made(0, 3);
        for (row, size) in [(0, 7.0f32), (1, -0.058), (2, -0.029)] {
            put(&mut made.person, AXES + 16 * row + 12, size);
        }
        let [told, stands] = [told(&made).unwrap(), unsafe { standing(at(&made.person)) }];
        assert_eq!(told.axes, stands.axes);
        for (told, drawn) in told.axes.iter().zip([[0.0, 0.942, 0.0], [-0.942, 0.0, 0.0], [0.0, 0.0, 0.971f32]]) {
            assert!(told.iter().zip(drawn).all(|(told, drawn)| (told - drawn).abs() < 1e-6), "{told:?} {drawn:?}");
        }
    }

    #[test]
    #[ignore = "reads the people of a recorded image from the file in COROQ_PEOPLE_RECORDED"]
    fn everyone_of_a_recorded_image_is_told_as_his_card_has_him() {
        const EACH: usize = 128;
        let all = std::fs::read(std::env::var_os("COROQ_PEOPLE_RECORDED").expect("the file")).expect("its people");
        let mut sizes = Vec::new();
        for both in all.chunks_exact(EACH) {
            let mut person = vec![0u64; 64];
            let floats: Vec<f32> = both.chunks_exact(4).map(|n| f32::from_le_bytes(n.try_into().unwrap())).collect();
            for (n, word) in both[..EACH / 2].chunks_exact(4).enumerate() {
                put(&mut person, AXES + 4 * n, u32::from_le_bytes(word.try_into().unwrap()));
            }
            let (told, card) = (unsafe { standing(at(&person)) }, &floats[16..]);
            for (row, axis) in told.axes.iter().enumerate() {
                assert!((0..3).all(|n| (axis[n] - card[4 * row + n]).abs() < 1e-5), "{:?} {card:?}", told.axes);
            }
            assert!(
                (0..3).all(|n| (told.place[n] - f64::from(card[12 + n])).abs() < 5e-3),
                "{:?} {card:?}",
                told.place
            );
            sizes.push(floats[7]);
        }
        assert!(sizes.len() >= 20 && sizes.iter().any(|size| size.abs() > 0.05), "{sizes:?}");
        println!("{} people, sizes {sizes:?}", sizes.len());
    }

    #[test]
    fn a_body_drawn_with_other_bones_is_not_told() {
        assert!(told(&made(1, 3)).is_none());
        assert!(told(&made(1, 2)).is_some());
        assert!(told(&made(4, 3)).is_none());
    }

    #[test]
    fn names_are_found_past_those_that_share_their_place() {
        let made = made(0, 3);
        let names = unsafe { pointer(at(&made.skeleton) + NAMES).unwrap() };
        let named = |name| unsafe { named(names, 812, name) };
        assert_eq!([HEAD, CARRIERS[0], CARRIERS[3], 0x1234].map(named), [Some(40), Some(41), None, None]);
    }
}
