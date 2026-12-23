// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::UserData;
use coroq_shader::resource::RootIndexedView;

use super::super::tests::program;
use super::*;

const NUMBERS: [u32; 28] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 15, 32, 33, 57, 59, 64, 96, 139, 160, 216, 217, 251, 252, 253, 4704, !0 >> 5 << 2, 1 << 20, 77,
];
const MAIN: u64 = 0;
const HANDLE: u64 = 1;
const SHAPED: u64 = 2;
const ROW: u64 = 3;
const LOAD: u64 = 4;
const GIVEN: u64 = 5;
const FUNCTIONS: u64 = 6;
const ADD: u64 = 0;
const SUBTRACT: u64 = 1;
const MULTIPLY: u64 = 2;
const LEFT: u64 = 7;
const RIGHT: u64 = 8;
const AND: u64 = 10;
const NO_VALUE: u64 = FUNCTIONS + NUMBERS.len() as u64;
const LISTS_AT: u64 = NO_VALUE + 1;
const WORDS_AT: u64 = NO_VALUE + 2;
const ZERO_AT: u64 = NO_VALUE + 3;
const MANY_AT: u64 = NO_VALUE + 4;
const OUTSIDE: u64 = NO_VALUE + 5;

#[derive(Default)]
struct Written {
    bits: Vec<bool>,
}

impl Written {
    fn put(&mut self, value: u64, bits: u32) {
        self.bits.extend((0..bits).map(|k| value >> k & 1 != 0));
    }

    fn variable(&mut self, mut value: u64, bits: u32) {
        let piece = 1 << (bits - 1);
        while value >= piece {
            self.put(value % piece | piece, bits);
            value /= piece;
        }
        self.put(value, bits);
    }

    fn align(&mut self) {
        self.bits.resize(self.bits.len().next_multiple_of(32), false);
    }

    fn record(&mut self, width: u32, code: u64, values: &[u64]) {
        self.put(3, width);
        self.variable(code, 6);
        self.variable(values.len() as u64, 6);
        values.iter().for_each(|&value| self.variable(value, 6));
    }

    fn short(&mut self, width: u32, id: u64, code: u64, values: &[u64]) {
        self.put(id, width);
        self.put(code, 6);
        self.variable(values.len() as u64, 6);
        values.iter().for_each(|&value| self.variable(value, 8));
    }

    fn shape_of_the_short_ones(&mut self, width: u32) {
        let [fixed, variable, array] = [1, 2, 3];
        self.put(2, width);
        self.variable(3, 5);
        self.put(0, 1);
        self.put(fixed, 3);
        self.variable(6, 5);
        self.put(0, 1);
        self.put(array, 3);
        self.put(0, 1);
        self.put(variable, 3);
        self.variable(8, 5);
    }

    fn block(&mut self, around: u32, id: u32, width: u32, inside: impl FnOnce(&mut Written)) {
        self.put(1, around);
        self.variable(id.into(), 8);
        self.variable(width.into(), 4);
        self.align();
        let length = self.bits.len();
        self.put(0, 32);
        inside(self);
        self.put(0, width);
        self.align();
        let words = (self.bits.len() - length) / 32 - 1;
        (0..32).for_each(|k| self.bits[length + k] = words >> k & 1 != 0);
    }

    fn bytes(self) -> Vec<u8> {
        self.bits.chunks(8).map(|byte| byte.iter().enumerate().map(|(k, &bit)| u8::from(bit) << k).sum()).collect()
    }
}

fn number(of: u32) -> u64 {
    FUNCTIONS + NUMBERS.iter().position(|&one| one == of).expect("a number of the test") as u64
}

struct Body {
    values: u64,
    records: Vec<(u64, Vec<u64>)>,
}

impl Body {
    fn made(&mut self, code: u64, record: Vec<u64>) -> u64 {
        self.records.push((code, record));
        self.values += 1;
        self.values - 1
    }

    fn back(&self, value: u64) -> u64 {
        self.values - value
    }

    fn call(&mut self, function: u64, arguments: &[u64]) -> u64 {
        const FIRST_TYPE: u64 = 3;
        let mut record = vec![0, 1 << 15, FIRST_TYPE + function, self.back(function)];
        record.extend(arguments.iter().map(|&value| self.back(value)));
        if function == GIVEN {
            self.records.push((34, record));
            return u64::MAX;
        }
        self.made(34, record)
    }

    fn handle(&mut self, bound: u64, index: u64) -> u64 {
        let bare = self.call(HANDLE, &[number(217), bound, index, number(0)]);
        self.call(SHAPED, &[number(216), bare, number(0)])
    }

    fn part(&mut self, of: u64, part: u64) -> u64 {
        self.made(26, vec![self.back(of), part])
    }

    fn both(&mut self, how: u64, left: u64, right: u64) -> u64 {
        self.made(2, vec![self.back(left), self.back(right), how])
    }

    fn word(&mut self, row: u64, part: u64) -> u64 {
        let words = self.handle(WORDS_AT, number(0));
        let row = self.call(ROW, &[number(59), words, row]);
        self.part(row, part)
    }

    fn place(&mut self, word: u64, plus: u64) -> u64 {
        let sum = self.both(ADD, word, plus);
        let entry = self.both(RIGHT, sum, number(5));
        self.both(LEFT, entry, number(2))
    }

    fn load(&mut self, from: u64, place: u64, mask: u32) -> u64 {
        self.call(LOAD, &[number(139), from, place, NO_VALUE, number(mask), number(4)])
    }
}

fn module(short: bool, body: impl FnOnce(&mut Body)) -> Vec<u8> {
    const WIDTH: u32 = 4;
    let mut made = Body { values: OUTSIDE, records: Vec::new() };
    body(&mut made);
    let mut all = Written::default();
    all.put(LLVM_MAGIC, 32);
    all.block(OUTER_WIDTH, MODULE, WIDTH, |of| {
        of.record(WIDTH, 1, &[1]);
        if short {
            of.block(WIDTH, BLOCK_INFO, WIDTH, |info| {
                info.record(WIDTH, 1, &[FUNCTION.into()]);
                info.shape_of_the_short_ones(WIDTH);
            });
        }
        of.block(WIDTH, TYPES, WIDTH, |types| {
            let [void, number, other] = [0, 1, 2];
            types.record(WIDTH, 1, &[9]);
            types.record(WIDTH, 2, &[]);
            types.record(WIDTH, 7, &[32]);
            types.record(WIDTH, 6, &[0]);
            types.record(WIDTH, 21, &[0, void]);
            types.record(WIDTH, 21, &[0, other, number, other, number, number]);
            types.record(WIDTH, 21, &[0, other, number, other, number]);
            types.record(WIDTH, 21, &[0, other, number, other, number]);
            types.record(WIDTH, 21, &[0, other, number, other, number, number, number, number]);
            types.record(WIDTH, 21, &[0, void, other]);
        });
        (0..FUNCTIONS).for_each(|k| of.record(WIDTH, 8, &[3 + k, 0, u64::from(k != MAIN), 0]));
        of.block(WIDTH, CONSTANTS, WIDTH, |constants| {
            constants.record(WIDTH, 1, &[1]);
            NUMBERS.iter().for_each(|&n| constants.record(WIDTH, 4, &[u64::from(n) << 1]));
            constants.record(WIDTH, 3, &[]);
            let bound = |fields: [u32; 4]| fields.map(number);
            constants.record(WIDTH, 7, &bound([252, 252, ROOT_CBV_SPACE, SRV_CLASS]));
            constants.record(WIDTH, 7, &bound([0, 0, USER_DATA_SPACE, CBV_CLASS]));
            constants.record(WIDTH, 7, &bound([0, 0, ZERO_WORD_SPACE, CBV_CLASS]));
            constants.record(WIDTH, 7, &bound([251, 253, ROOT_CBV_SPACE, SRV_CLASS]));
        });
        of.block(WIDTH, FUNCTION, WIDTH, |function| {
            for (code, record) in &made.records {
                if short { function.short(WIDTH, 4, *code, record) } else { function.record(WIDTH, *code, record) }
            }
            function.record(WIDTH, 10, &[]);
        });
    });
    all.bytes()
}

fn read_by(body: impl Fn(&mut Body)) -> Option<Vec<(u32, u32)>> {
    let [plain, short] = [false, true].map(|short| entries_read(&module(short, &body)));
    assert_eq!(plain, short);
    plain
}

#[test]
fn an_entry_is_known_by_the_word_of_its_table_and_its_place() {
    let read = read_by(|body| {
        let lists = body.handle(LISTS_AT, number(252));
        let first = body.word(number(1), 1);
        let place = body.place(first, number(4704));
        body.load(lists, place, 1);
        let place = body.place(first, number(0));
        body.load(lists, place, 3);
        let other = body.word(number(0), 2);
        let place = body.place(other, number(96));
        body.load(lists, place, 1);
    });
    assert_eq!(read, Some(vec![(5, 147), (5, 0), (5, 1), (2, 3)]));
    assert_eq!(read_by(|_| ()), Some(Vec::new()));
}

#[test]
fn every_way_the_place_of_an_entry_is_worked_out_is_known() {
    let read = read_by(|body| {
        let lists = body.handle(LISTS_AT, number(252));
        let zeros = body.handle(ZERO_AT, number(0));
        let zero = body.call(ROW, &[number(59), zeros, number(0)]);
        let zero = body.part(zero, 0);
        let row = body.both(ADD, number(3), zero);
        let word = body.word(row, 0);
        let entry = body.both(RIGHT, word, number(5));
        let entry = body.both(ADD, number(7), entry);
        let place = body.both(MULTIPLY, entry, number(4));
        let place = body.both(ADD, place, number(8));
        body.load(lists, place, 1);
        let sum = body.both(ADD, word, number(96));
        let sum = body.both(SUBTRACT, sum, number(32));
        let eighth = body.both(RIGHT, sum, number(3));
        let place = body.both(AND, eighth, number(!0 >> 5 << 2));
        body.load(lists, place, 1);
    });
    assert_eq!(read, Some(vec![(12, 9), (12, 2)]));
}

#[test]
fn a_program_that_picks_its_entry_as_it_runs_is_not_known() {
    let picked = read_by(|body| {
        let lists = body.handle(LISTS_AT, number(252));
        let table = body.word(number(1), 1);
        let picked = body.word(number(0), 0);
        let place = body.place(table, picked);
        body.load(lists, place, 1);
    });
    assert_eq!(picked, None);
    let within = read_by(|body| {
        let lists = body.handle(LISTS_AT, number(252));
        let table = body.word(number(1), 1);
        let place = body.place(table, number(33));
        body.load(lists, place, 1);
    });
    assert_eq!(within, None);
}

#[test]
fn a_view_of_the_lists_that_goes_anywhere_else_is_not_known() {
    let lists_then = |then: fn(&mut Body, u64)| {
        read_by(|body| {
            let lists = body.handle(LISTS_AT, number(252));
            then(body, lists);
        })
    };
    assert_eq!(lists_then(|_, _| ()), Some(Vec::new()));
    let ways: [fn(&mut Body, u64); 6] = [
        |body, lists| { body.call(GIVEN, &[lists]); },
        |body, lists| { body.made(29, vec![body.back(lists), body.back(lists), body.back(number(1))]); },
        |body, lists| { body.made(16, vec![1, body.back(lists) << 1, 0]); },
        |body, lists| body.records.push((44, vec![body.back(number(1)), body.back(lists), 0, 0])),
        |body, lists| { body.part(lists, 0); },
        |body, _| { body.call(ROW, &[number(57), number(0), number(0)]); },
    ];
    for (k, way) in ways.into_iter().enumerate() {
        assert_eq!(lists_then(way), None, "way {k}");
    }
}

#[test]
fn a_view_picked_among_those_beside_the_lists_is_not_known() {
    let picked = |index: fn(&mut Body) -> u64| {
        read_by(|body| {
            let index = index(body);
            let view = body.handle(MANY_AT, index);
            let table = body.word(number(1), 1);
            let place = body.place(table, number(64));
            body.load(view, place, 1);
        })
    };
    assert_eq!(picked(|body| body.word(number(0), 0)), None);
    assert_eq!(picked(|_| number(252)), Some(vec![(5, 2)]));
    assert_eq!(picked(|_| number(251)), Some(Vec::new()));
}

#[test]
fn a_program_cut_short_is_not_known() {
    let whole = module(true, |body| {
        let lists = body.handle(LISTS_AT, number(252));
        let table = body.word(number(1), 1);
        let place = body.place(table, number(64));
        body.load(lists, place, 1);
    });
    assert_eq!(entries_read(&whole), Some(vec![(5, 2)]));
    assert!((0..whole.len() - 4).all(|length| entries_read(&whole[..length]).is_none()));
    let mut other = whole;
    other[0] ^= 1;
    assert_eq!(entries_read(&other), None);
}

#[test]
fn what_is_read_is_told_by_table_and_only_where_all_of_it_is_known() {
    let word = |index, slot, root, dword| UserData { index, slot, root, dword };
    let mut host = program(b"", 0);
    host.user_data = vec![
        word(0, 9, RootType::Constants, 0),
        word(1, 4, RootType::Table, 0),
        word(2, 6, RootType::Table, 0),
        word(3, 5, RootType::Table, 1),
    ];
    let told = |host: &HostShader, words: &[(u32, u32)]| by_table(host, words).map(|reads| reads.entries());
    assert_eq!(told(&host, &[]), Some(Vec::new()));
    assert_eq!(told(&host, &[(2, 3), (1, 70), (2, 0)]), Some(vec![(4, 70), (6, 0), (6, 3)]));
    assert_eq!([(0, 1), (3, 1), (7, 1), (1, LIST_MOST)].map(|of| told(&host, &[of])), [const { None }; 4]);
    host.direct_cbvs = vec![(4, 12, 256)];
    assert_eq!(told(&host, &[(1, 1)]), Some(vec![(4, 1), (4, 12)]));
    let picked = RootIndexedView { table_slot: 4, constant_slot: 9, constant_dword: 0, byte_offset: 0, shift: 5 };
    host.root_indexed_views = vec![picked];
    assert_eq!(told(&host, &[(1, 1)]), None);
    assert!(read(&program(b"no lists to read", 0), b"no program at all").is_some_and(|reads| reads.entries().is_empty()));
    host.root_indexed_views = Vec::new();
    host.root_srvs = vec![SLOT_TABLES];
    assert!(read(&host, b"no program at all").is_none());
}
