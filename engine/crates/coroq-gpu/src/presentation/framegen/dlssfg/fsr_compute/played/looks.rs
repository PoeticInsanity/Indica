// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::presentation::color_filter;
use crate::presentation::hdr::{self, Look, space};
use crate::presentation::planes::{Lit, filter_for, lit, prepare_curve, record_hdr};

const PEAK: &str = "COROQ_TEST_HDR_PEAK";
const FRAMES: u32 = 4;
const BUFFERS: usize = 3;
const TARGET: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_RENDER_TARGET;

struct Played {
    title: Title,
    n: u32,
    drawn: Vec<Vec<u32>>,
}

fn scenery(x: i32, y: i32) -> u32 {
    let [r, g, b, _] = world(x, y).to_le_bytes().map(|part| 100 + 3 * u32::from(part));
    r | g << 10 | b << 20 | 3 << 30
}

fn read(title: &mut Title, of: &[&ID3D12Resource], record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Vec<Vec<u32>> {
    let copy = |texture: &&ID3D12Resource| snaps::read_back_buffer(&title.host.device, &crate::host::desc_of(texture)).expect("a copy");
    let copies: Vec<_> = of.iter().map(copy).collect();
    title.sends(|list| {
        record(list);
        for (texture, (copy, place)) in of.iter().zip(&copies) {
            unsafe { snaps::record_copy(list, texture, copy, *place) };
        }
        Vec::new()
    });
    title.landed();
    let texels = |(copy, place): (ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)| unsafe {
        let mut at = std::ptr::null_mut();
        copy.Map(0, None, Some(&mut at)).expect("mapped");
        let texel = |x: u32, y: u32| at.byte_add((y * place.Footprint.RowPitch + 4 * x) as usize).cast::<u32>().read();
        (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))).map(|(x, y)| texel(x, y)).collect()
    };
    copies.into_iter().map(texels).collect()
}

impl Played {
    fn frame(&mut self, as_given: bool) -> bool {
        self.n += 1;
        assert!(self.title.frame(self.n, false), "picture {}", self.n);
        self.title.settled();
        PresentQueue::for_test(self.title.host).idle();
        let pictures = held(&PRESENTING).as_ref().and_then(|p| p.pictures.clone()).expect("the pictures");
        let target = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, ..flat(SIZE, hdr::FORMAT) };
        let targets = [(); 2].map(|()| texture(&target, TARGET).expect("a target"));
        let chain = &self.title.chain.raw;
        let last = (unsafe { chain.GetCurrentBackBufferIndex() } as usize + BUFFERS - 1) % BUFFERS;
        let buffers = [0, 1, 2].map(|at| unsafe { chain.GetBuffer::<ID3D12Resource>(at) }.expect("a buffer"));
        let (scene, interface) = hdr::frame();
        let host = self.title.host;
        let filter = filter_for(true, hdr::FORMAT, pictures.over.is_empty());
        let of = [&pictures.kept, &targets[0], &targets[1], &buffers[0], &buffers[1], &buffers[2]];
        let read = read(&mut self.title, &of, |list| {
            for (picture, target) in [&pictures.kept, &pictures.generated[0]].into_iter().zip(&targets) {
                let scene = Lit { texture: picture, viewed: hdr::FORMAT, space: scene };
                let over = pictures.over.first().zip(interface);
                let over = over.map(|((plane, viewed), space)| Lit { texture: plane, viewed: *viewed, space });
                assert!(record_hdr(host, list, target, (&Layout::whole(SIZE), hdr::FORMAT), &scene, over.as_ref(), filter));
                unsafe { list.ResourceBarrier(&[transition(target, TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]) };
            }
        });
        let [given, kept, generated] = [0, 1, 2].map(|at| read[at].clone());
        let shown = &read[3..];
        assert_eq!(given == kept, as_given, "picture {}: drawn as the title gives it", self.n);
        assert!(shown[last] == kept, "picture {}: the title's own is not the one shown without generation", self.n);
        let there = shown.contains(&generated);
        self.drawn.extend([kept, generated]);
        let known = shown.iter().all(|buffer| self.drawn.contains(buffer));
        assert!(known || self.n < BUFFERS as u32, "picture {}: one shown that no pass draws", self.n);
        let old = self.drawn.len().saturating_sub(2 * BUFFERS);
        self.drawn.drain(..old);
        there
    }
}

fn plays() {
    let peak: f32 = std::env::var(PEAK).expect("a peak").parse().expect("a peak");
    let host = offered_a_stand_in();
    hdr::on_a_screen_of(peak);
    hdr::shot_output_pq(true);
    hdr::set_drawn_peak(peak.clamp(400.0, 1000.0) as u32);
    hdr::set_frame(space::G2084_P2020, None);
    hdr::set_look(Look::Soft);
    prepare_curve();
    until("the pipeline of the curves", || lit(space::G2084_P2020, hdr::FORMAT, true).then_some(()));
    let mut title = Title::shown_in(host, SIZE, RENDER, (hdr::FORMAT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL));
    title.world = scenery;
    until("the first picture", || title.frame(0, false).then_some(()));
    let mut played = Played { title, n: 0, drawn: Vec::new() };
    for apart in [false, true] {
        played.title.apart = apart;
        hdr::set_frame(space::G2084_P2020, apart.then_some(space::G22_P709));
        for (look, percent) in Look::ALL.into_iter().flat_map(|look| [0, 100].map(|percent| (look, percent))) {
            hdr::set_look(look);
            color_filter::set(percent);
            until("the filter's pipeline", || (percent == 0 || filter_for(true, hdr::FORMAT, !apart).is_some()).then_some(()));
            let as_given = look == Look::Original && peak >= 400.0 && !apart && percent == 0;
            let generated = (0..FRAMES).filter(|_| played.frame(as_given)).count();
            let named = format!("{look:?}, filter {percent} %, {peak} nits, interface apart {apart}");
            println!("{named}: {generated} generated pictures of {FRAMES} seen");
            assert!(generated > 0, "{named}: no generated picture was seen");
        }
    }
    played.title.ends();
}

#[test]
fn a_generated_picture_is_drawn_with_the_look_of_the_titles_own() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let ended_well = ["270", "1000"].map(|peak| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (PEAK, peak)];
        in_a_process_of_its_own(module_path!(), "a_generated_picture_is_drawn_with_the_look_of_the_titles_own", "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}
