// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};

use super::*;

const RING: u64 = 8;

pub(crate) type Record<'a> = &'a dyn Fn(&ID3D12GraphicsCommandList);

enum By {
    Model(runtime::Feature),
    StandIn(ID3D12Resource),
}

pub(crate) struct Answer {
    size: [u32; 2],
    pass: Pass,
    proxy: ID3D12Resource,
    model: ID3D12Resource,
    resolved: ID3D12Resource,
    inputs: NrInputs,
    by: By,
}

pub(crate) fn offered(host: &Host) -> Result<(), String> {
    tracing::subscriber::set_global_default(Said).expect("the only subscriber");
    begin_run(std::env::temp_dir().join(format!("coroq-nr-queued-{}", std::process::id())), "test");
    dlss::prepare()?;
    loop {
        match runtime::check(host) {
            Some(offered) => return offered.map_err(str::to_owned),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn made_on(size: [u32; 2], run: &dyn Fn(Record)) -> runtime::Feature {
    arm_session().expect("the session's mark");
    let feature = runtime::Feature::prepare(|map| configure_creation(map, size, &Tuning::DEFAULT)).expect("NGX is ready");
    let (feature, result) = (RefCell::new(feature), Cell::new(0));
    run(&|l| result.set(feature.borrow_mut().create(l, || {}).0));
    let (feature, result) = (feature.into_inner(), result.get());
    assert!(succeeded(result) && feature.created(), "NGX does not make DLSS 5 on this queue: {result:#x}");
    feature
}

fn view(resource: &ID3D12Resource) -> Option<(&ID3D12Resource, DXGI_FORMAT)> {
    Some((resource, PROXY_FORMAT))
}

impl Answer {
    pub(crate) fn new(host: &Host, shown: &Shown, real: bool, run: &dyn Fn(Record)) -> Answer {
        let size = shown.size;
        let unordered = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let made = |state| texture(host, size, PROXY_FORMAT, unordered, state).expect("a texture");
        Answer {
            size,
            pass: Pass::new(&host.device).expect("our own pass"),
            proxy: made(PROXY_REST),
            model: made(OUTPUT_REST),
            resolved: made(D3D12_RESOURCE_STATE_COMMON),
            inputs: shown.inputs(),
            by: if real { By::Model(made_on(size, run)) } else { By::StandIn(made(PROXY_REST)) },
        }
    }

    pub(crate) fn give(
        &self,
        l: &ID3D12GraphicsCommandList,
        n: u64,
        [picture, kept]: [&ID3D12Resource; 2],
        long: &dyn Fn(),
    ) {
        let Self { size, pass, proxy, model, resolved, inputs, by } = self;
        let (common, written) = (D3D12_RESOURCE_STATE_COMMON, OUTPUT_REST);
        let (source, target) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        let slot = (n % RING) as u32 * 2 * VIEWS_PER_FRAME;
        let plain = Constants {
            same_size: 1,
            src: *size,
            work: *size,
            white: 1.0,
            max_ratio: MAX_RATIO,
            strength: 1.0,
            ..Constants::default()
        };
        unsafe {
            l.ResourceBarrier(&[transition(picture, common, PROXY_REST), transition(proxy, PROXY_REST, written)]);
            pass.dispatch(l, slot, [view(picture), None, None], (proxy, PROXY_FORMAT), &plain, *size);
            l.ResourceBarrier(&[transition(proxy, written, PROXY_REST)]);
        }
        match by {
            By::Model(feature) => {
                let frame = Frame { color: proxy, output: model, inputs, size: *size, reset: n == 0 };
                let result = feature.evaluate(l, |map| set_evaluation(map, &frame, &Tuning::DEFAULT));
                assert!(succeeded(result), "picture {n}: {result:#x}");
            }
            By::StandIn(past) => {
                long();
                let half = Constants { mode: 1, strength: if n == 0 { 0.0 } else { 0.5 }, ..plain };
                let read = [view(proxy), view(proxy), view(past)];
                unsafe {
                    pass.dispatch(l, slot + VIEWS_PER_FRAME, read, (model, PROXY_FORMAT), &half, *size);
                    l.ResourceBarrier(&[transition(model, written, source), transition(past, PROXY_REST, target)]);
                    l.CopyResource(past, model);
                    l.ResourceBarrier(&[transition(model, source, written), transition(past, target, PROXY_REST)]);
                }
            }
        }
        let whole = Constants { mode: 1, ..plain };
        let read = [view(picture), view(proxy), view(model)];
        unsafe {
            l.ResourceBarrier(&[transition(model, written, PROXY_REST), transition(resolved, common, written)]);
            pass.dispatch(l, slot + 4, read, (resolved, PROXY_FORMAT), &whole, *size);
            l.ResourceBarrier(&[
                transition(model, PROXY_REST, written),
                transition(picture, PROXY_REST, common),
                transition(resolved, written, source),
                transition(kept, common, target),
            ]);
            l.CopyResource(kept, resolved);
            l.ResourceBarrier(&[transition(resolved, source, common), transition(kept, target, common)]);
        }
    }
}
