// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sony {
    DualShock4,
    DualSense,
}

pub const EDGE: u16 = 0x0DF2;

pub const FIRMWARE_REPORT: u8 = 0x20;

pub const IMPROVED_FROM: u16 = 0x0224;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Haptics {
    #[default]
    Classic,
    Improved,
    Audio,
}

pub fn firmware(report: &[u8]) -> Option<u16> {
    if report.first() != Some(&FIRMWARE_REPORT) {
        return None;
    }
    let version = report.get(44..46)?;
    Some(u16::from_le_bytes([version[0], version[1]]))
}

pub fn emulation(product: u16, firmware: Option<u16>) -> Haptics {
    if product == EDGE || firmware.is_some_and(|version| version >= IMPROVED_FROM) { Haptics::Improved } else { Haptics::Classic }
}

pub const ZONES: usize = 10;

pub const FORCE_MAX: u8 = 8;

pub const PAD_BLUE: [u8; 3] = [0x00, 0x00, 0x40];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pull {
    #[default]
    Free,
    Resist {
        from: u8,
        force: u8,
    },
    Catch {
        start: u8,
        end: u8,
        force: u8,
    },
    Buzz {
        from: u8,
        amplitude: u8,
        hz: u8,
    },
    ResistZones([u8; ZONES]),
    Ramp {
        start: u8,
        end: u8,
        start_force: u8,
        end_force: u8,
    },
    BuzzZones {
        hz: u8,
        amplitudes: [u8; ZONES],
    },
    Rumble {
        amplitude: u8,
        hz: u8,
    },
}

impl Pull {
    fn vibrates(self) -> bool {
        matches!(self, Pull::Buzz { .. } | Pull::BuzzZones { .. } | Pull::Rumble { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Trigger(Side, Pull),
    RumbleEnd(Side),
    Light(Option<[u8; 3]>),
    Motors,
    Unknown,
}

const TARGET_LEFT_TRIGGER: u32 = 2;
const TARGET_RIGHT_TRIGGER: u32 = 3;
const TARGET_LIGHT: u32 = 4;

pub const KIND_RUMBLE: u8 = 6;

pub fn ask(kind: u8, target: u32, values: &[u8]) -> Ask {
    let at = |i: usize| values.get(i).copied();
    let zones = |from: usize| -> Option<[u8; ZONES]> { values.get(from..from + ZONES)?.try_into().ok() };
    let side = match target {
        0 | 1 => return if matches!(kind, 0 | 2 | 10) { Ask::Motors } else { Ask::Unknown },
        TARGET_LEFT_TRIGGER => Side::Left,
        TARGET_RIGHT_TRIGGER => Side::Right,
        TARGET_LIGHT => {
            return match kind {
                1 => match (at(0), at(1), at(2)) {
                    (Some(r), Some(g), Some(b)) => Ask::Light(Some([r, g, b])),
                    _ => Ask::Unknown,
                },
                2 => Ask::Light(None),
                _ => Ask::Unknown,
            };
        }
        _ => return Ask::Unknown,
    };
    if kind == KIND_RUMBLE {
        let Some(level) = values.get(..4).and_then(|b| <[u8; 4]>::try_from(b).ok()) else {
            return Ask::Unknown;
        };
        return rumble(f32::from_le_bytes(level)).map_or(Ask::RumbleEnd(side), |pull| Ask::Trigger(side, pull));
    }
    let pull = match kind {
        2 => Some(Pull::Free),
        3 => at(0).zip(at(1)).map(|(from, force)| Pull::Resist { from, force }),
        4 => match (at(0), at(1), at(2)) {
            (Some(start), Some(end), Some(force)) => Some(Pull::Catch { start, end, force }),
            _ => None,
        },
        5 => match (at(0), at(1), at(2)) {
            (Some(from), Some(amplitude), Some(hz)) => Some(Pull::Buzz { from, amplitude, hz }),
            _ => None,
        },
        7 => zones(0).map(Pull::ResistZones),
        8 => match (at(0), at(1), at(2), at(3)) {
            (Some(start), Some(end), Some(start_force), Some(end_force)) => Some(Pull::Ramp { start, end, start_force, end_force }),
            _ => None,
        },
        9 => at(0).zip(zones(1)).map(|(hz, amplitudes)| Pull::BuzzZones { hz, amplitudes }),
        _ => None,
    };
    pull.map_or(Ask::Unknown, |pull| Ask::Trigger(side, pull))
}

pub fn rumble(level: f32) -> Option<Pull> {
    if level.is_nan() || level <= 0.0 {
        return None;
    }
    let amplitude = (level.min(1.0) * f32::from(FORCE_MAX)).round() as u8;
    if amplitude == 0 {
        return None;
    }
    let hz = 28 + (u16::from(amplitude - 1) * 52 / u16::from(FORCE_MAX - 1)) as u8;
    Some(Pull::Rumble { amplitude, hz })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub left: Pull,
    pub right: Pull,
    pub left_rumble: Pull,
    pub right_rumble: Pull,
    pub light: Option<[u8; 3]>,
    pub light_driven: bool,
}

impl Asked {
    pub const NONE: Asked =
        Asked { left: Pull::Free, right: Pull::Free, left_rumble: Pull::Free, right_rumble: Pull::Free, light: None, light_driven: false };

    pub fn take(&mut self, ask: Ask) -> bool {
        let before = *self;
        match ask {
            Ask::Trigger(side, pull @ Pull::Rumble { .. }) => *self.rumble_of(side) = pull,
            Ask::Trigger(Side::Left, pull) => self.left = pull,
            Ask::Trigger(Side::Right, pull) => self.right = pull,
            Ask::RumbleEnd(side) => *self.rumble_of(side) = Pull::Free,
            Ask::Light(colour) => {
                self.light = colour;
                self.light_driven = true;
            }
            Ask::Motors | Ask::Unknown => {}
        }
        *self != before
    }

    fn rumble_of(&mut self, side: Side) -> &mut Pull {
        if side == Side::Left { &mut self.left_rumble } else { &mut self.right_rumble }
    }

    pub fn played(&self) -> (Pull, Pull) {
        let one = |effect: Pull, rumble: Pull| if trigger_bytes(effect, 100) == FREE { rumble } else { effect };
        (one(self.left, self.left_rumble), one(self.right, self.right_rumble))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub triggers: bool,
    pub vibration: bool,
    pub percent: u8,
    pub light: bool,
    pub rest: Option<[u8; 3]>,
    pub brightness: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { triggers: true, vibration: true, percent: 100, light: true, rest: None, brightness: 100 }
    }
}

impl Choice {
    pub fn bytes(&self, pull: Pull) -> [u8; 11] {
        if self.vibration || !pull.vibrates() { trigger_bytes(pull, self.percent) } else { FREE }
    }

    fn at_rest(&self) -> Option<[u8; 3]> {
        self.rest.or((self.brightness < 100).then_some(PAD_BLUE))
    }

    pub fn lit(&self, colour: [u8; 3]) -> [u8; 3] {
        let percent = u16::from(self.brightness.min(100));
        colour.map(|side| ((u16::from(side) * percent + 50) / 100) as u8)
    }

    pub fn dim(&self) -> u8 {
        match self.brightness {
            _ if !self.light => 0,
            0..=37 => 2,
            38..=62 => 1,
            _ => 0,
        }
    }
}

pub fn scaled(force: u8, percent: u8) -> u8 {
    if force == 0 || percent == 0 {
        return 0;
    }
    let force = u16::from(force.min(FORCE_MAX));
    let share = u16::from(percent.min(100));
    ((force * share + 50) / 100).clamp(1, u16::from(FORCE_MAX)) as u8
}

pub const FREE: [u8; 11] = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn by_zone(mode: u8, forces: &[u8; ZONES]) -> [u8; 11] {
    let mut marked = 0u16;
    let mut packed = 0u32;
    for (zone, &force) in forces.iter().enumerate() {
        if force == 0 {
            continue;
        }
        marked |= 1 << zone;
        packed |= u32::from(force.min(FORCE_MAX) - 1) << (3 * zone);
    }
    if marked == 0 {
        return FREE;
    }
    let mut bytes = [0u8; 11];
    bytes[0] = mode;
    bytes[1..3].copy_from_slice(&marked.to_le_bytes());
    bytes[3..7].copy_from_slice(&packed.to_le_bytes());
    bytes
}

fn from_zone(from: u8, force: u8) -> [u8; ZONES] {
    let mut forces = [0u8; ZONES];
    if usize::from(from) < ZONES {
        forces[usize::from(from)..].fill(force);
    }
    forces
}

pub fn trigger_bytes(pull: Pull, percent: u8) -> [u8; 11] {
    let s = |force: u8| scaled(force, percent);
    match pull {
        Pull::Free => FREE,
        Pull::Resist { from, force } => by_zone(0x21, &from_zone(from, s(force))),
        Pull::ResistZones(forces) => by_zone(0x21, &forces.map(s)),
        Pull::Ramp { start, end, start_force, end_force } => {
            let end = end.min(ZONES as u8 - 1);
            if end <= start {
                return FREE;
            }
            let mut forces = [0u8; ZONES];
            let span = i32::from(end - start);
            for (zone, force) in forces.iter_mut().enumerate().skip(usize::from(start)) {
                let step = (zone as i32 - i32::from(start)).min(span);
                let along = i32::from(start_force) * span + (i32::from(end_force) - i32::from(start_force)) * step;
                *force = s(((along + span / 2) / span).clamp(0, i32::from(FORCE_MAX)) as u8);
            }
            by_zone(0x21, &forces)
        }
        Pull::Catch { start, end, force } => {
            let force = s(force);
            if force == 0 || !(2..=7).contains(&start) || end <= start || end > 8 {
                return FREE;
            }
            let mut bytes = [0u8; 11];
            bytes[0] = 0x25;
            bytes[1..3].copy_from_slice(&((1u16 << start) | (1u16 << end)).to_le_bytes());
            bytes[3] = force - 1;
            bytes
        }
        Pull::Buzz { from, amplitude, hz } => buzz(&from_zone(from, s(amplitude)), hz),
        Pull::BuzzZones { hz, amplitudes } => buzz(&amplitudes.map(s), hz),
        Pull::Rumble { amplitude, hz } => buzz(&from_zone(0, s(amplitude)), hz),
    }
}

fn buzz(amplitudes: &[u8; ZONES], hz: u8) -> [u8; 11] {
    if hz == 0 {
        return FREE;
    }
    let mut bytes = by_zone(0x26, amplitudes);
    if bytes[0] == 0x26 {
        bytes[9] = hz;
    }
    bytes
}

const SPEAKER_ONLY: u8 = 0x30;
const SPEAKER_BOOST: u8 = 0x02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    Taken { volume: u8 },
    GivenBack,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub low: u8,
    pub high: u8,
    pub left: Option<[u8; 11]>,
    pub right: Option<[u8; 11]>,
    pub light: Option<[u8; 3]>,
    pub light_setup: bool,
    pub player: Option<u8>,
    pub dim: Option<u8>,
    pub haptics: Haptics,
    pub speaker: Option<Speaker>,
}

const BLUETOOTH: usize = 78;
const CRC_AT: usize = 74;

pub fn report(pad: Sony, bluetooth: bool, sequence: u8, length: usize, out: &Out) -> Vec<u8> {
    let shortest = match (pad, bluetooth) {
        (_, true) => BLUETOOTH,
        (Sony::DualSense, false) => 48,
        (Sony::DualShock4, false) => 32,
    };
    let mut r = vec![0u8; shortest];
    let at = match (pad, bluetooth) {
        (Sony::DualSense, false) => {
            r[0] = 0x02;
            1
        }
        (Sony::DualSense, true) => {
            r[0] = 0x31;
            r[1] = (sequence & 0x0F) << 4;
            r[2] = 0x10;
            3
        }
        (Sony::DualShock4, false) => {
            r[0] = 0x05;
            1
        }
        (Sony::DualShock4, true) => {
            r[0] = 0x11;
            r[1] = 0xC0;
            3
        }
    };
    match pad {
        Sony::DualSense => {
            match out.haptics {
                Haptics::Classic => r[at] = 0x03,
                Haptics::Improved => {
                    r[at] = 0x02;
                    r[at + 38] |= 0x04;
                }
                Haptics::Audio => {}
            }
            if out.haptics != Haptics::Audio {
                r[at + 2] = out.high;
                r[at + 3] = out.low;
            }
            if let Some(bytes) = out.right {
                r[at] |= 0x04;
                r[at + 10..at + 21].copy_from_slice(&bytes);
            }
            if let Some(bytes) = out.left {
                r[at] |= 0x08;
                r[at + 21..at + 32].copy_from_slice(&bytes);
            }
            if let Some(colour) = out.light {
                r[at + 1] |= 0x04;
                r[at + 44..at + 47].copy_from_slice(&colour);
            }
            if let Some(player) = out.player {
                r[at + 1] |= 0x10;
                r[at + 43] = player;
            }
            if out.light_setup {
                r[at + 38] |= 0x02;
                r[at + 41] = 0x02;
            }
            if let Some(dim) = out.dim {
                r[at + 38] |= 0x01;
                r[at + 42] = dim;
            }
            match out.speaker {
                Some(Speaker::Taken { volume }) => {
                    r[at] |= 0xA0;
                    r[at + 1] |= 0x80;
                    r[at + 5] = volume;
                    r[at + 7] = SPEAKER_ONLY;
                    r[at + 37] = SPEAKER_BOOST;
                }
                Some(Speaker::GivenBack) => r[at] |= 0x80,
                None => {}
            }
        }
        Sony::DualShock4 => {
            r[at] = 0x01;
            r[at + 3] = out.high;
            r[at + 4] = out.low;
            if let Some(colour) = out.light {
                r[at] |= 0x02;
                r[at + 5..at + 8].copy_from_slice(&colour);
            }
        }
    }
    if bluetooth {
        seal(&mut r, CRC_AT);
    }
    if length > r.len() {
        r.resize(length, 0);
    }
    r
}

const BLOCK_FRAMES: usize = 32;
pub const SAMPLE_BLOCKS: usize = 2;
pub const SAMPLE_FRAMES: usize = BLOCK_FRAMES * SAMPLE_BLOCKS;
pub const SAMPLES_REPORT: usize = 142;
const SAMPLES_AT: usize = 10;
const SAMPLES_CRC_AT: usize = SAMPLES_REPORT - 4;
const PAD_BUFFER: u8 = 48;

const _: () = assert!(SAMPLES_AT + 2 * SAMPLE_FRAMES == SAMPLES_CRC_AT);

pub const SOUND_PACKETS: usize = 2;
pub const SOUND_BYTES: usize = 200;
pub const SPEAKING_REPORT: usize = 547;
const SOUND_AT: usize = 12;
const SOUND_END: usize = SOUND_AT + SOUND_PACKETS * SOUND_BYTES;
const SPEAKING_SAMPLES_AT: usize = SOUND_END + 2;
const SPEAKING_CRC_AT: usize = SPEAKING_REPORT - 4;
const SPEAKING_BUFFER: u8 = 60;

const _: () = assert!(SPEAKING_SAMPLES_AT + 2 * SAMPLE_FRAMES < SPEAKING_CRC_AT);

pub type SpeakerSound = [[u8; SOUND_BYTES]; SOUND_PACKETS];

fn put_samples(r: &mut [u8], frames: &[[i8; 2]; SAMPLE_FRAMES]) {
    for (at, frame) in r.chunks_exact_mut(2).zip(frames) {
        at.copy_from_slice(&frame.map(i8::cast_unsigned));
    }
}

fn seal(r: &mut [u8], at: usize) {
    let crc = crc32(&[&[0xA2], &r[..at]]);
    r[at..at + 4].copy_from_slice(&crc.to_le_bytes());
}

pub fn samples(sequence: u8, block: u8, length: usize, frames: &[[i8; 2]; SAMPLE_FRAMES]) -> Vec<u8> {
    let mut r = vec![0u8; length.max(SAMPLES_REPORT)];
    r[0] = 0x32;
    r[1] = (sequence & 0x0F) << 4;
    r[2..SAMPLES_AT].copy_from_slice(&[0x91, 4, 0x66, PAD_BUFFER, PAD_BUFFER, block, 0xD2, 2 * BLOCK_FRAMES as u8]);
    put_samples(&mut r[SAMPLES_AT..SAMPLES_CRC_AT], frames);
    seal(&mut r, SAMPLES_CRC_AT);
    r
}

pub fn speaking(sequence: u8, block: u8, length: usize, frames: &[[i8; 2]; SAMPLE_FRAMES], sound: &SpeakerSound) -> Vec<u8> {
    let mut r = vec![0u8; length.max(SPEAKING_REPORT)];
    r[0] = 0x39;
    r[1] = (sequence & 0x0F) << 4;
    r[2..SOUND_AT].copy_from_slice(&[0x91, 6, 0x7E, 0x51, 0x1F, 0x62, SPEAKING_BUFFER, block, 0xD5, SOUND_BYTES as u8]);
    r[SOUND_AT..SOUND_END].copy_from_slice(sound.as_flattened());
    r[SOUND_END..SPEAKING_SAMPLES_AT].copy_from_slice(&[0xD2, 2 * BLOCK_FRAMES as u8]);
    put_samples(&mut r[SPEAKING_SAMPLES_AT..SPEAKING_CRC_AT], frames);
    seal(&mut r, SPEAKING_CRC_AT);
    r
}

pub fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for &byte in parts.iter().flat_map(|part| part.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let low = crc & 1;
            crc >>= 1;
            if low != 0 {
                crc ^= 0xEDB8_8320;
            }
        }
    }
    !crc
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub low: u8,
    pub high: u8,
    pub left: Option<[u8; 11]>,
    pub right: Option<[u8; 11]>,
    pub light: Option<[u8; 3]>,
    pub light_set_up: bool,
    pub stars: Option<u8>,
    pub dim: u8,
    pub haptics: Option<Haptics>,
    pub speaker: Option<u8>,
    pub sequence: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    pub motors: (u8, u8),
    pub left: [u8; 11],
    pub right: [u8; 11],
    pub light: Option<[u8; 3]>,
    pub haptics: Haptics,
    pub light_ready: bool,
    pub light_stale: bool,
    pub player: Option<u8>,
    pub stars: Option<u8>,
    pub dim: u8,
    pub speaker: Option<u8>,
    pub speaker_stale: bool,
}

impl Sent {
    pub fn next(&self, hold: &Hold) -> Option<(Out, Sent)> {
        let (low, high) = hold.motors;
        let mut out = Out { low, high, haptics: hold.haptics, ..Out::default() };
        let mut after = Sent { low, high, haptics: Some(hold.haptics), ..*self };
        let mut changed = (low, high) != (self.low, self.high) || self.haptics != Some(hold.haptics);
        if self.left != Some(hold.left) {
            out.left = Some(hold.left);
            after.left = Some(hold.left);
            changed = true;
        }
        if self.right != Some(hold.right) {
            out.right = Some(hold.right);
            after.right = Some(hold.right);
            changed = true;
        }
        match (hold.light, self.light) {
            (Some(_), _) if !self.light_set_up => {
                if hold.light_ready {
                    out.light_setup = true;
                    after.light_set_up = true;
                    changed = true;
                }
            }
            (Some(colour), sent) if sent != Some(colour) || hold.light_stale => {
                out.light = Some(colour);
                out.player = hold.player;
                after.light = Some(colour);
                changed = true;
            }
            (None, Some(_)) => {
                out.light = Some(PAD_BLUE);
                out.player = hold.player.map(|_| 0);
                after.light = None;
                changed = true;
            }
            _ => {}
        }
        match hold.stars.filter(|_| hold.light_ready) {
            Some(stars) if self.stars != Some(stars) || out.light.is_some() || hold.light_stale => {
                out.player = Some(stars);
                after.stars = Some(stars);
                changed = true;
            }
            None if self.stars.is_some() => {
                out.player = Some(hold.player.filter(|_| after.light.is_some()).unwrap_or(0));
                after.stars = None;
                changed = true;
            }
            _ => {}
        }
        if hold.light_ready && (hold.dim != self.dim || hold.dim != 0 && hold.light_stale) {
            out.dim = Some(hold.dim);
            after.dim = hold.dim;
            changed = true;
        }
        out.speaker = match hold.speaker {
            Some(volume) if self.speaker != Some(volume) || hold.speaker_stale => Some(Speaker::Taken { volume }),
            None if self.speaker.is_some() => Some(Speaker::GivenBack),
            _ => None,
        };
        if out.speaker.is_some() {
            after.speaker = hold.speaker;
            changed = true;
        }
        if !changed {
            return None;
        }
        after.sequence = (self.sequence + 1) & 0x0F;
        Some((out, after))
    }
}

pub fn wanted(asked: &Asked, title: bool, levels: (f32, f32), choice: Choice) -> ([u8; 11], [u8; 11], Option<[u8; 3]>) {
    let _ = levels;
    let (left, right) = if !choice.triggers || !title {
        (FREE, FREE)
    } else {
        let (left, right) = asked.played();
        (choice.bytes(left), choice.bytes(right))
    };
    let light = match asked.light.filter(|_| asked.light_driven) {
        _ if !choice.light => None,
        None => choice.at_rest().or(asked.light_driven.then_some(PAD_BLUE)),
        shown => shown,
    };
    (left, right, light)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: usize = 547;

    fn sealed(report: &[u8], at: usize) -> bool {
        report[at..at + 4] == crc32(&[&[0xA2], &report[..at]]).to_le_bytes()
    }

    #[test]
    fn the_crc_is_the_one_the_pad_checks() {
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[&[0xA2], b"1234", b"56789"]), crc32(&[b"\xA2123456789"]));
        assert_eq!(crc32(&[&[0xA2]]), 0xEADA_2D49);
    }

    #[test]
    fn a_samples_report_carries_two_blocks_its_counters_and_its_crc() {
        let frames: [[i8; 2]; SAMPLE_FRAMES] = std::array::from_fn(|i| [i as i8, -(i as i8) - 1]);
        let r = samples(0x1F, 200, LONGEST, &frames);
        assert_eq!(r.len(), LONGEST);
        assert_eq!(r[..SAMPLES_AT], [0x32, 0xF0, 0x91, 4, 0x66, 48, 48, 200, 0xD2, 64]);
        assert_eq!(r[10..14], [0, 0xFF, 1, 0xFE]);
        assert_eq!(r[136..138], [63, 0xC0]);
        assert_eq!(r[138..142], crc32(&[&[0xA2], &r[..138]]).to_le_bytes());
        assert!(r[SAMPLES_REPORT..].iter().all(|&byte| byte == 0), "the rest is the collection's padding");
        assert_eq!(samples(0x1F, 200, 0, &frames), r[..SAMPLES_REPORT]);
        assert_ne!(samples(0, 200, 0, &frames)[138..], r[138..142], "the sequence is under the CRC");
    }

    #[test]
    fn a_speaking_report_carries_the_sound_then_the_two_blocks() {
        let frames: [[i8; 2]; SAMPLE_FRAMES] = std::array::from_fn(|i| [i as i8, -(i as i8) - 1]);
        let sound = [[0x11; SOUND_BYTES], [0x22; SOUND_BYTES]];
        let r = speaking(0x1F, 200, LONGEST, &frames, &sound);
        let mut whole = vec![0x39, 0xF0, 0x91, 6, 0x7E, 0x51, 0x1F, 0x62, 60, 200, 0xD5, 200];
        whole.extend([0x11; 200]);
        whole.extend([0x22; 200]);
        whole.extend([0xD2, 64]);
        whole.extend((0..64u8).flat_map(|i| [i, !i]));
        whole.push(0);
        whole.extend(crc32(&[&[0xA2], &whole]).to_le_bytes());
        assert_eq!((r.len(), &r), (547, &whole));
        assert_eq!(speaking(0x1F, 200, 0, &frames, &sound), whole, "never shorter");
        let longer = speaking(0x1F, 200, 600, &frames, &sound);
        assert!(longer[..547] == whole && longer[547..].iter().all(|&byte| byte == 0));
        assert!(sealed(&speaking(0, 0, 0, &frames, &sound), 543));
    }

    #[test]
    fn the_extremes_of_a_sample_keep_their_sign() {
        let r = samples(0, 0, 0, &[[i8::MIN, i8::MAX]; SAMPLE_FRAMES]);
        assert!(r[SAMPLES_AT..SAMPLES_CRC_AT].chunks_exact(2).all(|frame| frame == [0x80, 0x7F]));
        assert!(sealed(&r, SAMPLES_CRC_AT));
    }

    #[test]
    fn samples_own_the_actuators_and_leave_the_lights_and_triggers_over_both_links() {
        let trigger = trigger_bytes(Pull::Resist { from: 2, force: 6 }, 100);
        let out = Out {
            low: 0xAA,
            high: 0x55,
            left: Some(trigger),
            right: Some(FREE),
            light: Some([1, 2, 3]),
            light_setup: false,
            player: Some(0x04),
            dim: None,
            haptics: Haptics::Audio,
            speaker: None,
        };
        for (bluetooth, at) in [(false, 1), (true, 3)] {
            let r = report(Sony::DualSense, bluetooth, 9, if bluetooth { LONGEST } else { 48 }, &out);
            assert_eq!(r[at] & 0x03, 0, "no emulated vibration while the samples play");
            assert_eq!(r[at + 38] & 0x04, 0, "nor the improved one");
            assert_eq!(r[at + 2..at + 4], [0, 0]);
            assert_eq!(r[at] & 0x0C, 0x0C, "both triggers");
            assert_eq!(r[at + 10..at + 21], FREE);
            assert_eq!(r[at + 21..at + 32], trigger);
            assert_eq!(r[at + 1] & 0x14, 0x14, "the light bar and the player light");
            assert_eq!(r[at + 43], 0x04);
            assert_eq!(r[at + 44..at + 47], [1, 2, 3]);
            if bluetooth {
                assert_eq!(r[..3], [0x31, 0x90, 0x10]);
                assert!(sealed(&r, CRC_AT));
            }
            for (emulation, flags, improved) in [(Haptics::Classic, 0x03, 0), (Haptics::Improved, 0x02, 0x04)] {
                let r = report(Sony::DualSense, bluetooth, 9, 0, &Out { haptics: emulation, ..out });
                assert_eq!((r[at] & 0x03, r[at + 38] & 0x04), (flags, improved));
                assert_eq!(r[at + 2..at + 4], [0x55, 0xAA], "the light motor, then the heavy one");
            }
        }
    }

    struct Pad {
        bluetooth: bool,
        sent: Sent,
    }

    impl Pad {
        fn told(&mut self, hold: &Hold) -> Option<Vec<u8>> {
            let (out, after) = self.sent.next(hold)?;
            let report = report(Sony::DualSense, self.bluetooth, self.sent.sequence, 0, &out);
            self.sent = after;
            Some(report)
        }

        fn whole(&self, sequence: u8, common: &[(usize, u8)]) -> Option<Vec<u8>> {
            let (length, at) = if self.bluetooth { (BLUETOOTH, 3) } else { (48, 1) };
            let mut whole = vec![0u8; length];
            whole[0] = if self.bluetooth { 0x31 } else { 0x02 };
            for &(byte, value) in common {
                whole[at + byte] = value;
            }
            if self.bluetooth {
                whole[1] = sequence << 4;
                whole[2] = 0x10;
                let crc = crc32(&[&[0xA2], &whole[..CRC_AT]]);
                whole[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
            }
            Some(whole)
        }
    }

    #[test]
    fn the_stars_light_the_lamps_with_or_without_the_light_bar() {
        const BLUE: [(usize, u8); 3] = [(44, 0x00), (45, 0x00), (46, 0x40)];
        for bluetooth in [false, true] {
            let mut pad = Pad { bluetooth, sent: Sent::default() };
            let held = |stars, light, light_stale| Hold {
                left: FREE,
                right: FREE,
                light,
                light_ready: true,
                light_stale,
                player: Some(0x04),
                stars,
                ..Hold::default()
            };
            let settling = Hold { light_ready: false, ..held(Some(0x15), None, false) };
            assert_eq!(pad.told(&settling), pad.whole(0, &[(0, 0x0F), (10, 0x05), (21, 0x05)]), "not while the pad's own lights start");
            assert_eq!(pad.told(&settling), None);
            assert_eq!(pad.told(&held(Some(0x15), None, false)), pad.whole(1, &[(0, 0x03), (1, 0x10), (43, 0x15)]));
            assert_eq!(pad.told(&held(Some(0x15), None, false)), None, "nothing new");
            assert_eq!(pad.told(&held(Some(0x15), None, true)), pad.whole(2, &[(0, 0x03), (1, 0x10), (43, 0x15)]), "said again");
            assert_eq!(pad.told(&held(Some(0x00), None, false)), pad.whole(3, &[(0, 0x03), (1, 0x10), (43, 0x00)]));
            assert_eq!(pad.told(&held(None, None, false)), pad.whole(4, &[(0, 0x03), (1, 0x10), (43, 0x00)]), "given back");
            assert_eq!(pad.told(&held(None, None, true)), None, "left alone from then on");

            let red = Some([0xFF, 0x00, 0x00]);
            assert_eq!(pad.told(&held(Some(0x0A), red, false)), pad.whole(5, &[(0, 0x03), (1, 0x10), (38, 0x02), (41, 0x02), (43, 0x0A)]));
            let lit = |lamps| [(0, 0x03), (1, 0x14), (43, lamps), (44, 0xFF)];
            assert_eq!(pad.told(&held(Some(0x0A), red, false)), pad.whole(6, &lit(0x0A)), "the light bar's report keeps the stars");
            assert_eq!(pad.told(&held(Some(0x1B), red, false)), pad.whole(7, &[(0, 0x03), (1, 0x10), (43, 0x1B)]));
            assert_eq!(pad.told(&held(Some(0x1B), red, true)), pad.whole(8, &lit(0x1B)));
            assert_eq!(pad.told(&held(None, red, false)), pad.whole(9, &[(0, 0x03), (1, 0x10), (43, 0x04)]), "the player's lamp is back");
            assert_eq!(pad.told(&held(None, red, true)), pad.whole(10, &lit(0x04)));
            assert_eq!(pad.told(&held(Some(0x1F), None, false)), pad.whole(11, &[&[(0, 0x03), (1, 0x14), (43, 0x1F)][..], &BLUE].concat()));
            assert_eq!(pad.told(&held(None, None, false)), pad.whole(12, &[(0, 0x03), (1, 0x10), (43, 0x00)]));
        }
    }

    #[test]
    fn without_their_vibration_the_triggers_only_resist() {
        let still = Choice { vibration: false, ..Choice::default() };
        let resist = Pull::Resist { from: 3, force: 5 };
        let catch = Pull::Catch { start: 3, end: 6, force: 4 };
        let ramp = Pull::Ramp { start: 1, end: 8, start_force: 2, end_force: 7 };
        for pull in [resist, catch, ramp, Pull::ResistZones([4; ZONES])] {
            assert_ne!(trigger_bytes(pull, 100), FREE, "{pull:?}");
            assert_eq!(still.bytes(pull), trigger_bytes(pull, 100), "{pull:?}");
        }
        let buzz = Pull::Buzz { from: 2, amplitude: 6, hz: 30 };
        let rumble = Pull::Rumble { amplitude: 3, hz: 40 };
        for pull in [buzz, rumble, Pull::BuzzZones { hz: 20, amplitudes: [5; ZONES] }] {
            assert_eq!(Choice::default().bytes(pull), trigger_bytes(pull, 100), "{pull:?}");
            assert_eq!((trigger_bytes(pull, 100)[0], still.bytes(pull)), (0x26, FREE), "{pull:?}");
        }
        let mut asked = Asked::NONE;
        for (side, pull) in [(Side::Left, buzz), (Side::Right, resist), (Side::Right, rumble)] {
            asked.take(Ask::Trigger(side, pull));
        }
        let sent = |choice| {
            let (left, right, _) = wanted(&asked, true, (0.0, 0.0), choice);
            (left, right)
        };
        assert_eq!(sent(still), (FREE, trigger_bytes(resist, 100)));
        assert_eq!(sent(Choice { percent: 50, ..still }), (FREE, trigger_bytes(resist, 50)), "at the strength chosen");
        assert_eq!(sent(Choice::default()), (trigger_bytes(buzz, 100), trigger_bytes(resist, 100)));
    }

    #[test]
    fn the_light_bar_rests_in_the_colour_chosen_and_the_titles_own_come_first() {
        let shown = |asks: &[Ask], choice: Choice| {
            let mut asked = Asked::NONE;
            for &ask in asks {
                asked.take(ask);
            }
            wanted(&asked, true, (0.0, 0.0), choice).2
        };
        let own = Choice::default();
        let green = Choice { rest: Some([0, 120, 0]), ..own };
        let dark = Choice { rest: Some([0; 3]), ..own };
        let red = Ask::Light(Some([255, 0, 0]));
        assert_eq!([own, green, dark].map(|choice| shown(&[], choice)), [None, green.rest, dark.rest]);
        assert_eq!([own, green, dark].map(|choice| shown(&[red], choice)), [Some([255, 0, 0]); 3]);
        let given_back = [red, Ask::Light(None)];
        assert_eq!([own, green, dark].map(|choice| shown(&given_back, choice)), [Some(PAD_BLUE), green.rest, dark.rest]);
        let half = Choice { brightness: 50, ..own };
        assert_eq!(shown(&[], half), Some(PAD_BLUE), "the pad's own blue has to be sent to be dimmed");
        for choice in [own, green, half] {
            assert_eq!(shown(&given_back, Choice { light: false, ..choice }), None, "left to the pad");
            assert_eq!(shown(&[red], Choice { light: false, ..choice }), None);
        }
    }

    #[test]
    fn the_brightness_dims_every_colour_and_the_lamps() {
        let at = |brightness| Choice { brightness, ..Choice::default() };
        assert_eq!([25, 50, 75, 100].map(|percent| at(percent).lit([255, 0x40, 1])), [[64, 16, 0], [128, 32, 1], [191, 48, 1], [255, 64, 1]]);
        assert_eq!([25, 50, 75, 100].map(|percent| at(percent).dim()), [2, 1, 0, 0]);
        assert_eq!(Choice { light: false, ..at(25) }.dim(), 0, "left to the pad");
    }

    #[test]
    fn a_dark_light_bar_leaves_the_players_lamp_lit_as_on_the_ps5() {
        for bluetooth in [false, true] {
            let mut pad = Pad { bluetooth, sent: Sent { light_set_up: true, left: Some(FREE), right: Some(FREE), haptics: Some(Haptics::Classic), ..Sent::default() } };
            let held = |player| Hold { left: FREE, right: FREE, light: Some([0; 3]), light_ready: true, light_stale: true, player, ..Hold::default() };
            assert_eq!(pad.told(&held(Some(0x04))), pad.whole(0, &[(0, 0x03), (1, 0x14), (43, 0x04)]));
            assert_eq!(pad.told(&held(Some(0))), pad.whole(1, &[(0, 0x03), (1, 0x14), (43, 0)]), "unless every light is off");
            assert_eq!(pad.told(&held(None)), pad.whole(2, &[(0, 0x03), (1, 0x04)]), "or the player leaves it to the pad");
        }
    }

    #[test]
    fn dimmed_lamps_are_told_once_ready_said_again_and_given_back() {
        for bluetooth in [false, true] {
            let mut pad = Pad { bluetooth, sent: Sent::default() };
            let held = |dim, light_ready, light_stale| Hold { left: FREE, right: FREE, dim, light_ready, light_stale, ..Hold::default() };
            assert_eq!(pad.told(&held(2, false, false)), pad.whole(0, &[(0, 0x0F), (10, 0x05), (21, 0x05)]));
            assert_eq!(pad.told(&held(2, false, true)), None, "not while the pad's own lights start");
            let dimmed = |level| [(0, 0x03), (38, 0x01), (42, level)];
            assert_eq!(pad.told(&held(2, true, false)), pad.whole(1, &dimmed(2)));
            assert_eq!(pad.told(&held(2, true, false)), None);
            assert_eq!(pad.told(&held(2, true, true)), pad.whole(2, &dimmed(2)), "said again");
            assert_eq!(pad.told(&held(1, true, false)), pad.whole(3, &dimmed(1)));
            assert_eq!(pad.told(&held(0, true, false)), pad.whole(4, &dimmed(0)), "given back");
            assert_eq!(pad.told(&held(0, true, true)), None, "left alone from then on");
        }
    }

    #[test]
    fn the_speaker_is_taken_said_again_and_given_back() {
        const TAKEN: [(usize, u8); 3] = [(1, 0x80), (7, 0x30), (37, 0x02)];
        for bluetooth in [false, true] {
            let mut pad = Pad { bluetooth, sent: Sent::default() };
            let held = |speaker, speaker_stale| Hold {
                left: FREE,
                right: FREE,
                haptics: Haptics::Audio,
                speaker,
                speaker_stale,
                ..Hold::default()
            };
            let told = |first, volume| [&[(0, first), (5, volume)][..], &TAKEN].concat();
            assert_eq!(pad.told(&held(None, false)), pad.whole(0, &[(0, 0x0C), (10, 0x05), (21, 0x05)]));
            assert_eq!(pad.told(&held(None, true)), None, "nothing to say again");
            assert_eq!(pad.told(&held(Some(0x64), false)), pad.whole(1, &told(0xA0, 0x64)));
            assert_eq!(pad.told(&held(Some(0x64), false)), None);
            assert_eq!(pad.told(&held(Some(0x64), true)), pad.whole(2, &told(0xA0, 0x64)), "said again");
            assert_eq!(pad.told(&held(Some(0x47), false)), pad.whole(3, &told(0xA0, 0x47)));
            let shaking = Hold { motors: (0x11, 0x22), haptics: Haptics::Improved, ..held(Some(0x47), false) };
            let shaken = [(0, 0x02), (2, 0x22), (3, 0x11), (38, 0x04)];
            assert_eq!(pad.told(&shaking), pad.whole(4, &shaken), "the speaker is left as it is");
            assert_eq!(pad.told(&held(None, false)), pad.whole(5, &[(0, 0x80)]), "the pad's own path is back");
            assert_eq!(pad.told(&held(None, true)), None);
            let first = Hold { motors: (0x11, 0x22), haptics: Haptics::Classic, ..held(Some(0x51), false) };
            let both = [&[(2, 0x22), (3, 0x11)][..], &told(0xA3, 0x51)].concat();
            assert_eq!(pad.told(&first), pad.whole(6, &both), "together with the emulated motors");
        }
    }

    #[test]
    fn a_dualshock_4_is_never_told_about_a_speaker() {
        let out = |speaker| Out { low: 1, high: 2, speaker, ..Out::default() };
        for bluetooth in [false, true] {
            let silent = report(Sony::DualShock4, bluetooth, 0, 0, &out(None));
            for speaker in [Speaker::Taken { volume: 0x64 }, Speaker::GivenBack] {
                assert_eq!(report(Sony::DualShock4, bluetooth, 0, 0, &out(Some(speaker))), silent);
            }
        }
    }

    #[test]
    fn without_the_players_lamp_the_stars_leave_all_five_dark() {
        let mut pad = Pad { bluetooth: false, sent: Sent::default() };
        let held = |stars| Hold { left: FREE, right: FREE, light: Some([9, 9, 9]), light_ready: true, stars, ..Hold::default() };
        for _ in 0..2 {
            pad.told(&held(Some(0x1F)));
        }
        assert_eq!(pad.told(&held(None)), pad.whole(0, &[(0, 0x03), (1, 0x10), (43, 0x00)]));
        assert_eq!(pad.told(&held(None)), None);
    }
}
