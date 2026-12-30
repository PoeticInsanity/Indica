// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::diag::card_time;
use crate::host::flights::{Late, line};
use crate::submission::queue::host_queues::GRAPHICS;

pub(super) fn keeps_the_titles(of: u64) {
    if !card_time::profile_on() {
        return;
    }
    let line = line();
    let flight = line.line.iter().find_map(|item| match item {
        Late::Run(flight) if flight.number == of && flight.queue == GRAPHICS => Some(flight),
        _ => None,
    });
    let Some(flight) = flight else { return };
    flight.order.iter().for_each(|&i| card_time::goes_again(flight.lists[i].host()));
    flight.layers.iter().for_each(card_time::a_layer_goes_again);
}
