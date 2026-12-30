// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::emit::bitcode::interp::{
    End, Event, Trace, Val, by_value, first_difference, run, until_a_product_vanishes, with_scenes_alone,
};
use crate::emit::bitcode::opt::tests::check_ssa;
use crate::emit::bitcode::{Attr, Bin, Cast, Module, Op, Term, V, pred};
use crate::emit::by_hash::{with_plain_products, with_ruled_products};
use crate::emit::exact_check::{Verdict, over_scenes};

const SEEDS: u64 = 1 << 15;
const ONE: f32 = 1.0;

struct Scene {
    m: Module,
    b: usize,
    reads: u32,
    sent: u32,
}

impl Scene {
    fn new() -> Self {
        let mut m = Module::default();
        let b = m.new_block();
        Self { m, b, reads: 0, sent: 0 }
    }

    fn read(&mut self, name: &str, result: &str, code: u32, handle: u32) -> V {
        let float = self.m.float();
        let four = self.m.named_struct(result, vec![float; 4]);
        let (handle, row) = (self.m.i32(handle), self.m.i32(self.reads));
        self.reads += 1;
        let read = self.m.emit_dx_op(self.b, name, Attr::ReadOnly, four, code, &[handle, row]);
        self.m.extract(self.b, read, 0)
    }

    fn number(&mut self) -> V {
        self.read("cbufferLoadLegacy.f32", "dx.types.CBufRet.f32", 59, 0)
    }

    fn texel(&mut self, image: u32) -> V {
        self.read("textureLoad.f32", "dx.types.ResRet.f32", 66, image)
    }

    fn known(&mut self, x: f32) -> V {
        self.m.f32(x.to_bits())
    }

    fn bin(&mut self, op: Bin, x: V, y: V) -> V {
        self.m.bin(self.b, op, x, y)
    }

    fn one(&mut self, code: u32, x: V) -> V {
        let float = self.m.float();
        self.m.emit_dx_op(self.b, "unary.f32", Attr::ReadNone, float, code, &[x])
    }

    fn two(&mut self, code: u32, x: V, y: V) -> V {
        let float = self.m.float();
        self.m.emit_dx_op(self.b, "binary.f32", Attr::ReadNone, float, code, &[x, y])
    }

    fn inverse(&mut self, x: V) -> V {
        let one = self.known(ONE);
        self.bin(Bin::SDiv, one, x)
    }

    fn through_a_half(&mut self, x: V) -> V {
        let (whole, float) = (self.m.int(32), self.m.float());
        let half = self.m.emit_dx_op(self.b, "legacyF32ToF16", Attr::ReadNone, whole, 130, &[x]);
        self.m.emit_dx_op(self.b, "legacyF16ToF32", Attr::ReadNone, float, 131, &[half])
    }

    fn ruled(&mut self, x: V, y: V) -> V {
        let zero = self.m.f32(0);
        let made = self.bin(Bin::Mul, x, y);
        let tests = [x, y].map(|v| self.m.cmp(self.b, pred::OEQ, v, zero));
        let either = self.bin(Bin::Or, tests[0], tests[1]);
        self.m.select(self.b, either, zero, made)
    }

    fn root_of(&mut self, x: V, y: V) -> (V, V) {
        let (across, up) = (self.bin(Bin::Mul, x, x), self.bin(Bin::Mul, y, y));
        let sum = self.bin(Bin::Add, across, up);
        (sum, self.one(25, sum))
    }

    fn send_to(&mut self, target: u32, x: V) {
        let (void, target, zero, place) = (self.m.void(), self.m.i32(target), self.m.i32(0), self.m.i32(self.sent));
        self.sent += 1;
        self.m.emit_dx_op(self.b, "storeOutput.f32", Attr::NoUnwind, void, 5, &[target, zero, place, x]);
    }

    fn send(&mut self, x: V) {
        self.send_to(0, x);
    }

    fn send_the_size_of(&mut self, x: V) {
        let size = self.one(6, x);
        self.send(size);
    }
}

fn relaxed(m: &Module) -> Module {
    let mut m = m.clone();
    m.drop_proved_zero_tests();
    m.drop_dead();
    check_ssa(&m);
    m
}

fn spoilt(m: &Module) -> Module {
    let mut m = m.clone();
    let never = m.bool(false);
    for i in 0..m.insts.len() as u32 {
        if m.product_under_tests(i).is_some()
            && let Op::Select(both, ..) = &mut m.insts[i as usize].op
        {
            *both = never;
        }
    }
    m
}

fn tests(m: &Module) -> usize {
    m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| matches!(m.insts[i as usize].op, Op::Cmp(pred::OEQ, ..))).count()
}

fn holds(m: &Module) -> usize {
    m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| m.op_code(i) == Some(36)).count()
}

fn in_scenes<T>(f: impl FnOnce() -> T) -> T {
    by_value(|| with_scenes_alone(f))
}

fn apart_in(seed: u64, a: &Module, b: &Module) -> Option<String> {
    let (x, y) = (run(a, seed), run(b, seed));
    assert_eq!((&x.end, &y.end), (&End::Ret, &End::Ret));
    first_difference(&x, &y)?;
    until_a_product_vanishes(|| first_difference(&run(a, seed), &run(b, seed))).map(|first| format!("seed {seed}: {first}"))
}

fn apart(a: &Module, b: &Module) -> Option<String> {
    in_scenes(|| (0..SEEDS).find_map(|seed| apart_in(seed, a, b)))
}

fn first_sent(t: &Trace) -> f32 {
    let last = |e: &Event| match e {
        Event::Call { args, .. } => args.last().and_then(Val::bits).map(|x| f32::from_bits(x as u32)),
        _ => None,
    };
    t.events.iter().find_map(last).expect("a number sent")
}

#[track_caller]
fn keeps(left: usize, build: impl Fn(&mut Scene)) -> [Module; 2] {
    let mut s = Scene::new();
    build(&mut s);
    s.m.terminate(s.b, Term::Ret);
    let plain = with_plain_products(|| relaxed(&s.m));
    assert_eq!(tests(&plain), left);
    assert_eq!(apart(&s.m, &plain), None);
    [s.m, plain]
}

#[track_caller]
fn keeps_what_shows(left: usize, build: impl Fn(&mut Scene)) -> [Module; 2] {
    let [whole, plain] = keeps(left, build);
    assert!(apart(&whole, &spoilt(&whole)).is_some(), "nothing drawn shows the rule");
    [whole, plain]
}

#[test]
fn a_product_of_two_numbers_that_were_read_needs_no_test() {
    let [whole, _] = keeps(0, |s| {
        let (x, y) = (s.number(), s.number());
        let p = s.ruled(x, y);
        s.send_the_size_of(p);
    });
    assert_eq!(tests(&whole), 2);
    assert_eq!(tests(&with_plain_products(|| with_ruled_products(|| relaxed(&whole)))), 2);
}

#[test]
fn the_sign_of_nothing_decides_the_sign_of_its_inverse() {
    keeps_what_shows(2, |s| {
        let (x, y, one) = (s.number(), s.number(), s.known(ONE));
        let p = s.ruled(x, y);
        let far = s.inverse(p);
        let near = s.two(36, far, one);
        s.send(near);
    });
}

#[test]
fn a_sum_keeps_one_rule_for_the_sign_of_nothing() {
    keeps_what_shows(2, |s| {
        let mut sum = None;
        for _ in 0..3 {
            let (x, y) = (s.number(), s.number());
            let p = s.ruled(x, y);
            sum = Some(sum.map_or(p, |sum| s.bin(Bin::Add, sum, p)));
        }
        let far = s.inverse(sum.expect("a sum"));
        let one = s.known(ONE);
        let near = s.two(36, far, one);
        s.send(near);
    });
}

#[test]
fn an_inverse_keeps_its_size_and_its_sign() {
    keeps_what_shows(1, |s| {
        let (x, y) = (s.number(), s.number());
        let far = s.inverse(x);
        let p = s.ruled(y, far);
        s.send_the_size_of(p);
        let below = s.known(-ONE);
        let least = s.two(35, far, below);
        s.send(least);
    });
}

#[test]
fn the_logarithm_and_the_root_of_an_infinity_stay_infinite() {
    for code in [23, 24] {
        keeps_what_shows(1, |s| {
            let (x, y) = (s.number(), s.number());
            let size = s.one(6, x);
            let far = s.inverse(size);
            let far = s.one(code, far);
            let p = s.ruled(y, far);
            s.send_the_size_of(p);
        });
    }
}

#[test]
fn an_infinity_kept_in_memory_is_met_again() {
    keeps_what_shows(1, |s| {
        let float = s.m.float();
        let words = s.m.array(4, float);
        let (kept, second) = (s.m.global("kept", words, 3), s.m.i32(1));
        let (x, y) = (s.number(), s.number());
        let far = s.inverse(x);
        let at = s.m.element(s.b, kept, second);
        s.m.store(s.b, at, far);
        let again = s.m.element(s.b, kept, second);
        let met = s.m.load(s.b, again);
        let p = s.ruled(y, met);
        s.send_the_size_of(p);
    });
}

#[test]
fn an_infinity_kept_as_a_half_is_met_again() {
    keeps_what_shows(1, |s| {
        let (x, y) = (s.number(), s.number());
        let far = s.inverse(x);
        let met = s.through_a_half(far);
        let p = s.ruled(y, met);
        s.send_the_size_of(p);
    });
    keeps(0, |s| {
        let (x, y) = (s.number(), s.number());
        let met = s.through_a_half(x);
        let p = s.ruled(y, met);
        s.send_the_size_of(p);
    });
}

#[test]
fn an_infinity_that_means_no_limit_goes_through() {
    keeps_what_shows(1, |s| {
        let (weight, sum, before) = (s.number(), s.number(), s.number());
        let weight = s.through_a_half(weight);
        let share = s.inverse(weight);
        let mean = s.ruled(sum, share);
        let least = s.two(36, before, mean);
        s.send_the_size_of(least);
    });
}

#[test]
fn a_texel_may_be_no_number() {
    keeps_what_shows(1, |s| {
        let (c, y, zero) = (s.texel(1), s.number(), s.known(0.0));
        let above = s.two(35, c, zero);
        let p = s.ruled(above, y);
        s.send_the_size_of(p);
    });
}

#[test]
fn an_image_opened_from_a_share_holds_numbers() {
    let opened = |image: u32, by_a_sum: bool| {
        move |s: &mut Scene| {
            let (c, y, two, less) = (s.texel(1), s.number(), s.known(2.0), s.known(-ONE));
            let twice = if by_a_sum { s.bin(Bin::Add, c, c) } else { s.ruled(c, two) };
            let way = s.bin(Bin::Add, twice, less);
            s.send(way);
            let d = s.texel(image);
            let p = s.ruled(d, y);
            s.send_the_size_of(p);
        }
    };
    keeps(0, opened(1, true));
    keeps(1, opened(2, true));
    keeps(0, opened(1, false));
}

#[test]
fn a_program_that_describes_a_surface_reads_numbers() {
    let painted = |targets: u32, on_the_screen: bool| {
        move |s: &mut Scene| {
            s.m.set_targets((0..targets).filter(|_| on_the_screen).collect());
            let (c, y) = (s.texel(1), s.number());
            let p = s.ruled(c, y);
            let size = s.one(6, p);
            (0..targets).for_each(|target| s.send_to(target, size));
        }
    };
    keeps(0, painted(5, true));
    keeps(1, painted(4, true));
    keeps(1, painted(5, false));
}

#[test]
fn a_word_gathered_from_an_image_may_be_infinite() {
    keeps(1, |s| {
        let (whole, float) = (s.m.int(32), s.m.float());
        let four = s.m.named_struct("dx.types.ResRet.i32", vec![whole; 4]);
        let (image, row) = (s.m.i32(1), s.m.i32(s.reads));
        s.reads += 1;
        let read = s.m.emit_dx_op(s.b, "textureGather.i32", Attr::ReadOnly, four, 73, &[image, row]);
        let word = s.m.extract(s.b, read, 0);
        let (x, y) = (s.m.cast(s.b, Cast::Bitcast, word, float), s.number());
        let p = s.ruled(x, y);
        s.send_the_size_of(p);
    });
}

#[test]
fn a_half_known_to_be_infinite_keeps_the_rule() {
    let opened = |half: u32| {
        move |s: &mut Scene| {
            let (float, half) = (s.m.float(), s.m.i32(half));
            let x = s.m.emit_dx_op(s.b, "legacyF16ToF32", Attr::ReadNone, float, 131, &[half]);
            let y = s.number();
            let p = s.ruled(x, y);
            s.send_the_size_of(p);
        }
    };
    keeps(0, opened(0x3C00));
    keeps(1, opened(0x7C00));
}

#[test]
fn a_number_whose_kind_is_asked_through_a_sum_may_be_none() {
    keeps(1, |s| {
        let (x, y, z, zero) = (s.number(), s.number(), s.number(), s.known(0.0));
        let sum = s.bin(Bin::Add, x, z);
        let known = s.m.cmp(s.b, pred::ORD, sum, sum);
        let p = s.ruled(x, y);
        let kept = s.m.select(s.b, known, p, zero);
        s.send_the_size_of(kept);
    });
}

#[test]
fn a_number_whose_kind_is_asked_may_be_none() {
    keeps(1, |s| {
        let (x, y, zero) = (s.number(), s.number(), s.known(0.0));
        let bit = s.m.int(1);
        let far = s.m.emit_dx_op(s.b, "isSpecialFloat.f32", Attr::ReadNone, bit, 9, &[x]);
        let p = s.ruled(x, y);
        let kept = s.m.select(s.b, far, zero, p);
        s.send_the_size_of(kept);
    });
    keeps(1, |s| {
        let (x, y, zero, whole) = (s.number(), s.number(), s.known(0.0), s.m.int(32));
        let bits = s.m.cast(s.b, Cast::Bitcast, x, whole);
        let (size, ends) = (s.m.i32(0x7FFF_FFFF), s.m.i32(0x7F80_0000));
        let bits = s.bin(Bin::And, bits, size);
        let none = s.m.cmp(s.b, pred::IUGT, bits, ends);
        let p = s.ruled(x, y);
        let kept = s.m.select(s.b, none, zero, p);
        s.send_the_size_of(kept);
    });
}

fn lit_from(s: &mut Scene, way: [V; 2]) {
    let [l, k] = [(); 2].map(|_| s.number());
    let parts = [s.ruled(way[0], l), s.ruled(way[1], k)];
    let dot = s.bin(Bin::Add, parts[0], parts[1]);
    s.send_the_size_of(dot);
}

#[test]
fn a_direction_needs_no_test_and_no_length_gives_nothing() {
    let [whole, plain] = keeps_what_shows(0, |s| {
        let (x, y) = (s.number(), s.number());
        let (sum, root) = s.root_of(x, y);
        s.send(sum);
        let way = [x, y].map(|v| s.ruled(v, root));
        lit_from(s, way);
    });
    assert_eq!((holds(&whole), holds(&plain)), (0, 1));
    let lengths = in_scenes(|| (0..SEEDS).map(|seed| first_sent(&run(&whole, seed))).collect::<Vec<_>>());
    assert!(lengths.contains(&0.0));
    assert!(lengths.iter().any(|&x| x > 0.0 && x < 1e-25));
    let lost = |&seed: &u64| first_difference(&run(&whole, seed), &run(&plain, seed)).is_some();
    let lost: Vec<_> = in_scenes(|| (0..SEEDS).filter(lost).collect());
    assert!(!lost.is_empty() && lost.iter().all(|&seed| lengths[seed as usize] == 0.0), "{lost:?}");
}

#[test]
fn a_direction_made_without_the_rule_stays_as_it_is() {
    let [_, plain] = keeps_what_shows(2, |s| {
        let (x, y) = (s.number(), s.number());
        let (_, root) = s.root_of(x, y);
        let way = [x, y].map(|v| s.bin(Bin::Mul, v, root));
        let light = s.number();
        let parts = way.map(|v| s.ruled(v, light));
        let dot = s.bin(Bin::Add, parts[0], parts[1]);
        s.send_the_size_of(dot);
    });
    assert_eq!(holds(&plain), 0);
}

#[test]
fn a_sum_that_may_go_under_nothing_makes_no_direction() {
    let less_a_square = |sized: bool| {
        move |s: &mut Scene| {
            let (x, y, zero) = (s.number(), s.number(), s.known(0.0));
            let turned = s.bin(Bin::Sub, zero, y);
            let other = if sized { s.one(6, y) } else { y };
            let parts = [s.bin(Bin::Mul, x, x), s.bin(Bin::Mul, other, turned)];
            let sum = s.bin(Bin::Add, parts[0], parts[1]);
            let root = s.one(25, sum);
            let way = s.ruled(x, root);
            s.send_the_size_of(way);
        }
    };
    for sized in [false, true] {
        let [_, plain] = keeps_what_shows(1, less_a_square(sized));
        assert_eq!(holds(&plain), 0);
    }
}

#[test]
fn a_product_that_also_serves_without_its_rule_keeps_it() {
    let [_, plain] = keeps_what_shows(1, |s| {
        let (x, y) = (s.number(), s.number());
        let (_, root) = s.root_of(x, y);
        let way = s.ruled(x, root);
        let V::Inst(i) = way else { unreachable!() };
        let bare = s.m.product_under_tests(i).expect("a ruled product").plain;
        s.send(bare);
        s.send_the_size_of(way);
    });
    assert_eq!(holds(&plain), 0);
}

#[test]
fn a_direction_made_of_texels_keeps_its_tests() {
    keeps_what_shows(2, |s| {
        let (x, y, l) = (s.texel(1), s.texel(1), s.number());
        let (_, root) = s.root_of(x, y);
        let way = s.ruled(x, root);
        s.send_the_size_of(way);
        let lit = s.ruled(l, l);
        s.send(lit);
    });
}

#[test]
fn scenes_that_do_not_run_to_their_end_prove_nothing() {
    let failed = |whole: u32, vanished: u32| matches!(over_scenes(whole, vanished, 128), Verdict::Failed(_));
    assert!(failed(0, 0) && failed(0, 128) && failed(31, 97));
    assert_eq!(over_scenes(32, 0, 128), Verdict::Equal { seeds: 32 });
    assert!(matches!(over_scenes(96, 1, 128), Verdict::Proven(_)));
}
