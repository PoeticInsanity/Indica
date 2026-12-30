// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{CStr, CString};

#[derive(Debug, Default)]
pub(super) struct Orders {
    names: Vec<CString>,
    networks: Vec<Vec<usize>>,
}

impl Orders {
    pub(super) fn of<'a>(networks: impl IntoIterator<Item = Vec<&'a CStr>>) -> Orders {
        let mut orders = Orders::default();
        for network in networks {
            let launches = network.into_iter().map(|name| orders.place_of(name)).collect();
            orders.networks.push(launches);
        }
        orders
    }

    fn place_of(&mut self, name: &CStr) -> usize {
        self.known(name).unwrap_or_else(|| {
            self.names.push(name.to_owned());
            self.names.len() - 1
        })
    }

    pub(super) fn known(&self, name: &CStr) -> Option<usize> {
        self.names.iter().position(|known| known.as_c_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) network: usize,
    pub(super) launch: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Turn {
    list: usize,
    pub(super) at: Option<Place>,
}

impl Turn {
    pub(super) const NONE: Turn = Turn { list: 0, at: None };

    pub(super) fn after(self, orders: &Orders, list: usize, name: usize) -> Turn {
        let first = orders.networks.iter().position(|launches| launches.first() == Some(&name));
        let next = || {
            let before = self.at.filter(|_| self.list == list)?;
            let launch = before.launch + 1;
            (orders.networks[before.network].get(launch) == Some(&name)).then_some(Place { launch, ..before })
        };
        Turn { list, at: first.map(|network| Place { network, launch: 0 }).or_else(next) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orders() -> Orders {
        Orders::of([vec![c"in, folded", c"middle", c"tube", c"tube", c"out"], vec![c"in", c"middle", c"tube", c"out"]])
    }

    fn places(launched: &[(usize, &CStr)]) -> Vec<Option<(usize, usize)>> {
        let orders = orders();
        let mut turn = Turn::NONE;
        let step = |&(list, name): &(usize, &CStr)| {
            turn = turn.after(&orders, list, orders.known(name).expect("a known name"));
            turn.at.map(|place| (place.network, place.launch))
        };
        launched.iter().map(step).collect()
    }

    #[test]
    fn a_network_is_told_by_its_first_pass_and_a_repeated_pass_by_its_turn() {
        let first = [(1, c"in, folded"), (1, c"middle"), (1, c"tube"), (1, c"tube"), (1, c"out")];
        let second = [(1, c"in"), (1, c"middle"), (1, c"tube"), (1, c"out")];
        assert_eq!(places(&first), [0, 1, 2, 3, 4].map(|launch| Some((0, launch))));
        assert_eq!(places(&second), [0, 1, 2, 3].map(|launch| Some((1, launch))));
        let both: Vec<_> = first.into_iter().chain(second).chain(first).collect();
        assert_eq!(places(&both).iter().filter(|place| place.is_none()).count(), 0);
    }

    #[test]
    fn what_comes_out_of_order_is_no_ones_until_a_network_begins_again() {
        let launched = [(1, c"middle"), (1, c"in"), (1, c"tube"), (1, c"out"), (1, c"in"), (1, c"middle")];
        assert_eq!(places(&launched), [None, Some((1, 0)), None, None, Some((1, 0)), Some((1, 1))]);
        let on_another_list = [(1, c"in"), (2, c"middle"), (2, c"tube")];
        assert_eq!(places(&on_another_list), [Some((1, 0)), None, None]);
        let too_many = [(1, c"in"), (1, c"middle"), (1, c"tube"), (1, c"tube"), (1, c"out")];
        assert_eq!(places(&too_many)[3..], [None, None]);
    }
}
