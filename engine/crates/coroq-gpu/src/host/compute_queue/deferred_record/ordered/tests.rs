// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::s;

use super::super::{Execution, RootArguments};
use super::*;
use crate::host::lists::KeptByList;
use crate::host::{compile, root_param_constants, root_signature_from_params};
use crate::submission::draw::reach::Touch;

mod calls;
mod proof;

const REGION: u32 = 32;
const REGIONS: u32 = 24;
const IMAGES: usize = 3;
const WORDS: u32 = REGION * (REGIONS + IMAGES as u32);
const ASKED: usize = 4;
const READ_LAYOUT: u32 = 6;
const WRITE_LAYOUT: u32 = 3;
const SCOPES: [GlobalBarrier; 5] = [
    GlobalBarrier { sync: [0x80, 0x80], access: [0x10, 0x90] },
    GlobalBarrier { sync: [0x80, 0x880], access: [0x10, 0x290] },
    GlobalBarrier { sync: [0x280, 0x280], access: [0x410, 0x890] },
    GlobalBarrier { sync: [0x1000, 0x1000], access: [0x10, 0x90] },
    GlobalBarrier { sync: [1, 1], access: [0, 0] },
];
const RECORDS_TOO: GlobalBarrier = GlobalBarrier { sync: [0x880, 0x880], access: [0x210, 0x290] };
const TO_PIXELS: GlobalBarrier = GlobalBarrier { sync: [0x80, 0x10], access: [0x10, 0x90] };
const FROM_PIXELS: GlobalBarrier = GlobalBarrier { sync: [0x10, 0x80], access: [0x90, 0x90] };

const SOURCE: &str = "
cbuffer Words : register(b0) { uint from; uint to; uint count; uint seed; };
RWByteAddressBuffer words : register(u0);
RWTexture2D<uint> painted : register(u1);
Texture2D<uint> looked : register(t0);
uint mixed(uint a) { a ^= a >> 16; a *= 0x7feb352du; a ^= a >> 15; a *= 0x846ca68bu; return a ^ (a >> 16); }
uint slowly(uint a) { [loop] for (uint n = seed % 7 * 400; n > 0; n--) a = mixed(a + n); return mixed(a ^ seed); }
void put(uint i, uint value) { words.Store(4 * (to + i), slowly(value) + 3 * words.Load(4 * (to + i))); }
[numthreads(8, 1, 1)] void mixes(uint i : SV_DispatchThreadID) { if (i < count) put(i, words.Load(4 * (from + i))); }
[numthreads(8, 1, 1)] void turns(uint i : SV_DispatchThreadID) { if (i < count) put(i, ~words.Load(4 * (from + i)) * 5); }
[numthreads(8, 1, 1)] void looks(uint i : SV_DispatchThreadID) { if (i < count) put(i, looked.Load(int3(i, 0, 0))); }
[numthreads(8, 1, 1)] void asks(uint i : SV_DispatchThreadID) {
    if (i == 0) words.Store3(4 * to, uint3(1 + mixed(words.Load(4 * from) ^ seed) % 4, 1, 1));
}
[numthreads(8, 1, 1)] void paints(uint i : SV_DispatchThreadID) {
    if (i < count) painted[uint2(i, 0)] = slowly(words.Load(4 * (from + i))) + 3 * to * painted[uint2(i, 0)];
}";

struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % most
    }

    fn one_in(&mut self, most: u64) -> bool {
        self.below(most) == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    Mixes,
    Turns,
    Looks(usize),
    Paints(usize),
    Asks,
}

#[derive(Clone, Debug)]
enum Step {
    Launch { what: What, values: [u32; 4], records: Option<usize>, left_out: Option<usize>, known: bool },
    Wait(Option<GlobalBarrier>, Vec<(usize, bool, [u32; 2])>),
    Value(u32, u32),
    Heaps,
    Copy(u32),
    CopyWithin(u32),
    Own([u32; 2]),
    OwnWithin([u32; 2]),
    Cut,
    Native(bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftOut {
    BehindAWord,
    Marked,
    OfTheSecondList,
    OfTheSecondListInOrder,
}

struct Played {
    words: Vec<u32>,
    said: Vec<String>,
    calls: Vec<calls::Call>,
    absent: u64,
}

struct Machine {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    programs: [ID3D12PipelineState; 5],
    own: (ID3D12RootSignature, ID3D12PipelineState),
    words: ID3D12Resource,
    upload: ID3D12Resource,
    back: ID3D12Resource,
    asked: ID3D12Resource,
    asked_first: ID3D12Resource,
    images: [ID3D12Resource; IMAGES],
    heap: ID3D12DescriptorHeap,
    stride: u64,
    signature: &'static ID3D12CommandSignature,
    left_out: [Word; 2],
    said: Option<ID3D12InfoQueue>,
}

fn control_layer() -> bool {
    let mut layer: Option<ID3D12Debug> = None;
    let there = unsafe { D3D12GetDebugInterface(&mut layer) }.is_ok();
    layer.iter().for_each(|layer| unsafe { layer.EnableDebugLayer() });
    there
}

fn errors(said: &ID3D12InfoQueue) -> Vec<String> {
    let message = |i| unsafe {
        let mut size = 0;
        said.GetMessage(i, None, &mut size).ok()?;
        let mut buffer = vec![0u64; size.div_ceil(8)];
        let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
        said.GetMessage(i, Some(message), &mut size).ok()?;
        let text = std::slice::from_raw_parts((*message).pDescription.cast::<u8>(), (*message).DescriptionByteLength);
        ((*message).Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0).then(|| String::from_utf8_lossy(text).into_owned())
    };
    let errors = (0..unsafe { said.GetNumStoredMessages() }).filter_map(message).collect();
    unsafe { said.ClearStoredMessages() };
    errors
}

fn resource(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, desc: &D3D12_RESOURCE_DESC, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut made) }.expect("a resource");
    made.expect("a resource")
}

fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, words: u32, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: 4 * u64::from(words),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    resource(device, heap, &desc, state)
}

fn uploaded(device: &ID3D12Device, words: &[u32]) -> ID3D12Resource {
    let made = buffer(device, D3D12_HEAP_TYPE_UPLOAD, words.len() as u32, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    let mut at = std::ptr::null_mut();
    unsafe {
        made.Map(0, None, Some(&mut at)).expect("mapped");
        at.cast::<u32>().copy_from_nonoverlapping(words.as_ptr(), words.len());
        made.Unmap(0, None);
    }
    made
}

fn table(shader_register: u32, kind: D3D12_DESCRIPTOR_RANGE_TYPE) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: 1, BaseShaderRegister: shader_register, ..Default::default() }
}

fn param(range: &D3D12_DESCRIPTOR_RANGE) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: range },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

impl Machine {
    fn new(watched: bool) -> Self {
        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let adapter: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
            device.expect("a device")
        };
        let ranges = [table(1, D3D12_DESCRIPTOR_RANGE_TYPE_UAV), table(0, D3D12_DESCRIPTOR_RANGE_TYPE_SRV)];
        let words = D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, ..Default::default() };
        let root = |constants| {
            let params = [root_param_constants(0, constants), words, param(&ranges[0]), param(&ranges[1])];
            root_signature_from_params(&device, &params).expect("a root signature")
        };
        let program = |entry, root: &ID3D12RootSignature| {
            let code = compile(SOURCE, entry, s!("cs_5_1")).expect("compiled");
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState::<ID3D12PipelineState>(&desc) }.expect("a program")
        };
        let (root, own) = (root(4), root(5));
        let own = (own.clone(), program(s!("mixes"), &own));
        let programs = [s!("mixes"), s!("turns"), s!("looks"), s!("paints"), s!("asks")].map(|entry| program(entry, &root));
        let image = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(REGION),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32_UINT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let common = D3D12_RESOURCE_STATE_COMMON;
        let images: [ID3D12Resource; IMAGES] = std::array::from_fn(|_| resource(&device, D3D12_HEAP_TYPE_DEFAULT, &image, common));
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let (heap, stride) = unsafe {
            let heap: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: kind,
                    NumDescriptors: 2 * IMAGES as u32,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    ..Default::default()
                })
                .expect("a heap");
            let stride = device.GetDescriptorHandleIncrementSize(kind) as usize;
            let at = |n: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.GetCPUDescriptorHandleForHeapStart().ptr + n * stride };
            for (n, image) in images.iter().enumerate() {
                device.CreateUnorderedAccessView(image, None, None, at(2 * n));
                device.CreateShaderResourceView(image, None, at(2 * n + 1));
            }
            (heap, stride as u64)
        };
        let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() };
        let desc = D3D12_COMMAND_SIGNATURE_DESC { ByteStride: 12, NumArgumentDescs: 1, pArgumentDescs: &argument, NodeMask: 0 };
        let mut signature: Option<ID3D12CommandSignature> = None;
        unsafe { device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut signature) }.expect("a signature");
        let start: Vec<u32> = (0..WORDS).map(|n| n.wrapping_mul(0x9E37_79B9)).collect();
        let predicates = uploaded(&device, &[0, 0, 1, 0]);
        let written = |words| {
            let flags = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
            buffer(&device, D3D12_HEAP_TYPE_DEFAULT, words, flags, D3D12_RESOURCE_STATE_COMMON)
        };
        Machine {
            queue: unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue"),
            words: written(WORDS),
            upload: uploaded(&device, &start),
            back: buffer(&device, D3D12_HEAP_TYPE_READBACK, WORDS, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST),
            asked: written(4 * ASKED as u32),
            asked_first: uploaded(&device, &[2, 1, 1, 0].repeat(ASKED)),
            signature: Box::leak(Box::new(signature.expect("a signature"))),
            left_out: Word::two_for_test(predicates),
            said: watched.then(|| device.cast::<ID3D12InfoQueue>().expect("what the layer says")),
            root,
            programs,
            own,
            images,
            heap,
            stride,
            device,
        }
    }

    fn address(&self) -> u64 {
        unsafe { self.words.GetGPUVirtualAddress() }
    }

    fn asked_address(&self) -> u64 {
        unsafe { self.asked.GetGPUVirtualAddress() }
    }

    fn handle(&self, at: usize) -> u64 {
        unsafe { self.heap.GetGPUDescriptorHandleForHeapStart() }.ptr + at as u64 * self.stride
    }

    fn change(&self, image: usize, read: bool, sync: [u32; 2]) -> TextureBarrier {
        let write = (WRITE_LAYOUT, 0x10);
        let (from, to) = if read { (write, (READ_LAYOUT, 0x80)) } else { ((READ_LAYOUT, 0x80), write) };
        TextureBarrier {
            sync,
            access: [from.1, to.1],
            layout: [from.0, to.0],
            resource: self.images[image].as_raw(),
            sub: [u32::MAX, 0, 0, 0, 0, 0],
            flags: 0,
        }
    }

    fn held(&self, taken: bool, l: &ID3D12GraphicsCommandList7) {
        let ends = [(0, 0x8000_0000, 0), (0x80, 0x10, WRITE_LAYOUT)];
        let [from, to] = if taken { ends } else { [ends[1], ends[0]] };
        let change = |image: &ID3D12Resource| TextureBarrier {
            sync: [from.0, to.0],
            access: [from.1, to.1],
            layout: [from.2, to.2],
            resource: image.as_raw(),
            sub: [u32::MAX, 0, 0, 0, 0, 0],
            flags: 0,
        };
        crate::submission::barriers::record_groups(l, &[], &self.images.each_ref().map(change));
    }

    fn touches(&self, what: What, values: [u32; 4], records: Option<usize>) -> Vec<Touch> {
        touched(what, values, records, [self.address(), self.asked_address()], |n| self.images[n].as_raw() as u64)
    }

    fn begins(&self, chunk: &mut Chunk) {
        chunk.put(Command::Root(Pipe::Compute, KeptByList::new(&self.root).lent()));
    }

    fn copied(&self, region: u32) -> Command {
        Command::Copy(self.words.clone(), 4 * u64::from(region * REGION), self.upload.clone(), 0, 4 * u64::from(REGION))
    }

    fn tape(&self, story: &[Step], how: LeftOut) -> Vec<Chunk> {
        let left = |word: Option<usize>| {
            let word = word.map(|word| self.left_out[word]);
            if how == LeftOut::BehindAWord { Command::LeftOut(word) } else { Command::Apart(word) }
        };
        let mut chunks = vec![Chunk::default()];
        let mut sent: ([Option<u32>; 4], [Option<u64>; 3], Option<usize>) = Default::default();
        let mut over = false;
        chunks[0].put(Command::heaps(&[Some(self.heap.clone())], true));
        self.begins(&mut chunks[0]);
        for step in story {
            let chunk = chunks.last_mut().expect("a chunk");
            match step {
                Step::Launch { what, values, records, left_out, known } => {
                    let program = match what {
                        What::Mixes => 0,
                        What::Turns => 1,
                        What::Looks(_) => 2,
                        What::Paints(_) => 3,
                        What::Asks => 4,
                    };
                    let buffer = if *what == What::Asks { self.asked_address() } else { self.address() };
                    if sent.1[2].replace(buffer) != Some(buffer) || values[3] % 9 == 4 {
                        chunk.put(Command::View(Pipe::Compute, Arg::Uav, 1, buffer));
                    }
                    if sent.2.replace(program) != Some(program) {
                        let pso = &self.programs[program];
                        chunk.put(if program % 2 == 0 { Command::Pipeline(KeptByList::new(pso).lent()) } else { Command::OwnPipeline(pso.clone()) });
                    }
                    let mut arguments = RootArguments::default();
                    if let What::Looks(n) | What::Paints(n) = what {
                        let reads = matches!(what, What::Looks(_));
                        let (at, handle) = (usize::from(reads), self.handle(2 * n + usize::from(reads)));
                        if sent.1[at].replace(handle) != Some(handle) || values[3] % 3 == 1 {
                            arguments.view(Arg::Table, 2 + at as u32, handle);
                        }
                    }
                    let differ: Vec<usize> = (0..4).filter(|&at| sent.0[at] != Some(values[at])).collect();
                    for &at in &differ {
                        sent.0[at] = Some(values[at]);
                    }
                    if arguments.is_empty() {
                        for &at in &differ {
                            chunk.put(Command::Word(Pipe::Compute, 0, values[at], at as u32));
                        }
                    } else {
                        differ.iter().for_each(|&at| arguments.constants(0, &values[at..=at], at as u32));
                        let arguments = chunk.arguments(Pipe::Compute, &arguments);
                        chunk.put(arguments);
                    }
                    if left_out.is_some() {
                        chunk.put(left(*left_out));
                    }
                    if *known {
                        let touches = chunk.stash(&self.touches(*what, *values, *records));
                        chunk.put(Command::Reach(touches));
                    }
                    if left_out.is_none() && over {
                        chunk.put(left(None));
                    }
                    over = left_out.is_some();
                    if let Some(at) = records {
                        let run = chunk.stash(&[Execution::once(16 * *at as u64)]);
                        chunk.put(Command::Indirect(self.signature, self.asked.clone(), None, run));
                    } else {
                        chunk.put(Command::Dispatch(REGION / 8, 1, 1));
                    }
                }
                Step::Wait(scope, images) => {
                    let changes: Vec<TextureBarrier> = images.iter().map(|&(image, read, sync)| self.change(image, read, sync)).collect();
                    chunk.put(match (scope, &changes[..]) {
                        (Some(global), []) => Command::Global(*global),
                        _ => Command::Barriers(Box::new(coalesce::Held::new(scope.as_slice(), &changes))),
                    });
                }
                Step::Value(at, value) => {
                    sent.0[*at as usize] = Some(*value);
                    let span = chunk.stash(&[*value]);
                    chunk.put(Command::Constants(Pipe::Compute, 0, span, *at));
                }
                Step::Heaps => {
                    chunk.put(Command::heaps(&[Some(self.heap.clone())], true));
                    (sent.1[0], sent.1[1]) = (None, None);
                }
                Step::Copy(region) => {
                    if std::mem::take(&mut over) {
                        chunk.put(left(None));
                    }
                    let wait = |sync, access| Command::Global(GlobalBarrier { sync, access });
                    chunk.put(wait([0x80, 0x200], [0x10, 0x400]));
                    chunk.put(self.copied(*region));
                    chunk.put(wait([0x200, 0x80], [0x400, 0x10 | 0x80]));
                }
                Step::CopyWithin(region) => chunk.put(self.copied(*region)),
                Step::Own([from, to]) | Step::OwnWithin([from, to]) => {
                    if matches!(step, Step::Own(_)) && std::mem::take(&mut over) {
                        chunk.put(left(None));
                    }
                    let ((root, program), words) = (self.own.clone(), self.address());
                    let values = [REGION * from, REGION * to, REGION, 3];
                    chunk.put(Command::Global(RECORDS_TOO));
                    chunk.put(Command::Call(Box::new(move |l| unsafe {
                        l.SetComputeRootSignature(&root);
                        l.SetPipelineState(&program);
                        l.SetComputeRootUnorderedAccessView(1, words);
                        l.SetComputeRoot32BitConstants(0, 4, values.as_ptr().cast(), 0);
                        l.Dispatch(REGION / 8, 1, 1);
                    })));
                    chunk.put(Command::Global(RECORDS_TOO));
                    self.begins(chunk);
                    sent = Default::default();
                }
                Step::Cut | Step::Native(false) => chunks.push(Chunk::default()),
                Step::Native(true) => {
                    let mut chunk = Chunk::default();
                    self.begins(&mut chunk);
                    chunks.push(chunk);
                    sent = Default::default();
                }
            }
        }
        if over {
            chunks.last_mut().expect("a chunk").put(left(None));
        }
        chunks
    }

    fn played(&self, story: &[Step], way: Option<Way>, how: LeftOut) -> Played {
        let second = matches!(how, LeftOut::OfTheSecondList | LeftOut::OfTheSecondListInOrder);
        let cuts = story.iter().filter(|step| matches!(step, Step::Cut | Step::Native(_)));
        let native: Vec<bool> = cuts.map(|step| matches!(step, Step::Native(_))).collect();
        let common = D3D12_RESOURCE_STATE_COMMON;
        let filled = |l: &ID3D12GraphicsCommandList7, to: &ID3D12Resource, from: &ID3D12Resource, words: u32| unsafe {
            l.ResourceBarrier(&[crate::host::transition(to, common, D3D12_RESOURCE_STATE_COPY_DEST)]);
            l.CopyBufferRegion(to, 0, from, 0, 4 * u64::from(words));
            l.ResourceBarrier(&[crate::host::transition(to, D3D12_RESOURCE_STATE_COPY_DEST, common)]);
        };
        let mut held = Vec::new();
        let mut send = |goes: bool, record: &mut dyn FnMut(&ID3D12GraphicsCommandList7)| unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            calls::keep(&list);
            record(&list);
            let closed = list.Close();
            if closed.is_ok() && goes {
                self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            }
            held.push((allocator, list));
        };
        send(true, &mut |l| {
            filled(l, &self.words, &self.upload, WORDS);
            filled(l, &self.asked, &self.asked_first, 4 * ASKED as u32);
            self.held(true, l);
        });
        let (mut calls, mut kept, mut absent) = (Vec::new(), Vec::new(), 0);
        send(!second, &mut |l| {
            calls::taken();
            let (mut run, mut done) = (Run::default(), Vec::new());
            way.into_iter().for_each(|way| run.begins(way));
            for (n, chunk) in self.tape(story, how).into_iter().enumerate() {
                match way {
                    None => {
                        chunk.issue(l);
                        done.push(chunk);
                    }
                    Some(_) => run.take(chunk, l, &mut done),
                }
                if native.get(n) == Some(&true) {
                    way.into_iter().for_each(|_| run.finish(true, l, &mut done));
                    calls::apart();
                }
                if second {
                    kept.append(&mut done);
                }
                done.drain(..).for_each(|mut chunk| chunk.clear());
            }
            way.into_iter().for_each(|_| run.finish(false, l, &mut done));
            kept.append(&mut done);
            calls = calls::taken();
        });
        if second {
            send(true, &mut |l| {
                let told = match way.filter(|_| how == LeftOut::OfTheSecondListInOrder) {
                    Some(way) => {
                        let mut run = Run::default();
                        run.begins(way);
                        run.writes_second(&mut kept, l)
                    }
                    None => super::super::again::written(&kept, l),
                };
                (calls, absent) = (calls::taken(), told.absent);
            });
        }
        send(true, &mut |l| {
            self.held(false, l);
            let states = [common, D3D12_RESOURCE_STATE_COPY_SOURCE];
            unsafe {
                l.ResourceBarrier(&[crate::host::transition(&self.words, states[0], states[1])]);
                l.CopyBufferRegion(&self.back, 0, &self.words, 0, 4 * u64::from(WORDS));
                l.ResourceBarrier(&[crate::host::transition(&self.words, states[1], states[0])]);
            }
        });
        let words = unsafe {
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            self.queue.Signal(&fence, 1).expect("signalled");
            fence.SetEventOnCompletion(1, HANDLE::default()).expect("landed");
            self.device.GetDeviceRemovedReason().expect("the device is there");
            let mut at = std::ptr::null_mut();
            self.back.Map(0, None, Some(&mut at)).expect("mapped");
            let read = std::slice::from_raw_parts(at.cast::<u32>(), WORDS as usize).to_vec();
            self.back.Unmap(0, None);
            read
        };
        Played { words, said: self.said.as_ref().map(errors).unwrap_or_default(), calls, absent }
    }
}

fn touched(
    what: What,
    [from, to, count, _]: [u32; 4],
    records: Option<usize>,
    [words, asked]: [u64; 2],
    image: impl Fn(usize) -> u64,
) -> Vec<Touch> {
    let some = |base: u64, at: u32, count: u32, writes| Touch::bytes(base + 4 * u64::from(at), 4 * u64::from(count), writes);
    let image = |n: usize, writes| Touch::bytes(1 << 63 | image(n), 1, writes);
    let mut touches = match what {
        What::Mixes | What::Turns => vec![some(words, from, count, false), some(words, to, count, true)],
        What::Looks(n) => vec![image(n, false), some(words, to, count, true)],
        What::Paints(n) => vec![some(words, from, count, false), image(n, true)],
        What::Asks => vec![some(asked, from, 1, false), some(asked, to, 3, true)],
    };
    touches.extend(records.map(|at| some(asked, 4 * at as u32, 3, false)));
    touches
}

fn launch(what: What, values: [u32; 4]) -> Step {
    Step::Launch { what, values, records: None, left_out: None, known: true }
}

fn painted_first() -> Vec<Step> {
    let paint = |n: usize| launch(What::Paints(n), [REGION * n as u32, 0, REGION, 5 + n as u32]);
    (0..IMAGES).map(paint).chain([Step::Wait(Some(SCOPES[0]), Vec::new())]).collect()
}

fn looked_at_last(mut story: Vec<Step>, read: [bool; IMAGES]) -> Vec<Step> {
    let changes = |to: bool, read: &[bool; IMAGES]| (0..IMAGES).filter(|&n| read[n] != to).map(|n| (n, to, [0x80; 2])).collect::<Vec<_>>();
    story.push(Step::Wait(Some(SCOPES[0]), changes(true, &read)));
    story.extend((0..IMAGES).map(|n| launch(What::Looks(n), [0, REGION * (REGIONS + n as u32), REGION, 1000 + n as u32])));
    story.push(Step::Wait(Some(SCOPES[0]), changes(false, &[true; IMAGES])));
    story
}

fn thrown(dice: &mut Dice) -> Vec<Step> {
    const RECORDS: u64 = 1 << 40;
    let mut story = painted_first();
    let mut read = [false; IMAGES];
    let mut since: Vec<Touch> = Vec::new();
    let regions = 4 + dice.below(u64::from(REGIONS) - 4);
    let (waits, count) = (2 + dice.below(4), 12 + dice.below(80));
    for n in 0..count {
        let what = match dice.below(12) {
            0 | 1 => What::Looks(dice.below(IMAGES as u64) as usize),
            2 | 3 => What::Paints(dice.below(IMAGES as u64) as usize),
            4 | 5 => What::Turns,
            6 => What::Asks,
            _ => What::Mixes,
        };
        let mut changes = Vec::new();
        if let What::Looks(image) | What::Paints(image) = what {
            let reads = matches!(what, What::Looks(_));
            if read[image] != reads {
                read[image] = reads;
                changes.push((image, reads));
            }
        }
        for image in 0..IMAGES {
            if dice.one_in(12) && changes.iter().all(|c| c.0 != image) && what != What::Looks(image) && what != What::Paints(image) {
                read[image] = !read[image];
                changes.push((image, read[image]));
            }
        }
        if !changes.is_empty() || dice.below(waits) > 0 {
            let any = SCOPES[dice.below(SCOPES.len() as u64) as usize];
            let by = |sync| changes.iter().map(|&(image, read)| (image, read, sync)).collect::<Vec<_>>();
            let (steps, global) = match dice.below(5) {
                _ if changes.is_empty() => (vec![Step::Wait(Some(any), Vec::new())], true),
                0 => (vec![Step::Wait(Some(any), by([0x80; 2]))], true),
                1 => (vec![Step::Wait(None, by([0x80; 2]))], false),
                2 => (vec![Step::Wait(None, by([0x80; 2])), Step::Wait(Some(any), Vec::new())], true),
                3 => (vec![Step::Wait(Some(TO_PIXELS), Vec::new()), Step::Wait(None, by([0x10, 0x80]))], false),
                _ => (vec![Step::Wait(None, by([0x80, 0x10])), Step::Wait(Some(FROM_PIXELS), Vec::new())], false),
            };
            story.extend(steps);
            let changed = |touch: &Touch| changes.iter().any(|&(image, _)| touch.from == 1 << 63 | image as u64);
            since.retain(|touch| if global { touch.from >> 40 == 1 } else { !changed(touch) });
        }
        match dice.below(30) {
            0 => {
                story.push(Step::Copy(dice.below(regions) as u32));
                since.retain(|touch| touch.from >> 40 == 1);
            }
            1 => story.push(Step::Value(dice.below(4) as u32, dice.below(9) as u32)),
            2 => story.push(Step::Heaps),
            3 => story.push(Step::Native(dice.one_in(2))),
            4..=6 => story.push(Step::Cut),
            7 => {
                story.push(Step::Own([0; 2].map(|_: u32| dice.below(regions) as u32)));
                since.clear();
            }
            _ => {}
        }
        let words = |dice: &mut Dice| REGION * dice.below(regions) as u32 + dice.below(3) as u32 * 8;
        let ([from, to], most) = ([words(dice), words(dice)], 1 + dice.below(16) as u32);
        let values = [from, to, if from.abs_diff(to) < 16 && from != to { most.min(8) } else { most }, 100 + n as u32];
        let slot = |dice: &mut Dice| 4 * dice.below(ASKED as u64) as u32;
        let values = match what {
            What::Paints(_) => [values[0], 1, values[2], values[3]],
            What::Asks => [slot(dice), slot(dice), 1, values[3]],
            _ => values,
        };
        let records = (what != What::Asks && dice.one_in(5)).then(|| dice.below(ASKED as u64) as usize);
        let touches = touched(what, values, records, [0, RECORDS], |n| n as u64);
        if since.iter().any(|before| touches.iter().any(|touch| touch.meets(before))) {
            story.push(Step::Wait(Some(RECORDS_TOO), Vec::new()));
            since.clear();
        }
        since.extend(touches);
        let (left_out, known) = (dice.one_in(5).then(|| dice.below(2) as usize), !dice.one_in(14));
        story.push(Step::Launch { what, values, records, left_out, known });
    }
    looked_at_last(story, read)
}

fn waited_for_by_a_barrier_that_names_a_texture() -> Vec<Step> {
    let mixes = |n: u32, from: u32, to: u32| launch(What::Mixes, [REGION * from, REGION * to, REGION, 100 + n]);
    let named = |read| Step::Wait(None, vec![(1, read, [0x80; 2])]);
    let mut story = painted_first();
    story.extend([mixes(0, 3, 4), named(true), mixes(1, 4, 5), named(false), mixes(2, 6, 7), named(true), mixes(3, 5, 8)]);
    looked_at_last(story, [false, true, false])
}

fn records_read_then_written() -> Vec<Step> {
    let some = |n: u32, what, from: u32, to: u32, records| {
        let values = [from, to, if what == What::Asks { 1 } else { REGION }, 100 + n];
        Step::Launch { what, values, records, left_out: None, known: true }
    };
    let wait = || Step::Wait(Some(RECORDS_TOO), Vec::new());
    let mut story = painted_first();
    story.extend([
        some(0, What::Mixes, 3 * REGION, 4 * REGION, None),
        wait(),
        some(1, What::Mixes, 4 * REGION, 5 * REGION, Some(0)),
        wait(),
        some(2, What::Asks, 4, 0, None),
        wait(),
        some(3, What::Mixes, 5 * REGION, 6 * REGION, Some(0)),
        wait(),
        some(4, What::Mixes, 7 * REGION, 8 * REGION, None),
    ]);
    looked_at_last(story, [false; IMAGES])
}

fn within_what_is_left_out(step: Step) -> Vec<Step> {
    let mixes = |n: u32, from: u32, to: u32, left_out| {
        let values = [REGION * from, REGION * to, REGION, 100 + n];
        Step::Launch { what: What::Mixes, values, records: None, left_out, known: true }
    };
    let wait = || Step::Wait(Some(SCOPES[4]), Vec::new());
    let mut story = painted_first();
    story.extend([
        mixes(0, 3, 4, None),
        mixes(1, 5, 6, Some(0)),
        wait(),
        mixes(2, 6, 7, Some(0)),
        wait(),
        step,
        wait(),
        mixes(3, 7, 8, Some(0)),
        wait(),
        mixes(4, 9, 10, None),
        mixes(5, 8, 11, None),
        wait(),
        mixes(6, 10, 12, None),
    ]);
    looked_at_last(story, [false; IMAGES])
}

impl GlobalBarrier {
    pub(super) fn but_for_the_records(mut self) -> Self {
        (self.sync[0], self.access[0]) = (self.sync[0] & !0x800, self.access[0] & !0x200);
        self
    }
}

pub(super) fn with_a_launch_across_a_mark(mut chunks: Vec<Chunk>) -> Vec<Chunk> {
    for Chunk { commands, .. } in &mut chunks {
        let mark = commands.iter().position(|command| matches!(command, Command::Apart(_))).unwrap_or(commands.len());
        let launch = commands[mark..].iter().position(|c| matches!(c, Command::Dispatch(..) | Command::Indirect(..)));
        launch.into_iter().for_each(|launch| commands[mark..=mark + launch].rotate_left(1));
    }
    chunks
}

fn launches(calls: &[calls::Call]) -> usize {
    calls.iter().filter(|call| matches!(call, calls::Call::Launches(_))).count()
}

fn child(name: &str) -> bool {
    const CHILD: &str = "COROQ_TEST_ORDERED_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let name = [module_path!(), "::", name].concat();
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("the test in a process of its own");
    let said = String::from_utf8_lossy(&output.stdout);
    let wrong = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{wrong}", output.status);
    println!("{said}");
    false
}

#[test]
fn passes_put_in_order_write_the_same_words_and_the_control_layer_says_nothing() {
    if !child("passes_put_in_order_write_the_same_words_and_the_control_layer_says_nothing") {
        return;
    }
    let machine = Machine::new(control_layer());
    let mut dice = Dice(0x2545_F491_4F6C_DD1D);
    let mut stories: Vec<Vec<Step>> = (0..60).map(|_| thrown(&mut dice)).collect();
    stories.extend([waited_for_by_a_barrier_that_names_a_texture(), records_read_then_written()]);
    stories.extend([Step::CopyWithin(7), Step::OwnWithin([7, 13])].map(within_what_is_left_out));
    let titles: Vec<Played> = stories.iter().map(|story| machine.played(story, None, LeftOut::BehindAWord)).collect();
    for (n, title) in titles.iter().enumerate() {
        assert!(title.said.is_empty(), "story {n}, the title's order: {:?}", title.said);
    }
    let _ = tally::taken();
    let holds = |story: &[Step], title: &Played, played: &Played| machine.holds(story, &title.calls, &played.calls);
    for (n, (story, title)) in stories.iter().zip(&titles).enumerate() {
        for way in [Way::Needed, Way::TurnedRound, Way::Title] {
            let played = machine.played(story, Some(way), LeftOut::BehindAWord);
            assert!(played.said.is_empty(), "story {n}, {way:?}: {:?}", played.said);
            assert_eq!(holds(story, title, &played), Ok(()), "story {n}, {way:?}");
            assert_eq!(played.words, title.words, "story {n}, {way:?}");
        }
    }
    let made = tally::taken();
    println!("{made:?}");
    assert!(made.ordered > 100 && made.moved > 500 && made.waits < made.waits_before, "{made:?}");
    for fault in faults::STATE..=faults::RECORDS {
        faults::make(fault);
        let mut seen = [0; 3];
        for (story, title) in stories.iter().zip(&titles) {
            let played = machine.played(story, Some(Way::Needed), LeftOut::BehindAWord);
            let by = [holds(story, title, &played).is_err(), played.words != title.words, !played.said.is_empty()];
            seen.iter_mut().zip(by).for_each(|(seen, by)| *seen += usize::from(by));
        }
        faults::make(faults::NONE);
        println!("fault {fault}: seen by the calls, the words, the control layer in {seen:?} stories of {}", stories.len());
        assert!(seen[0] > 0, "fault {fault}");
    }
    what_is_marked_stays_where_the_title_has_it(&machine, &stories);
}

fn what_is_marked_stays_where_the_title_has_it(machine: &Machine, stories: &[Vec<Step>]) {
    let mut crossed = 0;
    let mut seen = [[0; 3]; faults::RECORDS as usize + 1];
    let _ = tally::taken();
    for (n, story) in stories.iter().enumerate() {
        let [whole, second] = [LeftOut::Marked, LeftOut::OfTheSecondList].map(|how| machine.played(story, None, how));
        assert!(whole.said.is_empty() && second.said.is_empty(), "story {n}: {:?} {:?}", whole.said, second.said);
        let is_absent = |step: &Step| matches!(step, Step::Launch { left_out: Some(0), .. });
        let absent = story.iter().filter(|step| is_absent(step)).count();
        assert_eq!(launches(&second.calls) + absent, launches(&whole.calls), "story {n}: what the second list holds");
        let there: Vec<Step> = story.iter().filter(|step| !is_absent(step)).cloned().collect();
        let mut unmarked = story.clone();
        for step in &mut unmarked {
            if let Step::Launch { left_out, .. } = step {
                *left_out = None;
            }
        }
        for way in [Way::Needed, Way::TurnedRound] {
            let played = machine.played(story, Some(way), LeftOut::Marked);
            assert!(played.said.is_empty(), "story {n}, {way:?}: {:?}", played.said);
            assert_eq!(machine.holds(story, &whole.calls, &played.calls), Ok(()), "story {n}, {way:?}, marked");
            assert_eq!(played.words, whole.words, "story {n}, {way:?}, marked");
            let bare = machine.played(&unmarked, Some(way), LeftOut::Marked);
            assert!(played.calls == bare.calls, "story {n}, {way:?}: a mark changes the title's own list");
            let played = machine.played(story, Some(way), LeftOut::OfTheSecondList);
            assert!(played.said.is_empty(), "story {n}, {way:?}: {:?}", played.said);
            assert!(played.calls == second.calls, "story {n}, {way:?}: a launch went across a mark");
            assert_eq!(played.words, second.words, "story {n}, {way:?}, the second list");
            let played = machine.played(story, Some(way), LeftOut::OfTheSecondListInOrder);
            assert!(played.said.is_empty(), "story {n}, {way:?}, the second list in order: {:?}", played.said);
            assert_eq!(machine.holds(&there, &second.calls, &played.calls), Ok(()), "story {n}, {way:?}, the second list in order");
            assert_eq!(played.words, second.words, "story {n}, {way:?}, the second list in order");
            assert_eq!(played.absent, second.absent, "story {n}, {way:?}: what the second list tells it leaves out");
        }
        faults::make(faults::APART);
        crossed += usize::from(machine.played(story, Some(Way::Needed), LeftOut::OfTheSecondList).calls != second.calls);
        for fault in faults::STATE..=faults::RECORDS {
            faults::make(fault);
            let played = machine.played(story, Some(Way::Needed), LeftOut::OfTheSecondListInOrder);
            let holds = machine.holds(&there, &second.calls, &played.calls).is_ok();
            let by = [!holds, played.words != second.words, !played.said.is_empty()];
            seen[fault as usize].iter_mut().zip(by).for_each(|(seen, by)| *seen += usize::from(by));
        }
        faults::make(faults::NONE);
    }
    println!("fault {}: seen by the second list in {crossed} stories of {}", faults::APART, stories.len());
    println!("in the second list, seen by the calls, the words, the control layer: {:?}", &seen[1..]);
    assert!(crossed > 0 && seen[1..].iter().all(|seen| seen[0] > 0));
}

#[test]
fn a_pass_counts_as_moved_when_one_the_title_starts_first_comes_behind_it() {
    let order = |steps| Order { steps, shifts: Vec::new(), head: true, tail: true };
    assert_eq!(moved(&order(vec![vec![0, 1], vec![2]])), 0);
    assert_eq!(moved(&order(vec![vec![1, 2, 0]])), 2);
    assert_eq!(moved(&order(vec![vec![0, 3], vec![1, 2]])), 1);
}
