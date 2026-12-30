// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    Aspect, Config, Layout, Mode, SCREEN_LINES, SCREEN_WIDTH_MAX, Shape, TALL, TALL_LINES_LEAST, fit,
    imposed_output, larger, screen_output_size, shapes_match, taller,
};
use std::sync::OnceLock;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("COROQ_CHOSEN_SIZE")
            .as_deref()
            .map(str::trim)
            != Ok("0")
    })
}

pub fn supported([w, h]: [u32; 2]) -> bool {
    (720..=SCREEN_LINES).contains(&h)
        && (1280..=SCREEN_WIDTH_MAX).contains(&w)
        && w.is_multiple_of(8)
        && w * 9 >= h * 16
        && w * 9 <= h * 32
}

pub fn offered(size: [u32; 2], stage: Option<[u32; 2]>, shape: Shape) -> bool {
    let [w, h] = size;
    let tall = (TALL_LINES_LEAST..=SCREEN_LINES).contains(&h)
        && w >= 1280
        && w.is_multiple_of(8)
        && shapes_match(size, TALL);
    if tall && stage.is_some_and(taller) {
        return true;
    }
    supported(size) && (shape != Shape::Tall || stage.is_none())
}

fn tall_lines(size: [u32; 2], room: Option<[u32; 2]>) -> u32 {
    let wider = |[w, h]: [u32; 2]| w * TALL[1] > h * TALL[0] && !shapes_match([w, h], TALL);
    if room.is_some_and(wider) || !shapes_match(size, [16, 9]) {
        return size[1];
    }
    size[0] / TALL[0] * TALL[1]
}

fn unchosen_lines(config: &Config, shape: Shape, monitor: Option<[u32; 2]>, snap: bool) -> Option<u32> {
    if stage(shape, monitor, snap).is_some_and(taller) {
        let chosen = config.size.filter(|&size| shape == Shape::Tall && enabled() && supported(size));
        let room = chosen.filter(|_| config.mode == Mode::Windowed).or(monitor);
        let lines = chosen.or(config.listed).map(|size| tall_lines(size, room));
        return lines.or_else(|| super::default_lines_on().then(|| super::default_tall_lines(monitor)));
    }
    super::unchosen_lines(monitor.map(|m| m[1]))
}

fn stage(shape: Shape, size: Option<[u32; 2]>, snap: bool) -> Option<[u32; 2]> {
    match shape {
        Shape::Own => None,
        Shape::Screen => screen_output_size(size?),
        Shape::Tall => super::tall_wanted().then_some(super::TALL_STAGE),
        Shape::Wide21 | Shape::Wide32 => shape.ratio().map(|r| imposed_output(r, size, snap)),
    }
}

fn resolve(
    config: &Config,
    shape: Shape,
    monitor: Option<[u32; 2]>,
    on: bool,
    snap: bool,
    lines_on: bool,
    unchosen: Option<u32>,
) -> Option<[u32; 2]> {
    if !on {
        return None;
    }
    let size = match config.size {
        Some(size) => size,
        None if config.lines.is_none() && config.shape.is_some() => {
            let native = monitor?;
            if unchosen.is_some_and(|n| native[1] > n) || !shapes_match(stage(shape, monitor, snap)?, native) {
                return None;
            }
            native
        }
        None => return None,
    };
    let own = stage(shape, Some(size), snap);
    (offered(size, own, shape) && (lines_on || own.is_none())).then_some(size)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Planned {
    pub stage: Option<[u32; 2]>,
    pub size: Option<[u32; 2]>,
}

pub fn planned(config: &Config, monitor: Option<[u32; 2]>) -> Planned {
    let (shape, snap, lines_on) = (Shape::of_config(config), super::snap_wanted(), super::wide_lines_on());
    let unchosen = unchosen_lines(config, shape, monitor, snap);
    let size = resolve(config, shape, monitor, enabled(), snap, lines_on, unchosen);
    let stage = stage(shape, size.or(monitor), snap);
    let by_lines = |full| super::lines_output(full, config.lines.or(unchosen), lines_on);
    Planned { stage, size: size.or(stage.map(by_lines)) }
}

pub fn size_chosen() -> bool {
    enabled()
}

pub fn wide_lines() -> bool {
    super::wide_lines_on()
}

pub fn stage_sizes(stage: [u32; 2], monitor: Option<[u32; 2]>) -> Vec<(u32, [u32; 2])> {
    let steps = if taller(stage) { [TALL_LINES_LEAST, 1200, 1600] } else { [720, 1080, 1440] };
    let own = monitor.map(|m| m[1]).filter(|lines| (steps[0]..SCREEN_LINES).contains(lines));
    let whole = (enabled() || super::default_lines_on()).then_some(SCREEN_LINES);
    let mut lines: Vec<u32> = steps.into_iter().chain(own).chain(whole).collect();
    lines.sort_unstable();
    lines.dedup();
    lines.into_iter().map(|n| (n, super::lines_output(stage, Some(n), true))).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Default,
    Listed([u32; 2]),
    Wide { stage: [u32; 2], scene: [u32; 2] },
}

fn plan(
    config: &Config,
    shape: Shape,
    monitor: Option<[u32; 2]>,
    on: bool,
    snap: bool,
    lines_on: bool,
    unchosen: Option<u32>,
) -> Output {
    let size = resolve(config, shape, monitor, on, snap, lines_on, unchosen);
    let Some(full) = stage(shape, size.or(monitor), snap) else {
        return size.map_or(Output::Default, Output::Listed);
    };
    let scene = match size {
        Some(size) => scene(full, size),
        None => super::lines_output(full, config.lines.or(unchosen), lines_on),
    };
    Output::Wide { stage: full, scene }
}

pub fn output_for(shape: Shape) -> Output {
    output_of(&super::config(), shape)
}

pub fn output_of(config: &Config, shape: Shape) -> Output {
    let monitor = (shape != Shape::Own).then(|| super::monitor_of(config)).flatten();
    if let Some(scene) = super::native_x::scene(config, shape, monitor) {
        return super::native_x::centred(scene);
    }
    let snap = super::snap_wanted();
    plan(
        config,
        shape,
        monitor,
        enabled(),
        snap,
        super::wide_lines_on(),
        unchosen_lines(config, shape, monitor, snap),
    )
}

pub(super) fn explicit(config: &Config) -> Option<[u32; 2]> {
    resolve(
        config,
        Shape::of_config(config),
        None,
        enabled(),
        super::snap_wanted(),
        super::wide_lines_on(),
        None,
    )
}

fn scene(full: [u32; 2], size: [u32; 2]) -> [u32; 2] {
    if shapes_match(full, size) {
        return size;
    }
    let [_, _, w, h] = fit(full, size);
    if h < 720 || w < 1280 {
        return super::lines_output(full, Some(720), true);
    }
    [
        ((w + 4) / 8 * 8).min(size[0]),
        (h.div_ceil(2) * 2).min(size[1]),
    ]
}

pub(super) fn place(
    picture: [u32; 2],
    size: [u32; 2],
    client: [u32; 2],
    aspect: Aspect,
    fitted: bool,
) -> Layout {
    let same = shapes_match(size, client);
    let buffers = if same && (!fitted || !larger(size, client)) {
        size
    } else {
        client
    };
    let [x, y, w, h] = if same {
        [0, 0, buffers[0], buffers[1]]
    } else {
        fit(size, buffers)
    };
    let picture = if aspect == Aspect::Stretch || shapes_match(picture, size) {
        [x, y, w, h]
    } else {
        let [dx, dy, pw, ph] = fit(picture, [w, h]);
        [x + dx, y + dy, pw, ph]
    };
    Layout { buffers, picture }
}

#[cfg(test)]
mod tests {
    use super::super::{TALL_STAGE, tall_from};
    use super::*;

    fn by_default() -> Config {
        Config { aspect: Aspect::Screen, ..Config::default() }
    }

    fn sized(size: [u32; 2]) -> Config {
        Config { size: Some(size), shape: Some(Shape::Screen), ..by_default() }
    }

    #[test]
    fn a_16_by_10_screen_is_filled_at_its_shape() {
        for (monitor, scene) in [
            ([2560, 1600], [2560, 1600]),
            ([1920, 1200], [1920, 1200]),
            ([2880, 1800], [2560, 1600]),
            ([3840, 2400], [2560, 1600]),
            ([1680, 1050], [1680, 1050]),
            ([1440, 900], [1440, 900]),
            ([1280, 800], [1280, 800]),
        ] {
            for shape in [None, Some(Shape::Screen)] {
                let config = Config { shape, ..by_default() };
                let made = planned(&config, Some(monitor));
                assert_eq!(made, Planned { stage: Some(TALL_STAGE), size: Some(scene) }, "{monitor:?} {shape:?}");
            }
        }
        let own = Config { shape: Some(Shape::Own), ..by_default() };
        assert_eq!(planned(&own, Some([2560, 1600])), Planned::default());
        assert!(tall_from(None) && tall_from(Some("1")) && !tall_from(Some(" 0 ")));
    }

    #[test]
    fn a_16_by_10_size_is_offered_and_kept_only_on_a_screen_of_that_shape() {
        for size in [[1280, 800], [1920, 1200], [2560, 1600], [2880, 1800], [3456, 2160]] {
            let on = |stage| offered(size, stage, Shape::Screen);
            assert!(on(Some(TALL_STAGE)) && !on(None) && !on(Some([5160, 2160])), "{size:?}");
            let kept = Planned { stage: Some(TALL_STAGE), size: Some(size) };
            assert_eq!(planned(&sized(size), Some([2560, 1600])), kept);
        }
        for size in [[3840, 2400], [1152, 720], [2560, 1700], [1600, 1200]] {
            assert!(!offered(size, Some(TALL_STAGE), Shape::Screen), "{size:?}");
        }
        assert_eq!(planned(&sized([3840, 2400]), Some([3840, 2400])).size, Some([2560, 1600]));
        assert_eq!(planned(&sized([2560, 1440]), Some([2560, 1600])), Planned { stage: None, size: Some([2560, 1440]) });
        let sizes: Vec<[u32; 2]> = stage_sizes(TALL_STAGE, Some([2880, 1800])).into_iter().map(|(_, size)| size).collect();
        assert_eq!(sizes, [[1280, 800], [1920, 1200], [2560, 1600], [2880, 1800], [3456, 2160]]);
    }

    #[test]
    fn a_listed_size_keeps_its_width_on_a_16_by_10_screen() {
        for (listed, scene) in [
            ([1280, 720], [1280, 800]),
            ([1664, 936], [1664, 1040]),
            ([1920, 1080], [1920, 1200]),
            ([2560, 1440], [2560, 1600]),
            ([3840, 2160], [3456, 2160]),
        ] {
            let config = Config { listed: Some(listed), ..by_default() };
            assert_eq!(planned(&config, Some([2560, 1600])), Planned { stage: Some(TALL_STAGE), size: Some(scene) });
            let lines = Config { lines: Some(1200), ..config.clone() };
            assert_eq!(planned(&lines, Some([2560, 1600])).size, Some([1920, 1200]));
            assert_eq!(planned(&config, Some([2560, 1440])), Planned::default());
            assert_eq!(planned(&config, Some([3440, 1440])).size, Some([3440, 1440]));
        }
    }

    #[test]
    fn a_16_by_10_picture_can_be_asked_on_any_screen() {
        let asked = Config { shape: Some(Shape::Tall), ..by_default() };
        for (monitor, scene) in [
            ([2560, 1600], [2560, 1600]),
            ([1920, 1080], [1728, 1080]),
            ([2560, 1440], [2304, 1440]),
            ([3840, 2160], [2560, 1600]),
            ([3440, 1440], [2304, 1440]),
        ] {
            let made = Planned { stage: Some(TALL_STAGE), size: Some(scene) };
            assert_eq!(planned(&asked, Some(monitor)), made, "{monitor:?}");
        }
        for (monitor, chosen, scene) in [
            ([2560, 1600], [2560, 1440], [2560, 1600]),
            ([2560, 1600], [1920, 1080], [1920, 1200]),
            ([2560, 1600], [1920, 1200], [1920, 1200]),
            ([2560, 1600], [3440, 1440], [2304, 1440]),
            ([2256, 1504], [1920, 1080], [1920, 1200]),
            ([2560, 1440], [2560, 1440], [2304, 1440]),
            ([3840, 2160], [2560, 1440], [2304, 1440]),
            ([3440, 1440], [3440, 1440], [2304, 1440]),
        ] {
            let made = Planned { stage: Some(TALL_STAGE), size: Some(scene) };
            let by_hand = Config { size: Some(chosen), ..asked.clone() };
            assert_eq!(planned(&by_hand, Some(monitor)), made, "{monitor:?} {chosen:?}");
            assert_eq!(explicit(&by_hand), (chosen == scene).then_some(scene), "{monitor:?} {chosen:?}");
            let listed = Config { listed: Some(chosen), ..asked.clone() };
            if supported(chosen) {
                assert_eq!(planned(&listed, Some(monitor)), made, "{monitor:?} {chosen:?}");
            }
        }
        let window = Config { mode: Mode::Windowed, size: Some([2560, 1440]), ..asked };
        assert_eq!(planned(&window, Some([2560, 1600])).size, Some([2304, 1440]));
        for size in [[1920, 1080], [2560, 1440], [3440, 1440]] {
            assert!(!offered(size, Some(TALL_STAGE), Shape::Tall) && offered(size, None, Shape::Tall), "{size:?}");
        }
    }

    #[test]
    fn other_screens_are_left_as_they_were() {
        for monitor in [[1280, 720], [1366, 768], [1920, 1080], [2560, 1440], [3840, 2160], [2256, 1504], [1024, 768]] {
            assert_eq!(planned(&by_default(), Some(monitor)), Planned::default(), "{monitor:?}");
        }
        for (monitor, stage, scene) in [
            ([3440, 1440], [5160, 2160], [3440, 1440]),
            ([2560, 1080], [5120, 2160], [2560, 1080]),
            ([5120, 1440], [7680, 2160], [5120, 1440]),
        ] {
            let made = planned(&by_default(), Some(monitor));
            assert_eq!(made, Planned { stage: Some(stage), size: Some(scene) }, "{monitor:?}");
        }
        let wide = Config { shape: Some(Shape::Wide21), ..by_default() };
        assert_eq!(planned(&wide, Some([2560, 1600])).stage, Some([5040, 2160]));
    }
}
