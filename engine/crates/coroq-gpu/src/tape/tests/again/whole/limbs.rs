// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const LEFT_BEHIND: &str = "show each image and the one in the middle, its limbs as the title drew them";
const LIMBS_TOO: &str = "show each image and the one in the middle, its limbs half a step on as well";
const PLACED: &str = "show each image and the one half way to the next, its walker placed there and posed by his last step";
const POSED_LATE: &str = "show each image and the one half way to the next, its walker posed as there once he is placed";
const LEFT_WITHOUT: &str = "show the same, his pose told after the last look, the image gone by then";
const WAITED_FOR: &str = "show the same, his pose told after the last look, the image still waiting for it";
const LOOKS_AT_MOST: u64 = 4;
const WITH_HIS_LAMP: &str = "show the same, the lamp he holds half way too";
const LAMP_PLACED: &str = "show the same, the lamp he holds going with the pose of his last step";
const LAMP_POSED_LATE: &str = "show the same, the lamp he holds placed again with his pose once it is told";
const WITH_A_LAMP: [&str; 3] = [WITH_HIS_LAMP, LAMP_PLACED, LAMP_POSED_LATE];
const HALF_WAY: &str = "show each image, and the whole one half way to the next, its walker in no hurry then hurrying";
const HALF_WAY_BY_HAND: &str = "show each image, and the whole one half way to the next, turned by the hand, its walker hurrying";
const HELD_WHOLE: &str = "show each image and the one in the middle, the bones the card holds compared with the title's";
const HELD_TORN: &str = "show each image and the one in the middle, a body drawn once from the bones of the image after it";
const HELD_APART: &str = "show the same, the place of each image's bones told as the title takes it";
const HELD_LATE: &str = "show the same with none torn, one body drawn from where the image before the one before it was posed";
const HELD_REFUSED: &str = "show each image and none in the middle, each refused once the look at its bones is ready";
const HELD_ANEW: &str = "show the same, the place of the late body taken for the next image and filled once its image is sent";
const HELD_UNTOLD: &str = "show the same, the place of the late body filled once its image is sent, none told that it is taken";
const HELD_HALF: &str = "show the same, the late body left half a step on, its place taken and filled once its image is sent";
const HELD_BEFORE: &str = "show the same, the place of the late body filled before its image is sent, the card never told";
const HELD_UNSENT: &str = "show the same, the bones of one body of an image never sent to the card";
const READ_BEHIND: &str = "show the same, the place of the late body filled on the card too once its image is drawn";
const NOT_READ: &str = "show the same, the card not read right behind the list that draws the late body";
const READ_HALF: &str = "show the same, the late body left half a step on, its place filled on the card too once it is drawn";
const HALF_NOT_READ: &str = "show the same, that body half a step on, the card not read right behind the list that draws it";
const FILLED_BETWEEN: &str = "show the same, that place filled once the card has all of its image but the lists, told only after";
const HALF_FILLED: &str = "show the same, the late body left half a step on, its place filled and told as before";
const LATE_BACK: &str = "show the same, the bones of each image back as the title posed them once the next one is drawn";
const MISSED: &str = "show the same, none in the middle after the image whose body is drawn late";
const MISSED_BACK: &str = "show the same with none in the middle after it, its bones back all the same";
const CUT: &str = "show the same, the camera cut after the image whose body is drawn late";
const CUT_BACK: &str = "show the same with the camera cut after it, its bones back all the same";
const FILLED_AS_IT_GOES: &str = "show each image and the one in the middle, a place filled while the bones there go back";
const FILLED_OPEN: &str = "show the same, the pages of those bones left open to what the title writes";
const READ_WHOLE: &str = "show each image and the one in the middle, all it reads of the title's read again";
const READ_OVER: &str = "show the same, the title writing over some of it once the one in the middle is worked out";
const READS_HELD: &str = "COROQ_MIDDLE_IMAGE_READS_HELD";
pub(super) const BONES_TOO: &str = "COROQ_MIDDLE_IMAGE_BONES";
pub(super) const BONES_BACK: &str = "COROQ_MIDDLE_IMAGE_BONES_BACK";
const BONES_HELD: &str = "COROQ_MIDDLE_IMAGE_BONES_HELD";
const BONES_SHUT: &str = "COROQ_MIDDLE_IMAGE_BONES_SHUT";
const BONES_READ: &str = "COROQ_MIDDLE_IMAGE_BONES_READ";
const QUEUED: &str = "COROQ_MIDDLE_IMAGE_QUEUED";
const POSE_WAITS: &str = "COROQ_MIDDLE_IMAGE_POSE_WAITS";

const FIRST: u64 = CLOSER + 1;
const NOT_LIFTED: u64 = FIRST + 3;
const LAST_ONE: u64 = ASIDE - 1;
const FROM_THE_NEXT: u64 = FIRST + 1;

const RING: u64 = 0xe_0000;
const CORNERS: u64 = 0xe_4000;
const CORNERS_OF_THE_LAMP: u64 = 0xe_6000;
const LAMP: u64 = 0x3800;
const OF_ONE_LAMP: u64 = 128;
const ON_HIS_ARM: Vector = [0.0, -0.46, 0.98];
pub(super) const BODIES: u64 = 0x3000;
const PARTS: u64 = 3;
const PART: u32 = 100;
const BONE: u64 = 48;
const GATE: u32 = 20;
const LIMBS_OF_THE_WALKER: usize = 6;
const CORNERS_OF_A_LIMB: usize = 36;
const ENTRIES_OF_A_BODY: u64 = 6;
const OF_ONE_BODY: [u32; 12] = [
    0,
    0,
    ENTRIES_OF_A_BODY as u32 | 3 << 24,
    3 << 24,
    0,
    0,
    1 << 16 | 282,
    4 << 16 | 5,
    5 << 16 | 283,
    18,
    2 << 16 | 8,
    3 << 16 | 86,
];

const OF_HIS_LAMP: [u32; 10] = [0, 0, ENTRIES as u32 | 1 << 24, 3 << 24, 0, 0, 1 << 16 | 634, 18, 2 << 16 | 8, 3 << 16 | 86];

type Bone = [[f32; 4]; 3];

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    for of in [READS_HELD, BONES_TOO, BONES_HELD, BONES_BACK, BONES_READ, BONES_SHUT] {
        child.env_remove(of);
    }
    if [FILLED_AS_IT_GOES, FILLED_OPEN].contains(&role) {
        child.env("COROQ_GPU_UPLOAD_HEAPS", "1").env("COROQ_FED_HEAP_DIRECT", "1");
    }
    if role == FILLED_OPEN {
        child.env(BONES_SHUT, "0");
    }
    if [NOT_READ, HALF_NOT_READ].contains(&role) {
        child.env(BONES_READ, "0");
    }
    let after_the_last_look = [(LEFT_WITHOUT, "count"), (WAITED_FOR, "1")];
    if let Some((_, waits)) = after_the_last_look.iter().find(|(of, _)| *of == role) {
        child.env(POSE_WAITS, waits);
    }
    let with_his_lamp = WITH_A_LAMP[1..].contains(&role);
    if with_his_lamp {
        child.env("COROQ_MIDDLE_IMAGE_LAMPS", "1").env("COROQ_MIDDLE_IMAGE_LAMPS_HELD", "1");
    }
    let is_followed = [PLACED, POSED_LATE, LEFT_WITHOUT, WAITED_FOR, by_hand::POSED_LATE].contains(&role);
    let follows = with_his_lamp || is_followed || cloth::goes_with_the_next(role);
    let fills = [FILLED_AS_IT_GOES, FILLED_OPEN].contains(&role);
    let looks = is_late(role) || fills || [HELD_WHOLE, HELD_TORN, HELD_APART, HELD_REFUSED, HELD_UNSENT].contains(&role);
    let for_test = [("refused", [HELD_REFUSED; 2]), ("missed", [MISSED, MISSED_BACK]), ("cut", [CUT, CUT_BACK])];
    if let Some((what, _)) = for_test.iter().find(|(_, roles)| roles.contains(&role)) {
        child.env("COROQ_MIDDLE_IMAGE_FOR_TEST", what);
    }
    if [HELD_TORN, HELD_LATE, HELD_HALF, READ_HALF, HALF_NOT_READ, HALF_FILLED, MISSED, CUT].contains(&role) {
        child.env(BONES_BACK, "0");
    }
    if looks {
        child.env(BONES_HELD, "1");
    }
    let reads = [READ_WHOLE, READ_OVER].contains(&role);
    if reads {
        child.env(READS_HELD, "1");
    }
    if follows || looks || reads || [LEFT_BEHIND, LIMBS_TOO].contains(&role) {
        child.env(SWITCH, "1");
    }
    if follows || looks || reads || role == LIMBS_TOO {
        child.env(BONES_TOO, "1");
    }
    if follows {
        child.env(NEXT_CAMERA, "1").env(NEXT_BODY, "1").env(QUEUED, "1");
    }
}

fn is_late(role: &str) -> bool {
    let held = [HELD_LATE, HELD_ANEW, HELD_UNTOLD, HELD_HALF, HELD_BEFORE];
    held.contains(&role) || fills_the_card(role) || [LATE_BACK, MISSED, MISSED_BACK, CUT, CUT_BACK].contains(&role)
}

fn fills_the_card(role: &str) -> bool {
    [READ_BEHIND, NOT_READ, READ_HALF, HALF_NOT_READ, FILLED_BETWEEN, HALF_FILLED].contains(&role)
}

fn place_taken(sent: u64) {
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    if TAKEN.fetch_max(sent, Ordering::AcqRel) < sent {
        let place = START + (RING + sent % PARTS * u64::from(PART) * BONE) as usize;
        crate::memory::fed_heap::image_heaps::taken([(0, 0), (0, 0), (place, PART as usize * BONE as usize)]);
    }
}

fn fills_untold(sent: u64, at: u32, bones: &[Bone]) {
    write(START as u64 + RING + (sent % PARTS * u64::from(PART) + u64::from(at)) * BONE, bones);
}

fn fills_a_place_while_its_bones_go_back() {
    static FILLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let image = NEXT.load(Ordering::Acquire) - 1;
    if image != NOT_LIFTED - 1 || FILLED.swap(true, Ordering::AcqRel) {
        return;
    }
    let sent = image - FIRST + 3;
    crate::host::middle::the_card_is_through_for_test();
    crate::host::said_done_for_test(|| {
        fills_untold(sent, GATE, &[gate_s(NOT_LIFTED as f64 - 1.0)]);
        written(START as u64 + RING + (sent % PARTS * u64::from(PART) + u64::from(GATE)) * BONE, BONE as usize);
    });
}

fn writes_over_what_was_read() {
    static WRITTEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let image = NEXT.load(Ordering::Acquire) - 1;
    if image == NOT_LIFTED - 1 && !WRITTEN.swap(true, Ordering::AcqRel) {
        fills_untold(image - FIRST + 1, GATE, &[gate_s(image as f64 + 5.0)]);
    }
}

fn begins_the_next(sent: u64, image: u64) {
    fills_untold(sent + 1, GATE, &[gate_s(image as f64 + 7.0)]);
}

pub(super) fn is_sent(role: &str, sent: u64, image: u64) {
    if [FILLED_AS_IT_GOES, FILLED_OPEN].contains(&role) {
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    if fills_the_card(role) {
        crate::host::middle::the_card_is_through_for_test();
        begins_the_next(sent, image);
        written(START as u64 + RING + ((sent + 1) % PARTS * u64::from(PART) + u64::from(GATE)) * BONE, BONE as usize);
    }
    if [HELD_ANEW, HELD_HALF].contains(&role) {
        place_taken(sent + 1);
    }
    if [HELD_ANEW, HELD_UNTOLD, HELD_HALF].contains(&role) {
        begins_the_next(sent, image);
    }
}

fn is_the_one_after_the_last_the_gate_goes_on_in() -> bool {
    NEXT.load(Ordering::Acquire) == NOT_LIFTED + 1
}

pub(super) fn hurries(t: f64) -> f64 {
    let whole = t.floor();
    let since = |n: f64| n + 0.4 * n.rem_euclid(2.0);
    since(whole) + (t - whole) * (since(whole + 1.0) - since(whole))
}

fn his_body(image: u64) -> crate::TitleBody {
    let limbs = walker_s(hurries(image as f64)).map(|bone| from_fn(|n| bone[n / 4][n % 4]));
    let (axes, place) = things(image, 0.0, &eye(image, 0.0))[WALKER].stands();
    crate::TitleBody {
        who: 7,
        axes,
        place,
        bones: limbs.into_iter().chain([limbs[1], limbs[5]]).collect(),
        joints: vec![[0.0, 0.0, 1.5], [0.0, -0.28, 1.42]],
        limbs: Vec::new(),
        head: LIMBS_OF_THE_WALKER,
        drawn: image as u32,
        groups: vec![[((image - FIRST + 1) % PARTS) as u32 * PART, LIMBS_OF_THE_WALKER as u32]],
        names: Vec::new(),
    }
}

pub(super) fn next() -> Option<u64> {
    Some(NEXT.load(Ordering::Acquire)).filter(|image| *image >= FIRST)
}

pub(super) fn next_is_placed() {
    let Some(image) = next() else { return };
    let eye = eye(image, 0.0);
    crate::host::middle::title_will_draw_its_body(|| Some(crate::TitleBody { bones: Vec::new(), ..his_body(image) }));
    crate::host::middle::title_chose_its_camera(eye.turned(), eye.stands(), None);
}

pub(super) fn next_is_posed() {
    let Some(image) = next() else { return };
    crate::host::middle::title_posed_its_body(|| Some(his_body(image)));
}

fn next_is_posed_at_work() -> bool {
    static ASKED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let Some(image) = next() else { return false };
    let again = ASKED[0].swap(image, Ordering::AcqRel) == image;
    if again {
        next_is_posed();
    }
    !again || ASKED[1].swap(image, Ordering::AcqRel) != image
}

fn next_is_placed_with_the_card_through_or_not() {
    if next().is_some_and(|image| image % 2 == 0) {
        crate::host::middle::the_card_is_through_for_test();
    }
    next_is_placed();
}

fn next_is_posed_once_the_last_look_is_over() -> bool {
    static ASKED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let Some(image) = next() else { return false };
    if ASKED[0].swap(image, Ordering::AcqRel) != image {
        ASKED[1].store(0, Ordering::Release);
    }
    if crate::host::middle::awaits_its_pose_past_the_last_look_for_test() {
        next_is_posed();
        return true;
    }
    ASKED[1].fetch_add(1, Ordering::AcqRel) < LOOKS_AT_MOST
}

pub(super) fn next_is_drawn() {
    next_is_placed();
    next_is_posed();
    if let Some(image) = next() {
        crate::host::middle::title_drew_its_body(|_| Some(his_body(image)));
    }
}

pub(super) fn told_late(role: &str) -> Option<[fn(); 2]> {
    let after_the_last_look = [LEFT_WITHOUT, WAITED_FOR].contains(&role);
    let is_posed_late = [POSED_LATE, LAMP_POSED_LATE, by_hand::POSED_LATE].contains(&role);
    if after_the_last_look {
        crate::host::middle::AT_WORK_FOR_TEST.set(next_is_posed_once_the_last_look_is_over).expect("set once");
        crate::host::middle::LAST_LOOK_IS_DUE_FOR_TEST.set(()).expect("set once");
        return Some([next_is_placed_with_the_card_through_or_not, next_is_drawn]);
    }
    if is_posed_late {
        crate::host::middle::AT_WORK_FOR_TEST.set(next_is_posed_at_work).expect("set once");
    }
    (is_posed_late || [PLACED, LAMP_PLACED].contains(&role)).then_some([next_is_placed, next_is_drawn])
}

fn about(joint: Vector, upright: bool, degrees: f64) -> Bone {
    let (sine, cosine) = degrees.to_radians().sin_cos();
    let turn = if upright {
        [[cosine, -sine, 0.0], [sine, cosine, 0.0], [0.0, 0.0, 1.0]]
    } else {
        [[cosine, 0.0, sine], [0.0, 1.0, 0.0], [-sine, 0.0, cosine]]
    };
    from_fn(|row| {
        let [x, y, z] = turn[row];
        [x, y, z, joint[row] - x * joint[0] - y * joint[1] - z * joint[2]].map(|n| n as f32)
    })
}

fn walker_s(t: f64) -> [Bone; LIMBS_OF_THE_WALKER] {
    let lifted = 0.015 * (t - FIRST as f64) as f32;
    [
        [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, lifted]],
        about([0.0, 0.0, 1.5], true, 4.0 * t),
        about([0.0, 0.1, 0.87], false, 9.0 * t),
        about([0.0, -0.1, 0.87], false, -9.0 * t),
        about([0.0, 0.28, 1.42], false, -9.0 * t),
        about([0.0, -0.28, 1.42], false, 70.0 * t),
    ]
}

fn gate_s(t: f64) -> Bone {
    let mut gate = about([0.0; 3], true, 9.0 * t);
    gate[1][3] = 1.0;
    gate
}

fn his_lamp(image: u64, ahead: f64, eye: &Eye) -> crate::Stance {
    let (axes, place) = things(image, ahead, eye)[WALKER].stands();
    let arm = walker_s(hurries(image as f64 + ahead))[LIMBS_OF_THE_WALKER - 1].map(|row| row.map(f64::from));
    let carried = |[x, y, z]: Vector, here: f64| -> Vector {
        let on_him = arm.map(|row| row[0] * x + row[1] * y + row[2] * z + row[3] * here);
        from_fn(|n| place[n] * here + (0..3).map(|axis| on_him[axis] * f64::from(axes[axis][n])).sum::<f64>())
    };
    let way = |way: Vector| {
        let way = carried(way, 0.0);
        way.map(|n| (n / way.iter().map(|n| n * n).sum::<f64>().sqrt()) as f32)
    };
    crate::Stance { place: carried(ON_HIS_ARM, 1.0).map(|n| n as f32), aim: way([1.0, 0.0, 0.0]), across: way([0.0, 1.0, 0.0]) }
}

struct Lamp {
    views: This,
    drawing: This,
}

impl Lamp {
    fn new(title: &Title) -> Lamp {
        let corners = boxed([-0.1; 3], [0.1; 3], [1.0, 0.9, 0.1], &Pose::upright([0.0; 3], 0.0));
        assert_eq!(corners.len(), CORNERS_OF_A_LIMB);
        laid(START as u64 + CORNERS_OF_THE_LAMP, &corners);
        let lamp = Lamp {
            views: descriptor_heap(0, (ENTRIES * PLACES) as u32, true),
            drawing: drawing_pipeline(&placed_corners(Placed::AtItsPlace), &coloured(), true),
        };
        for place in 0..PLACES {
            title.describes(lamp.table(place), place, WALKER as u64);
            rows_seen(START as u64 + place * PLACE + LAMP, OF_ONE_LAMP, lamp.table(place) + VIEW);
        }
        lamp
    }

    fn table(&self, place: u64) -> u64 {
        slots(self.views) + ENTRIES * place * VIEW
    }

    fn told_of(&self, place: u64, image: u64, taken: Taken) {
        let now = his_lamp(image, taken.ahead(), &taken.eye_before_the_hand(image));
        let before = his_lamp(image - 1, 0.0, &eye(image - 1, 0.0));
        let ([x, y, z], [a, b, c]) = (now.place, now.aim);
        let mut told = [0.0f32; OF_ONE_LAMP as usize / 4];
        told[..7].copy_from_slice(&[x, y, z, 1.0, a, b, c]);
        let at = START as u64 + place * PLACE + LAMP;
        write(at, &told);
        written(at, size_of_val(&told));
        crate::title_took_its_lamps(vec![crate::TitleLamp { rank: 0, now, before }]);
    }

    fn recorded(&self, list: This, place: u64, samplers: This) {
        call(list, 32, [2, at(&[self.views, samplers])]);
        call(list, 25, [self.drawing as u64]);
        let table = self.table(place);
        crate::submission::tablefill::filled(table, at(&OF_HIS_LAMP));
        call(list, 36, [0, table]);
        call(list, 44, [1, START as u64 + CORNERS_OF_THE_LAMP]);
        call(list, 12, [CORNERS_OF_A_LIMB as u64, 1, 0, 0]);
    }
}

pub(super) struct Walk {
    pub(super) title: Title,
    lamp: Option<Lamp>,
    views: This,
    drawing: This,
    hurries: bool,
    tears: bool,
    late: bool,
    late_twice: bool,
    tells_its_places: bool,
    keeps_one: bool,
    fills_before: bool,
}

impl Walk {
    pub(super) fn new(role: &str) -> Walk {
        let title = Title::new(role);
        let end = |[from, many]: [u64; 2]| from + many * CORNER;
        assert!(title.models.map(end).into_iter().max() <= Some(START as u64 + RING), "no room for the bones");
        let limbs = walker(0, 0.0);
        assert_eq!(limbs.len(), LIMBS_OF_THE_WALKER * CORNERS_OF_A_LIMB);
        let of = |(n, [[x, y, z, _], colour]): (usize, &Corner)| {
            [[*x, *y, *z, f32::from_bits((n / CORNERS_OF_A_LIMB) as u32)], *colour]
        };
        let corners: Vec<Corner> =
            limbs.iter().enumerate().chain(limbs[..CORNERS_OF_A_LIMB].iter().enumerate()).map(of).collect();
        laid(START as u64 + CORNERS, &corners);
        let walk = Walk {
            lamp: WITH_A_LAMP.contains(&role).then(|| Lamp::new(&title)),
            title,
            views: descriptor_heap(0, 2 * (ENTRIES_OF_A_BODY * PLACES) as u32, true),
            drawing: drawing_pipeline(&placed_corners(Placed::ByBones), &coloured(), true),
            hurries: WITH_A_LAMP.contains(&role)
                || cloth::hurries_too(role)
                || [HALF_WAY, PLACED, POSED_LATE, LEFT_WITHOUT, WAITED_FOR, HALF_WAY_BY_HAND, by_hand::POSED_LATE].contains(&role),
            tears: [HELD_TORN, HELD_APART].contains(&role),
            late: is_late(role),
            late_twice: [CUT, CUT_BACK].contains(&role),
            tells_its_places: is_late(role) || [HELD_APART, HELD_UNSENT, FILLED_AS_IT_GOES, FILLED_OPEN].contains(&role),
            keeps_one: [HELD_UNSENT, FILLED_AS_IT_GOES, FILLED_OPEN].contains(&role),
            fills_before: [HELD_BEFORE, FILLED_BETWEEN, HALF_FILLED].contains(&role),
        };
        for (place, body) in (0..PLACES).flat_map(|place| [(place, 0), (place, 1)]) {
            let table = walk.table(place, body);
            walk.title.describes(table, place, WALKER as u64);
            rows_seen(START as u64 + RING, PARTS * u64::from(PART) * BONE, table + 4 * VIEW);
            rows_seen(START as u64 + place * PLACE + BODIES + body * CARD, CARD, table + 5 * VIEW);
        }
        walk.poses(0, 0, &walk.limbs(FIRST as f64 - 1.0));
        walk.poses(0, GATE, &[gate_s(FIRST as f64 - 1.0)]);
        walk
    }

    fn limbs(&self, t: f64) -> [Bone; LIMBS_OF_THE_WALKER] {
        walker_s(if self.hurries { hurries(t) } else { t })
    }

    fn table(&self, place: u64, body: u64) -> u64 {
        slots(self.views) + ENTRIES_OF_A_BODY * (2 * place + body) * VIEW
    }

    fn poses(&self, sent: u64, at: u32, bones: &[Bone]) {
        let address = START as u64 + RING + (sent % PARTS * u64::from(PART) + u64::from(at)) * BONE;
        write(address, bones);
        written(address, size_of_val(bones));
    }

    fn told_of(&self, sent: u64, image: u64, ahead: f64, by_the_title: bool) {
        let first = |sent: u64| (sent % PARTS) as u32 * PART;
        let t = image as f64 + ahead;
        if self.tells_its_places {
            place_taken(sent);
        }
        self.poses(sent, 0, &self.limbs(t));
        let gate = if self.tears && image <= FROM_THE_NEXT + 1 {
            let gates = |t: f64| [gate_s(t); 3];
            if image <= FROM_THE_NEXT {
                self.poses(sent, GATE - 1, &gates(t));
            }
            if image == FROM_THE_NEXT {
                self.poses(sent + 1, GATE - 1, &gates(t + 1.0));
                [first(sent + 1) + GATE - 1, first(sent - 1) + GATE, 2, 2]
            } else {
                [first(sent) + GATE, first(sent - 1) + GATE, 1, 1]
            }
        } else if self.late && image == NOT_LIFTED + 1 {
            [first(sent - 2) + GATE, first(sent - 1) + GATE, 1, 1]
        } else if image == NOT_LIFTED && !by_the_title && self.late == self.late_twice {
            [first(sent - 1) + GATE, first(sent + 1) + GATE, 1, 1]
        } else {
            let gate = gate_s(if image < NOT_LIFTED { t } else { NOT_LIFTED as f64 - 1.0 });
            if self.keeps_one && image == NOT_LIFTED + 1 {
                fills_untold(sent, GATE, &[gate]);
            } else {
                self.poses(sent, GATE, &[gate]);
            }
            [first(sent) + GATE, first(if image < NOT_LIFTED { sent - 1 } else { sent }) + GATE, 1, 1]
        };
        let limbs = LIMBS_OF_THE_WALKER as u32;
        let cards = [[first(sent), first(sent - 1), limbs, limbs], gate].map(|told| {
            let mut card = [0u32; CARD as usize / 4];
            card[12..16].copy_from_slice(&told);
            card
        });
        let at_place = START as u64 + sent % PLACES * PLACE + BODIES;
        write(at_place, &cards);
        written(at_place, size_of_val(&cards));
    }

    pub(super) fn recorded(&self, list: This, sent: u64, image: u64, taken: Taken, by_the_title: bool) {
        self.title.told_of(sent % PLACES, image, taken);
        self.told_of(sent, image, taken.ahead(), by_the_title);
        call(list, 32, [2, at(&[self.views, self.title.images.samplers])]);
        self.title.begins_to_draw(list, self.drawing);
        for (body, first, limbs) in [(0, 0, LIMBS_OF_THE_WALKER), (1, LIMBS_OF_THE_WALKER, 1)] {
            let table = self.table(sent % PLACES, body);
            crate::submission::tablefill::filled(table, at(&OF_ONE_BODY));
            call(list, 36, [0, table]);
            call(list, 44, [1, START as u64 + CORNERS + (first * CORNERS_OF_A_LIMB) as u64 * CORNER]);
            call(list, 12, [(limbs * CORNERS_OF_A_LIMB) as u64, 1, 0, 0]);
        }
        if let Some(lamp) = &self.lamp {
            lamp.told_of(sent % PLACES, image, taken);
            lamp.recorded(list, sent % PLACES, self.title.images.samplers);
        }
        if self.fills_before {
            begins_the_next(sent, image);
        }
    }
}

#[test]
fn limbs_go_half_a_step_on_with_the_rest() {
    if let Some((role, folder)) = role() {
        let walk = Walk::new(&role);
        let by_the_title = role == BY_THE_TITLE;
        let each = if by_the_title { 2 } else { 1 };
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..each]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, by_the_title);
        });
        return;
    }
    let test = "whole::limbs::limbs_go_half_a_step_on_with_the_rest";
    let (told, seen) = told_and_kept(test, [BY_THE_TITLE, LEFT_BEHIND, LIMBS_TOO], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let [title, left, too] = &seen;
    let mut wrong = Vec::new();
    for image in FIRST..=LAST_ONE {
        let [title, left, too] = [title, left, too].map(|of| &of[image as usize - 1]);
        let ([now, half], [left_now, left], [too_now, too]) = (&title[..], &left[..], &too[..]) else {
            panic!("image {image}: {} by the title, {} and {} by the engine", title.len(), left.len(), too.len());
        };
        let [held, left, too] = [now, left, too].map(|shown| apart(shown, half));
        println!(
            "image {image}: {held:.2} % apart when held; in the middle {left:.2} % without the limbs, {too:.3} % with them"
        );
        let mut expected = |holds: bool, what: &str| {
            if !holds {
                wrong.push(format!("image {image}: {what}"))
            }
        };
        expected(now == left_now && now == too_now, "the title's own one is not as it draws it");
        expected(left > 0.5, "the limbs move too little to tell");
        expected(
            if image == FIRST { too == left } else { too < 0.05 },
            "the limbs are not where a whole one would show them",
        );
    }
    let lines = |of: usize, what: &str| told[of].matches(what).count() as u64;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(lines(1, BONES_TOO), 0, "the limbs are told of when nothing asks for them");
    assert_eq!(lines(2, "; 1 put back for a title's image"), 1, "the gate the title did not lift is put back once");
    assert!(lines(2, ", the bones of 2 bodies with them (7 bones, ") >= 1, "both bodies go on");
}

#[test]
fn a_body_the_card_holds_otherwise_than_the_title_is_told_with_who_wrote_it() {
    if let Some((role, folder)) = role() {
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::a_body_the_card_holds_otherwise_than_the_title_is_told_with_who_wrote_it";
    let (told, _) = told_and_kept(test, [HELD_WHOLE, HELD_TORN, HELD_APART, HELD_LATE, HELD_REFUSED], |_| ());
    told[..4].iter().for_each(|told| without_a_fault(told));
    for told in &told {
        told.lines().filter(|line| line.contains(BONES_HELD)).for_each(|line| println!("{line}"));
    }
    let lines = |of: usize, what: &str| told[of].matches(what).count();
    for (of, why) in [(0, "each body is drawn from its image's bones"), (2, "the image between keeps to its own place")] {
        assert!(lines(of, " the title's: 0 and 0 torn by the image in the middle, 0 and 0 by nothing known here") >= 1);
        assert_eq!(lines(of, "the card drew "), 0, "nothing is torn where {why}");
    }
    assert_eq!(lines(3, "the card drew "), 1, "one body of an image, posed two images before, is told once");
    assert_eq!(lines(3, "the card drew from where an earlier image was posed a body of 1 bones, "), 1);
    assert_eq!(lines(3, " torn by the image in the middle") - lines(3, ": 0 and 0 torn by the image in the middle"), 0);
    assert_eq!(lines(3, " posed, 1 stood where the image in the middle had moved them and 0 were otherwise"), 1);
    assert!(lines(4, BONES_HELD) >= 1, "it was asked for");
    let looked = lines(4, "were compared with the title's") + lines(4, "the card drew ");
    assert_eq!(looked, 0, "a copy that never went to the card says nothing");
    let torn = "the card drew a body of 1 bones, ";
    let by = " pieces of 16 bytes by \"layer: what moves, half a step on, for the image in the middle\"";
    assert_eq!(lines(1, "the card drew "), 1, "one body of the image after it is torn, once");
    assert!(told[1].lines().any(|line| line.contains(torn) && line.contains(by)));
    assert!(lines(1, ": 1 and 0 torn by the image in the middle, 0 and 0 by nothing known here") == 1);
}

#[test]
fn a_body_drawn_late_is_held_against_what_the_title_had_when_it_sent_its_list() {
    if let Some((role, folder)) = role() {
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::a_body_drawn_late_is_held_against_what_the_title_had_when_it_sent_its_list";
    let (told, _) = told_and_kept(test, [HELD_ANEW, HELD_UNTOLD, HELD_HALF, HELD_BEFORE, HELD_UNSENT], |_| ());
    for (of, told) in told.iter().enumerate() {
        without_a_fault(told);
        told.lines().filter(|line| line.contains(BONES_HELD)).for_each(|line| println!("{of}: {line}"));
    }
    let lines = |of: usize, what: &str| told[of].matches(what).count();
    let late = "the card drew from where an earlier image was posed a body of 1 bones, ";
    let as_sent = [": a body of 1 bones, ", ", was on the card as the title had it, every byte, when it sent "];
    let as_sent = |line: &&str| as_sent.iter().all(|what| line.contains(what));
    let counted = "; 1 drawn from there were as the title had them when it sent the list that draws them";
    let otherwise = ", otherwise too than when the title sent the list that draws it; image ";
    let all = |of: usize| {
        let [drew, late, counted, otherwise] = ["the card drew ", late, counted, otherwise].map(|what| lines(of, what));
        [drew, late, told[of].lines().filter(as_sent).count(), counted, otherwise]
    };
    assert_eq!(all(0), [0, 0, 1, 1, 0], "it is right, whatever the next image has there since");
    assert_eq!(all(1), [0, 0, 1, 1, 0], "nor is it asked who took the place");
    assert_eq!(all(2), [1, 1, 0, 0, 1], "it is still half a step on, with the next image's bones there since");
    let half = " pieces of 16 bytes by \"layer: what moves, half a step on, for the image in the middle\"";
    assert_eq!(lines(2, half), 1, "and it is told by whom");
    assert_eq!(lines(2, " posed, 1 stood where the image in the middle had moved them and 0 were otherwise"), 1);
    assert_eq!(all(3), [1, 1, 0, 0, 1], "the card was never told of what the title had there as it sent the list");
    assert_eq!(all(4), [1, 0, 0, 0, 1], "a body from its own image's place, never sent to the card");
}

#[test]
fn a_body_drawn_late_is_read_on_the_card_right_behind_the_list_that_draws_it() {
    if let Some((role, folder)) = role() {
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::a_body_drawn_late_is_read_on_the_card_right_behind_the_list_that_draws_it";
    let roles = [READ_BEHIND, NOT_READ, READ_HALF, HALF_NOT_READ, HELD_HALF, FILLED_BETWEEN, HALF_FILLED];
    let (told, _) = told_and_kept(test, roles, |_| ());
    for (of, told) in told.iter().enumerate() {
        without_a_fault(told);
        told.lines().filter(|line| line.contains(BONES_HELD)).for_each(|line| println!("{of}: {line}"));
    }
    let all = |of: usize| {
        let late = "the card drew from where an earlier image was posed a body of 1 bones, ";
        let untold = ", 1 could not be told as the card had what it wrote since, ";
        let right = "=0: not at all): 1 more were right each time, though the card had what the title wrote since, ";
        let only_there = " though the card had what the title wrote since, and 1 otherwise only there";
        let behind = ", read right behind the list that draws it, in submission ";
        [late, untold, right, only_there, behind].map(|what| told[of].matches(what).count())
    };
    let whole = |of: usize| told[of].matches("; 1 had there, whole, what the title had posed for an earlier image, ").count();
    assert_eq!(all(0), [0, 0, 1, 0, 0], "it was right as it was drawn, whatever the card has there since");
    assert_eq!(all(1), [0, 1, 0, 0, 0], "not read there, nothing can be told of it");
    assert_eq!(all(2), [1, 0, 0, 1, 1], "half a step on as it was drawn, whatever the card has there since");
    assert_eq!(all(3), [0, 1, 0, 0, 0], "not read there, it goes unseen");
    assert_eq!(all(4), [1, 0, 0, 0, 0], "still half a step on once the image is drawn, it is told once, as without the reading");
    let half = " pieces of 16 bytes by \"layer: what moves, half a step on, for the image in the middle\"";
    assert_eq!(all(5), [0, 1, 0, 0, 0], "the card had it as it was posed, the title no more: nothing can be told of it");
    assert_eq!(all(6), [1, 0, 0, 1, 1], "half a step on, it is told whatever the title has there by then");
    assert_eq!([2, 4, 6].map(|of| told[of].matches(half).count()), [1; 3], "and each is told by whom");
    assert_eq!([0, 1, 2, 3, 4, 5, 6].map(whole), [0, 0, 0, 0, 0, 1, 0], "a whole pose of the title's is never called torn");
}

#[test]
fn a_body_drawn_late_stands_as_the_title_posed_it_whatever_became_of_the_image_between() {
    if let Some((role, folder)) = role() {
        crate::host::middle::MISSES_FOR_TEST.set(is_the_one_after_the_last_the_gate_goes_on_in).expect("set once");
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::a_body_drawn_late_stands_as_the_title_posed_it_whatever_became_of_the_image_between";
    let (told, _) = told_and_kept(test, [HELD_LATE, LATE_BACK, MISSED, MISSED_BACK, CUT, CUT_BACK], |_| ());
    for (of, told) in told.iter().enumerate() {
        without_a_fault(told);
        let lines = |what: &str| told.matches(what).count();
        told.lines().filter(|line| line.contains(BONES_HELD)).for_each(|line| println!("{of}: {line}"));
        let goes_back = of % 2 == 1;
        let late = "the card drew from where an earlier image was posed a body of 1 bones, ";
        assert_eq!([lines("the card drew "), lines(late)], [usize::from(!goes_back); 2], "{of}: {goes_back}");
        assert_eq!(lines(" back as the title posed them once the title's next image was drawn, ") > 0, goes_back, "{of}");
        let again = usize::from(goes_back && of / 2 == 2);
        assert_eq!(lines(", 1 more before that image drew them, "), again, "{of}: the cut comes with the gate drawn late");
        let written = " put back, the title had written ";
        let none = lines(&format!("{written}0 before the card was there"));
        assert_eq!(lines(written), none, "{of}: the title fills no place the card has yet to put back");
        assert_eq!(lines("; of 0 put back, ") < none, goes_back, "{of}: what goes back is counted");
    }
    let not_drawn = |why: &str| told.each_ref().map(|told| told.contains(&format!("the image in the middle: not drawn, {why}")));
    let (learnt, cut) = ("it clears a texture that was not yet known", "the camera is not where it was going");
    assert_eq!(not_drawn(learnt), [false, false, true, true, false, false], "none was drawn after that image");
    assert_eq!(not_drawn(cut), [false, false, false, false, true, true], "the camera was cut after that image");
}

#[test]
fn what_the_title_fills_while_the_bones_there_go_back_is_what_the_card_holds() {
    if let Some((role, folder)) = role() {
        crate::host::middle::ONCE_READ_FOR_TEST.set(fills_a_place_while_its_bones_go_back).expect("set once");
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::what_the_title_fills_while_the_bones_there_go_back_is_what_the_card_holds";
    let (told, _) = told_and_kept(test, [FILLED_AS_IT_GOES, FILLED_OPEN], |_| ());
    for (of, told) in told.iter().enumerate() {
        without_a_fault(told);
        let wanted = |line: &&str| line.contains(BONES_HELD) || line.contains(BONES_SHUT);
        told.lines().filter(wanted).for_each(|line| println!("{of}: {line}"));
    }
    let lines = |of: usize, what: &str| told[of].matches(what).count();
    let back = " pieces of 16 bytes by \"layer: the bones it moved, back as the title posed them\"";
    assert_eq!([0, 1].map(|of| lines(of, " put back, the title had written 1 before the card was there")), [1; 2]);
    let loses = |of: usize| [lines(of, "the card drew "), lines(of, back), lines(of, "what it wrote is lost")];
    assert_eq!(loses(0), [0; 3], "a page that is shut loses nothing");
    if std::env::var(FETCHED).is_ok_and(|asked| asked.trim() == "all") {
        println!("the card copies what the title wrote at its own pace: an open page may lose it or not");
        return;
    }
    assert_eq!(loses(1), [1; 3], "a page left open loses it, and it is told");
    assert_eq!(lines(0, ": 1 of its writes were queued instead"), 1);
}

#[test]
fn what_the_title_writes_over_after_the_image_in_the_middle_read_it_is_told_with_its_place() {
    if let Some((role, folder)) = role() {
        if role == READ_OVER {
            crate::host::middle::ONCE_MADE_FOR_TEST.set(writes_over_what_was_read).expect("set once");
        }
        let walk = Walk::new(&role);
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, &EACH[..1]), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, false);
        });
        return;
    }
    let test = "whole::limbs::what_the_title_writes_over_after_the_image_in_the_middle_read_it_is_told_with_its_place";
    let (told, _) = told_and_kept(test, [READ_WHOLE, READ_OVER], |_| ());
    for (of, told) in told.iter().enumerate() {
        without_a_fault(told);
        told.lines().filter(|line| line.contains(READS_HELD)).for_each(|line| println!("{of}: {line}"));
    }
    let lines = |of: usize, what: &str| told[of].matches(what).count();
    let read = "the image in the middle read what the title wrote over while the card drew the image in the middle";
    assert_eq!([0, 1].map(|of| lines(of, "the image in the middle read what the title wrote over ")), [0, 1], "it is told once");
    assert_eq!(lines(1, &format!("{read}: the bones of a body (5) at ")), 1, "with what it is");
    assert_eq!(lines(1, ", byte 0 of it, "), 1, "with its first byte");
    let looked = |line: &str| line.split_once("; what ")?.1.split_once(" images read of the title's ")?.0.parse::<u32>().ok();
    assert!(told[0].lines().filter_map(looked).sum::<u32>() >= 3, "each image is looked at");
    let each = lines(0, " of them read or drew something ");
    assert_eq!(lines(0, " KB each, 100.0 % of it read as their lists were sent too): "), each, "all of it is named");
    assert_eq!(lines(0, ": 0 of them read or drew something "), each, "nothing was written over");
}

fn guessed_then_posed(test: &str, [whole, without, with]: [&str; 3]) -> Option<[String; 2]> {
    if let Some((role, folder)) = role() {
        let walk = Walk::new(&role);
        let by_the_title = role == whole;
        let each: &[Taken] = if by_the_title { &[Taken::AsItIs, Taken::HalfWay] } else { &EACH[..1] };
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, each), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, by_the_title);
        });
        return None;
    }
    let (told, seen) = told_and_kept(&format!("whole::limbs::{test}"), [whole, without, with], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let mut wrong = Vec::new();
    for image in FIRST..=LAST_ONE {
        let [title, placed, posed] = seen.each_ref().map(|of| &of[image as usize - 1]);
        let ([now, half], [placed_now, placed], [posed_now, posed]) = (&title[..], &placed[..], &posed[..]) else {
            panic!("image {image}: {} by the title, {} and {} by the engine", title.len(), placed.len(), posed.len());
        };
        let [guessed, true_pose] = [placed, posed].map(|shown| apart(shown, half));
        println!("image {image}: {guessed:.3} % apart with a guessed pose, {true_pose:.3} % with the one told late");
        let mut expected = |holds: bool, what: &str| {
            if !holds {
                wrong.push(format!("image {image}: {what}"))
            }
        };
        expected(now == placed_now && now == posed_now, "the title's own one is not as it draws it");
        if image > FIRST + 1 {
            expected(guessed > 0.2, "the guess is too good to tell");
            expected(true_pose < 0.05, "the pose told late is not the one shown");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let again = |told: &str| told.matches(" had only the player's body placed again, in ").count();
    assert_eq!([&told[1], &told[2]].map(|told| again(told) > 0), [false, true], "the body alone is placed again when its pose comes");
    let [_, without, with] = told;
    Some([without, with])
}

#[test]
fn a_pose_told_once_its_image_is_placed_is_shown_in_it() {
    _ = guessed_then_posed("a_pose_told_once_its_image_is_placed_is_shown_in_it", [HALF_WAY, PLACED, POSED_LATE]);
}

#[test]
fn a_lamp_he_holds_goes_where_a_pose_told_late_puts_his_hand() {
    let test = "a_lamp_he_holds_goes_where_a_pose_told_late_puts_his_hand";
    let Some(told) = guessed_then_posed(test, [WITH_HIS_LAMP, LAMP_PLACED, LAMP_POSED_LATE]) else { return };
    let said = told.each_ref().map(|told| {
        let last = told.lines().rfind(|line| line.contains(" times one went with a bone of the player's, "));
        last.expect("his lamp is told of").to_owned()
    });
    said.iter().for_each(|said| println!("{said}"));
    let none = " 0 of them placed again once his pose came";
    assert_eq!(said.map(|said| said.contains(none)), [true, false], "it is placed again when his pose comes");
}

#[test]
fn a_pose_told_after_the_last_look_is_shown_in_an_image_that_waits_for_it() {
    let test = "a_pose_told_after_the_last_look_is_shown_in_an_image_that_waits_for_it";
    let Some([left, waited]) = guessed_then_posed(test, [HALF_WAY, LEFT_WITHOUT, WAITED_FOR]) else { return };
    let said = |told: &str| {
        let [left, waited] = [" left at the last look without the player's pose (", " waited for the player's pose past the last look ("];
        [left, waited].map(|what| told.contains(what))
    };
    assert_eq!([said(&left), said(&waited)], [[true, false], [false, true]], "each is counted for what it did");
}

#[test]
fn a_pose_told_late_is_shown_where_the_hand_turned_the_view() {
    if let Some((role, folder)) = role() {
        let by_the_title = role == HALF_WAY_BY_HAND;
        by_hand::turns_the_title(by_the_title, FIRST + 2);
        let walk = Walk::new(&role);
        let each: &[Taken] = if by_the_title { &[Taken::AsItIs, Taken::HalfWay] } else { &EACH[..1] };
        shows(&walk.title, &role, &folder, (FIRST..=LAST_ONE, each), |list, sent, image, taken| {
            walk.recorded(list, sent, image, taken, by_the_title);
        });
        return;
    }
    let test = "whole::limbs::a_pose_told_late_is_shown_where_the_hand_turned_the_view";
    let (told, seen) = told_and_kept(test, [HALF_WAY_BY_HAND, by_hand::POSED_LATE], |folders| folders.map(read));
    told.iter().for_each(|told| without_a_fault(told));
    let mut wrong = Vec::new();
    for image in FIRST + 2..=LAST_ONE {
        let [title, posed] = seen.each_ref().map(|of| &of[image as usize - 1]);
        let ([now, half], [posed_now, posed]) = (&title[..], &posed[..]) else {
            panic!("image {image}: {} by the title, {} by the engine", title.len(), posed.len());
        };
        let [held, now, half] = [apart(now, half), apart(posed_now, now), apart(posed, half)];
        let said = format!("image {image}: {held:.2} % apart when held; {now:.3} % for the title's own, {half:.3} % in the middle");
        println!("{said}");
        if held < 0.5 || now.max(half) > 0.05 {
            wrong.push(said);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let again = told[1].matches(" had only the player's body placed again, in ").count();
    assert!(again > 0, "the body alone is placed again when its pose comes");
    let turned = told[1].matches(by_hand::AGAIN).count() as u64;
    assert!(turned >= LAST_ONE - FIRST, "{turned} images were turned");
}
