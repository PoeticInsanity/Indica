// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_DIMENSION_BUFFER;

use super::{Console, Gathered, One, common_bytes};
use crate::submission::barriers::LAYOUT_UNDEFINED;
use crate::submission::keep_contents::FLAG_DISCARD;

const SAID: usize = 12;
const LISTS_KEPT: usize = 4096;

pub(crate) fn watched() -> bool {
    crate::memory::census::on()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Lost {
    #[default]
    Nothing,
    Part,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Taken {
    AsItWas,
    Discarded,
    InUse,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Touched {
    address: usize,
    apart: bool,
    taken: Taken,
    writes: bool,
}

impl Touched {
    pub(crate) fn at(address: usize, apart: bool, layout: [u32; 2], flags: u32, writes: bool) -> Option<Self> {
        let taken = match (layout[0] == LAYOUT_UNDEFINED, flags & FLAG_DISCARD != 0) {
            _ if address == 0 || layout[1] == LAYOUT_UNDEFINED => return None,
            (false, _) => Taken::InUse,
            (true, false) => Taken::AsItWas,
            (true, true) => Taken::Discarded,
        };
        Some(Self { address, apart, taken, writes })
    }
}

struct Member {
    what: String,
    bytes: u64,
    over: Vec<(usize, Lost)>,
    under_whole: bool,
    apart: bool,
    written: bool,
    lost: Lost,
    by: usize,
    asked: [u32; 3],
    astray: u32,
}

impl Member {
    fn asks(&self) -> u32 {
        self.asked.iter().sum()
    }

    fn worst(&self) -> Lost {
        [Lost::Part, Lost::All].into_iter().find(|&lost| self.asked[lost as usize] > 0).unwrap_or_default()
    }
}

#[derive(Default)]
struct Watch {
    at: HashMap<usize, usize>,
    members: Vec<Member>,
}

impl Watch {
    fn of(ones: &[One], console: &[Console]) -> Self {
        let common = common_bytes(console);
        let under = |i: usize| console[i].on_pages.iter().map(|&(_, from, to)| (to - from) as u64).sum::<u64>();
        let texture = |i: usize| ones[i].desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER;
        let meets = |i: usize, j: usize| i != j && texture(i) && texture(j) && common[i][j] > 0;
        let members = (0..ones.len())
            .map(|i| {
                let d = &ones[i].desc;
                let lost = |j: usize| if common[i][j] < under(j) { Lost::Part } else { Lost::All };
                Member {
                    what: format!(
                        "{}x{}x{} {} mips f{} flags {:#x} at {:#x}",
                        d.Width, d.Height, d.DepthOrArraySize, d.MipLevels, d.Format.0, d.Flags.0, ones[i].address
                    ),
                    bytes: ones[i].size,
                    over: (0..ones.len()).filter(|&j| meets(i, j)).map(|j| (j, lost(j))).collect(),
                    under_whole: (0..ones.len()).all(|j| !meets(j, i) || common[j][i] >= under(i)),
                    apart: false,
                    written: false,
                    lost: Lost::Nothing,
                    by: i,
                    asked: [0; 3],
                    astray: 0,
                }
            })
            .collect();
        Self { at: ones.iter().enumerate().map(|(i, one)| (one.address, i)).collect(), members }
    }

    fn touch(&mut self, touched: &Touched) {
        let Some(&i) = self.at.get(&touched.address) else { return };
        let member = &mut self.members[i];
        member.apart = touched.apart;
        match touched.taken {
            Taken::AsItWas if member.written => member.asked[member.lost as usize] += 1,
            Taken::InUse if member.lost != Lost::Nothing => member.astray += 1,
            _ => {}
        }
        if touched.taken == Taken::Discarded || touched.writes {
            (member.written, member.lost) = (true, Lost::Nothing);
        }
        if !touched.writes {
            return;
        }
        for k in 0..self.members[i].over.len() {
            let (j, lost) = self.members[i].over[k];
            let under = &mut self.members[j];
            (under.lost, under.by) = (under.lost.max(lost), i);
        }
    }

    fn text(&self) -> String {
        let mb = |bytes: u64| bytes >> 20;
        let sum = |of: &dyn Fn(&&Member) -> bool| {
            let those: Vec<&Member> = self.members.iter().filter(|m| m.asks() > 0).filter(of).collect();
            format!("{} MB ({})", mb(those.iter().map(|m| m.bytes).sum()), those.len())
        };
        let kinds = |apart: bool| {
            [Lost::Nothing, Lost::All, Lost::Part].map(|worst| sum(&|m| m.apart == apart && m.worst() == worst))
        };
        let ([left, whole, part], [left_shared, whole_shared, part_shared]) = (kinds(true), kinds(false));
        let mut torn: Vec<&Member> = self.members.iter().filter(|m| m.worst() == Lost::Part).collect();
        torn.sort_unstable_by_key(|m| (Reverse(m.apart), Reverse(m.bytes)));
        let torn: Vec<String> = torn
            .iter()
            .take(SAID)
            .map(|m| {
                let [as_left, part, whole] = m.asked;
                format!(
                    "{}, {} KB{}: {as_left} as left, {whole} whole, {part} in part, last by {}",
                    m.what,
                    m.bytes >> 10,
                    if m.apart { "" } else { ", sharing" },
                    self.members[m.by].what
                )
            })
            .collect();
        format!(
            "what the members of the alias pool hold when the title takes them into use without the discard, by the worst \
             seen since the pool was laid out: with memory of their own {left} always what they were left with, {whole} at \
             times written over whole, {part} at times in part; sharing memory {left_shared}, {whole_shared}, \
             {part_shared}; of those with memory of their own {} lie under members that all cover them whole; {} taken \
             on in use though written over since; the largest written over in part: {}",
            sum(&|m| m.apart && m.under_whole),
            self.members.iter().map(|m| u64::from(m.astray)).sum::<u64>(),
            torn.join("; ")
        )
    }
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static NOTED: Mutex<Option<HashMap<u64, Vec<Touched>>>> = Mutex::new(None);

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn laid_out(there: &Gathered) {
    *lock(&WATCH) = Some(Watch::of(&there.ones, &there.console));
}

pub(crate) fn note(list: u64, touched: &mut Vec<Touched>) {
    if touched.is_empty() {
        return;
    }
    let mut noted = lock(&NOTED);
    let noted = noted.get_or_insert_default();
    if noted.len() >= LISTS_KEPT {
        noted.clear();
    }
    noted.entry(list).or_default().append(touched);
}

pub(crate) fn submitted(list: u64) {
    let Some(touched) = lock(&NOTED).as_mut().and_then(|noted| noted.remove(&list)) else { return };
    if let Some(watch) = lock(&WATCH).as_mut() {
        touched.iter().for_each(|touched| watch.touch(touched));
    }
}

pub(crate) fn text() -> Option<String> {
    lock(&WATCH).as_ref().map(Watch::text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::alias_pool::PAGE;
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D};

    const SHADER_RESOURCE: u32 = 6;
    const TARGET: u32 = 2;

    fn watch(spans: &[(usize, usize)]) -> Watch {
        let desc = D3D12_RESOURCE_DESC { Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D, ..Default::default() };
        let ones: Vec<One> = spans
            .iter()
            .enumerate()
            .map(|(i, &(from, to))| One {
                address: i + 1,
                desc,
                size: ((to - from) * PAGE) as u64,
                alignment: PAGE as u64,
                heap: 0,
                start: None,
            })
            .collect();
        let console: Vec<Console> = spans
            .iter()
            .map(|&(from, to)| Console {
                on_pages: (from..to).map(|page| ([0, page], 0, PAGE)).collect(),
                bytes: ((to - from) * PAGE) as u64,
            })
            .collect();
        Watch::of(&ones, &console)
    }

    fn take(watch: &mut Watch, member: usize, layout: [u32; 2], flags: u32) {
        watch.touch(&Touched::at(member + 1, true, layout, flags, layout[1] == TARGET).expect("a member taken into use"));
    }

    #[test]
    fn a_member_finds_what_it_held_until_another_is_drawn_over_it() {
        let mut w = watch(&[(0, 4), (0, 8), (6, 10), (20, 24)]);
        assert_eq!(w.members.iter().map(|m| m.under_whole).collect::<Vec<_>>(), [true, false, false, true]);
        let (history, big, torn, alone) = (0, 1, 2, 3);
        take(&mut w, history, [LAYOUT_UNDEFINED, SHADER_RESOURCE], 0);
        assert_eq!(w.members[history].asks(), 0, "nothing was ever written there");
        for member in [history, torn, alone] {
            take(&mut w, member, [LAYOUT_UNDEFINED, TARGET], FLAG_DISCARD);
            take(&mut w, member, [LAYOUT_UNDEFINED, SHADER_RESOURCE], 0);
        }
        take(&mut w, big, [LAYOUT_UNDEFINED, TARGET], FLAG_DISCARD);
        for member in [history, torn, alone] {
            take(&mut w, member, [LAYOUT_UNDEFINED, SHADER_RESOURCE], 0);
        }
        take(&mut w, history, [TARGET, SHADER_RESOURCE], 0);
        assert_eq!([history, torn, alone].map(|m| w.members[m].asked), [[1, 0, 1], [1, 1, 0], [2, 0, 0]]);
        assert_eq!([history, torn, alone].map(|m| w.members[m].astray), [1, 0, 0]);
        take(&mut w, history, [LAYOUT_UNDEFINED, TARGET], FLAG_DISCARD);
        take(&mut w, history, [LAYOUT_UNDEFINED, SHADER_RESOURCE], 0);
        assert_eq!(w.members[history].asked, [2, 0, 1], "written again, it is its own again");
        assert_eq!(w.members[big].lost, Lost::Part, "and the one under it lost a part");
        let said = w.text();
        assert!(said.contains("written over in part: 0x0x0 0 mips f0 flags 0x0 at 0x3, 256 KB: 1 as left, 0 whole, 1 in part"), "{said}");
    }

    #[test]
    fn a_barrier_out_of_use_touches_nothing() {
        assert!(Touched::at(1, true, [TARGET, LAYOUT_UNDEFINED], 0, false).is_none());
        assert!(Touched::at(0, true, [LAYOUT_UNDEFINED, TARGET], 0, true).is_none());
    }
}
