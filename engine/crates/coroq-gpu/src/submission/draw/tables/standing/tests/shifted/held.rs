// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R32_TYPELESS;

use super::*;
use crate::memory::buffer_objects::{Heap, Object};

const VIEWS: u32 = 16;
const WRITTEN_ANEW: u32 = 8;
const OPEN_MOST: usize = 3;
const ROUNDS: u32 = 600;
const PART: u64 = 64 << 10;

#[derive(Clone, Copy, Debug)]
struct Told {
    word: u32,
    packed: bool,
    object: u64,
    start: u64,
}

impl Told {
    fn read_now(title: &Title, word: u32, packed: bool) -> (u64, u64, u64) {
        assert_eq!(word & (BYTES_IN_HEAP | CONSTANTS_IN_HEAP), 0, "a view read where the title's memory lies, not at a slot");
        let host = title::heap(title.heap as This).host().expect("a view heap");
        let (at, by_table, _) = host.slot_for_test(word & TABLE_SLOT_MASK);
        let Some(ledger::Written::Read(object, Some(view))) = ledger::written(at) else { panic!("word {word:#x} shows no buffer") };
        let from = 4 * (u64::from(view[4]) | u64::from(view[5]) << 32);
        let by_word = 4 * (word >> SHIFT_PACK_SHIFT);
        assert!(packed || by_word == 0, "a list for a program that asks the table holds a shift");
        (object, from + u64::from(if packed { by_word } else { by_table }), from + u64::from(by_table))
    }
}

#[derive(Default)]
struct Listed {
    reads: Vec<Read>,
    told: Vec<Told>,
}

impl Listed {
    fn reads_what_it_was_told(&self, title: &Title, when: &str) {
        assert!(self.reads.iter().all(Read::stands), "{when}: the words of a list changed after its bind");
        for told in &self.told {
            let Told { word, packed, object, start } = *told;
            let now = Told::read_now(title, word, packed);
            assert_eq!(now, (object, start, start), "{when}: {told:x?} is read elsewhere: the object, by the program, by the table");
            assert!(ledger::is_there(object), "{when}: {told:x?} shows an object that is gone");
        }
    }
}

struct Views {
    buffers: Vec<usize>,
    parts: u64,
    past: [u32; VIEWS as usize],
}

impl Views {
    const FIRST: u32 = 64;

    fn raw(first: u32, count: u32) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
        D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: first.into(),
                    NumElements: count,
                    StructureByteStride: 0,
                    Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                },
            },
        }
    }

    fn start(&self, k: u32) -> u64 {
        u64::from(4 * (Self::FIRST + self.past[k as usize]))
    }

    fn change(&mut self, title: &Title, k: u32, past: u32) {
        self.past[k as usize] = past;
        if k < WRITTEN_ANEW {
            let view = Self::raw(Self::FIRST + past, Self::FIRST - past);
            title::create_srv(NOTHING, self.buffers[k as usize] as This, &words(&view), title.at(k));
        } else {
            let from = self.part(k) - self.start(k);
            crate::memory::shadow::register_object(Object::new(from as usize, 4096, 0, 0, Heap::WcHeap, true, false));
        }
    }

    fn part(&self, k: u32) -> u64 {
        self.parts + u64::from(k) * PART + 4096
    }

    fn placed_once(&self, title: &Title) {
        for k in WRITTEN_ANEW..VIEWS {
            let mut desc = [0; 16];
            desc[..10].copy_from_slice(&words::<_, 10>(&Self::raw(0, Self::FIRST)));
            (desc[10], desc[11]) = (self.part(k) as u32, (self.part(k) >> 32) as u32);
            title::create_placed_srv(NOTHING, &words(&buffer(256)), &desc, title.at(k));
        }
    }
}

#[test]
fn a_list_not_yet_run_reads_each_view_at_the_shift_it_was_told() {
    if !is_the_child() {
        return in_a_process_of_its_own(
            module_path!(),
            "a_list_not_yet_run_reads_each_view_at_the_shift_it_was_told",
            true,
        );
    }
    on_warp();
    let (title, objects) = Title::fed(0x6A09_E667_F3BC_C909, 64, 48);
    let mut dice = Dice(0xBB67_AE85_84CA_A73B);
    let is_buffer = |desc: &D3D12_RESOURCE_DESC| desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
    let buffers: Vec<usize> = objects.all.iter().filter(|(_, desc)| is_buffer(desc)).map(|&(object, _)| object).collect();
    assert!(buffers.len() >= WRITTEN_ANEW as usize);
    let mut views = Views { buffers, parts: title.memory + (1 << 20), past: [0; VIEWS as usize] };
    (0..VIEWS).for_each(|k| views.change(&title, k, k % 4));
    views.placed_once(&title);
    let tables = Tables { layouts: vec![Layout::with(&title, 0, VIEWS, 0..VIEWS)], title, kept: Vec::new() };
    tables.settle();
    let title = &tables.title;
    let every = || vec![read_table(0, super::super::Named::every(&tables.layouts[0].entries))];
    let stages = [true, false].map(|packed| Stage::of(empty_shader(packed), every()));
    let mut shifts_of: BTreeMap<u32, u64> = BTreeMap::new();
    let mut given_again = [0; 2];
    let mut bind = |side: &mut Side, listed: &mut Listed, views: &Views| {
        side.set_table(title, 0, title.at(0), Some(tables.layouts[0].at));
        for stage in &stages {
            let (lists, packed) = (side.lists(stage, NOW), stage.host.packed_shifts);
            let from = listed.reads.len();
            side.seen(&tables, &[Bound { first: 0, layout: Some(0) }], stage, lists, &mut listed.reads);
            let words: Vec<(u32, u32)> = listed.reads[from..].iter().flat_map(|read| read.words.iter().copied()).collect();
            assert_eq!(words.len(), VIEWS as usize);
            for (k, word) in words {
                let (object, by_program, by_table) = Told::read_now(title, word, packed);
                let start = views.start(k);
                assert_eq!((by_program, by_table), (start, start), "view {k} is not given where the title shows it, packed {packed}");
                listed.told.push(Told { word, packed, object, start });
                let shift = shifts_of.insert(word & TABLE_SLOT_MASK, start % 16);
                given_again[usize::from(k >= WRITTEN_ANEW)] += u64::from(shift.is_some_and(|shift| shift != start % 16));
            }
        }
    };
    let mut open: VecDeque<(Side, Listed)> = VecDeque::new();
    let mut sent: VecDeque<Listed> = VecDeque::new();
    let (mut landed, mut checked) = (rooms::landed(), 0);
    for round in 0..ROUNDS {
        for k in (0..VIEWS).filter(|_| dice.one_in(2)).collect::<Vec<_>>() {
            let past = (views.past[k as usize] + 1 + dice.below(3)) % 4;
            views.change(title, k, past);
        }
        crate::submission::frame::begun_for_test(if dice.one_in(12) { 40 } else { 1 });
        if dice.one_in(6) {
            stage::sweep();
        }
        for (side, listed) in &mut open {
            if dice.one_in(2) {
                bind(side, listed, &views);
            }
        }
        let mut side = Side::new(title, false);
        side.moves_to_a_room(title);
        if rooms::landed() != landed {
            landed = rooms::landed();
            sent.pop_front();
        }
        let mut listed = Listed::default();
        bind(&mut side, &mut listed, &views);
        open.push_back((side, listed));
        if open.len() > OPEN_MOST {
            let (mut side, listed) = open.pop_front().expect("a list");
            side.end();
            sent.push_back(listed);
        }
        for (what, listed) in open.iter().map(|(_, listed)| ("open", listed)).chain(sent.iter().map(|listed| ("sent", listed))) {
            listed.reads_what_it_was_told(title, &format!("round {round}, a list still {what}"));
            checked += listed.told.len();
        }
    }
    println!(
        "{checked} entries of lists the card had not run read again after the title changed its views; slots given again with \
         another shift once their lists were done: {given_again:?} (views written anew, views whose memory moved); {landed} \
         lists done"
    );
    assert!(given_again.iter().all(|&n| n > 100) && landed > 400);
    open.iter_mut().for_each(|(side, _)| side.end());
}
