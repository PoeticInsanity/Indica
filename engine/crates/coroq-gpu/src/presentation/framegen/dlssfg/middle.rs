// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::diag::turns;
use crate::host::middle::{Around, Guides};
use crate::presentation::framegen::offer::{self, Tier};
use crate::presentation::framegen::{fsrfg, fsrswap, hudless, streamline, title_menu_paused, trace, xefg};
use crate::presentation::middle_image::{Generated, Stopped, Takes};
use crate::presentation::reflex::flip_config;
use crate::presentation::{framewarp, middle_image};
use crate::textures::resource::HostTexture;

const SERVED: [Generator; 2] = [Generator::Dlss, Generator::Fsr];
const SETS: usize = 2;
const SETS_WITH_ONE: usize = 4;
const LEFT_AFTER: u32 = 120;
const IN_VAIN: u32 = 3;
const RESTS_FOR: Duration = Duration::from_secs(10);
const LEAST_SHARE: f32 = 1e-6;
const EVERY: Duration = Duration::from_secs(60);
const EVERY_IN_TURNS: Duration = Duration::from_secs(10);

static GIVEN: AtomicU64 = AtomicU64::new(0);
static ANEW: AtomicU64 = AtomicU64::new(0);
static LEFT: [AtomicU64; Left::ALL.len()] = [const { AtomicU64::new(0) }; Left::ALL.len()];
static RESTS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    NotFollowed,
    NoQueue,
    Paused,
    Feature,
    Camera,
    Motion,
    Memory,
    Waits,
    Failed,
    Warp,
}

impl Left {
    const ALL: [Left; 10] = [
        Left::NotFollowed,
        Left::NoQueue,
        Left::Paused,
        Left::Feature,
        Left::Camera,
        Left::Motion,
        Left::Memory,
        Left::Waits,
        Left::Failed,
        Left::Warp,
    ];

    fn in_the_menu(self) -> Stopped {
        match self {
            Left::Memory => Stopped::NoRoom,
            Left::Waits | Left::Failed => Stopped::NotTakenByTheCard,
            _ => Stopped::NoneDrawn,
        }
    }

    fn why(self) -> &'static str {
        match self {
            Left::NotFollowed => "the generator had not taken the image before it",
            Left::NoQueue => "the swap chain has no queue of its own",
            Left::Paused => "a menu is open",
            Left::Feature => "the generator is being made anew",
            Left::Camera => "its camera cannot be told",
            Left::Motion => "its motion since an image the mouse turned cannot be told",
            Left::Memory => "the card has no room for its pictures",
            Left::Waits => "the card could not wait for the pictures it writes over",
            Left::Failed => "the generation failed",
            Left::Warp => "Frame Warp turned the image before it and not this one, or the other way round",
        }
    }
}

pub(super) struct GoesOn {
    pub(super) inputs: Inputs,
    pub(super) hudless: Option<Arc<hudless::Picture>>,
    pub(super) eyes: by_the_mouse::Eyes,
    pub(super) made: Made,
    pub(super) each: u32,
    pub(super) most: usize,
}

pub(super) struct Middle {
    goes_on: Option<GoesOn>,
    given: bool,
    without: u32,
    in_vain: u32,
    title_made: Option<Instant>,
}

impl Default for Middle {
    fn default() -> Middle {
        Middle { goes_on: None, given: false, without: LEFT_AFTER, in_vain: 0, title_made: None }
    }
}

impl Middle {
    pub(super) fn title_comes(&mut self, around: Around) -> bool {
        self.goes_on = None;
        self.without = if around.one_after { 0 } else { self.without.saturating_add(1) };
        std::mem::take(&mut self.given)
    }

    pub(super) fn goes_on_from(&mut self, title: GoesOn) {
        self.goes_on = Some(title);
    }

    pub(super) fn lost(&mut self) {
        (self.goes_on, self.given) = (None, false);
    }

    pub(super) fn series_begins(&mut self, made: Instant, of_the_middle: bool, lasts: Duration) -> Instant {
        if of_the_middle {
            return self.title_made.map_or(made, |title| made.max(title + lasts));
        }
        self.title_made = Some(made);
        made
    }

    fn sets(&self, there: usize) -> usize {
        if self.without < LEFT_AFTER { there.clamp(SETS, SETS_WITH_ONE) } else { SETS }
    }

    fn left(&mut self) -> bool {
        self.in_vain += 1;
        let rests = self.in_vain >= IN_VAIN;
        if rests {
            self.in_vain = 0;
        }
        rests
    }
}

pub(super) fn begins_anew(around: Around, after_one: bool) -> bool {
    let anew = around.one_before != after_one;
    ANEW.fetch_add(u64::from(anew), Relaxed);
    anew
}

pub(super) fn between(interval: Duration, after_one: bool) -> Duration {
    if after_one { interval / 2 } else { interval }
}

pub(super) fn first_kept(frame: u64, sets: usize) -> u64 {
    (frame + 2).saturating_sub(sets as u64)
}

fn turns_of<T>(now: &mut Option<T>, others: &mut VecDeque<T>, sets: usize) -> Vec<T> {
    let had = now.is_some();
    others.extend(now.take());
    if !had || others.len() >= sets {
        *now = others.pop_front();
    }
    (sets..=others.len()).filter_map(|_| others.pop_front()).collect()
}

impl Uses {
    pub(super) fn of_the_title(&self, one_after: bool) {
        *held(&self.began) = latency::tick();
        self.middle.store(false, Relaxed);
        self.counted.store(one_after, Relaxed);
    }

    fn of_the_middle(&self) {
        *held(&self.began) = None;
        self.middle.store(true, Relaxed);
        self.counted.store(true, Relaxed);
    }
}

impl Pictures {
    pub(super) fn kind(&self, shown: Shown) -> Kind {
        match shown {
            Shown::Generated(_) => Kind::Generated,
            Shown::Kept if self.uses.middle.load(Relaxed) => Kind::Middle,
            Shown::Kept => Kind::Title,
        }
    }
}

impl Presenting {
    pub(super) fn sets(&self) -> usize {
        self.middle.sets(self.sets_there())
    }

    pub(super) fn sets_there(&self) -> usize {
        self.card.as_ref().map_or(0, |card| card.spare.len()) + usize::from(self.pictures.is_some())
    }

    pub(super) fn takes_turns(&mut self, sets: usize) {
        let Some(card) = self.card.as_mut() else { return };
        let let_go = turns_of(&mut self.pictures, &mut card.spare, sets);
        card.frame += 1;
        let_go.into_iter().for_each(|pictures| self.retire(drain::boxed(Work::Replacement, pictures)));
    }

    fn takes_back(&mut self) {
        let Some(card) = self.card.as_mut() else { return };
        let unused = std::mem::replace(&mut self.pictures, card.spare.pop_back());
        unused.into_iter().for_each(|pictures| card.spare.push_front(pictures));
        card.frame -= 1;
    }

    fn takes_the_middle(&mut self, host: &Host, (shown, over): (&Arc<HostTexture>, &[Over]), guides: &Guides) -> Result<(), Left> {
        let GoesOn { inputs, hudless, eyes, made, each, most } = self.middle.goes_on.take().ok_or(Left::NotFollowed)?;
        let frame = self.card.as_ref().ok_or(Left::NoQueue)?.frame;
        if left_as_it_is(made.generator, false, title_menu_paused(), streamline::settings_paused()).is_some() {
            return Err(Left::Paused);
        }
        let mut through = (made.generator == Generator::Dlss).then(crate::presentation::upscale::dlss::passes);
        let busy = matches!(through, Some(None));
        let feature = self.feature.clone().filter(|feature| !busy && feature.made_for == made).ok_or(Left::Feature)?;
        let (here, motion) = eyes.half_way(&guides.camera).ok_or(Left::Camera)?;
        if eyes.turned() && !guides.leads_to_the_title {
            return Err(Left::Motion);
        }
        let turns = self.turns_the_middle(host, (here, made), &inputs, guides, hudless.is_some() || !over.is_empty());
        if turns.is_some() != self.was_bare {
            return Err(Left::Warp);
        }
        if self.sets_there() < SETS_WITH_ONE && !room_for(host, made.picture, most + 1) {
            return Err(Left::Memory);
        }
        self.let_go_run();
        self.catch_up_card(host, first_kept(frame, SETS_WITH_ONE));
        self.takes_turns(SETS_WITH_ONE);
        let (size, format) = ([made.picture.0, made.picture.1], DXGI_FORMAT(made.picture.2));
        let Some(pictures) = self.pictures_for(size, format, most, over, &mut trace::Frame::of_the_middle()) else {
            self.takes_back();
            return Err(Left::Memory);
        };
        if self.graphics_waits(&pictures, turns.is_some()).is_err() {
            self.takes_back();
            return Err(Left::Waits);
        }
        pictures.uses.of_the_middle();
        let vectors_scale = scaled(inputs.vectors_scale, guides);
        let inputs = Inputs { vectors_scale, reset: false, ..inputs };
        let vectors = guides.vectors.as_ref().unwrap_or(&inputs.copies.vectors);
        let depth = guides.depth.as_ref().unwrap_or(&inputs.copies.depth);
        let (was_bare, mut batch) = (self.was_bare, None);
        let swap_chain = self.swap_chain.raw.as_raw();
        let frame_ms = between(self.step, true).as_secs_f32() * 1000.0;
        let mut generated = Ok(());
        let record = |list: &ID3D12GraphicsCommandList| {
            pictures.bring_to_rest(list);
            copy_in(list, Some(shown), &pictures, over);
            let (captured, captured_rest) = match &hudless {
                Some(picture) => (&picture.texture, hudless::REST),
                None => (&pictures.kept, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
            };
            batch = turns.as_ref().and_then(|ready| {
                let prepared = framewarp::Prepared {
                    captured,
                    captured_rest,
                    shown: &pictures.kept,
                    depth,
                    render: inputs.render,
                    inverted: inputs.depth_inverted,
                    generated: each,
                };
                framewarp::presenter_prepare(host, list, ready, &prepared)
            });
            let input = if batch.is_some() { captured } else { &pictures.kept };
            let bare = hudless.as_ref().filter(|_| batch.is_none()).map(|picture| &picture.texture);
            let reset = batch.is_some() != was_bare;
            let turned = |from, to| pictures.generated.iter().map(|g| transition(g, from, to)).collect::<Vec<_>>();
            unsafe { list.ResourceBarrier(&turned(PICTURE_REST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)) };
            generated = match &feature.of {
                Of::Ngx(ngx) => {
                    let evaluation = Evaluation {
                        feature: ngx,
                        pictures: &pictures,
                        inputs: &inputs,
                        depth,
                        vectors,
                        view: &here,
                        clip_to_earlier: motion.to_previous,
                        earlier_to_clip: motion.to_current,
                        reset,
                        count: each,
                        hudless: bare,
                        input,
                        tried: None,
                    };
                    let failed = (1..=each).map(|index| evaluate(list, &evaluation, index)).find(|&result| !succeeded(result));
                    drop(through.take());
                    failed.map_or(Ok(()), |result| Err(format!("an evaluation returned {result:#x}")))
                }
                Of::Fsr(context) => {
                    let [right, up, forward, position] = here.axes();
                    let fov = middle_lens::fov(&eyes.of_its_own(), &here, inputs.fov);
                    let frame = fsrfg::Frame {
                        swap_chain,
                        depth,
                        vectors,
                        picture: input,
                        output: &pictures.generated[0],
                        size,
                        format,
                        render: inputs.render,
                        jitter: inputs.jitter,
                        vectors_scale: inputs.vectors_scale,
                        planes: inputs.planes,
                        fov,
                        frame_ms,
                        reset,
                        position,
                        up,
                        right,
                        forward,
                        hudless: bare,
                        interface_apart: !over.is_empty(),
                        still: None,
                    };
                    context.generate(list, &frame)
                }
            };
            let mut back = turned(D3D12_RESOURCE_STATE_UNORDERED_ACCESS, PICTURE_REST);
            back.push(transition(&pictures.kept, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, PICTURE_REST));
            unsafe { list.ResourceBarrier(&back) };
        };
        let ran = self.run_over_picture(host, record).is_some();
        if ran {
            pictures.left(false);
        }
        let there = ran && generated.is_ok();
        let ours = (pictures.clone(), inputs.copies.clone(), Some(feature), hudless);
        self.was_bare = ran && batch.is_some();
        let names = GenerationNames::new(ours, shown, over).with([guides.vectors.clone(), guides.depth.clone()]);
        let hold = frame_hold::retire(names, there && frame_hold::wanted(made.generator, each, true), |objects| self.retire(objects));
        self.set_warp(&pictures, batch.filter(|_| ran));
        if !there {
            if let Err(why) = generated {
                static SAID: AtomicBool = AtomicBool::new(false);
                if !SAID.swap(true, Relaxed) {
                    let by = made.generator.name();
                    tracing::error!("{by} frame generation: {why}; an image in the middle is not shown (said once; counted)");
                }
            }
            (self.anew, self.earlier) = (true, None);
            self.takes_back();
            return Err(Left::Failed);
        }
        let (sent, interval) = (self.sent, self.interval);
        let step = step_of(between(interval, true), each);
        if let Some(card) = self.card.as_mut() {
            card.reflex_frame = 0;
            card.queue_frame(&pictures, sent, each, step, interval, Instant::now(), hold);
        }
        GENERATED[made.generator.index()].fetch_add(u64::from(each), Relaxed);
        self.earlier = Some(here);
        self.middle.given = true;
        self.again = true;
        Ok(())
    }

    fn turns_the_middle(&self, host: &Host, (here, made): (View, Made), inputs: &Inputs, guides: &Guides, fits: bool) -> Option<framewarp::Ready> {
        let mut ready = framewarp::presenter_begin(here, Some(framewarp::Read::HalfWay(guides.hand)), false)?;
        ready.motion = ready.motion.of_its_own_depth(guides.depth.is_some());
        if !fits {
            framewarp::presenter_held(framewarp::Held::Interface);
        }
        let (size, format) = ([made.picture.0, made.picture.1], DXGI_FORMAT(made.picture.2));
        let depth = guides.depth.as_ref().unwrap_or(&inputs.copies.depth);
        (fits && framewarp::presenter_fits(host, size, format, depth)).then_some(ready)
    }
}

pub(crate) fn scaled(vectors_scale: [f32; 2], guides: &Guides) -> [f32; 2] {
    let share = if guides.vectors.is_some() { 1.0 } else { guides.share.max(LEAST_SHARE) };
    vectors_scale.map(|scale| if scale == 0.0 { share } else { scale * share })
}

pub(super) fn step_of(between: Duration, each: u32) -> Duration {
    let step = between / (each + 1);
    crate::submission::frame::displayed_cap().map_or(step, |cap| cap.step(step))
}

fn room_for(host: &Host, picture: (u32, u32, i32), textures: usize) -> bool {
    let Some(figures) = crate::memory::card_budget::figures() else { return true };
    let each = unsafe { host.device.GetResourceAllocationInfo(0, &[planes::scene_desc(picture)]) }.SizeInBytes;
    figures.used.saturating_add(each.saturating_mul(textures as u64)) <= figures.target()
}

fn since_the_start_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn goes_with(with: Generated, by: Generator, (asked, many, dynamic): (Generator, u32, bool), each: u32, card: Tier) -> bool {
    let takes = Takes { dlss: middle_image::goes_with_dlss(card), fsr: true, xess: true };
    let goes = |by: Generator, each: u32| SERVED.contains(&by) && with.goes_with(by, !dynamic && each <= 1, takes);
    many > 0 && goes(asked, many) && goes(by, each)
}

fn goes_with_what_runs() -> bool {
    let with = middle_image::generated_too();
    running().is_some_and(|by| goes_with(with, by, wanted(), generated_each(), offer::tier()))
}

pub(crate) fn serves_the_middle() -> bool {
    of_the_layer_serves() || xefg::serves_the_middle() || streamline::serves_the_middle() || fsrswap::serves_the_middle()
}

fn of_the_layer_serves() -> bool {
    requested()
        && crate::host::middle::shown()
        && goes_with_what_runs()
        && crate::host::swap_chain_queue().is_some()
        && cadence::on()
        && !flip_config::asked_for()
        && middle_image::room_beside_a_generator()
}

pub(crate) fn lacks_room_for_the_middle() -> bool {
    let by_a_runtime = || xefg::goes_with_the_middle() || streamline::goes_with_the_middle() || fsrswap::goes_with_the_middle();
    requested() && (goes_with_what_runs() || by_a_runtime()) && !middle_image::room_beside_a_generator()
}

pub(crate) fn follows_the_middle() -> bool {
    of_the_layer_serves()
        && CEILING.load(Relaxed) != 0
        && !PASSED_THROUGH.load(Relaxed)
        && since_the_start_ms() >= RESTS_UNTIL_MS.load(Relaxed)
}

pub(crate) fn generated_with_the_middle() -> u32 {
    if follows_the_middle() {
        return generated_each();
    }
    match (streamline::live(), fsrswap::taken()) {
        (true, _) => streamline::generated_with_the_middle(),
        (false, true) => fsrswap::generated_with_the_middle(),
        (false, false) => xefg::generated_with_the_middle(),
    }
}

pub(crate) fn fewest_with_the_middle() -> u32 {
    fewest_of(generated_with_the_middle(), DYNAMIC_RUNNING.load(Relaxed) || comes_down_beside_it())
}

fn comes_down_beside_it() -> bool {
    follows_the_middle() && super::fill::fewer_beside_the_middle()
}

pub(crate) fn generated_once_held(generated: u32, chosen: u32) -> u32 {
    let comes_down = !DYNAMIC_RUNNING.load(Relaxed) && comes_down_beside_it();
    if comes_down { generated.min(super::fill::with_as_many_steps_as_alone(chosen)) } else { generated }
}

fn fewest_of(generated: u32, comes_down: bool) -> u32 {
    if comes_down { generated.min(1) } else { generated }
}

pub(crate) fn present_middle(host: &Host, shown: &Arc<HostTexture>, over: &[Over], guides: &Guides) -> Result<(), Stopped> {
    let _zone = coroq_telemetry::zone!("frame generation: the image in the middle");
    let mut presenting = long_present::locked(Part::Generator, &PRESENTING);
    let p = presenting.as_mut().ok_or(Stopped::NoneDrawn)?;
    let taken = p.takes_the_middle(host, (shown, over), guides);
    match taken {
        Ok(()) => {
            GIVEN.fetch_add(1, Relaxed);
            p.middle.in_vain = 0;
        }
        Err(left) => {
            LEFT[left as usize].fetch_add(1, Relaxed);
            if p.middle.left() {
                RESTS_UNTIL_MS.store(since_the_start_ms() + RESTS_FOR.as_millis() as u64, Relaxed);
            }
        }
    }
    drop(presenting);
    pacer_timer::wake();
    if taken.is_ok() {
        crate::host::middle::middle_given_to_the_generator();
    }
    taken.map_err(Left::in_the_menu)
}

pub(super) fn line() {
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    if middle_image::generated_asked() == Generated::Never {
        return;
    }
    let every = if turns::taken(middle_image::GENERATED) { EVERY_IN_TURNS } else { EVERY };
    {
        let mut since = held(&SINCE);
        if since.get_or_insert_with(Instant::now).elapsed() < every {
            return;
        }
        *since = Some(Instant::now());
    }
    let [given, anew] = [&GIVEN, &ANEW].map(|count| count.swap(0, Relaxed));
    let left = Left::ALL.map(|why| (why, LEFT[why as usize].swap(0, Relaxed)));
    if given + anew + left.iter().map(|(_, times)| times).sum::<u64>() > 0 {
        tracing::info!(target: "coroq_gpu::host", "frame generation, the image in the middle: {}", said(given, &left, anew));
    }
}

fn said(given: u64, left: &[(Left, u64)], anew: u64) -> String {
    let left: Vec<String> = left.iter().filter(|(_, times)| *times > 0).map(|(why, times)| format!("{times} as {}", why.why())).collect();
    let left = if left.is_empty() { "none".to_owned() } else { left.join(", ") };
    format!(
        "{given} of them given to the generator since the last line, drawn and not given: {left}; {anew} times it began anew \
         for one ({})",
        middle_image::GENERATED,
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn dlss_at_any_multiple_goes_with_it_on_an_rtx_40_or_50_and_fsr_on_every_card() {
        let (dlss, fsr) = (Generator::Dlss, Generator::Fsr);
        for (with, others) in [(Generated::Dlss, false), (Generated::Every, true)] {
            let left = |by, wanted, each, card| goes_with(with, by, wanted, each, card);
            for card in [Tier::Rtx50, Tier::Rtx40] {
                for (many, dynamic) in (1..=MOST_GENERATED).flat_map(|many| [(many, false), (many, true)]) {
                    let each = (0..=many).all(|each| left(dlss, (dlss, many, dynamic), each, card));
                    assert!(each, "{with:?}, {card:?}, {many} for each image, dynamic: {dynamic}");
                }
                assert!(left(dlss, (dlss, 1, false), 5, card) && left(dlss, (dlss, 5, false), 1, card), "from 6x to 2x and back");
                assert!(!left(dlss, (dlss, 0, false), 1, card), "turned off");
                assert_eq!(left(dlss, (fsr, 1, false), 1, card), others, "from DLSS to FSR");
            }
            for card in [Tier::Rtx50, Tier::Rtx30, Tier::Rtx20, Tier::OtherNvidia, Tier::Amd, Tier::Intel, Tier::Unknown] {
                assert_eq!(left(fsr, (fsr, 1, false), 1, card), others, "{with:?}, {card:?}");
                let none = [Generated::DlssTwice, with].iter().all(|&with| !goes_with(with, dlss, (dlss, 1, false), 1, card));
                assert_eq!(none, card != Tier::Rtx50, "{card:?}");
            }
        }
        let twice = |wanted, each| goes_with(Generated::DlssTwice, dlss, wanted, each, Tier::Rtx50);
        assert!([0, 1].into_iter().all(|each| twice((dlss, 1, false), each)));
        assert!(!twice((dlss, 2, false), 1) && !twice((dlss, 1, false), 2), "3x is asked for, or still shown");
        assert!(!twice((dlss, 0, false), 1) && !twice((dlss, 1, true), 1) && !twice((fsr, 1, false), 1), "off, dynamic or FSR");
        for (by, wanted) in [(dlss, (dlss, 3, false)), (fsr, (fsr, 1, false)), (dlss, (dlss, 3, true))] {
            assert!(goes_with(Generated::Always, by, wanted, wanted.1, Tier::Amd) && !goes_with(Generated::Never, by, wanted, wanted.1, Tier::Rtx50));
        }
        assert!(!goes_with(Generated::Always, Generator::Xess, (Generator::Xess, 1, false), 1, Tier::Intel));
    }

    #[test]
    fn dynamic_makes_room_for_it_by_generating_fewer() {
        assert_eq!([0, 1, 5].map(|generated| fewest_of(generated, false)), [0, 1, 5]);
        assert_eq!([0, 1, 5].map(|generated| fewest_of(generated, true)), [0, 1, 1]);
    }

    #[test]
    fn a_step_shows_all_its_pictures_evenly_whatever_the_multiple() {
        let ms = |ms: u64| Duration::from_millis(ms);
        let (start, interval) = (Instant::now() + ms(1_000), ms(48));
        for each in 1..=MOST_GENERATED {
            let (mut rhythm, mut middle, mut shown) = (cadence::Cadence::default(), Middle::default(), Vec::<Instant>::new());
            let step = between(interval, true) / (each + 1);
            for title in 0..12 {
                let at = start + interval * title;
                for (of_the_middle, called, made) in [(false, at, at + ms(11)), (true, at + ms(1), at + ms(26))] {
                    let made = shown.last().map_or(made, |&last| made.max(last));
                    let begins = middle.series_begins(made, of_the_middle, step * (each + 1));
                    for nth in 0..=each {
                        let by = cadence::reuse_by(called, interval, step);
                        let due = cadence::due_from(rhythm, [begins, made], nth, each, step, by);
                        rhythm = cadence::Cadence::shown_at(due, due);
                        shown.push(due);
                    }
                }
            }
            assert_eq!(shown.len(), 24 * (each as usize + 1));
            let gaps: Vec<Duration> = shown.windows(2).skip(4 * (each as usize + 1)).map(|two| two[1] - two[0]).collect();
            let off = |gap: &Duration| gap.abs_diff(interval / (2 * (each + 1))) > Duration::from_micros(1);
            assert!(!gaps.iter().any(off), "{}x: {gaps:?}", each + 1);
        }
    }

    #[derive(Default)]
    struct Sets {
        now: Option<u32>,
        others: VecDeque<u32>,
        made: u32,
    }

    impl Sets {
        fn there(&self) -> usize {
            self.others.len() + usize::from(self.now.is_some())
        }

        fn takes(&mut self, sets: usize) -> (u32, Vec<u32>) {
            let let_go = turns_of(&mut self.now, &mut self.others, sets);
            let now = *self.now.get_or_insert_with(|| {
                self.made += 1;
                self.made
            });
            (now, let_go)
        }
    }

    const NONE: Around = Around { one_before: false, one_after: false };
    const FIRST: Around = Around { one_before: false, one_after: true };
    const LAST: Around = Around { one_before: true, one_after: false };
    const EACH: Around = Around { one_before: true, one_after: true };

    #[test]
    fn without_one_two_sets_of_pictures_are_swapped_as_before() {
        let (mut sets, mut middle) = (Sets::default(), Middle::default());
        let (mut now, mut spare, mut made) = (None, None, 0);
        for image in 0..9 {
            assert!(!middle.title_comes(NONE));
            let of = middle.sets(sets.there());
            assert_eq!((of, first_kept(image, of)), (SETS, image), "image {image}");
            std::mem::swap(&mut now, &mut spare);
            let before = *now.get_or_insert_with(|| {
                made += 1;
                made
            });
            assert_eq!(sets.takes(of), (before, Vec::new()), "image {image}");
        }
        let mut one_alone = Sets { now: None, others: VecDeque::from([7]), made: 7 };
        assert_eq!((one_alone.takes(SETS), one_alone.there()), ((7, Vec::new()), 1), "what the swap did when a set was missing");
    }

    #[test]
    fn two_more_sets_join_the_turns_for_it_and_leave_them_later() {
        let (mut sets, mut middle, mut last) = (Sets::default(), Middle::default(), HashMap::new());
        let mut image = 0;
        let mut goes = |sets: &mut Sets, of: usize| {
            let (now, let_go) = sets.takes(of);
            let kept = first_kept(image, of);
            image += 1;
            let before = last.insert(now, image);
            assert!(before.is_none_or(|before| before < kept), "image {image} writes over one that may still be shown: {before:?}");
            assert!(let_go.iter().all(|gone| last[gone] < kept), "image {image} lets go of one that may still be shown");
            (now, let_go.len())
        };
        for _ in 0..5 {
            middle.title_comes(NONE);
            let of = middle.sets(sets.there());
            goes(&mut sets, of);
        }
        let mut order = Vec::new();
        for _ in 0..6 {
            middle.title_comes(EACH);
            let of = middle.sets(sets.there());
            order.push(goes(&mut sets, of).0);
            order.push(goes(&mut sets, SETS_WITH_ONE).0);
        }
        assert_eq!(sets.made, 4, "{order:?}");
        assert!(order[4..].windows(5).all(|five| five[0] == five[4]), "each comes back after four images: {order:?}");
        for title in 1..=2 * LEFT_AFTER {
            middle.title_comes(NONE);
            let of = middle.sets(sets.there());
            let (_, let_go) = goes(&mut sets, of);
            assert_eq!((of, let_go), if title < LEFT_AFTER { (4, 0) } else { (2, if title == LEFT_AFTER { 2 } else { 0 }) }, "{title}");
        }
        assert_eq!(sets.there(), SETS);
    }

    #[test]
    fn a_set_taken_back_leaves_the_turns_as_they_were() {
        let mut sets = Sets { now: Some(4), others: VecDeque::from([1, 2, 3]), made: 4 };
        assert_eq!(sets.takes(SETS_WITH_ONE), (1, Vec::new()));
        let unused = std::mem::replace(&mut sets.now, sets.others.pop_back());
        unused.into_iter().for_each(|unused| sets.others.push_front(unused));
        assert_eq!((sets.now, sets.others), (Some(4), VecDeque::from([1, 2, 3])));
    }

    #[test]
    fn the_generator_begins_anew_only_when_the_image_before_is_not_the_one_it_took() {
        let mut middle = Middle::default();
        let mut title = |around: Around, taken: bool| {
            let after_one = middle.title_comes(around);
            middle.given = taken;
            begins_anew(around, after_one)
        };
        assert!(!title(NONE, false), "the title's images alone");
        assert!(!title(FIRST, true), "the first one comes after this image");
        assert!(!title(EACH, true), "each took the one before");
        assert!(!title(EACH, false), "this one took it, the next one in the middle is drawn and not given");
        assert!(title(EACH, true), "what leads to that one cannot follow an image it never took");
        assert!(!title(LAST, false), "the last one was taken");
        assert!(!title(NONE, false), "none was drawn since");
        assert!(!title(NONE, true), "again the title's images alone");
        assert!(title(NONE, false), "it took one this image does not lead to");
    }

    #[test]
    fn three_left_in_a_row_let_the_mode_rest() {
        let mut middle = Middle::default();
        assert_eq!([(); 4].map(|()| middle.left()), [false, false, true, false]);
        middle.in_vain = 0;
        assert_eq!([(); 3].map(|()| middle.left()), [false, false, true]);
    }

    #[test]
    fn a_step_shows_its_four_pictures_a_quarter_of_it_apart() {
        let ms = |ms: u64| Duration::from_millis(ms);
        let (start, interval, each) = (Instant::now() + ms(1_000), ms(32), 1);
        let step = between(interval, true) / (each + 1);
        assert_eq!(step, ms(8));
        for takes in [ms(3), ms(9), ms(15), ms(20)] {
            let (mut rhythm, mut middle, mut shown) = (cadence::Cadence::default(), Middle::default(), Vec::<Instant>::new());
            for title in 0..12 {
                let at = start + interval * title;
                for (of_the_middle, called, made) in [(false, at, at + ms(11)), (true, at + ms(1), at + ms(11) + takes)] {
                    let by = cadence::reuse_by(called, interval, step);
                    let made = shown.last().map_or(made, |&last| made.max(last));
                    let begins = middle.series_begins(made, of_the_middle, step * (each + 1));
                    for nth in 0..=each {
                        let due = cadence::due_from(rhythm, [begins, made], nth, each, step, by);
                        rhythm = cadence::Cadence::shown_at(due, due);
                        shown.push(due);
                    }
                }
            }
            let gaps: Vec<Duration> = shown.windows(2).skip(8).map(|two| two[1] - two[0]).collect();
            assert!(gaps.iter().all(|&gap| gap == step), "{takes:?}: {gaps:?}");
        }
    }

    #[test]
    fn the_line_tells_how_many_were_given_and_why_the_others_were_not() {
        let left = [(Left::NotFollowed, 1), (Left::Paused, 0), (Left::Memory, 2)];
        assert_eq!(
            said(40, &left, 3),
            "40 of them given to the generator since the last line, drawn and not given: 1 as the generator had not taken the \
             image before it, 2 as the card has no room for its pictures; 3 times it began anew for one \
             (COROQ_MIDDLE_IMAGE_GENERATED)"
        );
        assert!(said(5, &[(Left::Paused, 0)], 0).contains("drawn and not given: none; 0 times"));
    }
}
