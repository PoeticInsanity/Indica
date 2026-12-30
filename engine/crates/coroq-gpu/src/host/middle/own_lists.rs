// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;
use windows::core::Interface;

use super::Why;
use super::calls::{Answer, is_at};
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::compute_queue::again::{self, Own};
use crate::host::sends::park_prologue;
use crate::presentation::middle_image;

const EMPTY: &str = "COROQ_MIDDLE_IMAGE_EMPTY_SHUT";

fn empty_stay_shut() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(EMPTY);
    let on = *ASKED.get_or_init(|| {
        let on = middle_image::brings(EMPTY);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the title's lists that hold nothing {} ({EMPTY}=0: opened, as before)",
            if on { "are not opened to look for them among those sent" } else { "are opened, and closed again, as they are looked for" }
        );
        on
    });
    on && TURNS.on()
}

fn sent_among<'a>(
    runs: &'a [&'a HostList],
    lists: &'a [Option<ID3D12CommandList>],
    shut: bool,
) -> impl Iterator<Item = (usize, &'a HostList)> {
    let looked_for = runs.iter().filter(move |run| !(shut && run.list.unopened()));
    let placed = looked_for.map(|&run| (run.list.direct_list().as_raw() as usize, run));
    placed.filter(move |&(place, _)| lists.iter().flatten().any(|list| is_at(list, place)))
}

#[derive(Default)]
pub(super) struct OwnLists(Vec<(usize, Arc<Own>)>);

impl OwnLists {
    pub(super) fn ask(&mut self, runs: &[&HostList], lists: &[Option<ID3D12CommandList>]) -> Result<(), Why> {
        if runs.iter().filter(|run| run.list.was_written_past()).count() != 0 {
            return Err(Why::WrittenPast);
        }
        for (place, run) in sent_among(runs, lists, empty_stay_shut()) {
            if !self.0.iter().any(|&(at, _)| at == place) {
                self.0.extend(run.list.written_again().map(|own| (place, own)));
            }
        }
        Ok(())
    }

    pub(super) fn answers(&self, number: u64) -> Result<Vec<Answer>, Why> {
        let answer = |(place, own): &(usize, Arc<Own>)| {
            let (lease, list) = own.taken().ok_or(Why::Room)?;
            let there = list.cast().map_err(|_| Why::Room);
            park_prologue(number, (lease, list), Vec::new());
            Ok(Answer { place: *place, list: there? })
        };
        self.0.iter().map(answer).collect()
    }
}

pub(super) fn taken(images: u64) -> String {
    again::taken(images)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::late_open;
    use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
    use crate::submission::list::compute_tests::{Frames, moves_a_texture};
    use crate::submission::list::host_list;

    #[test]
    fn a_list_that_holds_nothing_is_not_opened_to_look_for_it() {
        const NAME: &str = "a_list_that_holds_nothing_is_not_opened_to_look_for_it";
        const LISTS: usize = 9;
        const IN_PACKETS: [(&str, &str); 3] = [("COROQ_CARD_TIMES", "0"), ("COROQ_D3D12_DRED", "0"), ("COROQ_GPU_MARKERS", "0")];
        if !is_the_child() {
            return in_a_process_with(module_path!(), NAME, true, &IN_PACKETS);
        }
        crate::host::install_warp();
        late_open::FORCED.set(Some(true));
        let mut frames = Frames::new(0, LISTS);
        let record = |n| frames.record(|list| (n % 3 == 0).then(|| moves_a_texture(list)).unwrap_or_default());
        let titles: Vec<_> = (0..LISTS).map(record).collect();
        let runs: Vec<&HostList> = titles.into_iter().map(|list| host_list(list).expect("a host list")).collect();
        let shut = || runs.iter().filter(|run| run.list.unopened()).count();
        let (written, opened) = (LISTS / 3, || late_open::opened_for_test()[1]);
        assert_eq!(shut(), LISTS - written, "those that hold nothing");
        let lists: Vec<_> = runs.iter().step_by(3).map(|run| Some(run.list.direct_list())).collect();

        let looked_for = |shut: bool| {
            let before = opened();
            let places: Vec<usize> = sent_among(&runs, &lists, shut).map(|(place, _)| place).collect();
            (places, opened() - before)
        };
        let (found, opened_for_it) = looked_for(true);
        assert_eq!(
            found,
            lists.iter().flatten().map(|list| list.as_raw() as usize).collect::<Vec<_>>(),
            "each list sent is found"
        );
        assert_eq!(opened_for_it, 0, "nothing is opened");
        assert_eq!(shut(), LISTS - written, "they are as they were");
        let (as_before, opened_for_it) = looked_for(false);
        assert_eq!(found, as_before, "the same lists either way");
        assert_eq!(opened_for_it, (LISTS - written) as u64, "each is opened for nothing");
        assert_eq!(shut(), 0);
    }
}
