// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::ops::Range;

use iced_x86::{
    ConditionCode, Decoder, DecoderOptions, FlowControl, Instruction, InstructionInfoFactory, Mnemonic, OpAccess,
    OpKind, Register,
};

pub(super) const SYSTEM_OF_A_CAPTURE: usize = 8;
pub(super) const GROUP_OF_A_JOB: usize = 0x20;
pub(super) const GROUPS: [usize; 2] = [0x18, 0x30];
pub(super) const FIRST_GROUPS: usize = 0x20;
pub(super) const GROUP_SHIFT: u32 = 5;
pub(super) const STATES_WANTED: usize = 0x30;

const MOST_READ: u32 = 3000;
const MOST_IN_A_FUNCTION: u32 = 700;
const KNOWN_BY_NOW: u32 = 60;
const DEEPEST: u32 = 4;
const FARTHEST_JUMP: usize = 0x1000;
const LARGEST_THING: u32 = 0x8000;
const MOST_LINES: usize = 6;
const MOST_NAMED: usize = 3;
const SAME_LINE: u32 = 32;

const RAX: usize = 0;
const RCX: usize = 1;
const RDX: usize = 2;
const ARGUMENTS: [usize; 4] = [RCX, RDX, 8, 9];
const LOST_BY_A_CALL: [usize; 7] = [RAX, RCX, RDX, 8, 9, 10, 11];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Holds {
    #[default]
    Other,
    Capture,
    Job,
    System,
    Group,
    Index,
    Pool(usize),
    Things(usize),
    Thing,
    Named(u32),
}

type Registers = [Holds; 16];

#[derive(Clone, Copy)]
pub(super) struct Code<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct System {
    pub(super) pool: usize,
    pub(super) of_a_thing: Vec<u32>,
    pub(super) of_what_it_names: Vec<(u32, Vec<u32>)>,
}

#[derive(Default)]
struct Met {
    system: bool,
    group: bool,
    first_groups: bool,
    lists: [bool; 2],
    size_of_a_group: bool,
    pool: Option<usize>,
}

impl Met {
    fn found_its_group(&self) -> bool {
        self.system && self.group && self.first_groups && self.lists == [true; 2] && self.size_of_a_group
    }
}

struct Reader<'a> {
    code: Code<'a>,
    info: InstructionInfoFactory,
    left: u32,
    been: Vec<(usize, [Holds; 4])>,
    met: Met,
    of_a_thing: Vec<u32>,
    of_what_it_names: Vec<(u32, Vec<u32>)>,
}

pub(super) fn read(code: Code, body: usize) -> Option<System> {
    let mut reader = Reader {
        code,
        info: InstructionInfoFactory::new(),
        left: MOST_READ,
        been: Vec::new(),
        met: Met::default(),
        of_a_thing: Vec::new(),
        of_what_it_names: Vec::new(),
    };
    let mut given = Registers::default();
    given[RCX] = Holds::Capture;
    given[RDX] = Holds::Job;
    reader.follow(body, given, 0);
    let Reader { met, of_a_thing, of_what_it_names, .. } = reader;
    met.pool.filter(|_| met.found_its_group()).map(|pool| System { pool, of_a_thing, of_what_it_names })
}

fn number(register: Register) -> Option<usize> {
    register.is_gpr().then(|| register.full_register() as usize - Register::RAX as usize)
}

fn plain(one: &Instruction) -> Option<(usize, usize)> {
    let named = (0..one.op_count()).any(|k| one.op_kind(k) == OpKind::Memory);
    if !named || one.memory_index() != Register::None {
        return None;
    }
    number(one.memory_base()).map(|base| (base, one.memory_displacement64() as usize))
}

fn note(lines: &mut Vec<u32>, at: usize) {
    let at = u32::try_from(at).unwrap_or(u32::MAX);
    if at < LARGEST_THING && lines.len() < MOST_LINES && lines.iter().all(|line| line.abs_diff(at) >= SAME_LINE) {
        lines.push(at);
    }
}

impl Reader<'_> {
    fn follow(&mut self, start: usize, given: Registers, depth: u32) {
        let arguments = ARGUMENTS.map(|register| given[register]);
        if depth > DEEPEST || arguments == [Holds::Other; 4] || self.been.contains(&(start, arguments)) {
            return;
        }
        self.been.push((start, arguments));
        let mut next = VecDeque::from([(start, given)]);
        let mut runs: Vec<Range<usize>> = Vec::new();
        let mut done = 0;
        while let Some((from, mut registers)) = next.pop_front() {
            if runs.iter().any(|run| run.contains(&from)) {
                continue;
            }
            let end = runs.iter().map(|run| run.start).filter(|other| *other > from).min().unwrap_or(usize::MAX);
            let Some(bytes) = from.checked_sub(self.code.at).and_then(|at| self.code.bytes.get(at..)) else { continue };
            let mut decoder = Decoder::with_ip(64, bytes, from as u64, DecoderOptions::NONE);
            let mut before_a_call = None;
            let mut to = from;
            while to < end && decoder.can_decode() {
                if done == MOST_IN_A_FUNCTION || self.left == 0 || self.is_full() {
                    return;
                }
                done += 1;
                self.left -= 1;
                let one = decoder.decode();
                let decides = one.flow_control() == FlowControl::ConditionalBranch;
                if (decides || done == KNOWN_BY_NOW) && !self.met.found_its_group() {
                    self.left = 0;
                    return;
                }
                to = one.next_ip() as usize;
                if let (Some(kept), true) = (before_a_call.take(), makes_room_by_rax(&one)) {
                    registers = kept;
                    registers[RAX] = Holds::Other;
                }
                self.looks_at(&one, &registers);
                let target = one.near_branch_target() as usize;
                match one.flow_control() {
                    FlowControl::Next => self.moves(&one, &mut registers),
                    FlowControl::ConditionalBranch => next.push_back((target, registers)),
                    FlowControl::Call | FlowControl::IndirectCall => {
                        before_a_call = Some(registers);
                        if one.is_call_near() {
                            self.follow(target, only_arguments(&registers), depth + 1);
                        }
                        LOST_BY_A_CALL.iter().for_each(|lost| registers[*lost] = Holds::Other);
                    }
                    FlowControl::UnconditionalBranch => {
                        if (start..start + FARTHEST_JUMP).contains(&target) {
                            next.push_front((target, registers));
                        } else {
                            self.follow(target, only_arguments(&registers), depth + 1);
                        }
                        break;
                    }
                    _ => break,
                }
            }
            runs.push(from..to);
        }
    }

    fn is_full(&self) -> bool {
        let full = |lines: &Vec<u32>| lines.len() == MOST_LINES;
        full(&self.of_a_thing)
            && self.of_what_it_names.len() == MOST_NAMED
            && self.of_what_it_names.iter().all(|(_, lines)| full(lines))
    }

    fn looks_at(&mut self, one: &Instruction, registers: &Registers) {
        if matches!(one.mnemonic(), Mnemonic::Lea | Mnemonic::Nop) {
            return;
        }
        let Some((base, at)) = plain(one) else { return };
        match registers[base] {
            Holds::Thing => note(&mut self.of_a_thing, at),
            Holds::Named(field) if self.may_name(field) => note(self.lines_named_at(field), at),
            _ => {}
        }
    }

    fn lines_named_at(&mut self, field: u32) -> &mut Vec<u32> {
        let named = &mut self.of_what_it_names;
        let known = named.iter().position(|(at, _)| *at == field);
        let k = known.unwrap_or_else(|| {
            named.push((field, Vec::new()));
            named.len() - 1
        });
        &mut named[k].1
    }

    fn moves(&mut self, one: &Instruction, registers: &mut Registers) {
        let held = self.gives(one, registers);
        let to = (one.op0_kind() == OpKind::Register).then(|| number(one.op0_register())).flatten();
        for used in self.info.info(one).used_registers() {
            let written = matches!(
                used.access(),
                OpAccess::Write | OpAccess::CondWrite | OpAccess::ReadWrite | OpAccess::ReadCondWrite
            );
            if let (true, Some(register)) = (written, number(used.register())) {
                registers[register] = if to == Some(register) { held } else { Holds::Other };
            }
        }
    }

    fn gives(&mut self, one: &Instruction, registers: &Registers) -> Holds {
        let whole = one.op0_register().size() == 8;
        let from = (one.op1_kind() == OpKind::Register)
            .then(|| number(one.op1_register()))
            .flatten()
            .map(|from| registers[from]);
        let own = number(one.op0_register()).map_or(Holds::Other, |to| registers[to]);
        match one.mnemonic() {
            Mnemonic::Mov | Mnemonic::Movzx | Mnemonic::Movsxd => match from {
                Some(from) if whole || matches!(from, Holds::Group | Holds::Index) => from,
                Some(_) => Holds::Other,
                None => self.loads(one, registers),
            },
            Mnemonic::Lea => match plain(one).map(|(base, at)| (registers[base], at)) {
                Some((Holds::System, at)) if self.names_a_list(at) => Holds::Other,
                Some((held, 0)) => held,
                _ => Holds::Other,
            },
            Mnemonic::And if matches!(own, Holds::Named(_)) && from.is_none() => own,
            Mnemonic::Add if own == Holds::System && from.is_none() => {
                if let Ok(at) = one.try_immediate(1) {
                    self.names_a_list(at as usize);
                }
                Holds::Other
            }
            Mnemonic::Add => {
                let things = match (own, from, plain(one)) {
                    (Holds::Things(pool), _, _) | (_, Some(Holds::Things(pool)), _) => Some(pool),
                    (_, None, Some((base, 0))) => match registers[base] {
                        Holds::Pool(pool) => Some(pool),
                        _ => None,
                    },
                    _ => None,
                };
                if things.is_some() && things == self.met.pool { Holds::Thing } else { Holds::Other }
            }
            Mnemonic::Andn => {
                if let Some((base, STATES_WANTED)) = plain(one)
                    && let Holds::Pool(pool) = registers[base]
                {
                    self.met.pool.get_or_insert(pool);
                }
                Holds::Other
            }
            Mnemonic::Shl => {
                self.met.size_of_a_group |=
                    one.op1_kind() == OpKind::Immediate8 && u32::from(one.immediate8()) == GROUP_SHIFT;
                Holds::Other
            }
            _ if moves_on_a_condition(one) => from.filter(|from| *from != Holds::Other).unwrap_or(own),
            _ => Holds::Other,
        }
    }

    fn loads(&mut self, one: &Instruction, registers: &Registers) -> Holds {
        let size = one.memory_size().size();
        if one.is_ip_rel_memory_operand() {
            return if size == 8 { Holds::Pool(one.ip_rel_memory_address() as usize) } else { Holds::Other };
        }
        if size == 2 && one.memory_index() != Register::None && one.memory_index_scale() == 2 {
            return Holds::Index;
        }
        let Some((base, at)) = plain(one) else { return Holds::Other };
        match (registers[base], at, size) {
            (Holds::Capture, SYSTEM_OF_A_CAPTURE, 8) => {
                self.met.system = true;
                Holds::System
            }
            (Holds::Job, GROUP_OF_A_JOB, 4) => {
                self.met.group = true;
                Holds::Group
            }
            (Holds::System, FIRST_GROUPS, 2) => {
                self.met.first_groups = true;
                Holds::Other
            }
            (Holds::System, at, 8) => {
                self.names_a_list(at);
                Holds::Other
            }
            (Holds::Pool(pool), 0, 8) => Holds::Things(pool),
            (Holds::Thing, at, 8) if at < LARGEST_THING as usize => Holds::Named(at as u32),
            _ => Holds::Other,
        }
    }

    fn may_name(&self, field: u32) -> bool {
        let named = &self.of_what_it_names;
        named.len() < MOST_NAMED || named.iter().any(|(at, _)| *at == field)
    }

    fn names_a_list(&mut self, at: usize) -> bool {
        let list = GROUPS.iter().position(|list| *list == at);
        if let Some(list) = list {
            self.met.lists[list] = true;
        }
        list.is_some()
    }
}

fn moves_on_a_condition(one: &Instruction) -> bool {
    one.condition_code() != ConditionCode::None && one.flow_control() == FlowControl::Next && one.op_count() == 2
}

fn makes_room_by_rax(one: &Instruction) -> bool {
    one.mnemonic() == Mnemonic::Sub && one.op0_register() == Register::RSP && one.op1_register() == Register::RAX
}

fn only_arguments(registers: &Registers) -> Registers {
    let mut given = Registers::default();
    ARGUMENTS.iter().for_each(|argument| given[*argument] = registers[*argument]);
    given
}
