use super::{
    Aspect, Config, Layout, SCREEN_LINES, SCREEN_WIDTH_MAX, Shape, fit, imposed_output, larger,
    screen_output_size, shapes_match,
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

fn stage(shape: Shape, size: Option<[u32; 2]>, snap: bool) -> Option<[u32; 2]> {
    match shape {
        Shape::Own => None,
        Shape::Screen => screen_output_size(size?),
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
    (supported(size) && (lines_on || stage(shape, Some(size), snap).is_none())).then_some(size)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Planned {
    pub stage: Option<[u32; 2]>,
    pub size: Option<[u32; 2]>,
}

pub fn planned(config: &Config, monitor: Option<[u32; 2]>) -> Planned {
    let (shape, snap, lines_on) = (Shape::of_config(config), super::snap_wanted(), super::wide_lines_on());
    let unchosen = super::unchosen_lines(monitor.map(|m| m[1]));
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
    let own = monitor.map(|m| m[1]).filter(|lines| (720..SCREEN_LINES).contains(lines));
    let whole = (enabled() || super::default_lines_on()).then_some(SCREEN_LINES);
    let mut lines: Vec<u32> = [720, 1080, 1440].into_iter().chain(own).chain(whole).collect();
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
    plan(
        config,
        shape,
        monitor,
        enabled(),
        super::snap_wanted(),
        super::wide_lines_on(),
        super::unchosen_lines(monitor.map(|m| m[1])),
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
    if h < 720 {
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
