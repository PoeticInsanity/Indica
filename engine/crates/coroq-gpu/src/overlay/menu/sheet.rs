// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Timing {
    #[default]
    None,
    Live,
    Pause,
    Launch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tab {
    pub label: String,
    pub waits: Timing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Tab,
    Restart,
    Quit,
    Answer(bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foot {
    pub rate: String,
    pub quit: String,
    pub restart: Option<String>,
    pub question: Option<[String; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Preset,
    Heading { first: bool },
    Row,
    Noted,
    Fold { open: bool },
    Found,
    Achievement { trophy: bool },
    Banner,
    Filter,
}

pub const GAP: f32 = 4.;

impl Kind {
    pub const fn height(self) -> f32 {
        match self {
            Kind::Preset => 80.,
            Kind::Heading { first: true } => 24.,
            Kind::Heading { first: false } => 40.,
            Kind::Row | Kind::Fold { .. } | Kind::Filter => 44.,
            Kind::Noted => 64.,
            Kind::Found => 52.,
            Kind::Achievement { .. } => 140.,
            Kind::Banner => 76.,
        }
    }

    pub(super) const fn middle(self) -> f32 {
        match self {
            Kind::Noted => Kind::Row.height() / 2.,
            _ => self.height() / 2.,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    None,
    Info { text: String, figures: bool },
    Switch { on: Option<bool>, word: String },
    Segments { names: Vec<String>, picked: Option<usize>, lists: bool },
    Stepper { value: String, figures: bool, less: bool, more: bool, gauge: Option<(usize, usize)> },
    Slider { value: String, figures: bool, at: usize, last: usize },
    List { value: String, figures: bool },
    Keys { keys: Vec<String>, at: Option<usize>, waiting: bool },
    Action { word: String },
    Preset { name: String, note: String, lines: Vec<String>, buttons: Vec<Button> },
    Progress { value: String, status: String, line: String, at: u8, of: u8, trophy: bool, unlocked: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    #[default]
    Quiet,
    Main,
    Danger,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Button {
    pub word: String,
    pub key: String,
    pub weight: Weight,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flag {
    pub word: String,
    pub strong: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub at: usize,
    pub key: u64,
    pub kind: Kind,
    pub depth: u8,
    pub y: f32,
    pub label: String,
    pub under: String,
    pub flag: Option<Flag>,
    pub waits: Option<(Timing, String)>,
    pub control: Control,
    pub enabled: bool,
    pub focused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Well {
    pub key: u64,
    pub depth: u8,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Passage {
    Text(String),
    When(Timing, String),
    Locked(String),
    Note(String),
    Heading(String),
    Pair { name: String, value: String, picked: bool },
    Since { title: String, line: String, figures: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Help {
    pub title: String,
    pub passages: Vec<Passage>,
}

pub const KEY_SPACE: &str = " ";
pub const KEY_ERASE: &str = "\u{8}";
pub const KEY_DONE: &str = "\n";
pub const KEY_COLUMNS: usize = 7;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub open: bool,
    pub typing: bool,
    pub query: String,
    pub label: String,
    pub key: String,
    pub nothing: String,
    pub keyboard: Option<(Vec<String>, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub waits: Timing,
    pub title: String,
    pub lines: Vec<String>,
    pub key: String,
    pub buttons: Vec<Button>,
    pub focus: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    pub keys: Vec<String>,
    pub word: String,
}

pub const ENTRIES: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub note: String,
    pub line: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    pub row: usize,
    pub entries: Vec<Entry>,
    pub picked: Option<usize>,
    pub focus: usize,
    pub first: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub opening: u32,
    pub view: u32,
    pub tabs: Vec<Tab>,
    pub page: usize,
    pub over: Option<Hit>,
    pub pressed: bool,
    pub rail: Option<Spot>,
    pub foot: Foot,
    pub title: String,
    pub readout: String,
    pub rows: Vec<Row>,
    pub wells: Vec<Well>,
    pub length: f32,
    pub scroll: f32,
    pub help: Help,
    pub search: Search,
    pub bar: Option<Bar>,
    pub hints: Vec<Hint>,
    pub list: Option<List>,
    pub see_game: bool,
    pub sets_panel: bool,
    pub strip_high: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Outside,
    Card,
    Close,
    Field,
    Key(usize),
    Tab(usize),
    Restart,
    Quit,
    Answer(bool),
    Row(usize),
    Less(usize),
    More(usize),
    Choice(usize, usize),
    Value(usize),
    Track(usize, f32),
    Button(usize, usize),
    Scroll(f32),
    Entry(usize),
    Bar,
    BarButton(usize),
}

pub const fn view_height(bar: bool) -> f32 {
    if bar { LIST_OVER_BAR - LIST_TOP } else { LIST_END - LIST_TOP }
}

pub(super) const LIST_TOP: f32 = 84.;
pub(super) const LIST_END: f32 = 744.;
pub(super) const LIST_OVER_BAR: f32 = 668.;

#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn achievement_and_banner_rows_have_room_for_their_content() {
        assert_eq!(Kind::Achievement { trophy: false }.height(), 140.);
        assert_eq!(Kind::Achievement { trophy: true }.height(), 140.);
        assert_eq!(Kind::Banner.height(), 76.);
        assert_eq!(Kind::Achievement { trophy: true }.middle(), 70.);
        assert_eq!(Kind::Filter.height(), 44.);
        assert_eq!(Kind::Filter.middle(), 22.);
    }
}
