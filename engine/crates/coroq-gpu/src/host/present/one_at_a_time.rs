// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::behind::{self, Behind};
use super::{room, stuck};
use crate::diag::present_way;

const SWITCH: &str = "COROQ_PICTURES_APART";
const LASTS: Duration = Duration::from_secs(2);
const GOES_ON_AGAIN: Duration = Duration::from_millis(250);
const FIRST_AT_MOST: Duration = Duration::from_millis(500);
const NEXT_AT_MOST: Duration = Duration::from_millis(50);
const TOLD_MOST: u32 = 8;

static LINE: Mutex<Line> = Mutex::new(Line::new());

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    Never,
    AtFirst,
    Always,
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| asked_by(std::env::var(SWITCH).ok().as_deref()))
}

fn asked_by(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Never,
        Some(value) if value.eq_ignore_ascii_case("always") => Asked::Always,
        _ => Asked::AtFirst,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Why {
    Starts,
    GoesOnAgain,
    PanelClosed,
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Why::Starts => "frame generation starts",
            Why::GoesOnAgain => "frame generation goes on again",
            Why::PanelClosed => "F9 closed",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Waits {
    Not,
    ForAllBefore(Why),
    ForTheLast,
}

struct When {
    generated: Option<Instant>,
    panel: bool,
    until: Option<Instant>,
}

impl When {
    const fn new() -> When {
        When { generated: None, panel: false, until: None }
    }

    fn next(&mut self, asked: Asked, generating: bool, panel: bool, now: Instant) -> Waits {
        let goes_on = self.generated.is_some_and(|last| now.duration_since(last) < GOES_ON_AGAIN);
        let closed = std::mem::replace(&mut self.panel, panel) && !panel;
        let why = match self.generated {
            None if generating => Some(Why::Starts),
            Some(_) if generating && !goes_on => Some(Why::GoesOnAgain),
            _ => (closed && goes_on).then_some(Why::PanelClosed),
        };
        if generating {
            self.generated = Some(now);
        }
        if let Some(why) = why {
            self.until = Some(now + LASTS);
            return Waits::ForAllBefore(why);
        }
        let open = asked == Asked::Always || self.until.is_some_and(|until| now < until);
        if open { Waits::ForTheLast } else { Waits::Not }
    }
}

pub(super) struct Works {
    queues: Vec<(ID3D12CommandQueue, ID3D12Fence)>,
    marked: u64,
    event: HANDLE,
}

unsafe impl Send for Works {}

impl Works {
    pub(super) fn of(device: &ID3D12Device, queues: &[&ID3D12CommandQueue]) -> windows::core::Result<Works> {
        let fenced = |queue: &&ID3D12CommandQueue| {
            unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map(|fence| ((*queue).clone(), fence))
        };
        let queues = queues.iter().map(fenced).collect::<windows::core::Result<_>>()?;
        Ok(Works { queues, marked: 0, event: unsafe { CreateEventW(None, false, false, None) }? })
    }

    fn of_the_host() -> windows::core::Result<Works> {
        let host = crate::host::made().ok_or_else(windows::core::Error::empty)?;
        let own = crate::host::swap_chain_queue().map(|own| &own.queue);
        let queues: Vec<_> = std::iter::once(host.graphics().0).chain(own).collect();
        Works::of(&host.device, &queues)
    }

    pub(super) fn mark(&mut self) -> windows::core::Result<()> {
        self.marked += 1;
        self.queues.iter().try_for_each(|(queue, fence)| unsafe { queue.Signal(fence, self.marked) })
    }

    pub(super) fn finish_within(&self, most: Duration) -> bool {
        let until = Instant::now() + most;
        self.queues.iter().all(|(_, fence)| self.reaches(fence, until))
    }

    fn reaches(&self, fence: &ID3D12Fence, until: Instant) -> bool {
        loop {
            if unsafe { fence.GetCompletedValue() } >= self.marked {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || unsafe { fence.SetEventOnCompletion(self.marked, self.event) }.is_err() {
                return false;
            }
            unsafe { WaitForSingleObject(self.event, left.as_millis() as u32 + 1) };
        }
    }
}

impl Drop for Works {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.event) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Held {
    pictures: u32,
    unfinished: u32,
    waited: Duration,
    longest: Duration,
}

impl Held {
    const NONE: Held = Held { pictures: 0, unfinished: 0, waited: Duration::ZERO, longest: Duration::ZERO };

    fn note(&mut self, waited: Duration, finished: bool) {
        self.pictures += 1;
        self.unfinished += u32::from(!finished);
        self.waited += waited;
        self.longest = self.longest.max(waited);
    }
}

struct Line {
    when: When,
    works: Option<Works>,
    held: Held,
    told: u32,
}

impl Line {
    const fn new() -> Line {
        Line { when: When::new(), works: None, held: Held::NONE, told: 0 }
    }

    fn before(&mut self, asked: Asked, generating: bool) -> windows::core::Result<bool> {
        let waits = self.when.next(asked, generating, crate::overlay::corner_shown(), Instant::now());
        if waits != Waits::ForTheLast {
            self.tell();
        }
        let most = match waits {
            Waits::Not => return Ok(false),
            Waits::ForAllBefore(why) => {
                self.says_why(asked, why);
                FIRST_AT_MOST
            }
            Waits::ForTheLast => NEXT_AT_MOST,
        };
        let works = match &mut self.works {
            Some(works) => works,
            none => none.insert(Works::of_the_host()?),
        };
        if most == FIRST_AT_MOST {
            works.mark()?;
        }
        let from = Instant::now();
        let finished = works.finish_within(most);
        self.held.note(from.elapsed(), finished);
        Ok(true)
    }

    fn after(&mut self) {
        if self.works.as_mut().is_some_and(|works| works.mark().is_err()) {
            self.works = None;
        }
    }

    fn says_why(&mut self, asked: Asked, why: Why) {
        self.told += 1;
        if self.told <= TOLD_MOST {
            let who = present_way::told();
            tracing::info!("{}", how(&who, asked, why));
        }
    }

    fn tell(&mut self) {
        let held = std::mem::replace(&mut self.held, Held::NONE);
        if held.pictures > 0 && self.told <= TOLD_MOST {
            tracing::info!("{}", said(held));
        }
    }
}

fn how(who: &str, asked: Asked, why: Why) -> String {
    let long = match asked {
        Asked::Always => "every image is".to_owned(),
        _ => format!("for {} s an image is", LASTS.as_secs()),
    };
    format!(
        "another program draws on our images: {who}; {}: {long} presented once the graphics card has finished the one before \
         ({SWITCH}: 0 off, always for every image)",
        why.words()
    )
}

fn said(held: Held) -> String {
    let millis = |of: Duration| of.as_secs_f64() * 1000.0;
    format!(
        "another program draws on our images: {} presented one at a time, after {:.1} ms of waits for the graphics card in \
         all, {:.1} ms at the longest; {} presented before it had finished",
        held.pictures,
        millis(held.waited),
        millis(held.longest),
        held.unfinished
    )
}

fn line() -> MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(|e| e.into_inner())
}

#[must_use]
pub(crate) struct Presented {
    held: bool,
    image: Option<u64>,
    behind: Option<&'static Behind>,
}

pub(crate) fn before(generating: bool, drawn: Option<(&ID3D12Fence, u64)>) -> Presented {
    let held = holds(generating);
    let behind = (stuck::on() || room::on()).then(behind::made).flatten();
    Presented { held, image: stuck::presents(drawn), behind }
}

fn holds(generating: bool) -> bool {
    let asked = asked();
    if asked == Asked::Never || asked == Asked::AtFirst && !present_way::taken() {
        return false;
    }
    let mut line = line();
    line.before(asked, generating).unwrap_or_else(|e| {
        static SAID: Once = Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = %e, "another program draws on our images: they are not presented one at a time");
        });
        line.works = None;
        false
    })
}

impl Presented {
    pub(crate) fn waits_too(&self) {
        if let Some(image) = self.image {
            stuck::waits_too(image);
        }
    }
}

impl Drop for Presented {
    fn drop(&mut self) {
        let mark = self.behind.and_then(Behind::mark);
        if let Some((behind, mark)) = self.behind.zip(mark) {
            room::presented(behind, mark);
        }
        if let Some(image) = self.image {
            stuck::presented(image, mark);
        }
        if self.held {
            line().after();
        }
    }
}

#[cfg(test)]
mod tests;
