// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::frame_time::Origin;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Role {
    #[default]
    Other,
    Job,
    Noted,
    Recording,
    Submitting,
    Relay,
    CardCalls,
    Render,
    Update,
}

impl Role {
    const ALL: [Role; 9] = [
        Role::Other,
        Role::Job,
        Role::Noted,
        Role::Recording,
        Role::Submitting,
        Role::Relay,
        Role::CardCalls,
        Role::Render,
        Role::Update,
    ];

    pub(super) fn read(value: u8) -> Role {
        Role::ALL.get(usize::from(value)).copied().unwrap_or_default()
    }

    pub(super) fn said(self) -> &'static str {
        match self {
            Role::Other => "another thread",
            Role::Job => "a job thread",
            Role::Noted => "a thread of noted lists",
            Role::Recording => "a recording thread",
            Role::Submitting => "the submitting thread",
            Role::Relay => "the relay",
            Role::CardCalls => "the thread of the card's calls",
            Role::Render => "the render thread",
            Role::Update => "the update thread",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Rest,
    Held,
    Update,
    Built,
    Join,
    BeforeWave,
    Wave,
    AfterWave,
    Phase,
    Submission,
    Present,
    CardCalls,
    Landing,
    Pace,
    Evened,
    Sleep,
    NoPage,
    Card,
    ToCard,
    CardGap,
    WakeUp,
    NoCause,
    Full,
    Turn,
    Lock,
    HeapPass,
    Noted,
}

impl Kind {
    pub(super) fn role(self) -> Role {
        match self {
            Kind::Held | Kind::Update | Kind::Built | Kind::Join => Role::Update,
            Kind::BeforeWave | Kind::Wave | Kind::AfterWave => Role::Render,
            Kind::Phase => Role::Recording,
            Kind::Noted => Role::Noted,
            Kind::Submission | Kind::Present | Kind::Pace | Kind::Evened => Role::Submitting,
            Kind::CardCalls => Role::CardCalls,
            Kind::Landing => Role::Relay,
            _ => Role::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name {
    pub(super) kind: Kind,
    pub(super) part: u8,
    pub(super) id: u16,
}

impl Name {
    pub const fn of(kind: Kind) -> Name {
        Name { kind, part: 0, id: 0 }
    }

    pub const fn phase(id: u32, part: u8) -> Name {
        Name { kind: Kind::Phase, part, id: id as u16 }
    }

    pub(super) fn noted(of: Option<Name>) -> Name {
        Name { kind: Kind::Noted, ..of.unwrap_or_default() }
    }

    pub(super) const fn by(kind: Kind, role: Role) -> Name {
        Name { kind, part: 0, id: role as u16 }
    }

    pub(super) const fn card(origin: Origin, queue: usize) -> Name {
        Name { kind: Kind::Card, part: queue as u8, id: origin as u16 }
    }

    fn phase_said(self, phases: &[(u32, &str)]) -> String {
        let name = phases.iter().find(|(id, _)| *id == u32::from(self.id)).map_or("", |(_, name)| *name);
        let part = match self.part {
            0 => String::new(),
            n => format!(" part {n}"),
        };
        format!("phase {}{part}{}{name}", self.id, if name.is_empty() { "" } else { " " })
    }

    pub(super) fn said(self, phases: &[(u32, &str)]) -> String {
        let role = Role::read(self.id as u8).said();
        match self.kind {
            Kind::Rest => format!("{role}, the rest"),
            Kind::Held => "what holds the update back".to_owned(),
            Kind::Update => "the update".to_owned(),
            Kind::Built => "the update's end to its hand-over".to_owned(),
            Kind::Join => "the update's joins".to_owned(),
            Kind::BeforeWave => "the render thread before the wave".to_owned(),
            Kind::Wave => "the render thread closing the wave".to_owned(),
            Kind::AfterWave => "the render thread after the wave".to_owned(),
            Kind::Phase => self.phase_said(phases),
            Kind::Submission => "submissions".to_owned(),
            Kind::Present => "the present".to_owned(),
            Kind::CardCalls => "the card's calls".to_owned(),
            Kind::Landing => "landings".to_owned(),
            Kind::Pace => "the title's pace".to_owned(),
            Kind::Evened => "the even pacing's hold".to_owned(),
            Kind::Sleep => format!("a sleep of {role}"),
            Kind::NoPage => format!("{role} asleep until a page of constants is given back"),
            Kind::Card => format!("the card, {}", Origin::ALL.get(usize::from(self.id)).map_or("other", |o| o.name())),
            Kind::ToCard => "from a send to the card's start".to_owned(),
            Kind::CardGap => "the card between two sends".to_owned(),
            Kind::WakeUp => format!("waking {role}"),
            Kind::NoCause => format!("{role} waiting, cause not seen"),
            Kind::Full => "a send with too many lists in the air".to_owned(),
            Kind::Turn => "a send behind another thread's".to_owned(),
            Kind::Lock => format!("{role} waiting for a lock"),
            Kind::HeapPass => "the heap pass".to_owned(),
            Kind::Noted if self.id == 0 => "noted calls of no phase".to_owned(),
            Kind::Noted => format!("noted calls of {}", self.phase_said(phases)),
        }
    }
}
