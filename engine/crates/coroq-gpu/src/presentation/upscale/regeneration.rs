// SPDX-License-Identifier: GPL-3.0-or-later

use super::{dlss, ffx, rr};
use crate::host::HostList;
use crate::host::middle::AskedAgain;
use crate::presentation::between::CameraStep;
use crate::presentation::framegen::dlssfg;
use crate::raytracing::structures::{Standing, standing};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, OnceLock};
use windows::Win32::Graphics::Direct3D12::{ID3D12DescriptorHeap, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

mod pass;
mod sdk;

static SETTING: AtomicBool = AtomicBool::new(false);
static WATCH: AtomicBool = AtomicBool::new(false);
static PROVIDER: OnceLock<(u32, String)> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU64 = AtomicU64::new(0);
static UNANSWERED: AtomicU64 = AtomicU64::new(0);

const PRESENT_SLACK: u64 = 2;
const UNANSWERED_MOST: u64 = 90;

fn supports(vendor: u32, device: u32, win11: bool, sm66: bool) -> bool {
    crate::pipeline::is_rdna4(vendor, device) && win11 && sm66
}

pub fn forced() -> Option<bool> {
    static SWITCH: OnceLock<Option<bool>> = OnceLock::new();
    *SWITCH.get_or_init(|| {
        match rr::parse_switch(std::env::var("COROQ_FSR_RR").ok().as_deref()) {
            Some(rr::Switch::Auto) => None,
            Some(rr::Switch::On) => Some(true),
            _ => Some(false),
        }
    })
}

pub fn asked() -> bool {
    forced().unwrap_or_else(|| SETTING.load(Relaxed))
}

pub(crate) fn windows_runs_it() -> bool {
    let os = crate::platform::windows();
    os.windows11() && !os.simulated
}

pub(crate) fn asked_on(vendor: u32, device: u32) -> bool {
    asked() && crate::pipeline::is_rdna4(vendor, device) && windows_runs_it()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptOut {
    UntilNextStart,
    SharedMemory,
    SmallCard,
}

pub fn kept_out() -> Option<KeptOut> {
    (asked() && provider().is_some() && !failed())
        .then(crate::memory::card_budget::pool_sharing::keeps_regeneration_out)
        .flatten()
}

fn say_kept_out() {
    static SAID: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    let Some(why) = kept_out() else { return };
    if SAID[why as usize].swap(true, Relaxed) {
        return;
    }
    tracing::info!(
        "FSR Ray Regeneration kept out: {}",
        match why {
            KeptOut::UntilNextStart => "it was asked for after this start was decided: it runs from the next one",
            KeptOut::SharedMemory => "the alias pool's host copies share memory, as asked",
            KeptOut::SmallCard => "with ray tracing and a budget under 10 GB, it has not been played yet",
        }
    );
}

pub fn set_setting(on: bool) {
    SETTING.store(on, Relaxed);
    refresh();
}

pub fn provider() -> Option<(u32, &'static str)> {
    PROVIDER.get().map(|(id, name)| (*id, name.as_str()))
}

pub fn failed() -> bool {
    FAILED.load(Relaxed)
}

pub fn running() -> bool {
    let last = LAST.load(Relaxed);
    watching() && last != 0 && crate::submission::frame::current().saturating_sub(last) <= PRESENT_SLACK
}

pub fn relied_on() -> bool {
    watching() && dlss::upscaler() == dlss::FSR && matches!(standing(), Standing::On) && answers()
}

fn answers() -> bool {
    UNANSWERED.load(Relaxed) < UNANSWERED_MOST
}

pub(super) fn prepare() {
    let vendor = crate::host::vendor();
    let device = crate::host::device_id();
    if !crate::pipeline::is_rdna4(vendor, device) {
        return;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    if supports(vendor, device, windows_runs_it(), crate::platform::shader_model_6_6(&host.device))
        && let Some(name) = sdk::provider()
    {
        tracing::info!(%name, device, "FSR Ray Regeneration offered");
        let _ = PROVIDER.set((device, name));
        refresh();
    }
}

fn refresh() {
    let on = asked() && provider().is_some() && !failed();
    WATCH.store(on, Relaxed);
    if !on {
        LAST.store(0, Relaxed);
        UNANSWERED.store(0, Relaxed);
    }
}

pub(super) fn watching() -> bool {
    WATCH.load(Relaxed)
}

fn eligible(request: bool, supported: bool, rt: bool, shared: bool, flags: u32) -> bool {
    request
        && supported
        && rt
        && !shared
        && flags == (dlss::FFX_HDR | dlss::FFX_DEPTH_INVERTED | dlss::FFX_AUTO_EXPOSURE)
}

#[derive(Clone, Copy)]
struct Frame {
    matrices: rr::Matrices,
    position: [f32; 3],
    bounds: [f32; 2],
    jitter: [f32; 2],
    index: u64,
    serial: u32,
    size: [u32; 2],
}

impl Frame {
    fn slot(&self) -> usize {
        self.serial as usize & 1
    }

    fn half_a_step_on(&self, serial: u32, camera: &CameraStep) -> Frame {
        let matrices = rr::Matrices {
            world_to_view: self.matrices.world_to_view_after(camera),
            view_to_clip: self.matrices.view_to_clip_after(camera),
            ..self.matrices
        };
        let position = std::array::from_fn(|i| (f64::from(self.position[i]) + camera.by[i]) as f32);
        Frame { matrices, position, serial, ..*self }
    }

    fn follows(&self, before: &Self) -> bool {
        let travel: f32 = (0..3)
            .map(|i| (self.position[i] - before.position[i]).powi(2))
            .sum();
        let facing = |axis: usize| -> f32 {
            self.matrices.world_to_view[..3]
                .iter()
                .zip(&before.matrices.world_to_view)
                .map(|(now, old)| now[axis] * old[axis])
                .sum()
        };
        let close = |now: f32, old: f32, by: f32| (now / old - 1.0).abs() < by;
        self.index.checked_sub(before.index).is_some_and(|gap| gap <= PRESENT_SLACK)
            && self.size == before.size
            && travel < 25.0
            && facing(1) > 0.94
            && facing(2) > 0.94
            && (0..2).all(|i| {
                close(self.matrices.view_to_clip[i][i], before.matrices.view_to_clip[i][i], 0.05)
                    && close(self.bounds[i], before.bounds[i], 0.01)
            })
    }
}

pub(super) struct Inputs<'a> {
    pub textures: [&'a ID3D12Resource; 3],
    pub dispatch: rr::Dispatch,
    pub flags: u32,
    pub reset: bool,
    pub jitter: [f32; 2],
}

type Answers = Box<dyn Fn(&ffx::Header) -> u32 + Send + Sync>;
type Tables = [ID3D12DescriptorHeap; 2];

struct Pipeline {
    size: [u32; 2],
    pass: pass::Pass,
    answers: Answers,
}

impl Pipeline {
    fn record(
        &self,
        list: &ID3D12GraphicsCommandList,
        inputs: &pass::Inputs<'_>,
        tables: &Tables,
        now: &Frame,
        previous: Option<&Frame>,
    ) -> Result<Option<ffx::Resource>, String> {
        match self.pass.record(list, inputs, tables, now, previous, &self.answers) {
            ffx::OK => Ok(previous.is_some().then(|| ffx::resource(&self.pass.output, ffx::STATE_COMPUTE_READ))),
            refused => Err(format!("dispatch refused ({refused})")),
        }
    }
}

pub(super) struct Again {
    pipeline: Arc<Pipeline>,
    textures: [ID3D12Resource; 3],
    formats: [DXGI_FORMAT; 3],
    guides: [ID3D12Resource; 3],
    serial: u32,
}

unsafe impl Send for Again {}

#[derive(Default)]
pub(super) struct Stage {
    pipeline: Option<Arc<Pipeline>>,
    building: Option<Receiver<Result<Arc<Pipeline>, String>>>,
    previous: Option<Frame>,
    serial: u32,
    evaluations: u64,
    corrections: u64,
    again: Option<Again>,
    in_the_middle: u64,
}

impl Stage {
    fn stop(&mut self, reason: String) {
        tracing::warn!(%reason, "FSR Ray Regeneration disabled for this run");
        self.pipeline = None;
        FAILED.store(true, Relaxed);
        refresh();
    }

    pub(super) fn select(slot: &mut Option<Self>, watching: bool) -> Option<&mut Self> {
        if watching {
            return Some(slot.get_or_insert_with(Self::default));
        }
        if slot.is_some() {
            *slot = None;
        }
        None
    }

    pub(super) fn skip(&mut self) {
        self.previous = None;
    }

    fn start(&mut self, size: [u32; 2]) -> Result<(), String> {
        let device = crate::host::host().ok_or("no device")?.device.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("coroq-fsr-denoiser".into())
            .spawn(move || {
                let build = || -> Result<Arc<Pipeline>, String> {
                    rr::prepare_regeneration_guides(size)?;
                    let pass = pass::Pass::new(&device, size).map_err(|e| e.to_string())?;
                    let model = sdk::Model::new(size)?;
                    let answers = Box::new(move |header: &ffx::Header| model.record(header));
                    Ok(Arc::new(Pipeline { size, pass, answers }))
                };
                let _ = tx.send(build());
            })
            .map_err(|e| e.to_string())?;
        self.building = Some(rx);
        Ok(())
    }

    fn poll(&mut self, size: [u32; 2]) -> Result<(), String> {
        let Some(rx) = &self.building else {
            return Ok(());
        };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => Err("denoiser worker stopped".to_owned()),
            Ok(result) => result,
        };
        self.building = None;
        let ready = result?;
        if ready.size == size {
            self.pipeline = Some(ready);
        }
        Ok(())
    }

    pub(super) fn complete(&mut self, success: bool, applied: bool) {
        if applied {
            UNANSWERED.store(0, Relaxed);
        } else {
            UNANSWERED.fetch_add(1, Relaxed);
        }
        if !success {
            self.previous = None;
        }
        let Some(now) = &self.previous else {
            LAST.store(0, Relaxed);
            return;
        };
        LAST.store(if applied { now.index } else { 0 }, Relaxed);
        self.evaluations += 1;
        self.corrections += u64::from(applied);
        if self.evaluations == 1 || self.evaluations.is_multiple_of(120) {
            tracing::info!(
                evaluated = self.evaluations,
                accumulated = self.corrections,
                for_the_image_in_the_middle = self.in_the_middle,
                size = ?now.size,
                "FSR Ray Regeneration: estimated lighting"
            );
        }
    }

    pub(super) fn goes_again(&mut self) -> Option<Again> {
        self.again.take()
    }

    pub(super) fn record(
        &mut self,
        [list, goes_on]: [&HostList; 2],
        state: &mut crate::submission::draw::State,
        input: Inputs<'_>,
    ) -> Option<ffx::Resource> {
        self.again = None;
        let before = self.previous.take();
        let d = &input.dispatch;
        if !eligible(
            watching(),
            provider().is_some(),
            matches!(standing(), Standing::On),
            crate::memory::card_budget::pool_sharing::regeneration_stays_out(),
            input.flags,
        ) || !input.jitter.iter().all(|j| j.abs() <= 1.0)
            || d.render[0] > 3840
            || d.render[1] > 2160
            || !d.planes.iter().all(|v| v.is_finite())
        {
            say_kept_out();
            return None;
        }
        let formats =
            dlss::lighting::view_formats(input.textures.map(|t| unsafe { t.GetDesc() }), d.render)?;
        let camera = dlssfg::camera_now()?;
        let matrices = rr::matrices(&camera, d.planes, d.fov, d.depth_inverted)?;
        let now = Frame {
            matrices,
            position: std::array::from_fn(|i| camera.matrix[3][i]),
            bounds: [camera.near.min(camera.far), camera.near.max(camera.far)],
            jitter: input.jitter,
            index: crate::submission::frame::current(),
            serial: self.serial,
            size: d.render,
        };
        let previous = before
            .as_ref()
            .filter(|old| !input.reset && now.follows(old));
        let device = &crate::host::host()?.device;
        let size = d.render;
        if let Err(e) = self.poll(size) {
            self.stop(e);
            return None;
        }
        if self.building.is_some() {
            return None;
        }
        if self.pipeline.as_ref().is_none_or(|p| p.size != size) {
            self.pipeline = None;
            let figures = crate::memory::card_budget::figures()?;
            let need = (64 << 20) + u64::from(size[0]) * u64::from(size[1]) * 288;
            if rr::has_room(Some((figures.budget, figures.used)), need)
                && rr::has_regeneration_sources(d)
                && let Err(e) = self.start(size)
            {
                self.stop(e);
            }
            return None;
        }
        let pipeline = self.pipeline.as_ref()?.clone();
        let guides = rr::regeneration_guides(list, state, d, &matrices)?;
        let inputs = pass::Inputs {
            textures: input.textures,
            formats,
            guides: &guides,
            share: 1.0,
        };
        let tables = match pipeline
            .pass
            .tables(device, &inputs, now.slot())
        {
            Ok(tables) => tables,
            Err(e) => {
                self.stop(e.to_string());
                return None;
            }
        };
        for table in &tables {
            goes_on.keep(table);
        }
        goes_on.hold(Box::new(pipeline.clone()));
        crate::diag::card_time::own(goes_on, "layer: FSR Ray Regeneration");
        let output = pipeline.record(&goes_on.list, &inputs, &tables, &now, previous);
        crate::diag::card_time::own(goes_on, "layer: FSR upscaling");
        let output = match output {
            Ok(output) => output,
            Err(e) => {
                self.stop(e);
                return None;
            }
        };
        self.again = Some(Again { pipeline, textures: input.textures.map(Clone::clone), formats, guides, serial: now.serial });
        self.serial = self.serial.wrapping_add(1);
        self.previous = Some(now);
        output
    }

    pub(super) fn called_again(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        again: &Again,
        exact: Option<&ID3D12Resource>,
        asked: &AskedAgain,
    ) -> Option<ffx::Resource> {
        let device = &crate::host::host()?.device;
        let (output, tables) = self.recorded_again(device, list, again, exact, asked)?;
        crate::host::retire((again.pipeline.clone(), tables));
        Some(output)
    }

    fn recorded_again(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        again: &Again,
        exact: Option<&ID3D12Resource>,
        asked: &AskedAgain,
    ) -> Option<(ffx::Resource, Tables)> {
        let titles = self.previous.filter(|titles| titles.serial == again.serial)?;
        let now = titles.half_a_step_on(self.serial, &asked.camera);
        if !now.follows(&titles) {
            return None;
        }
        let [color, depth, motion] = again.textures.each_ref();
        let inputs = pass::Inputs {
            textures: [color, depth, exact.unwrap_or(motion)],
            formats: again.formats,
            guides: &again.guides,
            share: if exact.is_some() { 1.0 } else { asked.share },
        };
        let recorded = again.pipeline.pass.tables(device, &inputs, now.slot()).map_err(|e| e.to_string()).and_then(|tables| {
            let output = again.pipeline.record(list, &inputs, &tables, &now, Some(&titles))?;
            Ok((output, tables))
        });
        match recorded {
            Ok((output, tables)) => {
                self.serial = self.serial.wrapping_add(1);
                self.previous = Some(now);
                self.in_the_middle += 1;
                Some((output?, tables))
            }
            Err(e) => {
                self.previous = None;
                self.stop(e);
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presentation::upscale::rr::bench::{Bench, half};
    use std::sync::Mutex;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT};

    const SIDE: u32 = 16;
    const HALF_ONE: u16 = 0x3c00;
    const HALF_FOUR: u16 = 0x4400;
    const HALF_SIX: u16 = 0x4600;

    struct Drawn {
        told: Vec<sdk::Told>,
        velocity: [f32; 4],
        output: [f32; 4],
        by: [f32; 3],
        titles: Frame,
        middle: Frame,
    }

    fn the_image_in_the_middle(exact: bool, camera: CameraStep) -> Option<Drawn> {
        let mut bench = Bench::new();
        let device = bench.device.clone();
        let size = [SIDE; 2];
        let color = bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [HALF_ONE; 4]);
        let depth = bench.picture(DXGI_FORMAT_R32_FLOAT, size, |_, _| 0.01f32);
        let motion = bench.picture(DXGI_FORMAT_R16G16_FLOAT, size, |_, _| [HALF_FOUR, 0]);
        let worked_out = bench.picture(DXGI_FORMAT_R16G16_FLOAT, size, |_, _| [HALF_SIX, 0]);
        let guides = [(); 3].map(|()| bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [HALF_ONE; 4]));
        let told: Arc<Mutex<Vec<sdk::Told>>> = Arc::default();
        let tells = told.clone();
        let answers = Box::new(move |header: &ffx::Header| {
            tells.lock().unwrap().push(sdk::told(header));
            ffx::OK
        });
        let pass = pass::Pass::new(&device, size).expect("the pass");
        let pipeline = Arc::new(Pipeline { size, pass, answers });
        let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
        let titles = Frame { serial: 6, size, ..frame(100, 10.0, 0.0, 10.0, 60.0, PLANES) };
        let inputs = pass::Inputs { textures: [&color, &depth, &motion], formats, guides: &guides, share: 1.0 };
        let of_the_title = pipeline.pass.tables(&device, &inputs, titles.slot()).expect("its tables");
        let first = pipeline.record(&bench.list, &inputs, &of_the_title, &titles, None).expect("an answer");
        assert!(first.is_none(), "nothing came before the first one");
        let mut stage = Stage { previous: Some(titles), serial: 7, ..Stage::default() };
        let textures = [&color, &depth, &motion].map(Clone::clone);
        let again = Again { pipeline: pipeline.clone(), textures, formats, guides: guides.clone(), serial: 6 };
        let asked = AskedAgain { share: 0.5, by: 0.5, camera };
        let recorded = stage.recorded_again(&device, &bench.list, &again, exact.then_some(&worked_out), &asked);
        let Some((_, _tables)) = recorded else {
            assert!(told.lock().unwrap().len() == 1 && stage.serial == 7, "nothing of it was asked for");
            assert_eq!(stage.previous.map(|frame| frame.serial), Some(6), "the title's next goes on from the title's");
            return None;
        };
        assert_eq!((stage.serial, stage.in_the_middle), (8, 1));
        let texels = bench.read::<[u16; 4]>(&[&pipeline.pass.motion, &pipeline.pass.output]);
        let at = (SIDE * SIDE / 2 + SIDE / 4) as usize;
        let [velocity, output] = [0, 1].map(|n: usize| texels[n][at].map(half));
        let told = told.lock().unwrap().clone();
        let by = camera.by.map(|by| by as f32);
        Some(Drawn { told, velocity, output, by, titles, middle: stage.previous.expect("the next one goes on from it") })
    }

    fn a_step() -> CameraStep {
        let (s, c) = 3f64.to_radians().sin_cos();
        CameraStep { by: [0.4, -0.1, 0.2], turned: [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]], ..CameraStep::NONE }
    }

    #[test]
    fn the_image_in_the_middle_is_cleaned_after_the_title_s_and_leads_to_its_next() {
        for (exact, across) in [(false, 2.0), (true, 6.0)] {
            let drawn = the_image_in_the_middle(exact, a_step()).expect("an answer");
            let [first, second] = drawn.told[..] else { panic!("{:?}", drawn.told) };
            assert!(first.begins_anew && !second.begins_anew && [first.frame, second.frame] == [6, 7]);
            assert!((0..3).all(|n| (second.camera_delta[n] + drawn.by[n]).abs() < 1e-4), "{:?}", second.camera_delta);
            assert_ne!(first.view, second.view, "seen from where the image in the middle is");
            assert_eq!(second.view, drawn.titles.matrices.world_to_view_after(&a_step()));
            assert_eq!(drawn.velocity, [across / SIDE as f32, 0.0, 0.0, 1.0], "it goes on from the depth of the title's image");
            assert_eq!(drawn.output, [1.0; 4], "a model that says nothing leaves the picture as it is");
            let next = Frame { index: 101, serial: 8, ..drawn.middle };
            assert!(next.follows(&drawn.middle) && next.slot() == drawn.titles.slot() && next.slot() != drawn.middle.slot());
        }
    }

    fn a_still_image_after_another_jitter(name: &str, follows: &str) -> Option<Vec<[f32; 4]>> {
        use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
        if !is_the_child() {
            in_a_process_with(module_path!(), name, true, &[("COROQ_LAST_IMAGE_JITTER", follows)]);
            return None;
        }
        let mut bench = Bench::new();
        let (device, size) = (bench.device.clone(), [SIDE; 2]);
        let color = bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [HALF_ONE; 4]);
        let motion = bench.picture(DXGI_FORMAT_R16G16_FLOAT, size, |_, _| [0u16; 2]);
        let guides = [(); 3].map(|()| bench.picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, |_, _| [HALF_ONE; 4]));
        let jitters = [[-0.5f32, 0.5], [0.5, -0.5]];
        let seen = jitters.map(|[right, down]| {
            bench.picture(DXGI_FORMAT_R32_FLOAT, size, |x, y| {
                let still = [x as f32 + 0.5 - right, y as f32 + 0.5 - down];
                0.001 * 1.05f32.powf(still[0] + 3.0 * still[1])
            })
        });
        let pass = pass::Pass::new(&device, size).expect("the pass");
        let pipeline = Arc::new(Pipeline { size, pass, answers: Box::new(|_: &ffx::Header| ffx::OK) });
        let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
        let mut last: Option<Frame> = None;
        let mut kept = Vec::new();
        for (n, depth) in seen.iter().enumerate() {
            let one = frame(100 + n as u64, 0.0, 0.0, 10.0, 60.0, PLANES);
            let now = Frame { serial: 6 + n as u32, size, jitter: jitters[n], ..one };
            let inputs = pass::Inputs { textures: [&color, depth, &motion], formats, guides: &guides, share: 1.0 };
            let tables = pipeline.pass.tables(&device, &inputs, now.slot()).expect("its tables");
            pipeline.record(&bench.list, &inputs, &tables, &now, last.as_ref()).expect("an answer");
            last = Some(now);
            kept.push(tables);
        }
        let texels = bench.read::<[u16; 4]>(&[&pipeline.pass.motion]).remove(0);
        let inside = |at: &usize| [at % SIDE as usize, at / SIDE as usize].iter().all(|n| (1..SIDE as usize - 1).contains(n));
        Some((0..texels.len()).filter(inside).map(|at| texels[at].map(half)).collect())
    }

    #[test]
    fn a_point_of_a_still_image_is_found_again_where_the_last_jitter_put_it() {
        let name = "a_point_of_a_still_image_is_found_again_where_the_last_jitter_put_it";
        let Some(velocity) = a_still_image_after_another_jitter(name, "1") else { return };
        assert!(velocity.iter().all(|[_, _, dz, follows]| *follows == 1.0 && dz.abs() < 1e-3), "{velocity:?}");
    }

    #[test]
    fn on_the_other_side_of_the_jitter_no_point_of_a_still_image_is_found_again() {
        let name = "on_the_other_side_of_the_jitter_no_point_of_a_still_image_is_found_again";
        let Some(velocity) = a_still_image_after_another_jitter(name, "0") else { return };
        assert!(velocity.iter().all(|[.., follows]| *follows == 0.0), "{velocity:?}");
    }

    #[test]
    fn a_leap_of_the_camera_leaves_the_image_in_the_middle_out() {
        assert!(the_image_in_the_middle(false, CameraStep { by: [40.0, 0.0, 0.0], ..CameraStep::NONE }).is_none());
    }

    fn frame(index: u64, yaw: f32, roll: f32, x: f32, fov: f32, planes: [f32; 2]) -> Frame {
        let (s, c) = yaw.to_radians().sin_cos();
        let (rs, rc) = roll.to_radians().sin_cos();
        let (right, up, back) = ([c, 0.0, -s], [0.0, 1.0, 0.0], [s, 0.0, c]);
        let turn = |a: [f32; 3], b: [f32; 3], u: f32, v: f32| -> [f32; 4] {
            std::array::from_fn(|i| if i < 3 { a[i] * u + b[i] * v } else { 0.0 })
        };
        let camera = dlssfg::Camera {
            matrix: [turn(right, up, rc, rs), turn(up, right, rc, -rs), turn(back, up, 1.0, 0.0), [x, 20.0, 30.0, 1.0]],
            near: planes[0],
            far: planes[1],
            fov_degrees: fov,
            aspect: 16.0 / 9.0,
        };
        Frame {
            matrices: rr::matrices(&camera, planes, fov.to_radians(), true).expect("a camera"),
            position: [x, 20.0, 30.0],
            bounds: planes,
            jitter: [0.0; 2],
            index,
            serial: 0,
            size: [2560, 1440],
        }
    }

    const PLANES: [f32; 2] = [0.1, 5000.0];

    #[test]
    fn the_history_outlives_the_present_count_s_slack() {
        let before = frame(100, 0.0, 0.0, 10.0, 60.0, PLANES);
        for (now, keeps) in [(99, false), (100, true), (101, true), (102, true), (103, false)] {
            assert_eq!(frame(now, 0.0, 0.0, 10.0, 60.0, PLANES).follows(&before), keeps, "{now}");
        }
    }

    #[test]
    fn a_fast_turn_or_a_zoom_step_keeps_the_history_and_a_cut_drops_it() {
        let before = frame(100, 0.0, 0.0, 10.0, 60.0, PLANES);
        let next = |yaw, roll, x, fov, planes| frame(101, yaw, roll, x, fov, planes).follows(&before);
        assert!(next(15.0, 0.0, 10.0, 60.0, PLANES));
        assert!(next(0.0, 15.0, 10.0, 60.0, PLANES));
        assert!(next(0.0, 0.0, 14.0, 60.0, PLANES));
        assert!(next(0.0, 0.0, 10.0, 61.5, PLANES));
        assert!(!next(25.0, 0.0, 10.0, 60.0, PLANES));
        assert!(!next(0.0, 25.0, 10.0, 60.0, PLANES));
        assert!(!next(0.0, 0.0, 16.0, 60.0, PLANES));
        assert!(!next(0.0, 0.0, 10.0, 70.0, PLANES));
        assert!(!next(0.0, 0.0, 10.0, 60.0, [0.2, 5000.0]));
    }

    #[test]
    fn a_long_run_of_images_without_an_answer_is_not_relied_on() {
        let mut stage = Stage::default();
        for _ in 1..UNANSWERED_MOST {
            stage.complete(true, false);
            assert!(answers(), "a cut or a model being made");
        }
        stage.complete(true, false);
        assert!(!answers());
        stage.complete(true, true);
        assert!(answers());
    }

    #[test]
    fn another_render_size_drops_the_history() {
        let before = frame(100, 0.0, 0.0, 10.0, 60.0, PLANES);
        let now = Frame { size: [1920, 1080], ..frame(101, 0.0, 0.0, 10.0, 60.0, PLANES) };
        assert!(!now.follows(&before));
    }
}
