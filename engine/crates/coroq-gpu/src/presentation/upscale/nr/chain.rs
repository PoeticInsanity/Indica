// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_BARRIER, D3D12_RESOURCE_STATES, ID3D12GraphicsCommandList, ID3D12Resource,
};

use super::{OUTPUT_REST, PROXY_REST};
use crate::host::transition;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Surface {
    Proxy,
    Model,
    Ping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Read,
    Written,
}

impl Use {
    fn state(self) -> D3D12_RESOURCE_STATES {
        match self {
            Use::Read => PROXY_REST,
            Use::Written => OUTPUT_REST,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    surface: Surface,
    from: Use,
    to: Use,
}

#[derive(Debug)]
pub(super) struct Chain {
    model: Use,
    ping: Use,
}

impl Chain {
    pub(super) const fn new() -> Self {
        Self { model: Use::Written, ping: Use::Written }
    }

    fn turn(&mut self, surface: Surface, to: Use) -> Option<Change> {
        let held = match surface {
            Surface::Proxy => return None,
            Surface::Model => &mut self.model,
            Surface::Ping => &mut self.ping,
        };
        let from = std::mem::replace(held, to);
        (from != to).then_some(Change { surface, from, to })
    }

    pub(super) fn pass(&mut self, nth: usize) -> (Surface, Surface, [Option<Change>; 2]) {
        let (read, written) = match nth {
            0 => (Surface::Proxy, Surface::Model),
            n if n % 2 == 1 => (Surface::Model, Surface::Ping),
            _ => (Surface::Ping, Surface::Model),
        };
        let changes = [self.turn(read, Use::Read), self.turn(written, Use::Written)];
        (read, written, changes)
    }

    pub(super) fn rest(&mut self) -> [Option<Change>; 2] {
        [self.turn(Surface::Model, Use::Written), self.turn(Surface::Ping, Use::Written)]
    }
}

pub(super) struct Surfaces<'a> {
    pub proxy: &'a ID3D12Resource,
    pub model: &'a ID3D12Resource,
    pub ping: Option<&'a ID3D12Resource>,
}

impl<'a> Surfaces<'a> {
    pub(super) fn of(&self, surface: Surface) -> &'a ID3D12Resource {
        match surface {
            Surface::Proxy => self.proxy,
            Surface::Model => self.model,
            Surface::Ping => self.ping.unwrap_or(self.model),
        }
    }

    pub(super) fn change(&self, list: &ID3D12GraphicsCommandList, changes: [Option<Change>; 2]) {
        let barriers: Vec<D3D12_RESOURCE_BARRIER> = changes
            .into_iter()
            .flatten()
            .map(|c| transition(self.of(c.surface), c.from.state(), c.to.state()))
            .collect();
        if !barriers.is_empty() {
            unsafe { list.ResourceBarrier(&barriers) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(surface: Surface, from: Use, to: Use) -> Option<Change> {
        Some(Change { surface, from, to })
    }

    #[test]
    fn one_pass_reads_the_picture_and_changes_no_surface() {
        let mut chain = Chain::new();
        assert_eq!(chain.pass(0), (Surface::Proxy, Surface::Model, [None, None]));
        assert_eq!(chain.rest(), [None, None]);
    }

    #[test]
    fn each_pass_reads_what_the_one_before_it_wrote() {
        let mut chain = Chain::new();
        let mut written = Surface::Proxy;
        for nth in 0..3 {
            let (read, to, _) = chain.pass(nth);
            assert_eq!(read, written, "pass {nth}");
            assert_ne!(read, to, "pass {nth}");
            assert_ne!(to, Surface::Proxy, "the picture given stays whole for the resolve");
            written = to;
        }
        assert_eq!(written, Surface::Model);
    }

    #[test]
    fn the_surfaces_go_from_rest_to_rest_whatever_the_number_of_passes() {
        let mut two = Chain::new();
        two.pass(0);
        assert_eq!(two.pass(1).2, [change(Surface::Model, Use::Written, Use::Read), None]);
        assert_eq!(two.rest(), [change(Surface::Model, Use::Read, Use::Written), None]);
        assert_eq!(two.rest(), [None, None]);

        let mut three = Chain::new();
        three.pass(0);
        three.pass(1);
        assert_eq!(
            three.pass(2).2,
            [change(Surface::Ping, Use::Written, Use::Read), change(Surface::Model, Use::Read, Use::Written)]
        );
        assert_eq!(three.rest(), [None, change(Surface::Ping, Use::Read, Use::Written)]);
        assert_eq!((three.model, three.ping), (Use::Written, Use::Written));
    }
}
