// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::by_hash::{Code, switch_from};

const LEN: usize = 2880;
const FNV: u64 = 0x1ad5_558d_f03f_1eee;

const fn rule(from: usize, words: &'static [u32]) -> Code {
    Code { len: LEN, fnv: FNV, from, to: from + 4 * words.len(), words, every_host: true }
}

pub(super) static RULES: [Code; 7] = [
    rule(0x310, &[0xF42C_1210, 0xFA00_0040]),
    rule(0x354, &[0x7E44_5448]),
    rule(0x3ac, &[0x0000_9A34]),
    rule(0x3b8, &[0x0E44_444D]),
    rule(0x52c, &[0x1E2C_3EF2, 0x062C_2D22]),
    rule(0x6f8, &[0x1E3E_24F2, 0x063E_3F22]),
    rule(0x708, &[0x0000_9A35]),
];

static CONSERVATIVE: AtomicBool = AtomicBool::new(true);

thread_local! {
    static HERE: Cell<Option<bool>> = const { Cell::new(None) };
}

pub fn set_host_conservative(on: bool) {
    CONSERVATIVE.store(on, Ordering::Relaxed);
}

pub fn host_conservative() -> bool {
    HERE.get().unwrap_or_else(|| CONSERVATIVE.load(Ordering::Relaxed))
}

fn switched_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| switch_from(std::env::var("COROQ_WHOLE_WIRES").ok().as_deref()))
}

pub fn wires_widened() -> bool {
    !host_conservative() && switched_on()
}

pub(super) fn rules() -> &'static [Code] {
    if wires_widened() { &RULES } else { &[] }
}

#[cfg(test)]
pub(super) fn with<T>(conservative: bool, f: impl FnOnce() -> T) -> T {
    let was = HERE.replace(Some(conservative));
    let r = f();
    HERE.set(was);
    r
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::by_hash::code_rules_for;
    use super::*;
    use crate::gfx10::{Fields, Instruction, Operand, Valu, decode};

    const END: u32 = 0xBF81_0000;
    const PRODUCT: u32 = 0xD507_0016;
    const SHAPES: [[f32; 2]; 6] =
        [[1920.0, 1080.0], [2560.0, 1600.0], [3440.0, 1440.0], [5120.0, 1440.0], [640.0, 480.0], [512.0, 512.0]];

    fn decoded(words: &[u32]) -> Vec<Instruction> {
        let code: Vec<u8> = words.iter().chain(&[END]).flat_map(|word| word.to_le_bytes()).collect();
        let mut found = decode(&code).expect("whole instructions");
        assert_eq!(found.pop().and_then(|last| last.name()), Some("s_endpgm"));
        found
    }

    fn run(words: &[u32], scalars: &[(u8, f32)], lane: &mut BTreeMap<u8, f32>) {
        for inst in decoded(words) {
            let Fields::Valu(Valu { dst: Some(Operand::Vector { reg, .. }), src, .. }) = inst.fields(false) else {
                panic!("{}", inst.text(false));
            };
            let read = |from: &Operand| match *from {
                Operand::Vector { reg, .. } => lane[&reg],
                Operand::Scalar { code, .. } => scalars.iter().find(|s| s.0 == code).expect("a scalar").1,
                Operand::Const(242) => 1.0,
                _ => panic!("{}", inst.text(false)),
            };
            let read: Vec<f32> = src.iter().map(read).collect();
            let made = match (inst.name(), read.as_slice()) {
                (Some("v_rcp_f32"), [a]) => 1.0 / a,
                (Some("v_mul_legacy_f32"), [a, b]) => a * b,
                (Some("v_min_f32"), [a, b]) => a.min(*b),
                (Some("v_add_f32"), [a, b]) => a + b,
                _ => panic!("{}", inst.text(false)),
            };
            lane.insert(reg, made);
        }
    }

    fn halves([width, height]: [f32; 2], pixels: f32) -> [[f32; 2]; 2] {
        let shape = width / height;
        let radius = pixels * shape;
        let scalars = [(72, 1.2), (77, 1.2 * shape)];
        let mut lane = BTreeMap::from([(31, radius)]);
        for words in [RULES[1].words, RULES[3].words, RULES[4].words] {
            run(words, &scalars, &mut lane);
        }
        let now = radius + 0.5 * lane[&22];
        lane.insert(18, radius);
        run(RULES[5].words, &scalars, &mut lane);
        let before = radius + 0.5 * lane[&31];
        let title = radius + 0.5 * radius.min(1.0);
        [now, before].map(|half| [title / shape, half / shape])
    }

    #[test]
    fn a_wire_is_half_a_pixel_wider_on_each_side_whatever_the_shape_of_the_screen() {
        for shape in SHAPES {
            for pixels in [0.0, 0.01, 0.1, 0.3, 0.5, 1.0, 4.0] {
                let [now, before] = halves(shape, pixels);
                assert_eq!(now, before, "{shape:?} {pixels}");
                let [title, wide] = now;
                assert!((wide - title - 0.5).abs() < 1e-5, "{shape:?} {pixels}: {title} to {wide}");
            }
        }
    }

    #[test]
    fn a_wire_thinner_than_a_pixel_reaches_the_middle_of_one_in_every_column() {
        let missed = |half: f32| {
            let columns = 4000;
            (0..=45).step_by(3).map(|degrees| (degrees as f32).to_radians().tan()).fold(0, |all, slope| {
                let reach = half * slope.hypot(1.0);
                let empty = |column: &i32| {
                    let middle = 0.37 + slope * *column as f32;
                    (middle - reach).ceil() > (middle + reach).floor()
                };
                all + (0..columns).filter(empty).count()
            })
        };
        for shape in SHAPES {
            for pixels in [0.01, 0.1, 0.2] {
                let [[title, wide], _] = halves(shape, pixels);
                assert_eq!(missed(wide), 0, "{shape:?} {pixels}");
                assert!(missed(title) > 1000, "{shape:?} {pixels}");
            }
        }
    }

    #[test]
    fn the_words_read_the_two_scales_of_the_view_at_once() {
        let text = |words: &[u32]| decoded(words).iter().map(|inst| inst.text(false)).collect::<Vec<_>>();
        assert_eq!(text(RULES[0].words), ["s_buffer_load_dwordx8 s[72:79], s[32:35], 0x000040"]);
        assert_eq!(text(&[PRODUCT, RULES[2].words[0]]), ["v_mul_legacy_f32 v22, s52, s77"]);
        assert_eq!(text(&[PRODUCT, RULES[6].words[0]]), ["v_mul_legacy_f32 v22, s53, s77"]);
        assert!(RULES.iter().all(|rule| rule.to <= rule.len && rule.to - rule.from == 4 * rule.words.len()));
        assert!(RULES.windows(2).all(|two| two[0].to <= two[1].from));
    }

    #[test]
    fn only_a_card_that_draws_without_the_titles_mode_has_its_wires_widened() {
        let rules = |conservative, len, fnv| with(conservative, || code_rules_for(len, fnv).count());
        assert_eq!(rules(false, LEN, FNV), if switched_on() { RULES.len() } else { 0 });
        assert_eq!(rules(true, LEN, FNV), 0);
        assert_eq!(rules(false, LEN, FNV ^ 1), 0);
        assert_eq!(rules(false, LEN + 4, FNV), 0);
    }
}
