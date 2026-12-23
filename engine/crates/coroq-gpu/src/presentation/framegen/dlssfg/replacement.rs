use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use super::{AHEAD, Ahead, Feature, Generator, Made, PRESENTING, Presenting, Work, drain, held, make_ahead, wanted};

pub(super) fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("COROQ_FG_NGX_STABLE")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    *ON
}

pub(super) fn cancel(ahead: &mut Option<Ahead>) {
    match ahead {
        Some(Ahead::Making(m)) if m.generator == Generator::Dlss => *ahead = Some(Ahead::Cancelled),
        Some(Ahead::Made(f)) if f.made_for.generator == Generator::Dlss => *ahead = None,
        _ => {}
    }
}

pub(super) fn room(live: u64) -> bool {
    live < 2
}

#[derive(Default)]
pub(super) struct Sizes {
    wanted: Option<Made>,
    changed: Option<Instant>,
}

impl Sizes {
    fn stable(&mut self, wanted: Made, now: Instant) -> bool {
        if wanted.generator != Generator::Dlss {
            *self = Self::default();
            return true;
        }
        if self.wanted.replace(wanted).is_some_and(|old| old != wanted) {
            self.changed = Some(now);
        }
        self.changed
            .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_secs(1))
    }
}

impl Presenting {
    pub(super) fn ready_for(&mut self, wanted: Made, now: Instant) -> bool {
        if !enabled() {
            return true;
        }
        if self
            .feature
            .as_ref()
            .is_some_and(|f| f.made_for.generator == Generator::Dlss && f.made_for != wanted)
            && let Some(old) = self.feature.take()
        {
            self.let_feature_go(old);
        }
        self.sizes.stable(wanted, now) || is_made(&held(&AHEAD), wanted)
    }

    fn let_feature_go(&mut self, old: Arc<Feature>) {
        self.retire(drain::boxed(Work::Replacement, old));
        self.let_go_run();
        self.anew = true;
        self.earlier = None;
    }
}

fn is_made(ahead: &Option<Ahead>, wanted: Made) -> bool {
    matches!(ahead, Some(Ahead::Made(feature)) if feature.made_for == wanted)
}

fn outgrown(made: Made, generator: Generator, render: [u32; 2]) -> Option<Made> {
    (made.generator == generator && made.render != render).then_some(Made { render, ..made })
}

pub(crate) fn make_for(render: [u32; 2]) {
    let (generator, each, _) = wanted();
    if each == 0 || !crate::presentation::upscale::reset::quick() {
        return;
    }
    let made = held(&PRESENTING).as_mut().and_then(|p| {
        let made = outgrown(p.feature.as_ref()?.made_for, generator, render)?;
        let old = p.feature.take()?;
        p.let_feature_go(old);
        Some(made)
    });
    if let Some(made) = made {
        tracing::info!(
            generator = generator.name(),
            render = format_args!("{}x{}", render[0], render[1]),
            "frame generation: its feature is made for the title's new size during the title's reset"
        );
        make_ahead(made);
    }
}

pub(crate) fn make_for_apart(render: [u32; 2]) {
    let thread = std::thread::Builder::new().name("coroq-fg-again".into()).spawn(move || make_for(render));
    if let Err(e) = thread {
        tracing::warn!(error = %e, "frame generation: no thread to make its feature during the title's reset");
    }
}

#[test]
fn a_change_of_size_alone_asks_for_the_feature_the_next_pictures_take() {
    let made = |generator, render| Made { generator, picture: (2560, 1440, 28), render, flags: 5 };
    let (quality, native) = ([1712, 960], [2560, 1440]);
    let [dlss, fsr] = [Generator::Dlss, Generator::Fsr].map(|generator| made(generator, quality));
    assert_eq!(outgrown(dlss, Generator::Dlss, native), Some(made(Generator::Dlss, native)));
    assert_eq!(outgrown(fsr, Generator::Fsr, native), Some(made(Generator::Fsr, native)));
    assert_eq!(outgrown(dlss, Generator::Dlss, quality), None, "the one that runs is right");
    assert_eq!(outgrown(dlss, Generator::Fsr, native), None, "another generator was chosen since");
}
