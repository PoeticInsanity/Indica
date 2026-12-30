use std::collections::HashSet;
use std::fmt;

use super::{
    DEFINE_SPRITE, END, LENGTH_FOLLOWS, PLACE_OBJECT, PLACE_OBJECT_2, PLACE_OBJECT_3, SHOW_FRAME,
    SYMBOL_CLASS, UiMovie, le16, tags_in,
};

const DO_ABC: u16 = 82;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Still {
    AnyForm,
    DeclaredFrame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlayered {
    NoAvm2,
    NoClip,
    ControllerTaken,
    NoStillClip(usize),
    ShapeMissing(u16),
    NoFreeId,
    Unreadable,
}

impl fmt::Display for Unlayered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAvm2 => f.write_str("the movie runs no ActionScript 3"),
            Self::NoClip => f.write_str("no clip was asked for"),
            Self::ControllerTaken => {
                f.write_str("the movie already defines the controller's class")
            }
            Self::NoStillClip(asked) => write!(
                f,
                "none of the {asked} clips is one still frame of static placements"
            ),
            Self::ShapeMissing(id) => write!(f, "character {id} is not one shape of every drawing"),
            Self::NoFreeId => f.write_str("no character id is left free"),
            Self::Unreadable => f.write_str("a tag cannot be read or written"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Selector<'a> {
    pub class: &'a str,
    pub abc: &'a [u8],
}

#[derive(Clone, Copy)]
pub enum Skin<'s, 'a> {
    Movie(&'s UiMovie<'a>),
    Choice(Selector<'s>, [&'s Skin<'s, 'a>; 3]),
}

impl<'s> Skin<'s, '_> {
    fn classes(&self, into: &mut Vec<&'s str>) {
        if let Skin::Choice(selector, choices) = self {
            into.push(selector.class);
            choices.iter().for_each(|skin| skin.classes(into));
        }
    }
}

struct CharacterIds {
    used: Vec<bool>,
    next: u16,
}

impl CharacterIds {
    fn new(bytes: &[u8]) -> Self {
        let mut used = vec![false; 1 << 16];
        for pair in bytes.windows(2) {
            used[usize::from(u16::from_le_bytes([pair[0], pair[1]]))] = true;
        }
        Self {
            used,
            next: u16::MAX - 1,
        }
    }

    fn take(&mut self) -> Result<u16, Unlayered> {
        while self.next != 0 {
            let id = self.next;
            self.next -= 1;
            if !self.used[usize::from(id)] {
                return Ok(id);
            }
        }
        Err(Unlayered::NoFreeId)
    }
}

fn tag(out: &mut Vec<u8>, code: u16, body: &[u8]) -> Result<(), Unlayered> {
    out.extend(((code << 6) | LENGTH_FOLLOWS).to_le_bytes());
    out.extend(
        u32::try_from(body.len())
            .map_err(|_| Unlayered::Unreadable)?
            .to_le_bytes(),
    );
    out.extend(body);
    Ok(())
}

fn sprite(out: &mut Vec<u8>, id: u16, controls: &[u8]) -> Result<(), Unlayered> {
    let mut body = id.to_le_bytes().to_vec();
    body.extend(1u16.to_le_bytes());
    body.extend(controls);
    body.extend((SHOW_FRAME << 6).to_le_bytes());
    body.extend(0u16.to_le_bytes());
    tag(out, DEFINE_SPRITE, &body)
}

fn place(controls: &mut Vec<u8>, id: u16, depth: u16) -> Result<(), Unlayered> {
    let mut body = vec![6];
    body.extend(depth.to_le_bytes());
    body.extend(id.to_le_bytes());
    body.push(0);
    tag(controls, PLACE_OBJECT_2, &body)
}

struct Placement<'a> {
    code: u16,
    body: &'a [u8],
    id_at: usize,
}

fn still(body: &[u8], rule: Still) -> Option<Vec<Placement<'_>>> {
    let frames = le16(body, 2).ok()?;
    let tags = tags_in(body, 4, body.len()).ok()?;
    let [rest @ .., end] = tags.as_slice() else {
        return None;
    };
    if end.code != END || !end.body.is_empty() || end.body.end != body.len() {
        return None;
    }
    let shown = rest
        .last()
        .is_some_and(|last| last.code == SHOW_FRAME && last.body.is_empty());
    let places = if shown { &rest[..rest.len() - 1] } else { rest };
    let declared = match rule {
        Still::AnyForm => frames <= 1,
        Still::DeclaredFrame => frames == 1 && shown,
    };
    if !declared || places.is_empty() {
        return None;
    }
    places
        .iter()
        .map(|p| {
            let data = &body[p.body.clone()];
            let at = match p.code {
                PLACE_OBJECT => 0,
                PLACE_OBJECT_2 if data.first()? & !0x0c == 2 => 3,
                PLACE_OBJECT_3 if data.first()? & !0x0c == 2 && data.get(1) == Some(&0) => 4,
                _ => return None,
            };
            le16(data, at).ok()?;
            Some(Placement {
                code: p.code,
                body: data,
                id_at: at,
            })
        })
        .collect()
}

fn drawing(
    out: &mut Vec<u8>,
    placements: &[Placement<'_>],
    skin: &UiMovie<'_>,
    ids: &mut CharacterIds,
    original: bool,
) -> Result<u16, Unlayered> {
    let mut controls = Vec::new();
    for p in placements {
        let mut body = p.body.to_vec();
        let id = le16(&body, p.id_at).map_err(|_| Unlayered::Unreadable)?;
        if !original {
            let Some([index]) = skin.shapes.get(&id).map(Vec::as_slice) else {
                return Err(Unlayered::ShapeMissing(id));
            };
            let shape = &skin.tags[*index];
            let mut definition = skin.bytes[shape.body.clone()].to_vec();
            let fresh = ids.take()?.to_le_bytes();
            definition
                .get_mut(..2)
                .ok_or(Unlayered::Unreadable)?
                .copy_from_slice(&fresh);
            tag(out, shape.code, &definition)?;
            body[p.id_at..p.id_at + 2].copy_from_slice(&fresh);
        }
        tag(&mut controls, p.code, &body)?;
    }
    let id = ids.take()?;
    sprite(out, id, &controls)?;
    Ok(id)
}

struct Listeners<'s>(Vec<(&'s str, u16)>);

impl<'s> Listeners<'s> {
    fn of(&mut self, selector: Selector<'s>, out: &mut Vec<u8>, ids: &mut CharacterIds) -> Result<u16, Unlayered> {
        if let Some(&(_, id)) = self.0.iter().find(|(class, _)| *class == selector.class) {
            return Ok(id);
        }
        let id = ids.take()?;
        let mut script = vec![1, 0, 0, 0, 0];
        script.extend(selector.abc);
        tag(out, DO_ABC, &script)?;
        sprite(out, id, &[])?;
        let mut symbol = 1u16.to_le_bytes().to_vec();
        symbol.extend(id.to_le_bytes());
        symbol.extend(selector.class.as_bytes());
        symbol.push(0);
        tag(out, SYMBOL_CLASS, &symbol)?;
        self.0.push((selector.class, id));
        Ok(id)
    }
}

fn group(out: &mut Vec<u8>, pictures: [u16; 3], listener: u16, ids: &mut CharacterIds) -> Result<u16, Unlayered> {
    let mut layers = Vec::new();
    for (depth, id) in (1..).zip(pictures) {
        place(&mut layers, id, depth)?;
    }
    place(&mut layers, listener, 4)?;
    let id = ids.take()?;
    sprite(out, id, &layers)?;
    Ok(id)
}

struct Icon<'p, 'b, 's> {
    placements: &'p [Placement<'b>],
    drawn: Vec<(Vec<&'s [u8]>, u16)>,
}

impl<'s> Icon<'_, '_, 's> {
    fn look(&self, skin: &'s UiMovie<'_>) -> Result<Vec<&'s [u8]>, Unlayered> {
        self.placements
            .iter()
            .map(|p| {
                let id = le16(p.body, p.id_at).map_err(|_| Unlayered::Unreadable)?;
                let Some([index]) = skin.shapes.get(&id).map(Vec::as_slice) else {
                    return Err(Unlayered::ShapeMissing(id));
                };
                Ok(&skin.bytes[skin.tags[*index].body.clone()])
            })
            .collect()
    }

    fn picture(
        &mut self,
        skin: &'s Skin<'s, '_>,
        out: &mut Vec<u8>,
        ids: &mut CharacterIds,
        listeners: &mut Listeners<'s>,
    ) -> Result<u16, Unlayered> {
        match skin {
            Skin::Movie(movie) => {
                let look = self.look(movie)?;
                if let Some(&(_, id)) = self.drawn.iter().find(|(drawn, _)| *drawn == look) {
                    return Ok(id);
                }
                let id = drawing(out, self.placements, movie, ids, false)?;
                self.drawn.push((look, id));
                Ok(id)
            }
            Skin::Choice(selector, choices) => {
                let mut pictures = [0; 3];
                for (picture, skin) in pictures.iter_mut().zip(choices) {
                    *picture = self.picture(skin, out, ids, listeners)?;
                }
                if pictures[1..].iter().all(|&id| id == pictures[0]) {
                    return Ok(pictures[0]);
                }
                let listener = listeners.of(*selector, out, ids)?;
                group(out, pictures, listener, ids)
            }
        }
    }
}

impl UiMovie<'_> {
    pub fn with_layers<'s>(
        &self,
        clips: &[u16],
        keyboard: &'s Skin<'s, '_>,
        pad: &UiMovie<'_>,
        selector: Selector<'s>,
        rule: Still,
    ) -> Result<(Vec<u8>, usize), Unlayered> {
        const FILE_ATTRIBUTES: u16 = 69;
        let avm2 = self.bodies(FILE_ATTRIBUTES).next().map_or_else(
            || self.tags.iter().any(|t| t.code == DO_ABC),
            |flags| flags.first().is_some_and(|f| f & 8 != 0),
        );
        if !avm2 {
            return Err(Unlayered::NoAvm2);
        }
        if clips.is_empty() {
            return Err(Unlayered::NoClip);
        }
        let names = self.class_names().map_err(|_| Unlayered::Unreadable)?;
        let mut classes = vec![selector.class];
        keyboard.classes(&mut classes);
        if names.iter().any(|(_, name)| classes.iter().any(|class| *name == class.as_bytes())) {
            return Err(Unlayered::ControllerTaken);
        }
        let mut eligible: HashSet<_> = clips.iter().copied().collect();
        let mut ids = CharacterIds::new(self.bytes);
        let mut listeners = Listeners(Vec::new());
        let mut count = 0;
        let mut out = self.bytes[..self.first_tag].to_vec();
        for entry in &self.tags {
            let body = &self.bytes[entry.body.clone()];
            let clip = if entry.code == DEFINE_SPRITE {
                Some(le16(body, 0).map_err(|_| Unlayered::Unreadable)?)
            } else {
                None
            };
            let Some((id, placements)) = clip
                .filter(|id| eligible.remove(id))
                .and_then(|id| Some((id, still(body, rule)?)))
            else {
                out.extend(&self.bytes[entry.at..entry.body.end]);
                continue;
            };
            let listener = listeners.of(selector, &mut out, &mut ids)?;
            let own = drawing(&mut out, &placements, self, &mut ids, true)?;
            let keys = Icon { placements: &placements, drawn: Vec::new() }.picture(keyboard, &mut out, &mut ids, &mut listeners)?;
            let pad = drawing(&mut out, &placements, pad, &mut ids, false)?;
            let layers = group(&mut out, [own, keys, pad], listener, &mut ids)?;
            let mut content = Vec::new();
            place(&mut content, layers, 1)?;
            sprite(&mut out, id, &content)?;
            count += 1;
        }
        if count == 0 {
            return Err(Unlayered::NoStillClip(clips.len()));
        }
        let last = self.tags.last().ok_or(Unlayered::Unreadable)?;
        out.extend(&self.bytes[last.body.end..]);
        let length = u32::try_from(out.len()).map_err(|_| Unlayered::Unreadable)?;
        out[4..8].copy_from_slice(&length.to_le_bytes());
        Ok((out, count))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Act, Loop, NewShape, Step, Twips};
    use super::*;

    const ICONS: [u16; 2] = [11, 12];
    const SHAPES: [u16; 2] = [1, 2];
    const LIVE: Selector<'_> = Selector { class: "live", abc: &[1, 2, 3] };
    const PLACES: Selector<'_> = Selector { class: "places", abc: &[4, 5, 6] };

    fn shape(id: u16, red: u8) -> NewShape {
        let at = |x, y| Twips { x, y };
        let square = Loop { from: at(0, 0), steps: [at(20, 0), at(20, 20), at(0, 20), at(0, 0)].map(Step::Line).to_vec() };
        NewShape::solid(id, [red, 0, 0, 0xFF], &[square]).unwrap()
    }

    fn movie(reds: [u8; 2]) -> Vec<u8> {
        let mut out = b"GFX\x08\0\0\0\0\0\0\x18\x01\0".to_vec();
        tag(&mut out, 69, &[8, 0, 0, 0]).unwrap();
        for (id, red) in SHAPES.into_iter().zip(reds) {
            out.extend(shape(id, red).tag_bytes());
        }
        for (icon, id) in ICONS.into_iter().zip(SHAPES) {
            let mut content = Vec::new();
            place(&mut content, id, 1).unwrap();
            sprite(&mut out, icon, &content).unwrap();
        }
        out.extend((SHOW_FRAME << 6).to_le_bytes());
        out.extend([0, 0]);
        let len = out.len() as u32;
        out[4..8].copy_from_slice(&len.to_le_bytes());
        out
    }

    fn layered(foot: [u8; 2], wheel: [u8; 2], menu: [u8; 2]) -> Vec<u8> {
        let bytes = [[0, 0], foot, wheel, menu, [9, 9]].map(movie);
        let [own, foot, wheel, menu, pad] = bytes.each_ref().map(|bytes| UiMovie::open(bytes).unwrap());
        let [foot, wheel, menu] = [Skin::Movie(&foot), Skin::Movie(&wheel), Skin::Movie(&menu)];
        let keys = Skin::Choice(PLACES, [&foot, &wheel, &menu]);
        let (out, icons) = own.with_layers(&ICONS, &keys, &pad, LIVE, Still::DeclaredFrame).unwrap();
        assert_eq!(icons, 2);
        out
    }

    fn put(movie: &UiMovie<'_>, clip: u16) -> Vec<u16> {
        let clips = movie.clips().unwrap();
        let Some(clip) = clips.iter().find(|c| c.id == clip) else { return Vec::new() };
        clip.placed.iter().map(|p| if let Act::Put(id) = p.act { id } else { panic!("{p:?}") }).collect()
    }

    fn red(movie: &UiMovie<'_>, picture: u16) -> u8 {
        let [shape] = put(movie, picture)[..] else { panic!("one shape in {picture}") };
        movie.shape(shape).unwrap().colour.unwrap()[0]
    }

    fn keys_of(movie: &UiMovie<'_>, icon: u16) -> u16 {
        let [layers] = put(movie, icon)[..] else { panic!("one group in {icon}") };
        put(movie, layers)[1]
    }

    #[test]
    fn an_icon_whose_key_changes_with_the_place_holds_each_of_them() {
        let bytes = layered([1, 5], [2, 5], [1, 5]);
        let movie = UiMovie::open(&bytes).unwrap();
        let names = movie.class_names().unwrap();
        let class = |name: &[u8]| names.iter().find(|(_, class)| *class == name).unwrap().0;
        let choice = put(&movie, keys_of(&movie, ICONS[0]));
        assert_eq!(choice.len(), 4);
        assert_eq!([0, 1, 2].map(|i| red(&movie, choice[i])), [1, 2, 1]);
        assert_eq!((choice[0], choice[3]), (choice[2], class(b"places")));
        assert_eq!(red(&movie, keys_of(&movie, ICONS[1])), 5);
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn the_same_keys_everywhere_make_the_movie_of_one_set_of_keys() {
        let same = [3, 5];
        let [own, keys, pad] = [[0, 0], same, [9, 9]].map(movie);
        let [own, keys, pad] = [&own, &keys, &pad].map(|bytes| UiMovie::open(bytes).unwrap());
        let one = own.with_layers(&ICONS, &Skin::Movie(&keys), &pad, LIVE, Still::DeclaredFrame).unwrap().0;
        assert_eq!(layered(same, same, same), one);
        assert_eq!(UiMovie::open(&one).unwrap().class_names().unwrap().len(), 1);
    }
}
