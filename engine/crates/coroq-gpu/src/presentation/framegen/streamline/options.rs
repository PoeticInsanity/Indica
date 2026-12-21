use super::{Generation, abi, api_error};
use std::sync::LazyLock;

static MINIMAL: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("COROQ_STREAMLINE_MINIMAL")
        .ok()
        .is_none_or(|v| v.trim() != "0")
});

impl Generation {
    pub(super) fn active_count(&self, count: u32) -> bool {
        self.on && self.generated == count
    }
}

static KEEP: LazyLock<bool> =
    LazyLock::new(|| keep_by(std::env::var("COROQ_STREAMLINE_KEEP").ok().as_deref()));

fn keep_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Hints {
    pub(super) hudless_format: u32,
    pub(super) ui_format: u32,
    pub(super) recompose: bool,
    pub(super) inputs_size: [u32; 2],
    pub(super) vectors_format: u32,
    pub(super) depth_format: u32,
}

static INPUTS: LazyLock<bool> = LazyLock::new(|| {
    let on = std::env::var("COROQ_SL_INPUT_HINTS").ok().is_none_or(|v| v.trim() != "0");
    tracing::info!(
        on,
        "frame generation through Streamline: its options {} (COROQ_SL_INPUT_HINTS)",
        if on {
            "give the sizes and formats of the depth and motion vectors tagged, so it sizes its own copies to them"
        } else {
            "leave the inputs' sizes and formats out"
        }
    );
    on
});

pub(super) fn inputs_given() -> bool {
    *INPUTS
}

const TYPELESS: [i32; 17] = [1, 5, 9, 15, 19, 23, 27, 33, 39, 44, 48, 53, 60, 90, 92, 94, 97];

pub(super) fn typed(format: i32) -> u32 {
    if TYPELESS.contains(&format) { 0 } else { format as u32 }
}

pub(super) fn for_mode(mode: u32, generated: u32, size: [u32; 2], hints: Hints) -> abi::DlssgOptions {
    let given = (!*MINIMAL).then(|| (super::buffers().unwrap_or_default(), size));
    let mut options = options(mode, generated, given, *KEEP);
    options.hudless_format = hints.hudless_format;
    options.ui_format = hints.ui_format;
    options.ui_recomposition = if hints.recompose && mode == abi::DLSSG_ON { abi::TRUE } else { abi::FALSE };
    options.vectors_depth_width = hints.inputs_size[0];
    options.vectors_depth_height = hints.inputs_size[1];
    options.vectors_format = hints.vectors_format;
    options.depth_format = hints.depth_format;
    options
}

pub(super) fn off_released(generated: u32, size: [u32; 2], hints: Hints) -> abi::DlssgOptions {
    let mut options = for_mode(abi::DLSSG_OFF, generated, size, hints);
    options.flags &= !abi::DLSSG_KEEP_WHEN_OFF;
    options
}

fn options(
    mode: u32,
    generated: u32,
    hints: Option<(u32, [u32; 2])>,
    keep: bool,
) -> abi::DlssgOptions {
    let mut options = abi::DlssgOptions::new(mode);
    options.generated = generated.max(1);
    options.on_error = Some(api_error as abi::ErrorCallback);
    if keep {
        options.flags = abi::DLSSG_KEEP_WHEN_OFF;
    }
    if let Some((count, [width, height])) = hints {
        options.flags = abi::DLSSG_KEEP_WHEN_OFF;
        options.back_buffers = count;
        options.color_width = width;
        options.color_height = height;
    }
    options
}
