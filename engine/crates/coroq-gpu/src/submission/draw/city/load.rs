// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    MeshIndirect,
    Mesh,
    Vertices,
    DispatchIndirect,
    Dispatch,
}

impl Call {
    pub(super) fn compute(self) -> bool {
        matches!(self, Call::Dispatch | Call::DispatchIndirect)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Table {
    pub(super) places: u8,
    pub(super) spots: u8,
    pub(super) fixed: u8,
    pub(super) views: u8,
    pub(super) buffers: u8,
    pub(super) kept: u8,
    pub(super) stores: u8,
    pub(super) blocks: u8,
    pub(super) near: u16,
}

impl Table {
    pub(super) const fn bytes(&self) -> u8 {
        self.places + self.spots + self.fixed
    }

    pub(super) const fn reads(&self) -> u8 {
        self.bytes() + self.views + self.buffers + self.kept
    }

    pub(super) const fn entries(&self) -> u8 {
        self.reads() + self.stores + self.blocks
    }
}

#[derive(Clone, Copy)]
pub(super) enum Listed {
    Whole,
    NoViews,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Reads {
    pub(super) own: Option<Listed>,
    pub(super) pass: Option<Listed>,
    pub(super) scene: Option<Listed>,
    pub(super) blocks: u8,
    pub(super) raw: u8,
    pub(super) singles: u8,
    pub(super) bundled: bool,
    pub(super) stores: u8,
    pub(super) samplers: u8,
    pub(super) words: u8,
    pub(super) root_blocks: u8,
    pub(super) root_reads: u8,
    pub(super) root_stores: u8,
    pub(super) heap: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Family {
    pub(super) name: &'static str,
    pub(super) call: Call,
    pub(super) programs: u16,
    pub(super) own: Table,
    pub(super) wide: Table,
    pub(super) wide_in: u8,
    pub(super) gaps: u8,
    pub(super) stages: [Option<Reads>; 2],
}

pub(super) struct Phase {
    pub(super) name: &'static str,
    pub(super) thread: usize,
    pub(super) lists: usize,
    pub(super) bare: usize,
    pub(super) barriers: usize,
    pub(super) run: usize,
    pub(super) works: &'static [(usize, usize)],
}

pub(super) const THREADS: usize = 8;
pub(super) const PASS_EVERY: usize = 16;
pub(super) const LAYOUTS: usize = 4;
pub(super) const ROOTS: u8 = 8;

const NONE: Table = Table { places: 0, spots: 0, fixed: 0, views: 0, buffers: 0, kept: 0, stores: 0, blocks: 0, near: 1 };
pub(super) const PASS: Table = Table { places: 1, fixed: 1, views: 12, buffers: 1, blocks: 1, near: 40, ..NONE };
pub(super) const SCENE: Table = Table { fixed: 2, views: 12, buffers: 1, blocks: 1, near: 40, ..NONE };
const READS: Reads = Reads {
    own: None,
    pass: None,
    scene: None,
    blocks: 1,
    raw: 0,
    singles: 0,
    bundled: false,
    stores: 0,
    samplers: 2,
    words: 4,
    root_blocks: 0,
    root_reads: 0,
    root_stores: 0,
    heap: false,
};
const OWN: Reads = Reads { own: Some(Listed::Whole), ..READS };
const LISTS: Reads = Reads { pass: Some(Listed::Whole), scene: Some(Listed::Whole), ..OWN };
const GEOMETRY: Reads = Reads { pass: Some(Listed::NoViews), scene: Some(Listed::NoViews), raw: 1, root_reads: 1, ..OWN };

const COMPUTE_FAR: usize = 0;
const COMPUTE_NEAR: usize = 1;
const COMPUTE_PLAIN: usize = 2;
const MAIN: usize = 3;
const DEPTH: usize = 4;
const CUT: usize = 5;
const MESH: usize = 6;
const PLAIN: usize = 7;
const DEPTH_OWN: Table = Table { places: 2, fixed: 2, buffers: 1, kept: 1, blocks: 2, near: 200, ..NONE };

pub(super) const KINDS: usize = 8;

pub(super) static FAMILIES: [Family; KINDS] = [
    Family {
        name: "compute, first phase",
        call: Call::DispatchIndirect,
        programs: 90,
        own: Table { spots: 1, fixed: 4, views: 4, buffers: 1, kept: 2, stores: 3, blocks: 3, near: 200, ..NONE },
        wide: Table { spots: 2, views: 9, buffers: 3, near: 24, ..NONE },
        wide_in: 1,
        gaps: 5,
        stages: [
            Some(Reads {
                blocks: 4,
                raw: 5,
                singles: 6,
                bundled: true,
                stores: 3,
                samplers: 4,
                words: 6,
                root_blocks: 1,
                root_stores: 1,
                ..LISTS
            }),
            None,
        ],
    },
    Family {
        name: "compute, second phase",
        call: Call::DispatchIndirect,
        programs: 160,
        own: Table { spots: 1, fixed: 4, views: 3, buffers: 1, kept: 1, stores: 2, blocks: 3, near: 200, ..NONE },
        wide: Table { spots: 2, views: 9, buffers: 3, near: 24, ..NONE },
        wide_in: 1,
        gaps: 5,
        stages: [
            Some(Reads {
                blocks: 4,
                raw: 5,
                singles: 5,
                bundled: true,
                stores: 2,
                samplers: 4,
                words: 6,
                root_blocks: 1,
                heap: true,
                ..LISTS
            }),
            None,
        ],
    },
    Family {
        name: "compute, plain",
        call: Call::Dispatch,
        programs: 120,
        own: Table { places: 1, spots: 1, fixed: 2, views: 4, buffers: 1, kept: 1, stores: 2, blocks: 2, near: 200 },
        wide: Table { places: 1, spots: 1, views: 7, buffers: 3, near: 24, ..NONE },
        wide_in: 1,
        gaps: 5,
        stages: [
            Some(Reads { blocks: 2, raw: 3, singles: 5, bundled: true, stores: 2, samplers: 4, words: 6, root_blocks: 1, ..LISTS }),
            None,
        ],
    },
    Family {
        name: "raster, first phase",
        call: Call::MeshIndirect,
        programs: 80,
        own: Table { places: 1, fixed: 1, views: 1, kept: 1, blocks: 1, near: 200, ..NONE },
        wide: Table { spots: 2, views: 12, buffers: 2, near: 24, ..NONE },
        wide_in: 1,
        gaps: 6,
        stages: [
            Some(Reads { raw: 1, root_blocks: 1, samplers: 0, ..OWN }),
            Some(Reads { singles: 2, bundled: true, samplers: 3, ..LISTS }),
        ],
    },
    Family {
        name: "raster, depth",
        call: Call::MeshIndirect,
        programs: 160,
        own: DEPTH_OWN,
        wide: NONE,
        wide_in: 0,
        gaps: 0,
        stages: [Some(Reads { samplers: 0, ..GEOMETRY }), Some(Reads { raw: 1, words: 2, ..READS })],
    },
    Family {
        name: "raster, depth cut out",
        call: Call::MeshIndirect,
        programs: 120,
        own: DEPTH_OWN,
        wide: Table { spots: 1, views: 6, near: 24, ..NONE },
        wide_in: 1,
        gaps: 5,
        stages: [
            Some(Reads { scene: None, samplers: 0, ..GEOMETRY }),
            Some(Reads { singles: 2, bundled: true, samplers: 3, words: 2, ..READS }),
        ],
    },
    Family {
        name: "mesh",
        call: Call::Mesh,
        programs: 200,
        own: Table { places: 2, fixed: 2, views: 2, buffers: 2, kept: 1, blocks: 1, near: 200, ..NONE },
        wide: Table { places: 1, spots: 1, views: 7, buffers: 3, near: 24, ..NONE },
        wide_in: 2,
        gaps: 5,
        stages: [
            Some(Reads { scene: None, samplers: 0, root_reads: 0, ..GEOMETRY }),
            Some(Reads { pass: Some(Listed::Whole), singles: 1, bundled: true, samplers: 3, words: 2, ..READS }),
        ],
    },
    Family {
        name: "vertices",
        call: Call::Vertices,
        programs: 60,
        own: Table { places: 1, views: 2, kept: 1, blocks: 1, near: 200, ..NONE },
        wide: NONE,
        wide_in: 0,
        gaps: 0,
        stages: [
            Some(Reads { raw: 1, samplers: 0, words: 2, root_blocks: 1, ..READS }),
            Some(Reads { singles: 2, words: 2, root_blocks: 1, ..OWN }),
        ],
    },
];

pub(super) const PHASES: usize = 16;

pub(super) static CITY: [Phase; PHASES] = [
    Phase {
        name: "main",
        thread: 0,
        lists: 14,
        bare: 20,
        barriers: 500,
        run: 2,
        works: &[(COMPUTE_FAR, 610), (COMPUTE_PLAIN, 200), (MAIN, 540), (PLAIN, 70)],
    },
    Phase {
        name: "second",
        thread: 1,
        lists: 5,
        bare: 6,
        barriers: 40,
        run: 2,
        works: &[(COMPUTE_NEAR, 540), (COMPUTE_PLAIN, 65), (MESH, 95), (DEPTH, 100), (CUT, 25), (PLAIN, 35)],
    },
    Phase { name: "depth a", thread: 2, lists: 8, bare: 10, barriers: 20, run: 2, works: &[(DEPTH, 655), (CUT, 118)] },
    Phase { name: "cascades", thread: 3, lists: 8, bare: 12, barriers: 20, run: 2, works: &[(DEPTH, 545), (CUT, 8), (MESH, 22)] },
    Phase {
        name: "mesh a",
        thread: 4,
        lists: 5,
        bare: 9,
        barriers: 40,
        run: 2,
        works: &[(MESH, 265), (COMPUTE_PLAIN, 10), (DEPTH, 45), (PLAIN, 6)],
    },
    Phase {
        name: "depth b",
        thread: 5,
        lists: 4,
        bare: 8,
        barriers: 20,
        run: 2,
        works: &[(DEPTH, 240), (CUT, 120), (MESH, 52), (PLAIN, 16)],
    },
    Phase { name: "depth c", thread: 5, lists: 4, bare: 8, barriers: 20, run: 2, works: &[(DEPTH, 342), (MESH, 33)] },
    Phase { name: "depth d", thread: 6, lists: 3, bare: 7, barriers: 15, run: 2, works: &[(DEPTH, 293), (CUT, 65), (MESH, 2)] },
    Phase { name: "depth e", thread: 6, lists: 3, bare: 7, barriers: 15, run: 2, works: &[(DEPTH, 297), (CUT, 38)] },
    Phase {
        name: "mesh b",
        thread: 4,
        lists: 4,
        bare: 6,
        barriers: 20,
        run: 2,
        works: &[(MESH, 175), (DEPTH, 55), (CUT, 10), (PLAIN, 10)],
    },
    Phase { name: "depth f", thread: 3, lists: 4, bare: 8, barriers: 20, run: 2, works: &[(DEPTH, 280), (COMPUTE_PLAIN, 14)] },
    Phase { name: "mesh c", thread: 7, lists: 4, bare: 4, barriers: 20, run: 2, works: &[(MESH, 140), (DEPTH, 40), (CUT, 3)] },
    Phase { name: "depth g", thread: 7, lists: 4, bare: 7, barriers: 20, run: 2, works: &[(DEPTH, 202), (CUT, 40)] },
    Phase { name: "depth h", thread: 2, lists: 4, bare: 6, barriers: 20, run: 2, works: &[(DEPTH, 187), (CUT, 55)] },
    Phase { name: "depth i", thread: 6, lists: 4, bare: 7, barriers: 20, run: 2, works: &[(DEPTH, 270), (CUT, 90), (MESH, 28)] },
    Phase { name: "compute", thread: 7, lists: 4, bare: 6, barriers: 40, run: 2, works: &[(COMPUTE_PLAIN, 180), (PLAIN, 40)] },
];

pub(super) static ROAD: [Phase; PHASES] = [
    Phase {
        name: "main",
        thread: 0,
        lists: 14,
        bare: 20,
        barriers: 500,
        run: 2,
        works: &[(COMPUTE_FAR, 689), (COMPUTE_PLAIN, 226), (MAIN, 610), (PLAIN, 79)],
    },
    Phase {
        name: "second",
        thread: 1,
        lists: 5,
        bare: 6,
        barriers: 40,
        run: 2,
        works: &[(COMPUTE_NEAR, 470), (COMPUTE_PLAIN, 57), (MESH, 83), (DEPTH, 76), (CUT, 33), (PLAIN, 30)],
    },
    Phase { name: "depth a", thread: 2, lists: 8, bare: 10, barriers: 20, run: 6, works: &[(DEPTH, 1085), (CUT, 322)] },
    Phase { name: "cascades", thread: 3, lists: 8, bare: 12, barriers: 20, run: 6, works: &[(DEPTH, 341), (CUT, 8), (MESH, 14)] },
    Phase {
        name: "mesh a",
        thread: 4,
        lists: 5,
        bare: 9,
        barriers: 40,
        run: 2,
        works: &[(MESH, 273), (COMPUTE_PLAIN, 10), (DEPTH, 46), (PLAIN, 6)],
    },
    Phase {
        name: "depth b",
        thread: 5,
        lists: 4,
        bare: 8,
        barriers: 20,
        run: 6,
        works: &[(DEPTH, 315), (CUT, 315), (MESH, 91), (PLAIN, 28)],
    },
    Phase { name: "depth c", thread: 5, lists: 4, bare: 8, barriers: 20, run: 6, works: &[(DEPTH, 376), (MESH, 36)] },
    Phase { name: "depth d", thread: 6, lists: 3, bare: 7, barriers: 15, run: 6, works: &[(DEPTH, 469), (CUT, 176), (MESH, 4)] },
    Phase { name: "depth e", thread: 6, lists: 3, bare: 7, barriers: 15, run: 6, works: &[(DEPTH, 489), (CUT, 100)] },
    Phase {
        name: "mesh b",
        thread: 4,
        lists: 4,
        bare: 6,
        barriers: 20,
        run: 2,
        works: &[(MESH, 149), (DEPTH, 42), (CUT, 13), (PLAIN, 8)],
    },
    Phase { name: "depth f", thread: 3, lists: 4, bare: 8, barriers: 20, run: 6, works: &[(DEPTH, 694), (COMPUTE_PLAIN, 35)] },
    Phase { name: "mesh c", thread: 7, lists: 4, bare: 4, barriers: 20, run: 2, works: &[(MESH, 134), (DEPTH, 37), (CUT, 4)] },
    Phase { name: "depth g", thread: 7, lists: 4, bare: 7, barriers: 20, run: 6, works: &[(DEPTH, 273), (CUT, 90)] },
    Phase { name: "depth h", thread: 2, lists: 4, bare: 6, barriers: 20, run: 6, works: &[(DEPTH, 175), (CUT, 91)] },
    Phase { name: "depth i", thread: 6, lists: 4, bare: 7, barriers: 20, run: 6, works: &[(DEPTH, 202), (CUT, 122), (MESH, 25)] },
    Phase { name: "compute", thread: 7, lists: 4, bare: 6, barriers: 40, run: 2, works: &[(COMPUTE_PLAIN, 225), (PLAIN, 50)] },
];
