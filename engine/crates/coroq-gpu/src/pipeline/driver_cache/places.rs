// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::mem::ManuallyDrop;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH, E_ABORT, E_INVALIDARG,
};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter3;
use windows::core::{Error, Result};

use super::super::sampler_table::{self, Entry, TABLE};
use super::super::{blobs, guard, sampler_order};
use crate::host::vendor_profile::{AMD, INTEL};
use crate::host::{probe_buffer, read_back, release_warm_pipeline, transition};

const SWITCH: &str = "COROQ_SAMPLER_PLACES";
const AHEAD: &str = "COROQ_STATIC_SAMPLER_AHEAD";
const AHEAD_SPACE: u32 = 0x4B58;
const OWN_SPACE: u32 = 0x4B59;
pub(in crate::pipeline) const OWN_ORDER: u32 = 1 << 24;

pub(in crate::pipeline) const PROGRAM: &[u8] = include_bytes!("places/reads.dxil");
const HEAD: &[u8; 8] = b"COROQSP1";
const SEAL: usize = 16;
pub(in crate::pipeline) const BYTES_THAT_VARY: usize = 48;

const SAMPLERS: usize = TABLE.len();
const PLAIN: usize = 26;
const WORDS: usize = 20;
const APART: u8 = 1;
const KEPT: usize = 8;
const TURN: Duration = Duration::from_secs(5);
const TAKEN_AWAY: Duration = Duration::from_millis(250);
const UNFINISHED: u64 = 2;

type Reads = [[u8; WORDS]; SAMPLERS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Places {
    First,
    Same,
    Moved { known: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub(in crate::pipeline) enum Before {
    NotAsked,
    Fits,
    Elsewhere,
}

impl Before {
    fn told(told: u8) -> Before {
        match told {
            1 => Before::Fits,
            2 => Before::Elsewhere,
            _ => Before::NotAsked,
        }
    }
}

pub(in crate::pipeline) type Counts = [[u8; 3]; 2];

struct Today {
    places: Places,
    start: Option<u64>,
    file: PathBuf,
    holds_places: bool,
    known: Older,
    before: AtomicU8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Older {
    before: Before,
    sample: Counts,
}

impl Older {
    const NOT_ASKED: Older = Older { before: Before::NotAsked, sample: [[0; 3]; 2] };
}

static TODAY: OnceLock<Today> = OnceLock::new();

impl Today {
    fn moved(&self) -> bool {
        matches!(self.places, Places::Moved { .. })
    }

    fn mark(&self) -> String {
        match self.start {
            _ if !self.moved() => String::new(),
            Some(start) => format!(", as in the start {start:016x}"),
            None => ", at places not kept".to_owned(),
        }
    }
}

pub(in crate::pipeline) fn mark() -> String {
    TODAY.get().map_or_else(String::new, Today::mark)
}

pub(in crate::pipeline) fn lost() -> bool {
    TODAY.get().is_some_and(|today| today.moved() && today.start.is_none())
}

pub(in crate::pipeline) fn today() -> Option<u64> {
    TODAY.get()?.start
}

pub(in crate::pipeline) fn before() -> Before {
    TODAY.get().map_or(Before::NotAsked, |today| Before::told(today.before.load(Relaxed)))
}

pub(in crate::pipeline) fn sampled() -> bool {
    let asked = |today: &Today| today.holds_places && today.start.is_some() && !today.moved();
    TODAY.get().is_some_and(asked) && before() == Before::NotAsked
}

pub(in crate::pipeline) fn sample() -> Counts {
    TODAY.get().map_or(Older::NOT_ASKED, |today| today.known).sample
}

pub(in crate::pipeline) fn found_elsewhere_since() -> bool {
    TODAY.get().is_some_and(|today| {
        let now = matches!(kept_at(&today.file), Ok(Found::Kept(kept)) if kept.older.before == Before::Elsewhere);
        now && !today.moved() && today.known.before != Before::Elsewhere
    })
}

pub(in crate::pipeline) fn settle_before(before: Before, sample: Counts) -> bool {
    let Some(today) = TODAY.get() else { return false };
    let turn = Turn::take(&today.file);
    let kept = match kept_at(&today.file) {
        Ok(Found::Kept(kept)) if Some(kept.start()) == today.start => Some(kept),
        _ => None,
    };
    let told = kept.as_ref().map_or(Before::NotAsked, |kept| kept.older.before);
    let found = before.max(told).max(self::before());
    let older = Older { before: found, sample };
    if let Some(kept) = kept.filter(|kept| kept.older != older)
        && let Err(e) = keep(&today.file, &Kept { older, ..kept })
    {
        tracing::info!(error = %e, "static samplers: what the older programs are is not kept, it is asked again");
    }
    if let Ok(turn) = turn
        && turn.unfinished == 0
    {
        turn.over();
    }
    today.before.swap(found as u8, Relaxed) != found as u8 && found == before
}

pub(crate) fn settle(device: &ID3D12Device, queue: &ID3D12CommandQueue, adapter: Option<&IDXGIAdapter3>) {
    if TODAY.get().is_some() {
        return;
    }
    let Some((adapter, file)) = adapter.and_then(|adapter| Some((adapter, file_of(adapter)?))) else { return };
    let began = Instant::now();
    let holds_places = unsafe { adapter.GetDesc1() }.is_ok_and(|desc| ![AMD, INTEL].contains(&desc.VendorId));
    let found = look(&Card { device, queue, holds_places }, &file);
    say(&found, began.elapsed().as_secs_f64() * 1e3);
    let Ok(Looked { places, kept, .. }) = found else { return };
    let start = kept.as_ref().map(Kept::start);
    let known = kept.map_or(Older::NOT_ASKED, |kept| kept.older);
    let before = AtomicU8::new(known.before as u8);
    let _ = TODAY.set(Today { places, start, file, holds_places, known, before });
}

fn file_of(adapter: &IDXGIAdapter3) -> Option<PathBuf> {
    let store = blobs::store()?;
    if std::env::var(SWITCH).is_ok_and(|v| v.trim() == "0") {
        tracing::info!("static samplers: not asked whether the kept programs read the same ones here ({SWITCH}=0)");
        return None;
    }
    if crate::diag::pix::is_gpu_capturer_loaded() {
        return None;
    }
    let mut made_of = sampler_table::encoding();
    made_of.extend_from_slice(PROGRAM);
    let made_of = blake3::hash(&made_of).to_hex();
    Some(store.join(format!("static-samplers-{}-{}.bin", crate::host::identity_of(adapter)?, &made_of[..8])))
}

fn say(found: &Result<Looked>, ms: f64) {
    match found {
        Ok(Looked { places: Places::First, .. }) => tracing::info!(
            ms,
            "static samplers: a program that reads them all was compiled and kept: the next starts run it, to see \
             whether the programs this one keeps read the same samplers there ({SWITCH}=0: not asked)"
        ),
        Ok(Looked { places: Places::Same, .. }) => tracing::info!(
            ms,
            "static samplers: a program an earlier start compiled reads the same ones here: the kept programs fit \
             ({SWITCH}=0: not asked)"
        ),
        Ok(Looked { places: Places::Moved { .. }, kept: None, stands }) => tracing::warn!(
            stands,
            ms,
            "static samplers: the driver has them at other places than in the start that kept the programs, and where \
             could not be kept: no program with static samplers is taken from the kept ones, nor kept, in this run \
             ({SWITCH}=0: not asked)"
        ),
        Ok(Looked { places: Places::Moved { known }, stands, .. }) => tracing::warn!(
            known,
            stands,
            ms,
            "static samplers: the driver has them at other places than in the start that kept the programs, and those \
             would read the wrong ones: this start's programs have names of their own, are made once and kept (known: \
             an earlier start had them there and made some; stands: which of the table's samplers a kept program reads \
             in the place of each, - for none of them, empty where the driver has put that program right; {SWITCH}=0: \
             not asked)"
        ),
        Err(error) => tracing::info!(
            ms,
            %error,
            "static samplers: whether the kept programs read them here is not known, the kept ones are used"
        ),
    }
}

pub(crate) fn ahead(device: &ID3D12Device) {
    let asked = std::env::var(AHEAD).ok().and_then(|v| v.trim().parse::<u32>().ok());
    let Some(n) = asked.filter(|n| (1..=64).contains(n)) else { return };
    let samplers: Vec<D3D12_STATIC_SAMPLER_DESC> = (0..n)
        .map(|i| {
            let bias = (-1.0 - i as f32 / 8.0).to_bits();
            let entry = Entry::of([0x00, 1, 1, 1, bias, 1, 1, 0, 0, 0x4140_0000]);
            sampler_order::desc(&entry, i, AHEAD_SPACE, D3D12_SHADER_VISIBILITY_ALL)
        })
        .collect();
    match root_of(device, &[], &samplers) {
        Ok(root) => {
            tracing::warn!(
                n,
                "static samplers: some made before the table by a test's switch, which moves it ({AHEAD})"
            );
            std::mem::forget(root);
        }
        Err(e) => tracing::warn!(n, error = %e, "static samplers: the test's samplers were refused ({AHEAD})"),
    }
}

fn root_of(
    device: &ID3D12Device,
    params: &[D3D12_ROOT_PARAMETER1],
    samplers: &[D3D12_STATIC_SAMPLER_DESC],
) -> Result<ID3D12RootSignature> {
    let bytes = sampler_order::serialize(params, samplers)?;
    unsafe { device.CreateRootSignature(0, &bytes) }
}

struct Kept {
    own: u32,
    older: Older,
    reads: Reads,
    blob: Vec<u8>,
}

impl Kept {
    fn start(&self) -> u64 {
        let of = blake3::hash(&[&self.own.to_le_bytes()[..], &self.blob].concat());
        u64::from_le_bytes(of.as_bytes()[..8].try_into().unwrap_or_default())
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = HEAD.to_vec();
        bytes.extend_from_slice(&self.own.to_le_bytes());
        bytes.push(self.older.before as u8);
        bytes.extend_from_slice(self.older.sample.as_flattened());
        bytes.extend_from_slice(self.reads.as_flattened());
        bytes.extend_from_slice(&self.blob);
        let seal = blake3::hash(&bytes);
        bytes.extend_from_slice(&seal.as_bytes()[..SEAL]);
        bytes
    }

    fn of(bytes: &[u8]) -> Option<Kept> {
        let (held, seal) = bytes.split_at_checked(bytes.len().checked_sub(SEAL)?)?;
        (blake3::hash(held).as_bytes()[..SEAL] == *seal).then_some(())?;
        let (own, held) = held.strip_prefix(HEAD)?.split_first_chunk::<4>()?;
        let ([before, sample @ ..], held) = held.split_first_chunk::<7>()?;
        let sample = [[sample[0], sample[1], sample[2]], [sample[3], sample[4], sample[5]]];
        let (words, blob) = held.split_at_checked(SAMPLERS * WORDS)?;
        let mut reads = [[0; WORDS]; SAMPLERS];
        reads.as_flattened_mut().copy_from_slice(words);
        Some(Kept {
            own: u32::from_le_bytes(*own),
            older: Older { before: Before::told(*before), sample },
            reads,
            blob: blob.to_vec(),
        })
    }
}

enum Found {
    Nothing,
    Damaged,
    Kept(Kept),
}

fn kept_at(file: &Path) -> io::Result<Found> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(Kept::of(&bytes).map_or(Found::Damaged, Found::Kept)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Found::Nothing),
        Err(e) => Err(e),
    }
}

fn keep(file: &Path, kept: &Kept) -> io::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let beside = file.with_extension(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Relaxed)));
    let written = std::fs::write(&beside, kept.bytes()).and_then(|()| std::fs::rename(&beside, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    written
}

struct Turn {
    file: File,
    at: PathBuf,
    unfinished: u64,
}

impl Turn {
    fn take(of: &Path) -> io::Result<Turn> {
        Turn::take_within(of, TAKEN_AWAY)
    }

    fn take_within(of: &Path, taken_away: Duration) -> io::Result<Turn> {
        const ACCESS_DENIED: i32 = 5;
        const SHARING_VIOLATION: i32 = 32;
        if let Some(folder) = of.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let (at, began) = (of.with_extension("asked"), Instant::now());
        let another_start_has_it = |e: &io::Error| match e.raw_os_error() {
            Some(SHARING_VIOLATION) => began.elapsed() < TURN,
            Some(ACCESS_DENIED) => began.elapsed() < taken_away,
            _ => false,
        };
        loop {
            match OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).open(&at) {
                Err(e) if another_start_has_it(&e) => std::thread::sleep(Duration::from_millis(10)),
                opened => {
                    let file = opened?;
                    return Ok(Turn { unfinished: file.metadata()?.len(), file, at });
                }
            }
        }
    }

    fn begin(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::End(0))?;
        self.file.write_all(b"1")?;
        self.file.sync_all()
    }

    fn over(self) {
        if self.file.set_len(0).is_ok() {
            drop(self.file);
            let _ = std::fs::remove_file(self.at);
        }
    }
}

trait Asked {
    fn compiled(&self) -> Result<Kept>;
    fn compiled_now(&self, kept: &Kept) -> Result<Option<Vec<u8>>>;
    fn reads(&self, kept: &Kept) -> Result<Reads>;
    fn lives(&self) -> bool;
}

struct Looked {
    places: Places,
    kept: Option<Kept>,
    stands: String,
}

fn files_of(file: &Path) -> [PathBuf; KEPT] {
    std::array::from_fn(|at| if at == 0 { file.to_owned() } else { file.with_extension(format!("{at}.bin")) })
}

fn spare_of(file: &Path) -> PathBuf {
    file.with_extension("spare.bin")
}

fn look(card: &impl Asked, file: &Path) -> Result<Looked> {
    let mut turn = Turn::take(file)?;
    if turn.unfinished >= UNFINISHED {
        let (n, at) = (turn.unfinished, turn.at.display());
        let why = format!("{n} starts in a row ended while the driver was asked this, it is asked no more ({at})");
        return Err(Error::new(E_ABORT, why));
    }
    let looked = turn.begin().map_err(Error::from).and_then(|()| looked(card, file));
    if card.lives() {
        turn.over();
    }
    looked
}

fn refuses_it(e: &Error) -> bool {
    [D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH, E_INVALIDARG].contains(&e.code())
}

struct Known {
    at: usize,
    kept: Kept,
    read: Reads,
}

pub(in crate::pipeline) fn same_program(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).filter(|(a, b)| a != b).count() <= BYTES_THAT_VARY
}

fn makes_it_again(card: &impl Asked, file: &Path, kept: &Kept) -> Result<bool> {
    let Some(now) = card.compiled_now(kept)? else { return Ok(true) };
    let same = same_program(&kept.blob, &now);
    let spare = spare_of(file);
    if same
        && !spare.exists()
        && let Ok(compiled) = card.compiled()
    {
        let _ = keep(&spare, &compiled);
    }
    Ok(same)
}

fn stands_here(card: &impl Asked, files: &[PathBuf; KEPT], known: &[Known], compiled: &Reads) -> Result<Option<usize>> {
    let reading_as_it: Vec<_> = (0..known.len()).filter(|&n| alike(&known[n].read, compiled)).collect();
    for &n in &reading_as_it {
        if makes_it_again(card, &files[known[n].at], &known[n].kept)? {
            return Ok(Some(n));
        }
    }
    for n in reading_as_it {
        let Found::Kept(spare) = kept_at(&spare_of(&files[known[n].at]))? else { return Ok(Some(n)) };
        let fits = alike(&card.reads(&spare)?, compiled);
        tracing::info!(
            fits,
            "static samplers: a kept program reads the right ones, but the driver makes another of it now: the one kept \
             beside it, never compiled since, tells whether the driver has only put the first one right (fits=false: \
             it reads others, and so do the programs of that start)"
        );
        if fits {
            return Ok(Some(n));
        }
    }
    Ok(None)
}

fn looked(card: &impl Asked, file: &Path) -> Result<Looked> {
    let not_kept = |e: io::Error| {
        tracing::info!(error = %e, "static samplers: the program that reads them all is not kept, none is marked by it");
    };
    let files = files_of(file);
    let (mut known, mut free, mut first) = (Vec::new(), None, None);
    let fits = |at: usize, kept: Kept, first: Option<Reads>| {
        let places = if at == 0 { Places::Same } else { Places::Moved { known: true } };
        Ok(Looked { places, stands: stands(first.as_ref(), &kept.reads), kept: Some(kept) })
    };
    for (at, file) in files.iter().enumerate() {
        let read = match kept_at(file)? {
            Found::Kept(kept) => match card.reads(&kept) {
                Err(e) if refuses_it(&e) => None,
                read => Some((kept, read?)),
            },
            _ => None,
        };
        let Some((kept, read)) = read else {
            free = free.or(Some(at));
            continue;
        };
        let as_kept = alike(&kept.reads, &read);
        if as_kept && makes_it_again(card, file, &kept)? {
            return fits(at, kept, first);
        }
        first = first.or((at == 0 && !as_kept).then_some(read));
        known.push(Known { at, kept, read });
    }
    let compiled = card.compiled()?;
    if let Some(n) = stands_here(card, &files, &known, &compiled.reads)? {
        let Known { at, kept, read } = known.swap_remove(n);
        if alike(&kept.reads, &read) {
            return fits(at, kept, first);
        }
        tracing::info!("static samplers: read otherwise than when the program was kept, but as one compiled now does");
        let kept = Kept { reads: read, ..kept };
        keep(&files[at], &kept).unwrap_or_else(not_kept);
        return fits(at, kept, first);
    }
    let at = free.unwrap_or_else(|| oldest(&files));
    let _ = std::fs::remove_file(spare_of(&files[at]));
    let written = keep(&files[at], &compiled);
    let places = if at == 0 { Places::First } else { Places::Moved { known: false } };
    let stands = stands(first.as_ref(), &compiled.reads);
    Ok(Looked { places, kept: written.map_err(not_kept).ok().map(|()| compiled), stands })
}

fn oldest(files: &[PathBuf; KEPT]) -> usize {
    let written = |at: &usize| std::fs::metadata(&files[*at]).and_then(|file| file.modified()).ok();
    (1..KEPT).min_by_key(written).unwrap_or(1)
}

fn near(a: &[u8; WORDS], b: &[u8; WORDS]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= APART)
}

fn alike(a: &Reads, b: &Reads) -> bool {
    a.iter().zip(b).all(|(a, b)| near(a, b))
}

fn stands(first: Option<&Reads>, right: &Reads) -> String {
    let one = |read| right.iter().position(|right| near(read, right)).map_or("-".to_owned(), |at| at.to_string());
    first.into_iter().flatten().map(one).collect::<Vec<_>>().join(" ")
}

pub(in crate::pipeline) fn blob_of(pso: &ID3D12PipelineState) -> Result<Vec<u8>> {
    let blob = unsafe { pso.GetCachedBlob()? };
    let (at, len) = unsafe { (blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) };
    Ok(if len == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(at, len) }.to_vec() })
}

struct Card<'c> {
    device: &'c ID3D12Device,
    queue: &'c ID3D12CommandQueue,
    holds_places: bool,
}

struct Made {
    reads: Reads,
    pso: ID3D12PipelineState,
}

impl Made {
    fn let_go(self) -> Reads {
        release_warm_pipeline(self.pso);
        self.reads
    }
}

type Texel = fn(u32, [u32; 3]) -> [u8; 4];

fn pictures() -> [(D3D12_RESOURCE_DESC, Texel); 3] {
    let desc = |dimension, side: u32, depth: u16, mips: u16, format| D3D12_RESOURCE_DESC {
        Dimension: dimension,
        Width: side.into(),
        Height: side,
        DepthOrArraySize: depth,
        MipLevels: mips,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    [
        (desc(D3D12_RESOURCE_DIMENSION_TEXTURE3D, 4, 4, 3, DXGI_FORMAT_R8G8B8A8_UNORM), |mip, at| {
            let [x, y, z] = at.map(|at| 30 + 52 * at as u8);
            [x, y, z, [20, 100, 196][mip as usize]]
        }),
        (desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, 64, 1, 7, DXGI_FORMAT_R8G8B8A8_UNORM), |mip, _| {
            [20 + 36 * mip as u8; 4]
        }),
        (desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, 4, 1, 1, DXGI_FORMAT_R32_FLOAT), |_, [x, _, _]| {
            f32::from(u8::from(x >= 2)).to_le_bytes()
        }),
    ]
}

impl Asked for Card<'_> {
    fn compiled(&self) -> Result<Kept> {
        let own = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u32) % OWN_ORDER;
        let own = own | OWN_ORDER;
        let made = self.made(own, None)?;
        let blob = blob_of(&made.pso);
        Ok(Kept { own, older: Older::NOT_ASKED, reads: made.let_go(), blob: blob? })
    }

    fn compiled_now(&self, kept: &Kept) -> Result<Option<Vec<u8>>> {
        if !self.holds_places {
            return Ok(None);
        }
        let (_, pso) = self.pipeline(kept.own, None)?;
        let blob = blob_of(&pso);
        release_warm_pipeline(pso);
        blob.map(Some)
    }

    fn reads(&self, kept: &Kept) -> Result<Reads> {
        Ok(self.made(kept.own, Some(&kept.blob))?.let_go())
    }

    fn lives(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_ok()
    }
}

impl Card<'_> {
    fn pipeline(&self, own: u32, cached: Option<&[u8]>) -> Result<(ID3D12RootSignature, ID3D12PipelineState)> {
        let root: ID3D12RootSignature = unsafe { self.device.CreateRootSignature(0, &signature(own)?)? };
        let cached = cached.map_or_else(Default::default, |blob| D3D12_CACHED_PIPELINE_STATE {
            pCachedBlob: blob.as_ptr().cast(),
            CachedBlobSizeInBytes: blob.len(),
        });
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: PROGRAM.as_ptr().cast(), BytecodeLength: PROGRAM.len() },
            CachedPSO: cached,
            ..Default::default()
        };
        let pso = unsafe { guard::compute(self.device, &desc) }.inspect_err(|_| guard::begin())?;
        Ok((root, pso))
    }

    fn made(&self, own: u32, cached: Option<&[u8]>) -> Result<Made> {
        let (device, (root, pso)) = (self.device, self.pipeline(own, cached)?);
        let shown = Shown::make(device)?;
        let words = read_back::<WORDS, _>(device, self.queue, SAMPLERS, |list, written| unsafe {
            shown.copy(list);
            list.SetDescriptorHeaps(&[Some(shown.heap.clone())]);
            list.SetComputeRootSignature(&root);
            list.SetPipelineState(&pso);
            list.SetComputeRootDescriptorTable(0, shown.heap.GetGPUDescriptorHandleForHeapStart());
            list.SetComputeRootUnorderedAccessView(1, written);
            list.Dispatch(1, 1, 1);
            Ok((shown, root, pso.clone()))
        })?;
        let mut reads = [[0; WORDS]; SAMPLERS];
        for (at, words) in order(own).into_iter().zip(&words) {
            reads[at] = words.map(|word| (f32::from_bits(word) * 255.0).round() as u8);
        }
        Ok(Made { reads, pso })
    }
}

fn order(own: u32) -> [usize; SAMPLERS] {
    let mut order = std::array::from_fn(|at| at);
    if own & OWN_ORDER == 0 {
        return order;
    }
    let mut draw = u64::from(own);
    for last in (1..PLAIN).rev() {
        draw = draw.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        order.swap(last, (draw >> 33) as usize % (last + 1));
    }
    order
}

pub(in crate::pipeline) fn signature(own: u32) -> Result<Vec<u8>> {
    let samplers: Vec<D3D12_STATIC_SAMPLER_DESC> = (0..)
        .zip(order(own))
        .map(|(register, at)| sampler_order::desc(&TABLE[at], register, 0, D3D12_SHADER_VISIBILITY_ALL))
        .collect();
    let pictures = [D3D12_DESCRIPTOR_RANGE1 {
        RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
        NumDescriptors: 3,
        ..Default::default()
    }];
    let parameter = |kind, what| D3D12_ROOT_PARAMETER1 {
        ParameterType: kind,
        Anonymous: what,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let only_ours = D3D12_ROOT_CONSTANTS { ShaderRegister: own, RegisterSpace: OWN_SPACE, Num32BitValues: 1 };
    let params = [
        parameter(
            D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            D3D12_ROOT_PARAMETER1_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE1 {
                    NumDescriptorRanges: pictures.len() as u32,
                    pDescriptorRanges: pictures.as_ptr(),
                },
            },
        ),
        parameter(
            D3D12_ROOT_PARAMETER_TYPE_UAV,
            D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1::default() },
        ),
        parameter(D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, D3D12_ROOT_PARAMETER1_0 { Constants: only_ours }),
    ];
    sampler_order::serialize(&params, &samplers)
}

struct Shown {
    textures: Vec<ID3D12Resource>,
    upload: ID3D12Resource,
    copies: Vec<(usize, u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
    heap: ID3D12DescriptorHeap,
}

impl Shown {
    fn make(device: &ID3D12Device) -> Result<Shown> {
        let (mut textures, mut copies, mut bytes) = (Vec::new(), Vec::new(), Vec::new());
        for (desc, texel) in pictures() {
            let mut parts = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); desc.MipLevels.into()];
            let (mut total, mut made) = (0u64, None::<ID3D12Resource>);
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            unsafe {
                let mips = desc.MipLevels.into();
                device.GetCopyableFootprints(&desc, 0, mips, 0, Some(parts.as_mut_ptr()), None, None, Some(&mut total));
                let state = D3D12_RESOURCE_STATE_COPY_DEST;
                device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)?;
            }
            let start = bytes.len().next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as usize);
            bytes.resize(start + total as usize, 0u8);
            for (mip, mut part) in (0..).zip(parts) {
                part.Offset += start as u64;
                let size = &part.Footprint;
                for texel_at in 0..size.Depth * size.Height * size.Width {
                    let (row, x) = (texel_at / size.Width, texel_at % size.Width);
                    let at = part.Offset as usize + (row * size.RowPitch + 4 * x) as usize;
                    let place = [x, row % size.Height, row / size.Height];
                    bytes[at..at + 4].copy_from_slice(&texel(mip, place));
                }
                copies.push((textures.len(), mip, part));
            }
            textures.push(made.ok_or_else(Error::empty)?);
        }
        let (upload, heap) = unsafe {
            let state = D3D12_RESOURCE_STATE_GENERIC_READ;
            let size = bytes.len() as u64;
            let upload = probe_buffer(device, size, D3D12_HEAP_TYPE_UPLOAD, state, D3D12_RESOURCE_FLAG_NONE)?;
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, Some(&D3D12_RANGE::default()), Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast(), bytes.len());
            upload.Unmap(0, None);
            let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: textures.len() as u32,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let first = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            for (i, texture) in textures.iter().enumerate() {
                device.CreateShaderResourceView(texture, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + i * step });
            }
            (upload, heap)
        };
        Ok(Shown { textures, upload, copies, heap })
    }

    unsafe fn copy(&self, list: &ID3D12GraphicsCommandList) {
        let place = |resource: &ID3D12Resource| ManuallyDrop::new(Some(unsafe { std::mem::transmute_copy(resource) }));
        for (texture, mip, part) in &self.copies {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: place(&self.textures[*texture]),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: *mip },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: place(&self.upload),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *part },
            };
            unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
        }
        let (before, after) = (D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        let read: Vec<_> = self.textures.iter().map(|texture| transition(texture, before, after)).collect();
        unsafe { list.ResourceBarrier(&read) };
    }
}

#[cfg(test)]
pub(in crate::pipeline) mod tests;
