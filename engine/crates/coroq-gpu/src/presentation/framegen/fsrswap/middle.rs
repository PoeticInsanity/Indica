// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::Guides;
use crate::presentation::framegen::runtime_middle::Left;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_FSR_MIDDLE";

pub(super) struct GoesOn {
    pub(super) handed: dlssfg::Handed,
    pub(super) given: Given,
}

pub(super) type Middle = runtime_middle::Middle<GoesOn>;

#[cfg(test)]
pub(crate) static REFUSES_ONE_FOR_TEST: AtomicBool = AtomicBool::new(false);

pub(crate) fn may_take_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| runtime_middle::only_if_on(std::env::var(SWITCH).ok().as_deref()))
}

pub(crate) fn goes_with_the_middle() -> bool {
    let takes = middle_image::Takes { dlss: false, fsr: may_take_the_middle(), xess: false };
    taken() && middle_image::generated_too().goes_with(dlssfg::Generator::Fsr, true, takes)
}

pub(crate) fn serves_the_middle() -> bool {
    goes_with_the_middle()
        && crate::host::middle::shown()
        && dlssfg::requested()
        && dlssfg::fsr_asked()
        && middle_image::room_beside_a_generator()
}

pub(crate) fn follows_the_middle() -> bool {
    serves_the_middle() && held(&ROUTE).as_ref().is_some_and(|r| r.on && !r.middle.rests(Instant::now()))
}

pub(crate) fn generated_with_the_middle() -> u32 {
    u32::from(follows_the_middle())
}

pub(crate) fn takes_the_middle() -> bool {
    taken() && held(&ROUTE).as_ref().is_some_and(|r| r.middle.follows())
}

pub(crate) fn hands_over_the_middle(list: &ID3D12GraphicsCommandList, buffers: [u32; 2], guides: &Guides) -> bool {
    let _zone = coroq_telemetry::zone!("frame generation: hand the image in the middle to AMD's swap chain");
    let mut route = held(&ROUTE);
    let Some(r) = route.as_mut() else { return false };
    let taken = r.hands_over_the_middle(list, buffers, guides);
    r.middle.went(taken.is_ok());
    drop(route);
    runtime_middle::counts(taken);
    taken.is_ok()
}

impl Route {
    fn hands_over_the_middle(&mut self, list: &ID3D12GraphicsCommandList, buffers: [u32; 2], guides: &Guides) -> Result<(), Left> {
        let GoesOn { handed, given } = self.middle.takes().filter(|goes_on| goes_on.given.buffers == buffers).ok_or(Left::NotFollowed)?;
        if !self.on || !dlssfg::fsr_asked() || crate::presentation::framegen::title_menu_paused() {
            return Err(Left::Paused);
        }
        #[cfg(test)]
        if REFUSES_ONE_FOR_TEST.swap(false, Relaxed) {
            return Err(Left::Refused);
        }
        let frame = dlssfg::handed_again(handed, guides)?;
        self.gives(list, &frame, &given, false).map_err(|why| {
            self.refuses(&why);
            Left::Refused
        })?;
        GENERATES.store(true, Relaxed);
        let kept: Option<Arc<dyn Any + Send + Sync>> = self.held.pop_back();
        self.held.push_back(Arc::new((kept, frame.keep, given.hudless)));
        Ok(())
    }
}

pub(super) fn line() {
    if let Some(told) = runtime_middle::line(SWITCH) {
        tracing::info!("FSR frame generation on AMD's swap chain, the image in the middle: the last 5 s: {told}");
    }
}
