// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::schema::{Choice, Data, Field, Form, Int, Record, Shape, field, variant};

const RVA: Shape = Shape::Int(Int::USIZE);
const COUNT: Shape = Shape::Int(Int::USIZE);
const BYTE: Shape = Shape::Int(Int::U8);
const BYTES: Shape = Shape::SliceOf(&BYTE);
const TABLE: Shape = Shape::IndexOf("subrender.tables");
const COPY: &str = "Debug, Clone, Copy";
const COPY_EQ: &str = "Debug, Clone, Copy, PartialEq, Eq";

pub const GUEST_FUNCTION: Record = Record {
    form: Form::Struct("crate::hooks::GuestFunction"),
    derives: COPY,
    fields: &[
        field("rva", RVA),
        field("entry", BYTES),
        field("rip_relative", Shape::SliceOf(&COUNT)),
    ],
};

pub const GUEST_CALL: Record = Record {
    form: Form::Struct("crate::mips::GuestCall"),
    derives: COPY,
    fields: &[
        field("rva", RVA),
        field("bytes", Shape::ArrayOf(&BYTE, 5)),
    ],
};

const CODE_RANGE: Record = Record {
    form: Form::Struct("crate::task_graph::CodeRange"),
    derives: COPY,
    fields: &[
        field("rva", RVA),
        field("bytes", BYTES),
    ],
};

pub const TASK_GRAPH: Record = Record {
    form: Form::Struct("crate::task_graph::TaskGraph"),
    derives: COPY,
    fields: &[
        field("blake3", Shape::BuildDigest),
        field("finish", Shape::Keyed(&CODE_RANGE)),
        field("frame_call", Shape::Keyed(&CODE_RANGE)),
        field("signal", Shape::Keyed(&CODE_RANGE)),
        field("pools", RVA),
        field("layout", Shape::Sections(&CODE_RANGE, Some(5))),
    ],
};

const VIEW_TEXTURE_SOURCE: Choice = Choice {
    path: "crate::mips::ViewTextureSource",
    derives: COPY,
    variants: &[
        variant("global", Data::Tuple(&[RVA])),
        variant(
            "getter",
            Data::Named(&[
                field("call", RVA),
                field(
                    "thrice",
                    Shape::Bool,
                ),
            ]),
        ),
    ],
};

const VIEW_LAYOUT_ENTRY: Choice = Choice {
    path: "crate::mips::ViewLayoutEntry",
    derives: COPY,
    variants: &[
        variant("fixed", Data::Tuple(&[COUNT])),
        variant(
            "by_height",
            Data::Named(&[
                field("height", Shape::Int(Int::U16)),
                field("at", COUNT),
                field("otherwise", COUNT),
            ]),
        ),
    ],
};

const CPU_VIEW_FILL: Record = Record {
    form: Form::Struct("crate::mips::CpuViewFill"),
    derives: COPY,
    fields: &[
        field("function", Shape::Keyed(&GUEST_FUNCTION)),
        field("view", RVA),
        field("texture", Shape::Choice(&VIEW_TEXTURE_SOURCE)),
        field("layout", Shape::Choice(&VIEW_LAYOUT_ENTRY)),
    ],
};

const MIP_STREAM_CALLS: Record = Record {
    form: Form::Struct("crate::mips::MipStreamCalls"),
    derives: COPY,
    fields: &[
        field(
            "pool_release",
            RVA,
        ),
        field("round_size", RVA),
        field("file_offset", RVA),
        field("file_object", RVA),
        field("read", RVA),
        field("issued_seq", RVA),
        field(
            "create_texture",
            RVA,
        ),
        field("name_hash", RVA),
        field(
            "take_storage",
            RVA,
        ),
        field("release_ref", RVA),
        field("set_min_mip", RVA),
        field("slot_set_min_mip", RVA),
        field("level_bytes", RVA),
        field("requested_bytes", RVA),
        field("push_free", RVA),
        field(
            "d3d_desc",
            RVA,
        ),
        field("view_alloc", RVA),
        field("create_srv", RVA),
        field(
            "view_desc",
            RVA,
        ),
        field(
            "create_placed_srv",
            RVA,
        ),
        field("publish_record", RVA),
        field("dict_ready", RVA),
        field("texture_by_hash", RVA),
        field("readback_item", RVA),
        field("item_free_dest", RVA),
        field("item_free", RVA),
        field("bits_per_element", RVA),
        field(
            "linear_offset",
            RVA,
        ),
        field(
            "tls_init",
            RVA,
        ),
        field("place_base", RVA),
        field("needs_state_track", RVA),
        field("alloc_state_track", RVA),
        field("plain_size", RVA),
        field("create_resource", RVA),
        field("view_init", RVA),
        field("view_params_clamp", RVA),
        field("cpu_address_of", RVA),
        field("release_parts", RVA),
        field("readback_sync_level", RVA),
        field("new16", RVA),
        field("item_free_source", RVA),
        field(
            "array_reserve",
            RVA,
        ),
        field("row_pitch", RVA),
        field("slice_pitch", RVA),
        field("level_extent", RVA),
        field("level_depth", RVA),
        field(
            "archetype_drawable",
            RVA,
        ),
        field("alloc_aligned", RVA),
        field("free", RVA),
    ],
};

const MIP_STREAM_GLOBALS: Record = Record {
    form: Form::Struct("crate::mips::MipStreamGlobals"),
    derives: COPY,
    fields: &[
        field("classes", RVA),
        field("slots", RVA),
        field("jobs_pending", RVA),
        field("jobs_reading", RVA),
        field("jobs_reading_tail", RVA),
        field(
            "tracked",
            RVA,
        ),
        field("readback_done", RVA),
        field("readback_dict", RVA),
        field("readback_texture", RVA),
        field("readback_item", RVA),
        field("readback_table", RVA),
        field(
            "readback_hash",
            Shape::Int(Int::U64),
        ),
        field("tls_index", RVA),
        field("loaded_vtable", RVA),
        field("view_params_all", RVA),
        field("virtual_free", RVA),
        field("view_layouts", RVA),
        field("layout_vtable", RVA),
        field("default_view", RVA),
        field(
            "files",
            RVA,
        ),
    ],
};

const fn replaced(key: &'static str) -> Field {
    field(key, Shape::Keyed(&GUEST_FUNCTION))
}

pub const MIP_STREAM_PATCH: Record = Record {
    form: Form::Struct("crate::mips::MipStreamPatch"),
    derives: COPY,
    fields: &[
        field("blake3", Shape::BuildDigest),
        replaced(
            "residency_update",
        ),
        replaced("release_levels"),
        replaced("release_ready"),
        replaced("drop_ready"),
        replaced("swap_in"),
        replaced(
            "slot_free_memory",
        ),
        replaced("gpu_address"),
        replaced("write_view"),
        replaced("rewrite_view"),
        replaced("readback_once"),
        replaced("init_loaded"),
        replaced("release"),
        field("fills", Shape::Sections(&CPU_VIEW_FILL, Some(8))),
        replaced(
            "bc_level0",
        ),
        replaced("wind_levels"),
        replaced(
            "rows_from_memory",
        ),
        field(
            "ramp_address",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "ramp_layout",
            Shape::Keyed(&GUEST_CALL),
        ),
        field("calls", Shape::Keyed(&MIP_STREAM_CALLS)),
        field("globals", Shape::Keyed(&MIP_STREAM_GLOBALS)),
    ],
};

const BY: Choice = Choice {
    path: "crate::subrender::By",
    derives: COPY_EQ,
    variants: &[
        variant("slot", Data::Unit),
        variant("worker", Data::Unit),
        variant("thread", Data::Unit),
        variant("rank", Data::Unit),
    ],
};

const ELEMENT_FILL: Choice = Choice {
    path: "crate::subrender::ElementFill",
    derives: COPY_EQ,
    variants: &[
        variant("zero", Data::Unit),
        variant("ones", Data::Unit),
        variant(
            "copy",
            Data::Unit,
        ),
    ],
};

const THREAD_TABLE: Record = Record {
    form: Form::Struct("crate::subrender::ThreadTable"),
    derives: COPY,
    fields: &[
        field("rva", RVA),
        field("len", COUNT),
        field("stride", COUNT),
        field(
            "rows",
            Shape::SliceOf(&COUNT),
        ),
        field("by", Shape::Choice(&BY)),
        field("fill", Shape::Choice(&ELEMENT_FILL)),
        field("sites", Shape::Int(Int::U32)),
        field("extra", Shape::SliceOf(&Shape::Int(Int::U32))),
        field(
            "fields",
            Shape::SliceOf(&Shape::Tuple(&[Shape::Int(Int::U32), Shape::Int(Int::I32)])),
        ),
        field(
            "fix",
            Shape::SliceOf(&COUNT),
        ),
    ],
};

const PATCHED_INSTRUCTION: Record = Record {
    form: Form::Struct("crate::subrender::PatchedInstruction"),
    derives: COPY,
    fields: &[
        field("rva", RVA),
        field("old", BYTES),
    ],
};

const ACT: Choice = Choice {
    path: "crate::subrender::Act",
    derives: COPY_EQ,
    variants: &[
        variant("call", Data::Unit),
        variant(
            "copy",
            Data::Unit,
        ),
    ],
};

const UNROLLED_LAST_CALL: Record = Record {
    form: Form::Struct("crate::subrender::UnrolledLastCall"),
    derives: COPY,
    fields: &[
        field("call", Shape::Keyed(&GUEST_CALL)),
        field("stride", COUNT),
        field("by", Shape::Choice(&BY)),
        field("act", Shape::Choice(&ACT)),
        field(
            "rows",
            Shape::SliceOf(&Shape::Int(Int::ISIZE)),
        ),
        field(
            "into",
            Shape::Optional(&TABLE),
        ),
    ],
};

const HEAP_VIEWPORTS: Record = Record {
    form: Form::Struct("crate::subrender::HeapViewports"),
    derives: COPY,
    fields: &[
        field("table", TABLE),
        field("create", RVA),
        field("refresh", RVA),
        field("allocate", RVA),
        field("size", COUNT),
    ],
};

const ASYNC_COMPUTE_QUEUE: Record = Record {
    form: Form::Struct("crate::subrender::AsyncComputeQueue"),
    derives: COPY,
    fields: &[
        field("alloc", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("free", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("size", COUNT),
        field("construct", Shape::Keyed(&GUEST_CALL)),
        field("events_at", COUNT),
        field("event_create", RVA),
    ],
};

const LENT_CONTEXTS: Record = Record {
    form: Form::Struct("crate::subrender::LentContexts"),
    derives: COPY,
    fields: &[
        field("tags", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("create", Shape::Keyed(&GUEST_CALL)),
        field("created", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("queue", Shape::Keyed(&GUEST_CALL)),
        field("copy", Shape::Keyed(&GUEST_CALL)),
        field("switch", RVA),
        field("frame_kinds", RVA),
        field("kinds_added", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("safe", Shape::Int(Int::U32)),
        field("phases", Shape::SliceOf(&Shape::Tuple(&[RVA, Shape::Int(Int::U32)]))),
    ],
};

const PARTICLE_MANAGER: Record = Record {
    form: Form::Struct("crate::subrender::ParticleManager"),
    derives: COPY,
    fields: &[
        field("alloc", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("free", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("size", COUNT),
        field("constructor", RVA),
        field(
            "arrays",
            Shape::ArrayOf(&Shape::Tuple(&[COUNT, COUNT, BYTE]), 3),
        ),
        field(
            "uses",
            Shape::SliceOf(&Shape::Tuple(&[RVA, Shape::Below(3)])),
        ),
    ],
};

const GROWN_OBJECT: Record = Record {
    form: Form::Tuple,
    derives: COPY,
    fields: &[
        field("site", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("size", Shape::Int(Int::U32)),
    ],
};

const PHASE_QUEUE: Record = Record {
    form: Form::Struct("crate::subrender::PhaseQueue"),
    derives: COPY,
    fields: &[
        field(
            "wave_lock",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "wake",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "pick_lock",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "unlock",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "unlock_full",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "run",
            Shape::Keyed(&GUEST_CALL),
        ),
        field(
            "queue_lock",
            RVA,
        ),
        field(
            "queue_unlock",
            RVA,
        ),
        field(
            "set_event",
            RVA,
        ),
        field(
            "run_task",
            RVA,
        ),
        field(
            "ring",
            RVA,
        ),
        field("ring_len", COUNT),
        field("ring_write", RVA),
        field(
            "ring_read",
            RVA,
        ),
        field("ring_count", RVA),
        field(
            "phase_wait",
            COUNT,
        ),
        field(
            "phase_function",
            COUNT,
        ),
        field(
            "phase_id",
            COUNT,
        ),
        field(
            "lighting",
            RVA,
        ),
        field(
            "rt_bvh",
            Shape::Tuple(&[RVA, Shape::Int(Int::U32)]),
        ),
        field(
            "weights",
            Shape::SliceOf(&Shape::Tuple(&[RVA, Shape::Int(Int::U32)])),
        ),
        field(
            "weights_by_id",
            Shape::SliceOf(&Shape::Tuple(&[
                RVA,
                Shape::Int(Int::U32),
                Shape::Int(Int::U32),
            ])),
        ),
    ],
};

pub const RECORDING_THREAD_PATCH: Record = Record {
    form: Form::Struct("crate::subrender::RecordingThreadPatch"),
    derives: COPY,
    fields: &[
        field("tables", Shape::Sections(&THREAD_TABLE, None)),
        field("wait_semaphores", TABLE),
        field("semaphore_create", RVA),
        field(
            "replay",
            Shape::SliceOf(&Shape::Tuple(&[RVA, Shape::Int(Int::U32)])),
        ),
        field("dirty_words", TABLE),
        field("run_phases", RVA),
        field(
            "count",
            Shape::Keyed(&PATCHED_INSTRUCTION),
        ),
        field(
            "index_store",
            Shape::Keyed(&PATCHED_INSTRUCTION),
        ),
        field(
            "tag_index",
            Shape::Keyed(&PATCHED_INSTRUCTION),
        ),
        field(
            "rank_bounds",
            Shape::Sections(&PATCHED_INSTRUCTION, Some(3)),
        ),
        field("async_compute", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("async_kinds", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("async_queue", Shape::Keyed(&ASYNC_COMPUTE_QUEUE)),
        field("lent", Shape::Keyed(&LENT_CONTEXTS)),
        field(
            "context_slots",
            Shape::Keyed(&PATCHED_INSTRUCTION),
        ),
        field("context_slot_take", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field("context_slot_return", Shape::Keyed(&PATCHED_INSTRUCTION)),
        field(
            "track_slots",
            Shape::Sections(&PATCHED_INSTRUCTION, Some(6)),
        ),
        field(
            "shadow_views",
            Shape::Sections(&PATCHED_INSTRUCTION, Some(2)),
        ),
        field("track_made", Shape::Keyed(&GUEST_CALL)),
        field(
            "built",
            Shape::Sections(&UNROLLED_LAST_CALL, None),
        ),
        field("slot_viewports", Shape::Keyed(&HEAP_VIEWPORTS)),
        field(
            "grown",
            Shape::Sections(&GROWN_OBJECT, None),
        ),
        field(
            "reset",
            Shape::Tuple(&[RVA, TABLE]),
        ),
        field("particles", Shape::Keyed(&PARTICLE_MANAGER)),
        field("flag_at", COUNT),
        field("index_at", COUNT),
        field(
            "added",
            BYTES,
        ),
        field(
            "phases",
            Shape::Keyed(&PHASE_QUEUE),
        ),
    ],
};
