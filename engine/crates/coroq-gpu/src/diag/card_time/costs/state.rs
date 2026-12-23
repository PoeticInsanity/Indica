// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const VIEWS: u32 = 4096;
const SAMPLERS: u32 = 64;
const LONG_PIXEL: u32 = 64;

const OTHERS: &str = "
cbuffer Words : register(b0) { uint4 words[2]; };
float4 vs(uint id : SV_VertexID) : SV_Position {
    return float4(float2(id >> 1, id & 1) * 0.01f + float2(words[1].xy & 1u), 0.5f, 1.0f);
}
float4 ps(float4 at : SV_Position) : SV_Target { return at.z; }
float4 vs_wide(uint id : SV_VertexID) : SV_Position {
    return float4(float2(id & 2, (id << 1) & 2) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), 0.5f, 1.0f);
}
float4 ps_long(float4 at : SV_Position) : SV_Target {
    float4 v = float4(at.yx, 2.0f, 1.0f) * 0.01f;
    [loop] for (uint i = 0; i < words[0].y; i++) { v = mad(v.wxyz, 0.6f, v.yzwx * 0.4f); }
    return v;
}
";

struct Kind {
    name: &'static str,
    items: u32,
    instances: u32,
    own: ID3D12PipelineState,
    other: ID3D12PipelineState,
    blended: ID3D12PipelineState,
    elsewhere: ID3D12PipelineState,
}

struct State {
    root: ID3D12RootSignature,
    views: [ID3D12DescriptorHeap; 2],
    samplers: ID3D12DescriptorHeap,
    targets: ID3D12DescriptorHeap,
    step: usize,
    _kept: [ID3D12Resource; 2],
    kinds: [Kind; 3],
}

impl State {
    fn new(bench: &Bench) -> Self {
        let device = &bench.device;
        let heap = |kind, count, flags| unsafe {
            device
                .CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: count,
                    Flags: flags,
                    NodeMask: 0,
                })
                .expect("a heap")
        };
        let shown = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE;
        let root = root_signature_from_params(
            device,
            &[
                root_param_constants(0, WORDS),
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_CBV, 1),
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
            ],
        )
        .expect("a root signature");
        let made = |root: &ID3D12RootSignature, blend: bool, from: &str, entries: [windows::core::PCSTR; 2]| {
            let vs = compile(from, entries[0], s!("vs_5_1")).expect("a shader");
            let ps = compile(from, entries[1], s!("ps_5_1")).expect("a shader");
            crate::presentation::planes::make_pipeline(device, root, FORMAT, blend, &vs, &ps).expect("a pipeline")
        };
        let kind = |name, items: u32, instances, entries| Kind {
            name,
            items: items.max(2),
            instances,
            own: made(&bench.root, false, SOURCE, entries),
            other: made(&bench.root, false, OTHERS, entries),
            blended: made(&bench.root, true, SOURCE, entries),
            elsewhere: made(&root, false, SOURCE, entries),
        };
        let items = bench.size.items;
        let kinds = [
            kind("draws of one small triangle", items, 1, [s!("vs"), s!("ps")]),
            kind("draws of 1,000 small triangles", items / 4, TRIANGLES, [s!("vs"), s!("ps")]),
            kind("draws of 65,536 long pixels", items / 16, 1, [s!("vs_wide"), s!("ps_long")]),
        ];
        let targets = heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV, 2, D3D12_DESCRIPTOR_HEAP_FLAG_NONE);
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) } as usize;
        let drawn = D3D12_RESOURCE_STATE_RENDER_TARGET;
        let kept = [0, 1].map(|i| unsafe {
            let target = texture(device, [SIDE, SIDE, 1], FORMAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, drawn);
            let at = targets.GetCPUDescriptorHandleForHeapStart().ptr + i * step;
            device.CreateRenderTargetView(&target, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at });
            target
        });
        Self {
            root,
            views: [0, 1].map(|_| heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, VIEWS, shown)),
            samplers: heap(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, SAMPLERS, shown),
            targets,
            step,
            _kept: kept,
            kinds,
        }
    }

    fn heaps(&self, l: &ID3D12GraphicsCommandList7, i: usize) {
        unsafe { l.SetDescriptorHeaps(&[Some(self.views[i].clone()), Some(self.samplers.clone())]) };
    }

    fn target(&self, l: &ID3D12GraphicsCommandList7, i: usize) {
        unsafe {
            let at = self.targets.GetCPUDescriptorHandleForHeapStart().ptr + i * self.step;
            l.OMSetRenderTargets(1, Some(&D3D12_CPU_DESCRIPTOR_HANDLE { ptr: at }), false, None);
        }
    }
}

type Change<'a> = Box<dyn Fn(&ID3D12GraphicsCommandList7, usize) + 'a>;

impl Bench {
    fn rooted_again(&self, l: &ID3D12GraphicsCommandList7, root: &ID3D12RootSignature) {
        unsafe {
            let given = self.given.GetGPUVirtualAddress();
            l.SetGraphicsRootSignature(root);
            l.SetGraphicsRoot32BitConstants(0, WORDS, [0, LONG_PIXEL, 0, 0, 0, 0, 0, 0u32].as_ptr().cast(), 0);
            l.SetGraphicsRootConstantBufferView(1, self.constants(0));
            l.SetGraphicsRootShaderResourceView(2, given + RECORDS);
            l.SetGraphicsRootShaderResourceView(3, given + RECORDS);
        }
    }

    fn state_changes(&self) -> Vec<(String, f64)> {
        let state = State::new(self);
        let s = &state;
        let view = |l: &ID3D12GraphicsCommandList7, side: u32| unsafe {
            let side = side as f32;
            l.RSSetViewports(&[D3D12_VIEWPORT { Width: side, Height: side, MaxDepth: 1.0, ..Default::default() }]);
        };
        s.kinds
            .iter()
            .flat_map(|kind| {
                let pipelines = |second| [&kind.own, second];
                let set = |l: &ID3D12GraphicsCommandList7, one: &ID3D12PipelineState| unsafe { l.SetPipelineState(one) };
                let changes: Vec<(&str, Change<'_>)> = vec![
                    ("nothing between", Box::new(|_, _| ())),
                    ("another program between", Box::new(move |l, i| set(l, pipelines(&kind.other)[i]))),
                    ("the same program, blended or not, between", Box::new(move |l, i| set(l, pipelines(&kind.blended)[i]))),
                    ("the same root signature and its arguments again", Box::new(|l, _| self.rooted_again(l, &self.root))),
                    ("another root signature, its arguments and pipeline", Box::new(move |l, i| {
                        self.rooted_again(l, [&self.root, &s.root][i]);
                        set(l, pipelines(&kind.elsewhere)[i]);
                    })),
                    ("the same descriptor heaps again", Box::new(|l, _| s.heaps(l, 0))),
                    ("another heap of views", Box::new(|l, i| s.heaps(l, i))),
                    ("the same target again", Box::new(|l, _| s.target(l, 0))),
                    ("another target", Box::new(|l, i| s.target(l, i))),
                    ("another viewport", Box::new(move |l, i| view(l, SIDE - 1 + i as u32))),
                    ("a wait of all", Box::new(|l, _| record_global(l, EVERYTHING))),
                ];
                changes.into_iter().map(|(how, change)| {
                    self.warm();
                    let took = self.median(|| {
                        self.run(|l| {
                            self.state(l);
                            self.rooted_again(l, &self.root);
                            s.heaps(l, 0);
                            s.target(l, 0);
                            set(l, &kind.own);
                            self.mark(l, 0);
                            for i in 0..kind.items {
                                change(l, i as usize % 2);
                                unsafe { l.DrawIndexedInstanced(3, kind.instances, 0, 0, 0) };
                            }
                            self.mark(l, 1);
                        });
                        self.ns()
                    });
                    (format!("{}: {how}", kind.name), took / f64::from(kind.items))
                })
                .collect::<Vec<_>>()
            })
            .collect()
    }
}

#[test]
#[ignore = "draws every change of state on the software card, run alone with --ignored --nocapture"]
fn every_change_of_state_is_drawn_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let table = text(&bench.state_changes());
    println!("{table}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(table.lines().count(), 33, "{table}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_a_change_of_state_costs_the_card() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 4096, lists: 4, runs: 9, warm: Duration::from_millis(150) });
    let table = text(&bench.state_changes());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
