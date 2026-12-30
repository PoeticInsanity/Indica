// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_gpu::overlay::menu::{KEY_COLUMNS, KEY_DONE, KEY_ERASE, KEY_SPACE};

use super::super::{State, lang, locale};
use super::model::{self, Item};
use super::{CLEAR, CONFIRM, DOWN, LEFT, RIGHT, UP, Zone, placement};

pub(super) const KEYS: [&str; 35] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z", "\u{c9}", "\u{c8}", "\u{c0}", "\u{c7}", "'", "-", KEY_SPACE,
    KEY_ERASE, KEY_DONE,
];
const LONGEST: usize = 40;

#[derive(Default)]
pub(in crate::settings) struct Search {
    pub query: String,
    pub rows: Vec<Item>,
    pub keyboard: Option<usize>,
    pub pad: bool,
}

pub(super) fn open(s: &mut State, pad: bool) {
    match s.menu.search.as_mut() {
        Some(search) => {
            search.keyboard = (pad && search.keyboard.is_none()).then_some(0);
            search.pad = pad;
        }
        None => {
            s.menu.search = Some(Search { keyboard: pad.then_some(0), pad, ..Search::default() });
            super::turn(s);
        }
    }
    s.menu.list = None;
    s.menu.question = None;
    s.menu.zone = Zone::Page;
}

pub(super) fn leave(s: &mut State) {
    if s.menu.search.take().is_some() {
        super::turn(s);
        s.menu.zone = Zone::Page;
    }
}

fn changed(s: &mut State, change: impl FnOnce(&mut String)) {
    let Some(search) = s.menu.search.as_mut() else { return };
    let before = search.query.clone();
    change(&mut search.query);
    if search.query == before {
        return;
    }
    let rows = find(s, &s.menu.search.as_ref().map_or_else(String::new, |search| search.query.clone()));
    if let Some(search) = s.menu.search.as_mut() {
        search.rows = rows;
    }
    s.menu.focus = None;
    s.menu.scroll = 0.;
}

fn put(query: &mut String, c: char) {
    if query.chars().count() < LONGEST && !(c == ' ' && query.is_empty()) {
        query.push(c);
    }
}

pub(super) fn type_keys(s: &mut State, fresh: &[u8], shift: bool) -> bool {
    if s.menu.search.is_none() {
        return false;
    }
    let mut taken = false;
    for &vk in fresh {
        if vk == 0x08 {
            changed(s, |query| {
                query.pop();
            });
            taken = true;
        } else if let Some(c) = typed(vk, shift) {
            changed(s, |query| put(query, c));
            taken = true;
        }
    }
    if let Some(search) = s.menu.search.as_mut().filter(|_| taken) {
        search.pad = false;
        search.keyboard = None;
    }
    taken
}

pub(super) fn press(s: &mut State, k: usize) {
    let Some(&key) = KEYS.get(k) else { return };
    if let Some(search) = s.menu.search.as_mut() {
        search.keyboard = Some(k);
    }
    match key {
        KEY_DONE => {
            if let Some(search) = s.menu.search.as_mut() {
                search.keyboard = None;
            }
        }
        KEY_ERASE => changed(s, |query| {
            query.pop();
        }),
        key => changed(s, |query| key.chars().flat_map(char::to_lowercase).for_each(|c| put(query, c))),
    }
}

pub(super) fn keyboard(s: &mut State, act: u32) -> bool {
    let Some(at) = s.menu.search.as_ref().and_then(|search| search.keyboard) else { return false };
    if act & CONFIRM != 0 {
        press(s, at);
        return true;
    }
    if act & CLEAR != 0 {
        changed(s, |query| {
            query.pop();
        });
        return true;
    }
    if act & (UP | DOWN | LEFT | RIGHT) == 0 {
        return false;
    }
    let to = moved(at, act);
    if let Some(search) = s.menu.search.as_mut() {
        search.keyboard = Some(to);
    }
    true
}

fn moved(at: usize, act: u32) -> usize {
    let (row, column) = (at / KEY_COLUMNS, at % KEY_COLUMNS);
    let rows = KEYS.len().div_ceil(KEY_COLUMNS);
    let (row, column) = if act & UP != 0 {
        (row.checked_sub(1).unwrap_or(rows - 1), column)
    } else if act & DOWN != 0 {
        ((row + 1) % rows, column)
    } else if act & LEFT != 0 {
        (row, column.checked_sub(1).unwrap_or(KEY_COLUMNS - 1))
    } else {
        (row, (column + 1) % KEY_COLUMNS)
    };
    (row * KEY_COLUMNS + column).min(KEYS.len() - 1)
}

pub(super) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => out.push('a'),
            'ç' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            'ё' => out.push('е'),
            c if c.is_alphanumeric() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

pub(super) fn matches(query: &str, texts: &[String]) -> bool {
    let query = fold(query);
    let mut words = query.split_whitespace().peekable();
    if words.peek().is_none() {
        return false;
    }
    let texts: Vec<String> = texts.iter().map(|t| fold(t)).collect();
    words.all(|word| texts.iter().any(|text| text.split_whitespace().any(|w| w.starts_with(word))))
}

pub(super) fn texts(s: &State, item: Item) -> (Vec<String>, Vec<String>) {
    let (mut labels, mut others) = (Vec::new(), Vec::new());
    let player = lang::current();
    let spoken: &[lang::Lang] = if player == lang::Lang::En { &[player] } else { &[player, lang::Lang::En] };
    for &spoken in spoken {
        lang::speaking(spoken, || {
            let (label, keys) = model::asked(|| {
                let label = model::label(s, item);
                others.push(model::help(s, item));
                label
            });
            labels.push(label);
            others.push(placement::path(s, item));
            let own = match item {
                Item::Setting(i) => Some(s.opts[i].def.key.to_owned()),
                Item::Together(at) => Some(placement::table().together[usize::from(at)].name.to_owned()),
                _ => None,
            };
            for key in own.into_iter().chain(keys) {
                let words = locale::get(spoken, &format!("search.{key}")).filter(|words| !words.is_empty());
                others.extend(words.map(str::to_owned));
            }
        });
    }
    (labels, others)
}

pub(super) fn find(s: &State, query: &str) -> Vec<Item> {
    if fold(query).split_whitespace().next().is_none() {
        return Vec::new();
    }
    let (mut first, mut then, mut hidden) = (Vec::new(), Vec::new(), Vec::new());
    for item in placement::all(s).filter(|&item| shown(s, item)) {
        let (labels, others) = texts(s, item);
        let named = matches(query, &labels);
        if !named && !matches(query, &[labels, others].concat()) {
            continue;
        }
        let place = if !model::visible(s, item) {
            &mut hidden
        } else if named {
            &mut first
        } else {
            &mut then
        };
        place.push(item);
    }
    [first, then, hidden].concat()
}

pub(super) fn shown(s: &State, item: Item) -> bool {
    model::visible(s, item) || model::hidden_by(s, item).is_some()
}

pub(super) fn typed(vk: u8, shift: bool) -> Option<char> {
    #[cfg(all(windows, not(test)))]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MAPVK_VK_TO_VSC, MapVirtualKeyExW, ToUnicodeEx};
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let window = coroq_gpu::presentation::window::game_window().unwrap_or(std::ptr::null_mut());
        unsafe {
            let thread = if window.is_null() { 0 } else { GetWindowThreadProcessId(window, std::ptr::null_mut()) };
            let layout = GetKeyboardLayout(thread);
            let mut state = [0u8; 256];
            if shift {
                state[0x10] = 0x80;
                state[0xA0] = 0x80;
            }
            let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, layout);
            let mut out = [0u16; 4];
            let n = ToUnicodeEx(u32::from(vk), scan, state.as_ptr(), out.as_mut_ptr(), out.len() as i32, 4, layout);
            if n == 1 {
                return char::from_u32(u32::from(out[0])).filter(|c| !c.is_control());
            }
            if n != 0 {
                return None;
            }
        }
    }
    let c = match vk {
        b'A'..=b'Z' => char::from(if shift { vk } else { vk.to_ascii_lowercase() }),
        b'0'..=b'9' => char::from(vk),
        0x60..=0x69 => char::from(b'0' + (vk - 0x60)),
        0x20 => ' ',
        0xBD | 0x6D => '-',
        0xDE => '\'',
        _ => return None,
    };
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_asked_starts_a_word_of_the_row() {
        let texts = ["Ombres douces".to_owned(), "\u{c9}clairage".to_owned()];
        assert!(matches("omb", &texts));
        assert!(matches("ombre eclair", &texts));
        assert!(!matches("mbres", &texts));
        assert!(!matches("  ", &texts));
    }

    #[test]
    fn the_keyboard_on_screen_wraps_at_its_edges() {
        assert_eq!(moved(0, LEFT), KEY_COLUMNS - 1);
        assert_eq!(moved(KEY_COLUMNS - 1, RIGHT), 0);
        assert_eq!(moved(3, UP), KEYS.len() - KEY_COLUMNS + 3);
        assert_eq!(moved(KEYS.len() - 1, DOWN), KEY_COLUMNS - 1);
    }

    #[test]
    fn a_query_does_not_start_with_a_space_nor_run_on() {
        let mut query = String::new();
        put(&mut query, ' ');
        assert!(query.is_empty());
        (0..60).for_each(|_| put(&mut query, 'a'));
        assert_eq!(query.len(), LONGEST);
    }
}
