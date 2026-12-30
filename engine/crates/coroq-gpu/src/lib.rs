// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! println {
    () => {
        ::coroq_base::out::stdout(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stdout(format_args!($($line)*))
    };
}
#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! eprintln {
    () => {
        ::coroq_base::out::stderr(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stderr(format_args!($($line)*))
    };
}

pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

pub mod presentation;
pub mod raytracing;
pub mod submission;
pub mod device;
pub mod memory;
pub mod textures;
pub mod diag;
#[cfg(feature = "diagnostics")]
mod passes;
mod host;
mod out_of_memory;
mod room;
pub mod heap;
pub mod overlay;
pub mod outlines;
pub mod pipeline;
pub mod platform;
pub mod tape;

pub use presentation::display::alt_enter;
pub use host::arc::{on_discrete_arc, overlap as dispatch_overlap};
pub use submission::draw::depth_again::on as depth_map_by_phase;
pub use submission::draw::depth_first::on as depth_first_by_phase;
pub use submission::draw::lists::by_phase as triangle_lists_by_phase;
pub use host::middle::fog::rests as fog_rests;
pub use host::middle::{
    fresh_camera_will_turn, middle_image_moves_lamps, middle_image_stays_within, middle_image_takes_the_next_body, middle_image_takes_the_next_cloth, pieces_sorted_since_the_last_line,
    the_eye_goes_round, title_camera_took_the_mouse,
    title_chose_its_camera, title_clock_moved, title_drew_halos, title_drew_its_body, title_let_the_mouse_go, title_looks_at_most, title_looks_beyond,
    title_looks_from, title_mouse_is_followed,
    title_mouse_moved, title_mouse_turns_by, title_posed_its_body, title_stick_leans, title_took_its_lamps, title_will_draw_its_body,
    title_writes_cloth, title_wrote_cloth,
};
pub use presentation::between::lamps::{Stance, TitleLamp};
pub use presentation::between::next_body::{Body as TitleBody, Limb as TitleLimb};
pub use host::{on_every_report, on_failure, on_frame_thread, on_report, send_by_plain_copies};
pub use host::{plays_on_the_other_screen, try_other_screen};
pub use host::pgo_reset::{on_pgo_reset, pgo_reset_after_compile};
pub use diag::long_send::every_stack;
pub use diag::stall::{last_report as last_stall_report, on_hang, stack_of_one};
pub use host::{FailureKind, HostFailure, crash_details, remove_device_for_test, stall_submissions_for_test};
pub use host::{gave_way_to_a_loss, traced_now};
pub use out_of_memory::{on_out_of_memory, out_of_memory_for_test, out_of_memory_now};
pub use memory::host_pools::title_wc_heap;
pub use textures::views::title_pages::title_memory_view;
pub fn mapping_call<T>(unmap: bool, f: impl FnOnce() -> T) -> T {
    let _zone = if unmap {
        coroq_telemetry::zone!("title memory: unmap a view")
    } else {
        coroq_telemetry::zone!("title memory: map a view")
    };
    diag::vm_calls::timed(f, |_| if unmap { diag::vm_calls::Vm::Unmap } else { diag::vm_calls::Vm::Map })
}
#[derive(Clone, Copy)]
pub enum MappingCall {
    Split,
}
pub fn mapping_call_of<T>(kind: MappingCall, f: impl FnOnce() -> T, ok: impl FnOnce(&T) -> bool) -> T {
    let _zone = match kind {
        MappingCall::Split => coroq_telemetry::zone!("title memory: split a placeholder"),
    };
    diag::vm_calls::timed(f, |r| match kind {
        MappingCall::Split if ok(r) => diag::vm_calls::Vm::Split,
        MappingCall::Split => diag::vm_calls::Vm::SplitFailed,
    })
}
pub fn mapping_note(what: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    diag::vm_calls::count_mapping_note(what, n);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (what, n);
}
#[derive(Clone, Copy)]
pub enum MappingOrigin {
    Scatter,
    Title { at: usize, image: usize },
}
pub fn mapping_change(origin: MappingOrigin, map: bool, pages: u64) {
    #[cfg(feature = "diagnostics")]
    diag::vm_calls::count_mapping_change(origin, map, pages);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (origin, map, pages);
}
pub use memory::watch::{
    ViewShort, kernel_write_begins, kernel_writes_later, kernel_wrote, title_memory_reading, title_memory_remapped,
    title_memory_remapping,
    title_memory_view_again, title_memory_view_call, title_memory_view_cut, title_memory_view_short,
};
