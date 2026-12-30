// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port adding the finish-recording zone (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

mod stage_times;

use std::cell::Cell;

use self::stage_times::OpenZones;
pub use self::stage_times::{StageTotals, log_stage_times, stage_totals};
use crate::{Location, Zone};

macro_rules! zone_table {
    (
        $(#[$attr:meta])*
        pub enum $kind:ident {
            $( $(#[$doc:meta])* $variant:ident = $name:literal; )+
        }
    ) => {
        $(#[$attr])*
        #[derive(Clone, Copy)]
        pub enum $kind {
            $( $(#[$doc])* $variant, )+
        }

        impl $kind {
            pub const NAMES: &'static [&'static str] = &[$( $name ),+];

            fn site(self) -> &'static Location {
                match self {
                    $( $kind::$variant => crate::location!($name), )+
                }
            }
        }
    };
}

zone_table! {
    pub enum SubmitZone {
        Lock = "submit: the submission lock";
        Plan = "submit: plan_card_order";
        Blocked = "submit: late_blocked";
        Sweep = "submit: sweep";
        Begin = "submit: make_waiting";
        AskOnce = "submit: the write-watch asking";
        Steps = "submit: steps (copies, refreshes, fills)";
        Preludes = "submit: preludes";
        Flush = "submit: flushes";
        Snapshots = "submit: snapshots";
        PiecesSend = "submit: pieces_send";
        TextureSend = "submit: texture_send";
        LevelLook = "submit: waiting texture levels looked at";
        LevelCopies = "submit: new texture levels sent";
        LevelSlots = "submit: new texture levels shown";
        TextureReads = "submit: textures read";
        TextureUploads = "submit: the title's textures copied";
        WrittenSlots = "submit: texture slots the title wrote";
        HeldSlots = "submit: held texture slots shown";
        EndedSlots = "submit: slots of textures let go";
        SmallSend = "submit: small_send";
        FedHeap = "submit: heap announcements sent";
        CardBefore = "submit: card_before";
        FinishRecording = "submit: finish pending command lists";
        Recordings = "submit: lists still being recorded";
        Execute = "submit: execute and signal";
        After = "submit: after the send";
        Sync = "submit: waited-for submission";
        Queue = "the title's ExecuteCommandLists";
        Join = "execute_late: join the line";
        Most = "execute_late: the wait under 256 lists";
        Land = "land: lists reset";
        Release = "release_held";
        Present = "the title's present";
        Signal = "the title's queue Signal";
        Wait = "the title's queue Wait";
        FrameWait = "frame event wait";
    }
}

zone_table! {
    pub enum RecordZone {
        TableLists = "record: table lists";
    }
}

zone_table! {
    pub enum Kind {
        Landings = "wait: landings or the card";
        HeapPass = "wait: the heap pass";
        Lock = "wait: the submission lock";
        ShownTextures = "wait: the textures shown";
        Host = "host call";
    }
}

#[must_use]
pub struct RecordGuard {
    zone: RecordZone,
    started: Option<u64>,
    _traced: Zone,
}

#[must_use]
pub struct InnerGuard {
    timed: Option<(Kind, u64)>,
    _traced: Zone,
}

#[must_use]
pub struct ZoneGuard {
    place: Zone,
    set_aside: Option<Zone>,
    timed: Option<OpenZones>,
}

thread_local! {
    static STAGE: Cell<Option<Zone>> = const { Cell::new(None) };
}

#[inline]
pub fn enter_zone(place: SubmitZone) -> ZoneGuard {
    let timed = stage_times::enter_place(place);
    if !crate::ON {
        return ZoneGuard::untraced(timed);
    }
    let zone = zone_if_connected(|| place.site());
    ZoneGuard {
        place: zone,
        set_aside: swap_stage(None),
        timed,
    }
}

#[inline]
pub fn open_submission_zone() -> ZoneGuard {
    let timed = stage_times::enter_submission();
    if !crate::ON {
        return ZoneGuard::untraced(timed);
    }
    let zone = zone_if_connected(submission_site);
    let lock = zone_if_connected(|| SubmitZone::Lock.site());
    ZoneGuard {
        place: zone,
        set_aside: swap_stage(Some(lock)),
        timed,
    }
}

#[inline]
pub fn to(place: SubmitZone) {
    stage_times::to(place);
    if !crate::ON {
        return;
    }
    let _ = STAGE.try_with(|stage| {
        stage.set(None);
        stage.set(Some(zone_if_connected(|| place.site())));
    });
}

#[inline]
pub fn record(zone: RecordZone) -> RecordGuard {
    RecordGuard {
        zone,
        started: stage_times::record_start(),
        _traced: if crate::ON {
            zone_if_connected(|| zone.site())
        } else {
            Zone::off()
        },
    }
}

impl Drop for RecordGuard {
    #[inline]
    fn drop(&mut self) {
        if let Some(started) = self.started {
            stage_times::record_end(self.zone, started);
        }
    }
}

#[inline]
pub fn enter_inner_zone(kind: Kind) -> InnerGuard {
    InnerGuard {
        timed: stage_times::inner_start().map(|started| (kind, started)),
        _traced: zone_if_connected(|| kind.site()),
    }
}

impl Drop for InnerGuard {
    #[inline]
    fn drop(&mut self) {
        if let Some((kind, started)) = self.timed {
            stage_times::inner_end(kind, started);
        }
    }
}

#[inline]
pub fn time_engine_call<R>(call: impl FnOnce() -> R) -> R {
    Kind::Host.around(call)
}

impl Kind {
    #[inline]
    fn around<R>(self, work: impl FnOnce() -> R) -> R {
        let _inner = enter_inner_zone(self);
        work()
    }
}

impl ZoneGuard {
    fn untraced(timed: Option<OpenZones>) -> ZoneGuard {
        ZoneGuard {
            place: Zone::off(),
            set_aside: None,
            timed,
        }
    }
}

impl Drop for ZoneGuard {
    #[inline]
    fn drop(&mut self) {
        if let Some(set_aside) = self.timed {
            stage_times::leave(set_aside);
        }
        if !crate::ON {
            return;
        }
        let set_aside = self.set_aside.take();
        let _ = STAGE.try_with(|stage| {
            stage.set(None);
            self.place = Zone::off();
            stage.set(set_aside);
        });
    }
}

fn submission_site() -> &'static Location {
    crate::location!("submission")
}

#[inline]
fn zone_if_connected(site: impl FnOnce() -> &'static Location) -> Zone {
    if crate::connected() {
        Zone::at(site())
    } else {
        Zone::off()
    }
}

fn swap_stage(next: Option<Zone>) -> Option<Zone> {
    STAGE.try_with(|stage| stage.replace(next)).unwrap_or(None)
}
