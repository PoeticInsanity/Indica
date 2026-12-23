// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::turns::Turns;
use crate::host::own_queue::{Lane, OwnQueue, Priority, own_compute};
use crate::submission::barriers::{ACCESS_COPY_SOURCE, bracket, record_textures};
use crate::submission::queue::host_queues::GRAPHICS;

const SWITCH: &str = "COROQ_NR_ASYNC";

const BY_THE_CARDS_TIME: &str = "its size follows the card's time, which is told on the graphics queue";
const NOT_SCHEDULED: &str = "hardware-accelerated GPU scheduling is off in Windows";
const NO_WINDOW_QUEUE: &str = "the window is shown from the graphics queue";
const NO_COMPUTE_QUEUE: &str = "the card gives the layer no compute queue";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Side {
    #[default]
    Graphics,
    Compute,
}

impl Side {
    pub(super) fn lists(self) -> D3D12_COMMAND_LIST_TYPE {
        match self {
            Side::Graphics => D3D12_COMMAND_LIST_TYPE_DIRECT,
            Side::Compute => D3D12_COMMAND_LIST_TYPE_COMPUTE,
        }
    }
}

fn asked_by(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = asked_by(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "DLSS 5 neural rendering: its model runs {} ({SWITCH}: off; 1 on a compute queue of the layer's own)",
            if on { "on a compute queue, beside the title's next frame" } else { "on the graphics queue, ahead of the title's next frame" }
        );
        on
    })
}

fn closed(automatic: bool, scheduled: bool, window_queue: bool) -> Option<&'static str> {
    if automatic {
        Some(BY_THE_CARDS_TIME)
    } else if !scheduled {
        Some(NOT_SCHEDULED)
    } else if !window_queue {
        Some(NO_WINDOW_QUEUE)
    } else {
        None
    }
}

static REFUSED: AtomicBool = AtomicBool::new(false);
static MEAN_MS: AtomicU32 = AtomicU32::new(0);
static READ_BY: Mutex<Option<Mark>> = Mutex::new(None);

pub(crate) fn answer_read_by(reader: Mark) {
    *held(&READ_BY) = Some(reader);
}

pub(super) fn graphics_after_readers(host: &Host) {
    if let Some((fence, value)) = held(&READ_BY).take() {
        host.queue_after(GRAPHICS, &fence, value);
    }
}

pub(super) fn side(host: &Host, mode: Mode) -> Side {
    static SAID: Mutex<Option<&'static str>> = Mutex::new(None);
    if !asked() || REFUSED.load(Relaxed) {
        return Side::Graphics;
    }
    let scheduled = crate::platform::hags().is_some_and(|hags| hags.enabled);
    let why = closed(mode == Mode::Auto, scheduled, crate::host::swap_chain_queue().is_some())
        .or_else(|| queue(host, Side::Compute).is_none().then_some(NO_COMPUTE_QUEUE));
    if std::mem::replace(&mut *held(&SAID), why) != why
        && let Some(why) = why
    {
        tracing::info!("DLSS 5 neural rendering: its model stays on the graphics queue: {why} ({SWITCH})");
    }
    if why.is_some() { Side::Graphics } else { Side::Compute }
}

pub(super) fn queue(host: &Host, side: Side) -> Option<&'static OwnQueue> {
    match side {
        Side::Graphics => None,
        Side::Compute => own_compute(host, Priority::Normal),
    }
}

pub(super) fn refused(side: Side, why: &str) -> bool {
    if side == Side::Graphics {
        return false;
    }
    if !REFUSED.swap(true, Relaxed) {
        tracing::warn!(
            "DLSS 5 neural rendering: no longer on a compute queue: {why}; its model is loaded again for the graphics queue ({SWITCH})"
        );
    }
    true
}

pub(super) fn card_ms() -> Option<f32> {
    Some(f32::from_bits(MEAN_MS.load(Relaxed))).filter(|&ms| ms > 0.0)
}

fn took(ms: f32) {
    let mean = card_ms().map_or(ms, |mean| mean + (ms - mean) / 16.0);
    MEAN_MS.store(mean.to_bits(), Relaxed);
    crate::host::frame_time::recent::neural(ms);
}

pub(super) struct Own {
    lane: Lane,
    taken: Option<Taken>,
    written: u64,
    after: Option<Mark>,
}

impl Default for Own {
    fn default() -> Own {
        Own { lane: Lane::new("DLSS 5 neural rendering", Origin::Neural), taken: None, written: 0, after: None }
    }
}

struct Taken {
    size: [u32; 2],
    format: DXGI_FORMAT,
    texture: ID3D12Resource,
    _memory: features::Held,
}

impl State {
    pub(super) fn taken(&mut self, host: &Host, shown: &HostTexture, size: [u32; 2]) -> Result<ID3D12Resource, String> {
        let format = unsafe { shown.texture.GetDesc() }.Format;
        if let Some(taken) = self.beside.taken.as_ref().filter(|taken| taken.size == size && taken.format == format) {
            return Ok(taken.texture.clone());
        }
        self.leave_taken();
        let texture = texture(host, size, format, D3D12_RESOURCE_FLAG_NONE, PROXY_REST)?;
        let _memory = features::Held::new(CardFeature::Neural, passes::surface_bytes(size));
        self.beside.taken = Some(Taken { size, format, texture: texture.clone(), _memory });
        Ok(texture)
    }

    pub(super) fn leave_taken(&mut self) {
        if let Some(taken) = self.beside.taken.take() {
            self.retire(Box::new(taken));
        }
    }

    pub(super) fn graphics_after_compute(&self, host: &Host) {
        if self.beside.written != 0 {
            host.queue_after(GRAPHICS, &self.fence, self.beside.written);
        }
    }

    pub(super) fn comes_after(&mut self) -> Option<Mark> {
        self.beside.after.take()
    }

    pub(super) fn run_beside(
        &mut self,
        host: &Host,
        queue: &OwnQueue,
        (shown, taken): (&HostTexture, &ID3D12Resource),
        inputs: &NrInputs,
        record: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> bool {
        let copied = self.run_as(host, Origin::Copies, |list| {
            let (read, unread) = bracket(shown, ACCESS_COPY_SOURCE);
            record_textures(list, &read);
            unsafe {
                list.ResourceBarrier(&[transition(taken, PROXY_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
                list.CopyResource(taken, &shown.texture);
                list.ResourceBarrier(&[transition(taken, D3D12_RESOURCE_STATE_COPY_DEST, PROXY_REST)]);
            }
            record_textures(list, &unread);
        });
        if !copied {
            return false;
        }
        static TURNS: Turns = Turns::of(SWITCH);
        let (before, then) = (self.sent, self.sent + 1);
        let reader = held(&READ_BY).clone();
        let after: Vec<_> = std::iter::once((&self.fence, before)).chain(reader.iter().map(|(fence, value)| (fence, *value))).collect();
        match self.beside.lane.run(host, queue, &after, (&self.fence, then), record) {
            Ok(ms) => ms.into_iter().for_each(|ms| took(ms as f32)),
            Err(error) => {
                tracing::warn!(%error, "DLSS 5 neural rendering: a list did not run on the compute queue");
                return false;
            }
        }
        (self.sent, self.beside.written) = (then, then);
        inputs.read_beside(&self.fence, then);
        if TURNS.on() {
            self.beside.after = Some((self.fence.clone(), then));
        } else {
            self.graphics_after_compute(host);
        }
        true
    }
}

#[cfg(test)]
pub(crate) fn serves(host: &Host, size: [u32; 2]) -> bool {
    let Choices { mode, scale, passes, tuning, .. } = choices();
    let (side, work) = (side(host, mode), work_size(size, scale));
    let made = Made { size, work, scale, preset: tuning.preset, structure: tuning.local_structure, side };
    let state = held(&STATE);
    state.as_ref().and_then(|state| state.live.as_ref()).is_some_and(|live| live.made == made && live.passes() == passes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compute_queue_is_taken_only_when_asked_for_and_where_it_can_serve() {
        assert!([None, Some(""), Some("0"), Some("on"), Some("2")].into_iter().all(|value| !asked_by(value)));
        assert!(asked_by(Some(" 1 ")));
        assert_eq!(closed(false, true, true), None);
        assert_eq!(closed(true, true, true), Some(BY_THE_CARDS_TIME));
        assert_eq!(closed(false, false, true), Some(NOT_SCHEDULED));
        assert_eq!(closed(false, true, false), Some(NO_WINDOW_QUEUE));
    }
}
