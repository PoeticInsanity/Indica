// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::*;

use super::*;
use crate::diag::snaps;
use crate::presentation::between::CameraStep;
use crate::presentation::{color_filter, hdr, planes};
use crate::presentation::display::Layout;
use crate::presentation::keep_alive::Showing;
use crate::presentation::middle_image::{FSR4, FSR4_LIGHT, Player};
use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};
use crate::submission::frame::slowed_unseen_for_test;

const SIZE: [u32; 2] = [64, 48];
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const FRAMES: &str = "COROQ_FRAME_FILE";
const STEPS: u8 = 12;
const PLAYED_AGAIN_ON_A_BUSY_PC: usize = 8;
const TITLE_WORKS: Duration = Duration::from_millis(8);

pub(crate) struct Screen {
    host: &'static Host,
    chain: IDXGISwapChain3,
    buffers: u32,
}

impl Screen {
    pub(crate) fn new(host: &'static Host, size: [u32; 2]) -> Screen {
        Screen::of(host, size, OWN_QUEUE_BUFFERS)
    }

    pub(crate) fn of(host: &'static Host, size: [u32; 2], buffers: u32) -> Screen {
        Screen::holding(host, size, buffers, FORMAT)
    }

    pub(crate) fn holding(host: &'static Host, size: [u32; 2], buffers: u32, format: DXGI_FORMAT) -> Screen {
        let queue = PresentQueue::for_test(host);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size[0],
            Height: size[1],
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: buffers,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let chain = unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let chain = factory.CreateSwapChainForComposition(&queue.queue, &desc, None).expect("a swap chain without a window");
            chain.cast::<IDXGISwapChain3>().expect("a swap chain")
        };
        Screen::with(host, chain, size, buffers, format)
    }

    pub(crate) fn through_xess(host: &'static Host, size: [u32; 2]) -> Screen {
        let (chain, buffers) = xefg::on_card::a_chain_of_the_engine(&host.device, host.graphics().0);
        Screen::with(host, chain, size, buffers, FORMAT)
    }

    pub(crate) fn through_amd(host: &'static Host, size: [u32; 2]) -> Screen {
        let (chain, buffers) = xefg::on_card::a_chain_of_amds(&host.device, host.graphics().0);
        Screen::with(host, chain, size, buffers, FORMAT)
    }

    fn with(host: &'static Host, chain: IDXGISwapChain3, size: [u32; 2], buffers: u32, format: DXGI_FORMAT) -> Screen {
        let copy = host.new_list().expect("a list");
        copy.close();
        *host.presenter.lock().expect("no presenter yet") = Some(Presenter {
            pacing: latency::Binding::Disabled,
            swap_chain: SwapChain::for_test(chain.clone()),
            buffers,
            layout: Layout::whole(size),
            format,
            copy,
            ahead: Vec::new(),
            meter: Meter::new(),
            keep: Keep::default(),
            composed: 0,
            stand_ins: present_queue::StandIns::default(),
            hdr_tried: false,
            whole: None,
            generated: None,
        });
        Screen { host, chain, buffers }
    }

    pub(crate) fn swap_chain(&self) -> SwapChain {
        SwapChain::for_test(self.chain.clone())
    }

    pub(crate) fn presents(&self) -> u32 {
        unsafe { self.chain.GetLastPresentCount() }.expect("a count")
    }

    fn next(&self) -> u32 {
        unsafe { self.chain.GetCurrentBackBufferIndex() }
    }

    pub(crate) fn last(&self, presents: u32) -> Vec<Vec<[u8; 4]>> {
        (1..=presents).rev().map(|before| self.texels((self.next() + self.buffers - before) % self.buffers)).collect()
    }

    fn texels(&self, index: u32) -> Vec<[u8; 4]> {
        let queue = PresentQueue::for_test(self.host);
        let back = unsafe { self.chain.GetBuffer::<ID3D12Resource>(index) }.expect("a buffer");
        let (copy, place) = snaps::read_back_buffer(&self.host.device, &super::super::super::desc_of(&back)).expect("a copy");
        let (allocator, list) = a_list(self.host);
        let (rest, read) = (D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_SOURCE);
        unsafe {
            list.ResourceBarrier(&[transition(&back, rest, read)]);
            snaps::record_copy(&list, &back, &copy, place);
            list.ResourceBarrier(&[transition(&back, read, rest)]);
            list.Close().expect("closed");
        }
        let sent = queue.run(&[], &list, None).expect("sent");
        until("an image is read back", || queue.completed() >= sent);
        drop((allocator, list));
        let of = place.Footprint;
        let mut texels = std::ptr::null_mut();
        unsafe {
            copy.Map(0, None, Some(&mut texels)).unwrap_or_else(|e| {
                self.host.log_messages();
                panic!("not mapped: {e}, {:?}", self.host.device.GetDeviceRemovedReason())
            });
            let row = |y| std::slice::from_raw_parts(texels.byte_add((of.RowPitch * y) as usize).cast(), of.Width as usize);
            (0..of.Height).flat_map(row).copied().collect()
        }
    }
}

fn a_list(host: &Host) -> (ID3D12CommandAllocator, ID3D12GraphicsCommandList) {
    let (device, kind) = (&host.device, D3D12_COMMAND_LIST_TYPE_DIRECT);
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
        let list = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
        (allocator, list)
    }
}

fn a_picture(host: &Host, format: DXGI_FORMAT) -> Arc<HostTexture> {
    a_picture_of(host, SIZE, format)
}

fn a_picture_of(host: &Host, size: [u32; 2], format: DXGI_FORMAT) -> Arc<HostTexture> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = picture_desc(size, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    let mut made = None::<ID3D12Resource>;
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, COMMON, None, &mut made) }.expect("a picture");
    let picture = made.expect("a picture");
    unsafe { picture.SetName(windows::core::w!("the title's picture")) }.expect("a name");
    Arc::new(HostTexture::own(picture, COMMON.0 as u32))
}

fn a_view(host: &Host, picture: &HostTexture) -> ID3D12DescriptorHeap {
    let views = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() };
    unsafe {
        let view: ID3D12DescriptorHeap = host.device.CreateDescriptorHeap(&views).expect("a view");
        host.device.CreateRenderTargetView(&picture.texture, None, view.GetCPUDescriptorHandleForHeapStart());
        view
    }
}

struct Title {
    host: &'static Host,
    screen: Screen,
    size: [u32; 2],
    picture: Arc<HostTexture>,
    view: ID3D12DescriptorHeap,
    fence: ID3D12Fence,
    sent: u64,
    lists: Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
}

impl Title {
    fn new() -> Title {
        Title::on(FORMAT)
    }

    fn on(screen: DXGI_FORMAT) -> Title {
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let picture = a_picture(host, screen);
        let view = a_view(host, &picture);
        let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let screen = Screen::holding(host, SIZE, OWN_QUEUE_BUFFERS, screen);
        Title { host, screen, size: SIZE, picture, view, fence, sent: 0, lists: Vec::new() }
    }

    fn takes_the_size(&mut self, size: [u32; 2]) {
        self.card_ends_all();
        self.size = size;
        self.picture = a_picture_of(self.host, size, FORMAT);
        self.view = a_view(self.host, &self.picture);
    }

    fn card_ends_all(&mut self) {
        self.sent += 1;
        self.host.signal_graphics(&self.fence, self.sent).expect("signalled");
        until("the card ends all that reads the picture", || unsafe { self.fence.GetCompletedValue() } >= self.sent);
    }

    fn draws(&mut self, [red, green]: [u8; 2]) {
        self.draws_all([red, green, 0]);
    }

    fn draws_all(&mut self, colour: [u8; 3]) {
        let [red, green, blue] = colour.map(|part| f32::from(part) / 255.0);
        let (picture, view) = (self.picture.clone(), self.view.clone());
        self.fills(&picture, &view, [red, green, blue, 1.0]);
    }

    fn fills(&mut self, picture: &HostTexture, view: &ID3D12DescriptorHeap, colour: [f32; 4]) {
        let (allocator, list) = a_list(self.host);
        let target = D3D12_RESOURCE_STATE_RENDER_TARGET;
        unsafe {
            list.ResourceBarrier(&[transition(&picture.texture, COMMON, target)]);
            list.ClearRenderTargetView(view.GetCPUDescriptorHandleForHeapStart(), &colour, None);
            list.ResourceBarrier(&[transition(&picture.texture, target, COMMON)]);
            list.Close().expect("closed");
        }
        self.sent += 1;
        drop(self.host.run_for_present(&list, &self.fence, self.sent).expect("sent"));
        self.lists.push((allocator, list));
    }

    fn shows(&mut self, colour: [u8; 2], present: impl FnOnce(&Host, &Arc<HostTexture>) -> bool) -> Option<[u8; 2]> {
        self.draws(colour);
        let before = self.screen.presents();
        let shown = present(self.host, &self.picture);
        let shown_since = self.screen.presents() - before;
        assert_eq!(shown_since, u32::from(shown));
        shown.then(|| self.on_the_screen())
    }

    fn shows_again(&self) -> [u8; 2] {
        let before = self.screen.presents();
        assert!(matches!(self.host.show_kept(), Showing::Shown));
        assert_eq!(self.screen.presents() - before, 1);
        self.on_the_screen()
    }

    fn on_the_screen(&self) -> [u8; 2] {
        let texels = self.screen.last(1).remove(0);
        assert_eq!(texels.len(), (self.size[0] * self.size[1]) as usize);
        let [red, green, ..] = texels[0];
        assert!(texels.iter().all(|&texel| texel == [red, green, 0, 255]), "one colour all over");
        [red, green]
    }

    fn whole(&mut self, frame: u8) {
        let shown = self.shows([frame, 0], |host, picture| host.present(picture, &[], frame.into()).is_some());
        assert_eq!(shown, Some([frame, 0]), "the whole image");
    }

    fn windows_takes(&self, taken: bool) {
        let mut presenter = self.host.presenter.lock().expect("a presenter");
        presenter.as_mut().expect("a swap chain").swap_chain.is_refused_for_test(!taken);
    }

    fn middle(&mut self, frame: u8, of: u8) -> Option<[u8; 2]> {
        self.shows([frame, 255], |host, picture| host.present_middle(picture, &[], of.into(), &Guides::for_test(CameraStep::NONE)))
    }
}

impl Drop for Title {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.card_ends_all();
    }
}

fn until(what: &str, mut there: impl FnMut() -> bool) {
    let since = Instant::now();
    while !there() {
        assert!(since.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn counted() -> usize {
    crate::overlay::perf::with_frames(|frames| frames.times.len()).unwrap_or_default()
}

fn played(name: &str, asked: &str) -> Vec<(String, i64)> {
    played_with(name, asked, "1")
}

fn played_with(name: &str, asked: &str, rays: &str) -> Vec<(String, i64)> {
    played_beside(name, asked, rays, &[])
}

fn played_beside(name: &str, asked: &str, rays: &str, more: &[(&str, &str)]) -> Vec<(String, i64)> {
    let file = std::env::temp_dir().join(format!("coroq-middle-{}-{name}.csv", std::process::id()));
    let mut child = a_process_for(module_path!(), name, true);
    let output = child.env(SWITCH, asked).env(RAYS_SWITCH, rays).env(FRAMES, &file).envs(more.iter().copied()).output().expect("a process");
    let told = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
    let rows = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    assert!(output.status.success() && told[0].contains("1 passed"), "{}\n{}\n{}", output.status, told[0], told[1]);
    let row = |line: &str| {
        let cells: Vec<_> = line.split(',').collect();
        (cells[3].to_owned(), cells[0].parse().expect("a time"))
    };
    rows.lines().skip(1).map(row).collect()
}

fn marks(rows: &[(String, i64)]) -> Vec<&str> {
    rows.iter().map(|(mark, _)| mark.as_str()).collect()
}

#[test]
fn the_image_in_the_middle_is_shown_behind_the_whole_one_and_counts() {
    if !is_the_child() {
        let mut seen = Vec::new();
        for played_before in 0..PLAYED_AGAIN_ON_A_BUSY_PC {
            let rows = played("the_image_in_the_middle_is_shown_behind_the_whole_one_and_counts", "1");
            assert_eq!(marks(&rows), ["0", "2"].repeat(STEPS.into()));
            assert!(rows.is_sorted_by_key(|(_, at)| *at), "{rows:?}");
            let after = |of: &[(String, i64)]| (of[1].1 - of[0].1) as f64 / (of[2].1 - of[0].1) as f64;
            let mut shares: Vec<_> = rows[8..].windows(3).step_by(2).map(after).collect();
            shares.sort_unstable_by(f64::total_cmp);
            let half = (0.35..0.65).contains(&shares[shares.len() / 2]);
            seen.push(shares);
            if half {
                println!("shown half a step after the whole image at the first go but {played_before}");
                return;
            }
        }
        panic!("never half a step after the whole image: {seen:?}");
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    assert_eq!(refused(), None);
    for step in 1..=STEPS {
        title.whole(step);
        assert!(present_queue::halfway::followed());
        assert_eq!(title.middle(step, step), Some([step, 255]), "the image in the middle");
        std::thread::sleep(TITLE_WORKS);
    }
    until("every image is counted", || counted() >= 2 * usize::from(STEPS) - 2);
    crate::diag::frame_file::flush();
    unsafe { title.host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
fn the_color_filter_is_on_the_titles_images_and_on_those_in_the_middle() {
    const YELLOWED: [u8; 3] = [200, 170, 120];
    if !is_the_child() {
        let rows = played("the_color_filter_is_on_the_titles_images_and_on_those_in_the_middle", "1");
        assert_eq!(marks(&rows), ["0", "2"].repeat(4));
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let guides = Guides::for_test(CameraStep::NONE);
    let mut shown = |step: u8| {
        title.draws_all(YELLOWED);
        assert!(title.host.present(&title.picture, &[], step.into()).is_some());
        let whole = title.screen.last(1).remove(0);
        title.draws_all(YELLOWED);
        assert!(title.host.present_middle(&title.picture, &[], step.into(), &guides));
        let middle = title.screen.last(1).remove(0);
        assert!(whole == middle && whole.iter().all(|texel| *texel == whole[0]), "step {step}: one colour in both");
        whole[0]
    };
    for (step, percent, wanted) in [(1, 0, YELLOWED), (2, 50, [200, 170, 127]), (3, 100, [199, 169, 134]), (4, 0, YELLOWED)] {
        color_filter::set(percent);
        until("the filter's pipeline", || percent == 0 || planes::filter_for(false, FORMAT, true).is_some());
        let [red, green, blue] = wanted;
        assert_eq!(shown(step), [red, green, blue, 255], "{percent} %");
    }
    until("every image is counted", present_queue::halfway::none_waits);
    crate::diag::frame_file::flush();
}

#[test]
fn on_an_hdr_screen_it_has_the_light_and_the_interface_of_the_titles_own() {
    const TEN: DXGI_FORMAT = hdr::FORMAT;
    const LIGHTS: [[f32; 4]; 2] = [[0.75, 0.58, 0.31, 1.0], [0.12, 0.44, 0.66, 1.0]];
    let name = "on_an_hdr_screen_it_has_the_light_and_the_interface_of_the_titles_own";
    if !is_the_child() {
        assert_eq!(marks(&played(name, "1")), ["0", "2"].repeat(2 * 5));
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::on(TEN);
    let interface = a_picture(title.host, FORMAT);
    let over_it = a_view(title.host, &interface);
    title.fills(&interface, &over_it, [0.4, 0.25, 0.1, 0.5]);
    hdr::on_a_screen_of(1000.0);
    hdr::shot_output_pq(true);
    let guides = Guides::for_test(CameraStep::NONE);
    let mut step = 0u64;
    let mut shown = |over: &[Arc<HostTexture>]| {
        let mut one = |[whole, middle]: [[f32; 4]; 2]| {
            step += 1;
            let (picture, view) = (title.picture.clone(), title.view.clone());
            title.fills(&picture, &view, whole);
            assert!(title.host.present(&picture, over, step).is_some());
            let whole = title.screen.last(1).remove(0);
            title.fills(&picture, &view, middle);
            assert!(title.host.present_middle(&picture, over, step, &guides), "step {step}: not shown");
            [whole, title.screen.last(1).remove(0)].map(|texels| {
                assert!(texels.iter().all(|texel| *texel == texels[0]), "step {step}: one light all over");
                let code = u32::from_le_bytes(texels[0]);
                [code & 1023, code >> 10 & 1023, code >> 20 & 1023]
            })
        };
        let [first, second] = LIGHTS;
        let ([of_first, middle_second], [of_second, middle_first]) = (one([first, second]), one([second, first]));
        assert_eq!([middle_first, middle_second], [of_first, of_second], "the image in the middle, then the title's own");
        [of_first, of_second]
    };
    let codes = LIGHTS.map(|light| [light[0], light[1], light[2]].map(|part| (part * 1023.0).round() as u32));
    let interface = [interface];
    hdr::set_frame(hdr::space::G2084_P2020, None);
    let alone = shown(&[]);
    assert_eq!(alone, codes, "the title's HDR picture is shown as it is");
    hdr::set_frame(hdr::space::G2084_P2020, Some(hdr::space::G22_P709));
    let with_the_interface = shown(&interface);
    hdr::set_frame(hdr::space::G22_P709, None);
    let from_sdr = shown(&[]);
    color_filter::set(50);
    until("the filter's pipeline", || planes::filter_for(true, TEN, true).is_some());
    hdr::set_frame(hdr::space::G2084_P2020, None);
    let filtered = shown(&[]);
    color_filter::set(0);
    hdr::shot_output_pq(false);
    let on_an_sdr_screen = shown(&[]);
    println!("{alone:?} {with_the_interface:?} {from_sdr:?} {filtered:?} {on_an_sdr_screen:?}");
    assert!([with_the_interface, from_sdr, filtered, on_an_sdr_screen].iter().all(|other| *other != alone));
    until("every image is counted", present_queue::halfway::none_waits);
    crate::diag::frame_file::flush();
    unsafe { title.host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
fn it_goes_on_when_the_window_takes_another_size() {
    const SIZES: [[u32; 2]; 4] = [SIZE, [96, 72], [80, 34], SIZE];
    const AT_EACH: u8 = 3;
    if !is_the_child() {
        let rows = played("it_goes_on_when_the_window_takes_another_size", "1");
        assert_eq!(marks(&rows), ["0", "2"].repeat(SIZES.len() * usize::from(AT_EACH)));
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let mut step = 0;
    for size in SIZES {
        title.takes_the_size(size);
        for _ in 0..AT_EACH {
            step += 1;
            title.whole(step);
            assert_eq!(title.middle(step, step), Some([step, 255]), "{size:?}: the image in the middle");
        }
    }
    until("every image is counted", present_queue::halfway::none_waits);
    crate::diag::frame_file::flush();
    unsafe { title.host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
fn it_lies_in_a_window_of_any_shape_as_the_titles_own_does() {
    const WINDOWS: [[u32; 2]; 5] = [SIZE, [160, 48], [64, 90], [32, 24], SIZE];
    const AT_EACH: u8 = 3;
    const BARS: [u8; 4] = [0, 0, 0, 255];
    if !is_the_child() {
        let rows = played("it_lies_in_a_window_of_any_shape_as_the_titles_own_does", "1");
        assert_eq!(marks(&rows), ["0", "2"].repeat(WINDOWS.len() * usize::from(AT_EACH)));
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let guides = Guides::for_test(CameraStep::NONE);
    let mut step = 0;
    for window in WINDOWS {
        crate::presentation::display::window_is_for_test(window);
        for _ in 0..AT_EACH {
            step += 1;
            title.draws([step, 0]);
            assert!(title.host.present(&title.picture, &[], step.into()).is_some());
            let whole = title.screen.last(1).remove(0);
            title.draws([step, 255]);
            assert!(title.host.present_middle(&title.picture, &[], step.into(), &guides), "{window:?}: not shown");
            let middle = title.screen.last(1).remove(0);
            let bars = whole.iter().filter(|texel| **texel == BARS).count();
            assert_eq!((whole.len(), bars > 0), ((window[0] * window[1]) as usize, window[0] * SIZE[1] != window[1] * SIZE[0]));
            assert!(whole.iter().all(|texel| [BARS, [step, 0, 0, 255]].contains(texel)), "{window:?}: the title's own");
            let wanted: Vec<_> = whole.iter().map(|texel| if *texel == BARS { BARS } else { [step, 255, 0, 255] }).collect();
            assert!(middle == wanted, "{window:?}: the image in the middle lies where the title's own does");
        }
    }
    until("every image is counted", present_queue::halfway::none_waits);
    crate::diag::frame_file::flush();
    unsafe { title.host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
fn an_image_held_until_its_time_is_known_to_wait_for_us() {
    if !is_the_child() {
        played("an_image_held_until_its_time_is_known_to_wait_for_us", "1");
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    for step in 1..=60 {
        title.whole(step);
        title.draws([step, 255]);
        assert!(title.host.present_middle(&title.picture, &[], step.into(), &Guides::for_test(CameraStep::NONE)));
        if crate::host::present::stuck::held_for_test().is_some_and(|by| by.contains("the gate that holds an image until its time")) {
            return;
        }
        std::thread::sleep(TITLE_WORKS);
    }
    panic!("no image in the middle was seen behind the gate that holds it");
}

#[test]
fn nothing_is_shown_between_two_images_where_it_is_refused() {
    if !is_the_child() {
        let rows = played("nothing_is_shown_between_two_images_where_it_is_refused", "1");
        assert_eq!(marks(&rows), ["0", "0", "0", "2", "0", "0", "0", "2", "0", "0", "2", "0", "0", "2"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    framewarp::set_setting(true);
    let mut title = Title::new();
    title.whole(1);
    assert_eq!(refused(), None, "Frame Warp has nothing to move");
    assert_eq!(title.middle(1, 2), None, "of another image");
    assert_eq!(title.middle(1, 1), None, "too late");
    slowed_unseen_for_test(true);
    title.whole(2);
    assert_eq!((refused(), present_queue::halfway::followed()), (Some(Refused::Unseen), false));
    assert_eq!(title.middle(2, 2), None, "refused before the whole image");
    slowed_unseen_for_test(false);
    title.whole(3);
    assert_eq!(title.middle(3, 3), Some([3, 255]), "taken again in one image");
    title.whole(4);
    slowed_unseen_for_test(true);
    assert_eq!(title.middle(4, 4), None, "refused after the whole image");
    slowed_unseen_for_test(false);
    crate::host::middle::upscaled_for_test(true);
    title.whole(5);
    assert_eq!((refused(), present_queue::halfway::followed()), (Some(Refused::Upscaled), false));
    assert_eq!(middle_image::stopped(), Some(Stopped::Upscaled), "F10 says it, whichever upscaler was picked");
    assert_eq!(title.middle(5, 5), None, "the upscaler answers once an image");
    for upscaler in [FSR4, FSR4_LIGHT, "xess", "fsr"] {
        crate::host::middle::upscaled_for_test(false);
        crate::host::middle::upscaled_for_test(true);
        let goes_with_it = crate::host::middle::upscaled_too(upscaler);
        let for_good = if matches!(upscaler, FSR4 | FSR4_LIGHT) { Stopped::Fsr4 } else { Stopped::Upscaled };
        let at_once = if goes_with_it { Stopped::UpscaledOnce } else { for_good };
        assert_eq!((super::may_follow(), middle_image::stopped()), (false, Some(at_once)), "{upscaler}, one image missed");
        (0..60).for_each(|_| crate::host::middle::upscaled_for_test(true));
        assert_eq!((super::may_follow(), middle_image::stopped()), (false, Some(for_good)), "{upscaler}, image after image");
        assert_eq!(crate::host::middle::last_upscaler(), upscaler, "what the log says when the card is lost");
    }
    assert!(crate::host::middle::upscaled_too("fsr"), "one of them is asked again, and may miss one image only");
    crate::host::middle::upscaled_for_test(false);
    title.whole(6);
    assert_eq!(title.middle(6, 6), Some([6, 255]), "upscaled no more");
    crate::host::middle::ON_SHARED_PAGES_FOR_TEST.store(true, Ordering::Relaxed);
    title.whole(7);
    assert_eq!((refused(), middle_image::stopped()), (Some(Refused::SharedPages), Some(Stopped::SurfacesShared)));
    assert_eq!(title.middle(7, 7), None, "its textures share their memory");
    crate::host::middle::ON_SHARED_PAGES_FOR_TEST.store(false, Ordering::Relaxed);
    title.whole(8);
    assert_eq!((title.middle(8, 8), middle_image::stopped()), (Some([8, 255]), None), "they share it no more");
    let before = pool_sharing::hold_back_for_test(true);
    title.whole(9);
    assert_eq!((refused(), middle_image::stopped()), (Some(Refused::SmallCard), Some(Stopped::RaysNotTried)));
    assert_eq!(title.middle(9, 9), None, "a card of less than 12 GB with ray tracing, whatever the player picked");
    pool_sharing::hold_back_for_test(before);
    title.whole(10);
    assert_eq!((title.middle(10, 10), middle_image::stopped()), (Some([10, 255]), None), "a larger one");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn an_image_windows_does_not_take_is_not_counted_and_its_cause_is_kept() {
    if !is_the_child() {
        let rows = played("an_image_windows_does_not_take_is_not_counted_and_its_cause_is_kept", "1");
        assert_eq!(marks(&rows), ["0", "2", "0", "0", "2"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    assert!(!middle_image::on_the_screen(), "none yet");
    title.whole(1);
    assert_eq!((title.middle(1, 1), middle_image::on_the_screen()), (Some([1, 255]), true));
    title.whole(2);
    title.windows_takes(false);
    assert_eq!(title.middle(2, 2), None, "drawn, and not taken");
    assert_eq!(middle_image::last_missed(), Some(Stopped::NotTakenByWindows));
    assert_eq!(Refused::NoneDrawn.by_the_pc(), Some(Stopped::NotTakenByWindows), "F10 names the last cause");
    title.windows_takes(true);
    title.whole(3);
    assert_eq!((title.middle(3, 3), middle_image::last_missed()), (Some([3, 255]), None));
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn the_player_turns_it_off_and_on_again_while_the_game_runs() {
    if !is_the_child() {
        let rows = played("the_player_turns_it_off_and_on_again_while_the_game_runs", "1");
        assert_eq!(marks(&rows), ["0", "2", "0", "0", "0", "2"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    assert!(!middle_image::ready() && !middle_image::turned_off(), "not known before the card is");
    let mut title = Title::new();
    title.whole(1);
    assert_eq!(title.middle(1, 1), Some([1, 255]));
    assert!(middle_image::ready(), "the game started with what it needs");
    title.whole(2);
    middle_image::turn(Player::Never);
    assert_eq!(title.middle(2, 2), None, "turned off after the whole image");
    title.whole(3);
    assert_eq!((refused(), present_queue::halfway::followed()), (Some(Refused::TurnedOff), false));
    assert_eq!((title.middle(3, 3), middle_image::follows(), middle_image::ready()), (None, false, true));
    middle_image::turn(Player::Always);
    title.whole(4);
    assert_eq!((refused(), title.middle(4, 4)), (None, Some([4, 255])), "on again in one image");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn a_player_who_wants_it_always_has_it_where_auto_would_do_without() {
    if !is_the_child() {
        let rows = played("a_player_who_wants_it_always_has_it_where_auto_would_do_without", "auto");
        assert_eq!(marks(&rows), ["0", "0", "2", "0", "2", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    middle_image::turn(Player::Auto);
    title.whole(1);
    assert_eq!((refused(), title.middle(1, 1)), (Some(Refused::NotKnown), None), "Auto has not weighed it yet");
    middle_image::turn(Player::Always);
    title.whole(2);
    assert_eq!((refused(), title.middle(2, 2)), (None, Some([2, 255])), "nothing is weighed");
    title.whole(3);
    assert_eq!(title.middle(3, 3), Some([3, 255]));
    middle_image::turn(Player::Auto);
    title.whole(4);
    assert_eq!((refused(), title.middle(4, 4)), (Some(Refused::NotKnown), None), "it is weighed again");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn auto_does_without_it_while_xess_generates() {
    const NAME: &str = "auto_does_without_it_while_xess_generates";
    if !is_the_child() {
        assert_eq!(marks(&played(NAME, "auto")), ["0", "0", "2", "0", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let kept_out = (Some(Refused::BesideXess), Some(Stopped::Later), false);
    let stands = || (refused(), middle_image::stopped(), middle_image::follows());
    middle_image::turn(Player::Auto);
    xefg::GENERATES_FOR_TEST.store(true, Ordering::Relaxed);
    title.whole(1);
    assert_eq!((stands(), title.middle(1, 1)), (kept_out, None), "Auto, and XeSS generates");
    middle_image::turn(Player::Always);
    title.whole(2);
    assert_eq!((refused(), title.middle(2, 2)), (None, Some([2, 255])), "the player wants both");
    middle_image::turn(Player::Auto);
    title.whole(3);
    assert_eq!((stands(), title.middle(3, 3)), (kept_out, None), "on Auto again");
    xefg::GENERATES_FOR_TEST.store(false, Ordering::Relaxed);
    title.whole(4);
    assert_eq!((refused(), title.middle(4, 4)), (Some(Refused::NotKnown), None), "without XeSS it is weighed as before");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn a_picture_let_go_as_it_is_shown_stays_until_the_card_has_read_it() {
    if !is_the_child() {
        let rows = played("a_picture_let_go_as_it_is_shown_stays_until_the_card_has_read_it", "1");
        assert_eq!(marks(&rows), ["0", "2", "0", "2"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    title.whole(1);
    assert_eq!(title.middle(1, 1), Some([1, 255]));
    let (host, guides) = (title.host, Guides::for_test(CameraStep::NONE));
    let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a gate");
    for (step, middle) in [(1, false), (2, true)] {
        let (picture, over) = (a_picture(host, FORMAT), [a_picture(host, FORMAT)]);
        let read = [&picture, &over[0]].map(Arc::downgrade);
        let there = || read.each_ref().map(|picture| picture.strong_count() > 0);
        unsafe { host.graphics().0.Wait(&gate, step) }.expect("the card stands");
        let shown = if middle {
            host.present_middle(&picture, &over, 2, &guides)
        } else {
            host.present(&picture, &over, 2).is_some()
        };
        drop((picture, over));
        assert!(shown, "step {step}");
        assert_eq!(there(), [true; 2], "step {step}: the card has not read them yet");
        unsafe { gate.Signal(step) }.expect("the card goes on");
        until("both go once the card has read them", || there() == [false; 2]);
    }
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
}

#[test]
fn a_game_started_without_it_does_not_take_it_on_its_way() {
    if !is_the_child() {
        let rows = played("a_game_started_without_it_does_not_take_it_on_its_way", "0");
        assert_eq!(marks(&rows), ["0", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    title.whole(1);
    middle_image::turn(Player::Never);
    middle_image::turn(Player::Always);
    title.whole(2);
    assert_eq!((middle_image::ready(), middle_image::turned_off(), title.middle(2, 2)), (false, false, None));
    crate::diag::frame_file::flush();
}

#[test]
fn a_screen_each_image_waits_for_keeps_it_out_only_where_it_is_too_slow() {
    use crate::presentation::reflex::screen_sync::Forced;
    let of = |hz: u32| Some(vblanks::Refresh::hz(hz));
    for (own, forced) in [(true, None), (false, Some(Forced::Fixed))] {
        for not_known in [false, true] {
            let without = |refresh| synced_without_room(own, forced, refresh, not_known);
            assert_eq!([of(144), of(60), of(50), None].map(without), [false, false, true, !not_known]);
        }
    }
    for refresh in [of(50), None] {
        assert!(!synced_without_room(false, None, refresh, false) && !synced_without_room(false, Some(Forced::Follows), refresh, false));
    }
}

#[test]
fn all_that_keeps_it_away_is_said_in_f10() {
    for why in Refused::BY_ANOTHER {
        assert_eq!(why.by_the_pc().is_none(), why == Refused::TurnedOff, "{why:?}");
    }
    let beside = [Refused::Neural, Refused::FrameWarp].map(|why| why.by_the_pc());
    assert_eq!(beside, [Some(Stopped::BesideNeural), Some(Stopped::BesideFrameWarp)]);
    assert_eq!((Refused::Queue.by_the_pc(), middle_image::held()), (Some(Stopped::NoneDrawn), None), "the screen is this card's");
    assert_eq!(Refused::Unseen.by_the_pc(), Some(Stopped::Unseen));
    assert_eq!([(true, false), (true, true), (false, false)].map(|(kept, is_virtual)| no_queue_there(kept, is_virtual)), [
        Stopped::OtherCardsScreen,
        Stopped::VirtualScreen,
        Stopped::NextStart
    ]);
}

#[test]
fn it_goes_on_alone_while_the_automatic_mode_suspends_the_generator() {
    if !is_the_child() {
        let rows = played("it_goes_on_alone_while_the_automatic_mode_suspends_the_generator", "1");
        assert_eq!(marks(&rows), ["0", "0", "2", "0", "2", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    dlssfg::asked_for_test(dlssfg::Generator::Dlss, 1);
    title.whole(1);
    assert_eq!((refused(), title.middle(1, 1)), (Some(Refused::Generated), None), "the generator has been given no image yet");
    assert_eq!(middle_image::stopped(), Some(Stopped::BesideGeneration), "F10 names what it waits for");
    automatic::holds_for_test(true);
    for step in 2..=3 {
        automatic::second(60.0, 1.0, false);
        title.whole(step);
        assert_eq!((dlssfg::running(), refused()), (None, None), "from the image that turns the generator off");
        assert_eq!(title.middle(step, step), Some([step, 255]));
    }
    automatic::holds_for_test(false);
    title.whole(4);
    assert_eq!((refused(), title.middle(4, 4)), (Some(Refused::Generated), None), "it is asked again");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn it_goes_on_alone_while_dlss_rests_under_the_settings() {
    const NAME: &str = "it_goes_on_alone_while_dlss_rests_under_the_settings";
    if !is_the_child() {
        let played = |more: &[(&str, &str)]| played_beside(NAME, "1", "1", more);
        assert_eq!(marks(&played(&[(UNDER_THE_SETTINGS, "1")])), ["0", "0", "2", "0", "2", "0"]);
        assert_eq!(marks(&played(&[])), ["0"; 4], "off by default");
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    dlssfg::asked_for_test(dlssfg::Generator::Dlss, 1);
    title.whole(1);
    assert_eq!((refused(), title.middle(1, 1)), (Some(Refused::Generated), None), "the generator has been given no image yet");
    crate::overlay::opens_the_menu_undrawn();
    let goes_on = goes_on_under_the_settings();
    for step in 2..=3 {
        title.whole(step);
        assert_eq!(refused(), (!goes_on).then_some(Refused::Generated), "from the first image under the menu");
        assert_eq!(middle_image::stopped(), (!goes_on).then_some(Stopped::WhileInTheSettings));
        assert_eq!(title.middle(step, step).is_some(), goes_on);
    }
    crate::overlay::hide();
    title.whole(4);
    assert_eq!((refused(), title.middle(4, 4)), (Some(Refused::Generated), None), "it is asked again");
    if goes_on {
        until("every image is counted", || present_queue::halfway::none_waits());
    }
    crate::diag::frame_file::flush();
}

#[test]
fn once_the_world_is_back_from_a_loading_screen_it_names_the_generator_it_waits_with() {
    use crate::diag::capture::{world_drawn_for_test, world_left_for_test};
    use crate::presentation::framegen::{title_menu_open, world_first::after_loading_for_test};
    const NAME: &str = "once_the_world_is_back_from_a_loading_screen_it_names_the_generator_it_waits_with";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    dlssfg::asked_for_test(dlssfg::Generator::Dlss, 1);
    let why = || Refused::Generated.by_the_pc();
    world_drawn_for_test();
    title_menu_open(true);
    assert_eq!(why(), Some(Stopped::NoWorld), "a menu over the world");
    after_loading_for_test(true);
    assert_eq!(why(), Some(Stopped::NoWorld), "the menu is what the player sees");
    title_menu_open(false);
    assert_eq!(why(), Some(Stopped::BesideGeneration), "the world is on the screen");
    world_left_for_test();
    assert_eq!(why(), Some(Stopped::NoWorld), "the loading screen itself");
}

#[test]
fn a_swap_chain_a_generator_left_is_said_to_go_at_the_next_start() {
    const NAME: &str = "a_swap_chain_a_generator_left_is_said_to_go_at_the_next_start";
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), NAME, true);
    }
    fsrswap::takes_for_test();
    assert!(Refused::Queue.now() && !dlssfg::requested(), "generation was on at the start, and is off");
    assert_eq!(Refused::Queue.by_the_pc(), Some(Stopped::NextStart));
}

#[test]
fn it_is_shown_with_rays_where_the_lamps_they_meet_go_on_or_where_it_is_asked_for() {
    let shown = |value| [false, true].map(|their_lamps_go_on| with_rays_by(value, their_lamps_go_on));
    assert_eq!([None, Some(""), Some(" ")].map(shown), [[false, true]; 3]);
    assert_eq!([Some("1"), Some(" on ")].map(shown), [[true; 2]; 2]);
    assert_eq!([Some("0"), Some("off")].map(shown), [[false; 2]; 2]);
}

#[test]
fn none_is_shown_while_rays_are_traced_unless_a_trial_asks_for_it() {
    if !is_the_child() {
        let rows = played_with("none_is_shown_while_rays_are_traced_unless_a_trial_asks_for_it", "1", "");
        assert_eq!(marks(&rows), ["0", "0", "2"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    assert!(!rays_off(), "the software card traces rays");
    title.whole(1);
    assert_eq!((refused(), middle_image::stopped(), middle_image::follows()), (Some(Refused::Rays), Some(Stopped::NoneDrawn), false));
    assert_eq!(title.middle(1, 1), None, "rays are traced");
    crate::raytracing::structures::configure(false);
    title.whole(2);
    assert_eq!((refused(), title.middle(2, 2)), (None, Some([2, 255])), "none is traced any more");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn by_itself_it_is_shown_only_once_it_is_known_to_pay() {
    if !is_the_child() {
        let rows = played("by_itself_it_is_shown_only_once_it_is_known_to_pay", "auto");
        assert_eq!(marks(&rows), ["0", "0", "0", "2", "0", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let shown = |title: &mut Title, step: u8| {
        title.whole(step);
        (refused(), middle_image::follows(), title.middle(step, step))
    };
    assert_eq!(shown(&mut title, 1), (Some(Refused::NotKnown), false, None));
    worth::announced_for_test();
    assert_eq!(shown(&mut title, 2), (Some(Refused::Announced), true, None), "the view is widened first");
    worth::pays_for_test();
    assert_eq!(shown(&mut title, 3), (None, true, Some([3, 255])));
    slowed_unseen_for_test(true);
    assert_eq!(shown(&mut title, 4), (Some(Refused::Unseen), false, None));
    slowed_unseen_for_test(false);
    assert_eq!(shown(&mut title, 5), (Some(Refused::NotKnown), false, None), "what was known is no longer");
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn an_image_is_shown_or_not_as_it_was_begun_when_the_choice_changes() {
    if !is_the_child() {
        let rows = played("an_image_is_shown_or_not_as_it_was_begun_when_the_choice_changes", "auto");
        assert_eq!(marks(&rows), ["0", "0", "0", "2", "0", "2", "0"]);
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    let mut shown = |step: u8, chosen: bool| {
        worth::chosen_for_test(chosen);
        let _step = title_presents().expect("a choice of its own");
        title.whole(step);
        title.middle(step, step).is_some()
    };
    assert!(!shown(1, false));
    assert!(!shown(2, true), "its lists went once to the card");
    assert!(shown(3, true));
    assert!(shown(4, false), "its lists go twice");
    assert!(!shown(5, false));
    until("every image is counted", || present_queue::halfway::none_waits());
    crate::diag::frame_file::flush();
}

#[test]
fn without_the_switch_every_image_is_presented_as_before() {
    if !is_the_child() {
        let rows = played("without_the_switch_every_image_is_presented_as_before", "0");
        assert_eq!(marks(&rows), ["0"].repeat(STEPS.into()));
        return;
    }
    assert!(crate::diag::frame_file::start());
    let mut title = Title::new();
    for step in 1..=STEPS {
        title.whole(step);
        assert!(!present_queue::halfway::followed());
        assert_eq!(title.middle(step, step), None);
    }
    crate::diag::frame_file::flush();
}

#[test]
fn the_image_shown_again_in_a_silence_is_the_last_one_shown() {
    if !is_the_child() {
        played("the_image_shown_again_in_a_silence_is_the_last_one_shown", "1");
        return;
    }
    keep_alive::by_hand_for_test();
    let mut title = Title::new();
    title.whole(1);
    assert_eq!(title.shows_again(), [1, 0], "nothing in the middle yet");
    assert_eq!(title.middle(1, 1), Some([1, 255]));
    assert_eq!((title.shows_again(), title.shows_again()), ([1, 255], [1, 255]), "never a step back");
    title.whole(2);
    assert_eq!(title.shows_again(), [2, 0], "the next whole image");
}

#[test]
fn an_image_shown_again_that_is_left_out_is_tried_again() {
    if !is_the_child() {
        played("an_image_shown_again_that_is_left_out_is_tried_again", "1");
        return;
    }
    keep_alive::by_hand_for_test();
    let mut title = Title::new();
    title.whole(1);
    let slow: ID3D12Fence = unsafe { title.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    PresentQueue::for_test(title.host).wait_for(&slow, 1).expect("behind work that does not come");
    let (chain, before) = (title.screen.swap_chain(), title.screen.presents());
    for _ in 0..3 {
        let one = one_at_a_time::before(false, None);
        chain.makes_room();
        unsafe { chain.present() }.ok().expect("Windows takes it");
        drop(one);
    }
    let shown = title.host.show_kept();
    assert_eq!(super::super::room::left_out_for_test(), 1, "Windows had no room for it");
    assert!(matches!(shown, Showing::Busy), "it does not stop for the run");
    assert_eq!(title.screen.presents() - before, 3);
    unsafe { slow.Signal(1) }.expect("it comes");
    let from = Instant::now();
    while !matches!(title.host.show_kept(), Showing::Shown) {
        assert!(from.elapsed() < Duration::from_secs(10), "it is shown again once there is room");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(title.screen.presents() - before, 4);
}

#[test]
fn a_snapshot_of_a_whole_image_brings_the_middle_one_and_the_next() {
    let folder = std::env::temp_dir().join(format!("coroq-middle-snaps-{}", std::process::id()));
    if !is_the_child() {
        let name = "a_snapshot_of_a_whole_image_brings_the_middle_one_and_the_next";
        let mut child = a_process_for(module_path!(), name, true);
        child.env(SWITCH, "1").env(RAYS_SWITCH, "1").env("COROQ_SHOWN_SNAPS", &folder).env("COROQ_SHOWN_SNAPS_MS", "3000");
        let output = child.output().expect("a process");
        let told = std::fs::read_to_string(folder.join("shown.txt")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let by: Vec<_> = told.lines().filter_map(|line| line.split(' ').nth(2)).collect();
        assert_eq!(by, ["title", "middle", "title", "title"], "{told}");
        return;
    }
    let folder = std::path::PathBuf::from(std::env::var_os("COROQ_SHOWN_SNAPS").expect("a folder"));
    let kept = || std::fs::read_to_string(folder.join("shown.txt")).unwrap_or_default().lines().count();
    let mut title = Title::new();
    for step in 1..=3 {
        title.whole(step);
        assert_eq!(title.middle(step, step), Some([step, 255]));
        std::thread::sleep(Duration::from_millis(200));
    }
    until("three snapshots", || kept() == 3);
    std::thread::sleep(Duration::from_millis(3_100));
    title.whole(4);
    until("one more", || kept() == 4);
}

#[test]
fn a_snapshot_goes_on_for_as_many_middle_images_as_asked() {
    let folder = std::env::temp_dir().join(format!("coroq-middle-snaps-two-{}", std::process::id()));
    if !is_the_child() {
        let mut child = a_process_for(module_path!(), "a_snapshot_goes_on_for_as_many_middle_images_as_asked", true);
        child.env(SWITCH, "1").env(RAYS_SWITCH, "1").env("COROQ_SHOWN_SNAPS", &folder).env("COROQ_SHOWN_SNAPS_MIDDLES", "2");
        let output = child.env("COROQ_SHOWN_SNAPS_MS", "60000").output().expect("a process");
        let told = std::fs::read_to_string(folder.join("shown.txt")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let by: Vec<_> = told.lines().filter_map(|line| line.split(' ').nth(2)).collect();
        assert_eq!(by, ["title", "middle", "title", "middle", "title"], "{told}");
        return;
    }
    let folder = std::path::PathBuf::from(std::env::var_os("COROQ_SHOWN_SNAPS").expect("a folder"));
    let kept = || std::fs::read_to_string(folder.join("shown.txt")).unwrap_or_default().lines().count();
    let mut title = Title::new();
    for step in 1..=4 {
        title.whole(step);
        assert_eq!(title.middle(step, step), Some([step, 255]));
    }
    until("five snapshots", || kept() == 5);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(kept(), 5);
}

#[test]
fn a_snapshot_of_the_image_in_the_middle_waits_for_the_card() {
    let folder = std::env::temp_dir().join(format!("coroq-middle-snap-{}", std::process::id()));
    if !is_the_child() {
        let mut child = a_process_for(module_path!(), "a_snapshot_of_the_image_in_the_middle_waits_for_the_card", true);
        let output = child.env(SWITCH, "1").env(RAYS_SWITCH, "1").env("COROQ_SHOWN_SNAPS", &folder).output().expect("a process");
        let _ = std::fs::remove_dir_all(&folder);
        let told = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
        assert!(output.status.success(), "{}\n{}", told[0], told[1]);
        return;
    }
    let folder = std::path::PathBuf::from(std::env::var_os("COROQ_SHOWN_SNAPS").expect("a folder"));
    let kept = || std::fs::read_to_string(folder.join("shown.txt")).unwrap_or_default().lines().count();
    let mut title = Title::new();
    title.whole(1);
    until("the whole image is kept", || kept() == 1);
    title.draws([1, 255]);
    let card = unsafe { title.host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { title.host.graphics().0.Wait(&card, 1) }.expect("the card stands");
    let shown = title.host.present_middle(&title.picture, &[], 1, &Guides::for_test(CameraStep::NONE));
    std::thread::sleep(Duration::from_millis(400));
    let too_early = kept();
    unsafe { card.Signal(1) }.expect("the card goes on");
    assert!(shown);
    assert_eq!(too_early, 1, "read before the card has drawn it");
    until("the image in the middle is kept", || kept() == 2);
}

#[test]
fn the_price_alone_shows_nothing() {
    assert!([None, Some("0"), Some("price"), Some("")].into_iter().all(|value| !asked_by(value)));
    assert!(["1", " 1 ", "on", "true", "auto"].into_iter().all(|value| asked_by(Some(value))));
    assert!(by_itself_for(Some(" auto ")) && ![None, Some("1"), Some("on"), Some("0")].into_iter().any(by_itself_for));
}
