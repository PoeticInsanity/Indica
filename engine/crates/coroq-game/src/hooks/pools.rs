// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{GuestFunction, PatchedLoad};

#[derive(Debug, Clone, Copy)]
pub struct CallSite {
    pub rva: usize,
    pub bytes: [u8; 5],
}

#[derive(Debug, Clone, Copy)]
pub struct RecordPools {
    pub gpu_slabs_init: GuestFunction,
    pub page_count: usize,
    pub r3_slab_size: usize,
    pub r4_slab_size: usize,
    pub frameheap_layout_init: GuestFunction,
    pub record48_count_offset: usize,
    pub gpupool_count_lookup: GuestFunction,
    pub record32_pool_index: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct RecordFull {
    pub taken: GuestFunction,
    pub none: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct PoolFull {
    pub take: GuestFunction,
    pub trap: PatchedLoad,
    pub pool: usize,
    pub storage_at: usize,
    pub count_at: usize,
    pub in_use_at: usize,
    pub head_at: usize,
    pub empty: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct JobPool {
    pub size_lookup: CallSite,
    pub lookup: usize,
    pub hash: u32,
    pub default: u32,
    pub pool: usize,
    pub element_size_at: usize,
    pub count_at: usize,
    pub in_use_at: usize,
    pub element_size: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ModelInfo {
    pub call: CallSite,
    pub lookup: usize,
    pub read_to: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct WorkerPool {
    pub size_call: CallSite,
    pub named_at: usize,
    pub hash: u32,
    pub global: usize,
    pub bytes: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct WorkerPools {
    pub lookup: usize,
    pub lookup_entry: [u8; 6],
    pub room_at: usize,
    pub in_use_at: usize,
    pub most: u32,
    pub pools: [WorkerPool; 3],
}

pub(super) const WORKER_POOLS: WorkerPools = WorkerPools {
    lookup: 0x50C_EF40,
    lookup_entry: [0x85, 0xD2, 0x74, 0x2A, 0x41, 0x89],
    room_at: 0xC,
    in_use_at: 0x10,
    most: 0x1_FFF0,
    pools: [
        WorkerPool {
            size_call: CallSite { rva: 0x5AB_B940, bytes: [0xE8, 0xFB, 0x35, 0x61, 0xFF] },
            named_at: 0x5AB_B92D,
            hash: 0x1EFC_75E3,
            global: 0x98F_14D0,
            bytes: 0xC0,
        },
        WorkerPool {
            size_call: CallSite { rva: 0x5AB_BA40, bytes: [0xE8, 0xFB, 0x34, 0x61, 0xFF] },
            named_at: 0x5AB_BA2D,
            hash: 0xDA79_3F18,
            global: 0x98F_14D8,
            bytes: 0x220,
        },
        WorkerPool {
            size_call: CallSite { rva: 0x5AB_BE40, bytes: [0xE8, 0xFB, 0x30, 0x61, 0xFF] },
            named_at: 0x5AB_BE2D,
            hash: 0x89FD_A7D2,
            global: 0x98F_14E0,
            bytes: 0xE0,
        },
    ],
};

#[derive(Debug, Clone, Copy)]
pub struct AssetPool {
    pub holds: &'static str,
    pub size_call: CallSite,
    pub named_at: usize,
    pub hash: u32,
    pub global: usize,
    pub bytes: u32,
    pub most: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct TitleHeaps {
    pub size_at: usize,
    pub in_use_at: usize,
    pub least_free_at: usize,
    pub main: usize,
    pub pools: usize,
    pub main_sizes: [(usize, u64); 2],
}

#[derive(Debug, Clone, Copy)]
pub struct ObjectRecords {
    pub reserve: usize,
    pub make: CallSite,
    pub makes: usize,
    pub full: PatchedLoad,
}

#[derive(Debug, Clone, Copy)]
pub struct AssetRequests {
    pub lookup: usize,
    pub lookup_entry: [u8; 6],
    pub room_at: usize,
    pub in_use_at: usize,
    pub pools: [AssetPool; 3],
    pub heap: [(usize, u64); 2],
    pub request: GuestFunction,
    pub full: [PatchedLoad; 2],
    pub records: ObjectRecords,
    pub heaps: TitleHeaps,
}

pub(super) const ASSET_REQUESTS: AssetRequests = AssetRequests {
    lookup: 0x50C_EF40,
    lookup_entry: [0x85, 0xD2, 0x74, 0x2A, 0x41, 0x89],
    room_at: 0xC,
    in_use_at: 0x10,
    pools: [
        AssetPool {
            holds: "requests",
            size_call: CallSite { rva: 0x5B1_3B20, bytes: [0xE8, 0x1B, 0xB4, 0x5B, 0xFF] },
            named_at: 0x5B1_3B0D,
            hash: 0x7DBA_9E3A,
            global: 0x98C_C208,
            bytes: 0x10,
            most: 0xFFF0,
        },
        AssetPool {
            holds: "assets asked for",
            size_call: CallSite { rva: 0x5DC_1020, bytes: [0xE8, 0x1B, 0xDF, 0x30, 0xFF] },
            named_at: 0x5DC_100D,
            hash: 0xFD0C_01EF,
            global: 0x98D_26A0,
            bytes: 0x10,
            most: 0xEFF0,
        },
        AssetPool {
            holds: "nodes of the requests",
            size_call: CallSite { rva: 0x1D4_B890, bytes: [0xE8, 0xAB, 0x36, 0x38, 0x03] },
            named_at: 0x1D4_B87D,
            hash: 0x77E9_2DFA,
            global: 0x98C_C210,
            bytes: 0x30,
            most: 0x3_FFF0,
        },
    ],
    heap: [(0x618_62D0, 0x2540_0000), (0x618_6280, 0x1020_0000)],
    request: GuestFunction {
        rva: 0x3E4_29C0,
        entry: &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53],
        rip_relative: &[],
    },
    full: [
        PatchedLoad {
            rva: 0x3E4_25DA,
            old: &[0xCC, 0x48, 0xC7, 0x44, 0x24, 0x20, 0x00, 0x00, 0x00, 0x00],
            new: &[0x31, 0xC0, 0xE9, 0xFF, 0x02, 0x00, 0x00, 0xCC, 0xCC, 0xCC],
        },
        PatchedLoad { rva: 0x3E4_2A8D, old: &[0xCC, 0x31, 0xF6], new: &[0xEB, 0xF7, 0xCC] },
    ],
    records: ObjectRecords {
        reserve: 0x98F_1478,
        make: CallSite { rva: 0x4B_DD74, bytes: [0xE8, 0xC7, 0x75, 0xC9, 0x04] },
        makes: 0x515_5340,
        full: PatchedLoad {
            rva: 0x515_566B,
            old: &[0xCC, 0x31, 0xFF, 0xE9, 0x65, 0xFD, 0xFF, 0xFF],
            new: &[0x31, 0xC9, 0xEB, 0xE5, 0xCC, 0xCC, 0xCC, 0xCC],
        },
    },
    heaps: TitleHeaps {
        size_at: 0x1230,
        in_use_at: 0x1238,
        least_free_at: 0x1248,
        main: 0x71C_1560,
        pools: 0x744_38B0,
        main_sizes: [(0x618_62A8, 0x4940_0000), (0x618_6258, 0x48A0_0000)],
    },
};

pub(super) const RECORD_POOLS: RecordPools = RecordPools {
    gpu_slabs_init: GuestFunction {
        rva: 0x5C5_FF00,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40],
        rip_relative: &[],
    },
    page_count: 0xA94_3914,
    r3_slab_size: 0xA94_3918,
    r4_slab_size: 0xA94_3920,
    frameheap_layout_init: GuestFunction {
        rva: 0x0CC_8170,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53],
        rip_relative: &[],
    },
    record48_count_offset: 0x18,
    gpupool_count_lookup: GuestFunction {
        rva: 0x50C_EF10,
        entry: &[0x48, 0x8B, 0x05, 0xD9, 0xFF, 0xAE, 0x05],
        rip_relative: &[3],
    },
    record32_pool_index: 9,
};

pub(super) const RECORD_FULL: RecordFull = RecordFull {
    taken: GuestFunction {
        rva: 0x4F3_FC06,
        entry: &[0x89, 0x06, 0x48, 0x89, 0xF8],
        rip_relative: &[],
    },
    none: 0x6BA_7C30,
};

pub(super) const POOL_FULL: PoolFull = PoolFull {
    take: GuestFunction {
        rva: 0xC3_2580,
        entry: &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53],
        rip_relative: &[],
    },
    trap: PatchedLoad {
        rva: 0xC3_263B,
        old: &[0x31, 0xFF, 0xE9, 0xA6, 0x00, 0x00, 0x00, 0xCC, 0x31, 0xFF],
        new: &[0x31, 0xFF, 0xE9, 0xA6, 0x00, 0x00, 0x00, 0xEB, 0xF7, 0xCC],
    },
    pool: 0xA9E_C960,
    storage_at: 0x0,
    count_at: 0xC,
    in_use_at: 0x10,
    head_at: 0x20,
    empty: 0x1_FFFE,
};

pub(super) const JOB_POOL: JobPool = JobPool {
    size_lookup: CallSite {
        rva: 0x5AD_A160,
        bytes: [0xE8, 0xDB, 0x4D, 0x5F, 0xFF],
    },
    lookup: 0x50C_EF40,
    hash: 0x2B86_8553,
    default: 1,
    pool: 0x99A_AD38,
    element_size_at: 0x8,
    count_at: 0xC,
    in_use_at: 0x10,
    element_size: 0x9660,
};

pub(super) const MODEL_INFO: ModelInfo = ModelInfo {
    call: CallSite {
        rva: 0x62_5698,
        bytes: [0xE8, 0xE3, 0x0B, 0x8D, 0x04],
    },
    lookup: 0x4EF_6280,
    read_to: 0xA2,
};
