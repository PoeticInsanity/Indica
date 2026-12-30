// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::NOWHERE;

pub(super) const ENDLESS: u32 = u32::MAX / 4;

pub(super) struct Flow {
    first: Vec<usize>,
    next: Vec<usize>,
    to: Vec<usize>,
    room: Vec<u32>,
}

impl Flow {
    pub(super) fn new(places: usize) -> Self {
        Flow { first: vec![NOWHERE; places], next: Vec::new(), to: Vec::new(), room: Vec::new() }
    }

    pub(super) fn join(&mut self, from: usize, to: usize, room: u32) {
        for (a, b, room) in [(from, to, room), (to, from, 0)] {
            self.next.push(std::mem::replace(&mut self.first[a], self.to.len()));
            self.to.push(b);
            self.room.push(room);
        }
    }

    fn depths(&self, source: usize) -> Vec<usize> {
        let mut depth = vec![NOWHERE; self.first.len()];
        depth[source] = 0;
        let mut seen = vec![source];
        let mut k = 0;
        while let Some(&a) = seen.get(k) {
            let mut e = self.first[a];
            while e != NOWHERE {
                let b = self.to[e];
                if self.room[e] > 0 && depth[b] == NOWHERE {
                    depth[b] = depth[a] + 1;
                    seen.push(b);
                }
                e = self.next[e];
            }
            k += 1;
        }
        depth
    }

    pub(super) fn fill(&mut self, source: usize, sink: usize) -> Option<Vec<bool>> {
        let mut through = 0u32;
        loop {
            let depth = self.depths(source);
            if depth[sink] == NOWHERE {
                return (through < ENDLESS).then(|| depth.iter().map(|&d| d != NOWHERE).collect());
            }
            let mut ahead = self.first.clone();
            let mut path: Vec<usize> = Vec::new();
            loop {
                let here = path.last().map_or(source, |&e| self.to[e]);
                let e = ahead[here];
                if here == sink {
                    let most = path.iter().fold(ENDLESS, |most, &e| most.min(self.room[e]));
                    for &e in &path {
                        self.room[e] -= most;
                        self.room[e ^ 1] += most;
                    }
                    through = through.saturating_add(most);
                    path.truncate(path.iter().position(|&e| self.room[e] == 0).unwrap_or(0));
                } else if e == NOWHERE {
                    let Some(e) = path.pop() else { break };
                    ahead[self.to[e ^ 1]] = self.next[e];
                } else if self.room[e] > 0 && depth[self.to[e]] == depth[here] + 1 {
                    path.push(e);
                } else {
                    ahead[here] = self.next[e];
                }
            }
        }
    }
}
