// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;

use super::early;
use super::fold::Work;
use crate::host::HostList;
use crate::host::compute_queue::behind::{self, tally};

struct Before {
    run: usize,
    place: usize,
}

pub(super) struct Behind {
    on: Option<bool>,
    goes: bool,
    before: Option<Before>,
    went: Vec<(usize, Work)>,
}

fn may_share_a_list(list: &HostList) -> bool {
    let work = list.deferred();
    let goes_apart = work.goes_in_the_first_image || !work.tops.is_empty();
    !work.ends_at_write && !goes_apart && !work.goes_only_once && work.called_again.is_none()
}

impl Behind {
    pub(super) fn of(runs: &[&HostList], may_go: bool) -> Self {
        let on = (may_go && behind::asked()).then(behind::on);
        let once = || !early::named_twice(&runs.iter().map(|&run| std::ptr::from_ref(run)).collect::<Vec<_>>());
        Behind { on, goes: on == Some(true) && once(), before: None, went: Vec::new() }
    }

    pub(super) fn takes(
        &mut self,
        at: usize,
        runs: &[&HostList],
        lists: &[Option<ID3D12CommandList>],
        ends: &[usize],
    ) -> bool {
        if !self.goes || !may_share_a_list(runs[at]) {
            return false;
        }
        let Some(items) = runs[at].list.barriers_alone() else { return false };
        let Some(before) = &self.before else {
            tally::add(tally::NONE_BEFORE);
            return false;
        };
        if lists.len() != before.place + 1 || ends.last() == Some(&lists.len()) {
            tally::add(tally::NOT_NEXT);
            return false;
        }
        let Some(merged) = runs[before.run].list.goes_on_with(&items) else {
            tally::add(tally::CLOSED_BEFORE);
            return false;
        };
        self.went.push((before.place, Work::Folded { at, items }));
        tally::add(tally::WENT);
        if merged {
            tally::add(tally::MERGED);
        }
        true
    }

    pub(super) fn sent(&mut self, run: usize, list: &HostList, place: usize) {
        self.before = (self.goes && may_share_a_list(list)).then_some(Before { run, place });
    }

    pub(super) fn finish(&self, lists: &[(usize, &HostList)]) {
        if behind::asked() {
            behind::finish(lists.iter().map(|(_, list)| &list.list));
        }
    }

    pub(super) fn waited(&self, since: std::time::Instant) {
        if let Some(on) = self.on {
            tally::add_many(if on { tally::WAITED_ON } else { tally::WAITED_OFF }, since.elapsed().as_nanos() as u64);
        }
    }

    pub(super) fn lost_with(&mut self, place: usize) -> Vec<Work> {
        let (lost, went): (Vec<_>, Vec<_>) = std::mem::take(&mut self.went).into_iter().partition(|(at, _)| *at == place);
        self.went = went;
        lost.into_iter().map(|(_, work)| work).collect()
    }
}
