// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{self, Read as _};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{DXGI_STATUS_OCCLUDED, E_OUTOFMEMORY, LUID};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};

use super::super::*;
use super::tearing::Timing;
use crate::host::present_queue::{PresentQueue, StandIns};

const SAYS: &str = "other screen: ";
const LIMIT: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(5);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const GAVE_UP: i32 = 4;
const IMAGES: u32 = 4;

static CLOSED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::host) struct Place {
    pub(in crate::host) card: LUID,
    pub(in crate::host) area: [i32; 4],
    pub(in crate::host) seen: bool,
}

impl Place {
    fn words(&self) -> Vec<String> {
        let numbers = [i64::from(self.card.HighPart), i64::from(self.card.LowPart)].into_iter().chain(self.area.map(i64::from));
        numbers.chain([i64::from(self.seen)]).map(|number| number.to_string()).collect()
    }

    fn read(words: impl Iterator<Item = String>) -> Option<Self> {
        let numbers: Vec<i64> = words.map(|word| word.trim().parse().ok()).collect::<Option<_>>()?;
        let &[high, low, x, y, width, height, seen] = numbers.as_slice() else { return None };
        let card = LUID { LowPart: u32::try_from(low).ok()?, HighPart: i32::try_from(high).ok()? };
        let mut area = [0; 4];
        for (side, number) in area.iter_mut().zip([x, y, width, height]) {
            *side = i32::try_from(number).ok()?;
        }
        (area[2] > 1 && area[3] > 1).then_some(Self { card, area, seen: seen == 1 })
    }

    fn stages(&self) -> [[i32; 4]; 2] {
        let [x, y, width, height] = self.area;
        [[x + width / 4, y + height / 4, width / 2, height / 2], self.area]
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(in crate::host) enum Answer {
    Took(String),
    Refused(String),
    NotTried(String),
}

impl Answer {
    const KINDS: [(&str, fn(String) -> Answer); 3] =
        [("took, ", Self::Took), ("refused, ", Self::Refused), ("not tried, ", Self::NotTried)];

    fn line(&self) -> String {
        let (kind, said) = match self {
            Self::Took(said) => (Self::KINDS[0].0, said),
            Self::Refused(said) => (Self::KINDS[1].0, said),
            Self::NotTried(said) => (Self::KINDS[2].0, said),
        };
        format!("{SAYS}{kind}{said}")
    }

    fn read(told: &str) -> Option<Self> {
        let told = told.lines().find_map(|line| line.split_once(SAYS))?.1;
        Self::KINDS.iter().find_map(|(kind, of)| told.strip_prefix(kind).map(|said| of(said.trim().to_owned())))
    }
}

pub(in crate::host) fn tried(place: &Place) -> Answer {
    match started(place) {
        Ok(child) => watched(child, limit()),
        Err(e) => Answer::NotTried(format!("the trial's process did not start: {e}")),
    }
}

fn started(place: &Place) -> io::Result<Child> {
    use std::os::windows::process::CommandExt as _;
    #[cfg(not(test))]
    let mut command = its_process(place)?;
    #[cfg(test)]
    let mut command = tests::its_process(place)?;
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()
}

#[cfg(not(test))]
fn its_process(place: &Place) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg("--try-other-screen").args(place.words());
    Ok(command)
}

fn limit() -> Duration {
    #[cfg(test)]
    if let Some(limit) = tests::limit_for_test() {
        return limit;
    }
    LIMIT
}

fn watched(mut child: Child, limit: Duration) -> Answer {
    let began = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if began.elapsed() < limit => std::thread::sleep(LOOK),
            Ok(None) => break Err(format!("no answer in {} s", limit.as_secs_f32())),
            Err(e) => break Err(format!("the trial's process is not followed any more: {e}")),
        }
    };
    if let Err(why) = ended {
        let _ = child.kill();
        return Answer::Refused(why);
    }
    let mut told = String::new();
    let read = child.stdout.take().map(|mut out| out.read_to_string(&mut told));
    match (Answer::read(&told), ended) {
        (Some(Answer::Took(_)), Ok(status)) if !status.success() => Answer::Refused(format!("its process then ended with {status}")),
        (Some(answer), _) => answer,
        (None, Ok(status)) => Answer::Refused(format!("its process ended with {status} and without an answer ({read:?})")),
        (None, Err(why)) => Answer::Refused(why),
    }
}

pub fn plays(words: impl Iterator<Item = String>) -> bool {
    std::thread::spawn(|| {
        std::thread::sleep(LIMIT + Duration::from_secs(2));
        std::process::exit(GAVE_UP);
    });
    let mut trial = None;
    let answer = match Place::read(words) {
        Some(place) => plays_on(&place, &mut trial),
        None => Answer::NotTried("the place asked for is not read".to_owned()),
    };
    println!("{}", answer.line());
    matches!(answer, Answer::Took(_))
}

fn plays_on(place: &Place, trial: &mut Option<Trial>) -> Answer {
    super::super::without_device();
    let trial = match unsafe { Trial::new(place) } {
        Ok(made) => trial.insert(made),
        Err(e) => return before_the_first_image(&e),
    };
    for (stage, area) in place.stages().into_iter().enumerate() {
        if stage > 0
            && let Err(e) = unsafe { trial.moves(area) }
        {
            return stopped_by(&e, format!("the swap chain's new size: {}", trial.told(&e)));
        }
        for image in 1..=IMAGES {
            let which = || format!("image {image} of {IMAGES} at {}x{}", area[2], area[3]);
            match unsafe { trial.shows() } {
                Ok(status) if nobody_sees(status, place.seen) => {
                    return Answer::NotTried(format!("{}: Windows shows nothing there, the screen is off or locked", which()));
                }
                Ok(_) => {}
                Err(e) => return stopped_by(&e, format!("{}: {}", which(), trial.told(&e))),
            }
            if CLOSED.load(Ordering::Relaxed) {
                return Answer::NotTried("its window was closed".to_owned());
            }
        }
    }
    trial.queue.idle();
    match trial.stands() {
        Ok(()) => Answer::Took(format!("{} images, {}", 2 * IMAGES, trial.counted())),
        Err(e) => Answer::Refused(format!("after the last image: {}", trial.told(&e))),
    }
}

fn nobody_sees(status: windows::core::HRESULT, seen: bool) -> bool {
    seen && status == DXGI_STATUS_OCCLUDED
}

fn stopped_by(error: &windows::core::Error, said: String) -> Answer {
    if error.code() == E_OUTOFMEMORY { Answer::NotTried(said) } else { Answer::Refused(said) }
}

fn before_the_first_image(error: &windows::core::Error) -> Answer {
    let said = format!("before the first image: {:#010x} {}", error.code().0 as u32, error.message());
    match error.code() {
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_RESET | DXGI_ERROR_DEVICE_HUNG => Answer::Refused(said),
        DXGI_ERROR_DRIVER_INTERNAL_ERROR | DXGI_ERROR_INVALID_CALL => Answer::Refused(said),
        DXGI_ERROR_ACCESS_DENIED | DXGI_ERROR_UNSUPPORTED => Answer::Refused(said),
        _ => Answer::NotTried(said),
    }
}

struct Trial {
    window: HWND,
    seen: bool,
    size: [u32; 2],
    device: ID3D12Device,
    graphics: ID3D12CommandQueue,
    fence: ID3D12Fence,
    drawn: u64,
    targets: ID3D12DescriptorHeap,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
    queue: PresentQueue,
    stand_ins: StandIns,
    timing: Timing,
    chain: IDXGISwapChain3,
}

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

fn size_of_area([_, _, width, height]: [i32; 4]) -> [u32; 2] {
    [width.max(1) as u32, height.max(1) as u32]
}

fn black_window([x, y, width, height]: [i32; 4], seen: bool) -> windows::core::Result<HWND> {
    unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            WM_CLOSE => CLOSED.store(true, Ordering::Relaxed),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            _ => return unsafe { DefWindowProcW(window, message, w, l) },
        }
        LRESULT(0)
    }
    const NAME: PCWSTR = w!("CoroqOtherScreen");
    unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(handle),
            hInstance: instance.into(),
            lpszClassName: NAME,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let (called, instance) = (w!("Coroq"), Some(instance.into()));
        let window = CreateWindowExW(style, NAME, called, WS_POPUP | WS_DISABLED, x, y, width, height, None, None, instance, None)?;
        if seen {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        Ok(window)
    }
}

impl Trial {
    unsafe fn new(place: &Place) -> windows::core::Result<Self> {
        unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let card: IDXGIAdapter1 =
                if asked_device::asked() == Asked::Software { asked_device::software()? } else { factory.EnumAdapterByLuid(place.card)? };
            #[cfg(test)]
            layer_for_test::over_a_card_of_the_tests_own();
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&card, D3D_FEATURE_LEVEL_12_0, &mut device)?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            #[cfg(test)]
            layer_for_test::tells(&device);
            let graphics: ID3D12CommandQueue =
                device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })?;
            let queue = PresentQueue::new(&device, &graphics)?;
            let targets = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })?;
            let [first, _] = place.stages();
            let size = size_of_area(first);
            let window = black_window(first, place.seen)?;
            use crate::presentation::display::tearing as choice;
            let timing = Timing::new(choice::current(), crate::platform::supports_tearing(&factory), choice::sync_enabled());
            let desc = timing.descriptor(size[0], size[1], FORMAT, super::native_buffers().max(super::OWN_QUEUE_BUFFERS));
            let chain = factory.CreateSwapChainForHwnd(&queue.queue, window, &desc, None, None)?.cast()?;
            factory.MakeWindowAssociation(window, DXGI_MWA_NO_WINDOW_CHANGES | DXGI_MWA_NO_ALT_ENTER)?;
            Ok(Self {
                window,
                seen: place.seen,
                size,
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                device,
                graphics,
                drawn: 0,
                targets,
                lists: Vec::new(),
                queue,
                stand_ins: StandIns::default(),
                timing,
                chain,
            })
        }
    }

    unsafe fn moves(&mut self, area: [i32; 4]) -> windows::core::Result<()> {
        self.queue.idle();
        self.stands()?;
        let [x, y, width, height] = area;
        self.size = size_of_area(area);
        unsafe {
            SetWindowPos(self.window, None, x, y, width, height, SWP_NOACTIVATE | SWP_NOZORDER)?;
            self.answers_windows();
            self.chain.ResizeBuffers(0, self.size[0], self.size[1], DXGI_FORMAT_UNKNOWN, self.timing.chain_flags)
        }
    }

    unsafe fn shows(&mut self) -> windows::core::Result<windows::core::HRESULT> {
        let taken = self.stand_ins.take(&self.device, &self.queue, self.size, FORMAT);
        let (index, picture) = taken.ok_or_else(|| windows::core::Error::from(E_OUTOFMEMORY))?;
        self.stand_ins.before_drawing(index, &self.queue)?;
        unsafe {
            self.draws(&picture)?;
            let back: ID3D12Resource = self.chain.GetBuffer(self.chain.GetCurrentBackBufferIndex())?;
            self.stand_ins.copy_in(&self.device, &self.queue, index, &back, (&self.fence, self.drawn))?;
            drop(back);
            let shown = || self.chain.Present(self.timing.interval, self.timing.present_flags);
            #[cfg(test)]
            let shown = || tests::instead(&self.device, self.drawn).unwrap_or_else(shown);
            let status = shown();
            status.ok()?;
            self.answers_windows();
            let _ = DwmFlush();
            self.stands().map(|()| status)
        }
    }

    unsafe fn draws(&mut self, picture: &ID3D12Resource) -> windows::core::Result<()> {
        let (rest, drawn_to) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        unsafe {
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            let target = self.targets.GetCPUDescriptorHandleForHeapStart();
            self.device.CreateRenderTargetView(picture, None, target);
            list.ResourceBarrier(&[transition(picture, rest, drawn_to)]);
            list.ClearRenderTargetView(target, &[0.0, 0.0, 0.0, 1.0], None);
            list.ResourceBarrier(&[transition(picture, drawn_to, rest)]);
            list.Close()?;
            self.graphics.ExecuteCommandLists(&[Some(list.cast()?)]);
            self.graphics.Signal(&self.fence, self.drawn + 1)?;
            self.lists.push((allocator, list));
        }
        self.drawn += 1;
        Ok(())
    }

    unsafe fn answers_windows(&self) {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
    }

    fn stands(&self) -> windows::core::Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }
    }

    fn told(&self, error: &windows::core::Error) -> String {
        let card = match self.stands() {
            Ok(()) => "the card stands".to_owned(),
            Err(lost) => format!("the card is lost, {:#010x}", lost.code().0 as u32),
        };
        format!("{:#010x} {} ({card})", error.code().0 as u32, error.message())
    }

    fn counted(&self) -> String {
        let mut counted = DXGI_FRAME_STATISTICS::default();
        let window = if self.seen { "in a black window" } else { "in a window that is not shown" };
        match unsafe { self.chain.GetFrameStatistics(&mut counted) } {
            Ok(()) => format!("{window}, {} of them on the screen by Windows' count", counted.PresentCount),
            Err(e) => format!("{window}, Windows does not count them ({:#010x})", e.code().0 as u32),
        }
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let until = Instant::now() + Duration::from_secs(1);
        while unsafe { self.fence.GetCompletedValue() } < self.drawn && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.queue.idle();
    }
}

#[cfg(test)]
pub(in crate::host) mod tests;
