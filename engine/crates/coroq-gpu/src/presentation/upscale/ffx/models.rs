// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod builds;
mod guard;
mod kept;

use std::ffi::c_void;
use std::sync::OnceLock;

use builds::{FITS_CARD, FUNCTIONS, LOADER, Programs, UPSCALER, Upscaler};
pub(in crate::presentation::upscale) use guard::{Refusal, Turn, watch, watched};
#[cfg(test)]
pub(in crate::presentation::upscale) use guard::{break_program, made_here, sent};
#[cfg(test)]
pub(in crate::presentation::upscale) use kept::forget_programs;
pub(in crate::presentation::upscale) use kept::programs_kept;

use super::version::Asked;
use super::{Offered, OnCard};
use crate::host::Compute;
use crate::pipeline::{AmdArch, amd_arch};
use crate::presentation::library::{Identity, Loaded, Module as _, check_file, check_image, version_text};

const AMD: u32 = 0x1002;
const LEAST_SHADER_MODEL: u32 = 0x64;
const RDNA3_SHADER_MODEL: u32 = 0x66;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Full,
    Light,
}

impl Model {
    pub fn word(self) -> &'static str {
        match self {
            Model::Full => "4",
            Model::Light => "4-light",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Card {
    vendor: u32,
    device: u32,
    compute: Compute,
}

impl Card {
    fn here() -> Option<Self> {
        let host = crate::host::host()?;
        Some(Self {
            vendor: crate::host::vendor(),
            device: crate::host::device_id(),
            compute: crate::host::compute_features(&host.device),
        })
    }

    fn programs(&self, model: Model) -> Option<Programs> {
        let Compute { shader_model, native_16, wave_ops } = self.compute;
        if !native_16 || !wave_ops || shader_model < LEAST_SHADER_MODEL {
            return None;
        }
        let arch = (self.vendor == AMD).then(|| amd_arch(self.device));
        match (model, arch) {
            (_, Some(AmdArch::Gcn | AmdArch::Rdna1 | AmdArch::Rdna4 | AmdArch::Unknown)) | (Model::Full, None) => None,
            (Model::Light, _) => Some(Programs::Light),
            (Model::Full, Some(arch)) if arch == AmdArch::Rdna2 || shader_model < RDNA3_SHADER_MODEL => Some(Programs::Rdna2),
            (Model::Full, Some(_)) => Some(Programs::Rdna3),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Pinned {
    loader: usize,
    upscaler: usize,
}

static PINNED: OnceLock<Result<Pinned, String>> = OnceLock::new();
static LISTED_BY_AMD: OnceLock<bool> = OnceLock::new();

fn word_at(module: &Loaded, rva: u32) -> Option<usize> {
    let bytes = module.read(rva, size_of::<usize>())?;
    Some(usize::from_le_bytes(bytes.try_into().ok()?))
}

fn same_image(module: &Loaded, known: &Identity) -> Result<(), String> {
    match module.version() {
        Some(version) if version == known.version => check_image(module, known),
        Some(version) => Err(format!("version {}, the known one is {}", version_text(version), version_text(known.version))),
        None => Err("it says no version".to_owned()),
    }
}

fn as_shipped(known: &Upscaler, base: usize, word: impl Fn(u32) -> Option<usize>) -> Result<(), String> {
    let at = |rva: u32| Some(base + rva as usize);
    let place = |table: u32, i: usize| table + (size_of::<usize>() * i) as u32;
    let listed = known.fsr4.iter().map(|p| p.object).chain(known.older);
    if let Some((i, _)) = listed.enumerate().find(|&(i, object)| word(place(known.list, i)) != at(object)) {
        return Err(format!("place {i} of its list of versions is not as shipped"));
    }
    for provider in &known.fsr4 {
        let functions = known.functions(provider);
        let whole = word(provider.object) == at(provider.table)
            && functions.iter().enumerate().all(|(i, &function)| word(place(provider.table, i)) == at(function));
        if !whole {
            return Err(format!("the functions of FSR 4 ({}) are not as shipped", provider.of.name()));
        }
    }
    Ok(())
}

fn pin(loader: usize) -> Result<Pinned, String> {
    let of = |file: &'static str| move |why: String| format!("{file}: {why}");
    let module = Loaded::new(loader);
    let known = || {
        check_file(&module, &LOADER.identity)?;
        same_image(&module, &LOADER.identity)
    };
    known().map_err(of("AMD's loader"))?;
    let upscaler = word_at(&module, LOADER.upscaler).filter(|&base| base != 0).ok_or("AMD's loader has no upscaler library")?;
    let module = Loaded::new(upscaler);
    let known = || {
        check_file(&module, &UPSCALER.identity)?;
        same_image(&module, &UPSCALER.identity)?;
        as_shipped(&UPSCALER, upscaler, |rva| word_at(&module, rva))
    };
    known().map_err(of("AMD's upscaler"))?;
    Ok(Pinned { loader, upscaler })
}

unsafe extern "C" fn fits(_provider: *const c_void, _device: *const c_void) -> bool {
    true
}

unsafe extern "C" fn does_not_fit(_provider: *const c_void, _device: *const c_void) -> bool {
    false
}

fn offer_only(base: usize, wanted: Programs) -> Result<(), String> {
    let module = Loaded::new(base);
    let mut done: Vec<(u32, usize, usize)> = Vec::new();
    for provider in &UPSCALER.fsr4 {
        let mut functions: [usize; FUNCTIONS] = UPSCALER.functions(provider).map(|rva| base + rva as usize);
        functions[FITS_CARD] = if provider.of == wanted { fits as *const () as usize } else { does_not_fit as *const () as usize };
        let ours = std::ptr::from_ref::<[usize; FUNCTIONS]>(Box::leak(Box::new(functions))) as usize;
        let shipped = base + provider.table as usize;
        if let Err(why) = module.repoint(provider.object, shipped, ours) {
            let undone = done.iter().all(|&(object, shipped, ours)| module.repoint(object, ours, shipped).is_ok());
            return Err(format!("{why}; {}", if undone { "everything was put back" } else { "it could not be put back" }));
        }
        done.push((provider.object, shipped, ours));
    }
    Ok(())
}

pub(super) fn prepare(loader: usize, asked: Option<&Asked>, listed: &[Offered]) {
    let by_amd = *LISTED_BY_AMD.get_or_init(|| listed.iter().any(Offered::is_fsr4));
    let Some(model) = asked.and_then(Asked::model) else { return };
    let Some(card) = Card::here().filter(|card| card.vendor != AMD || amd_arch(card.device) != AmdArch::Rdna4) else { return };
    let began = std::time::Instant::now();
    let pinned = match PINNED.get_or_init(|| pin(loader)) {
        Ok(pinned) => pinned,
        Err(why) => {
            tracing::warn!(why, "FSR 4: not AMD's files of this package: its versions stay as they offer them, and no guard watches them");
            return;
        }
    };
    let took_ms = began.elapsed().as_millis() as u64;
    if model == Model::Full && by_amd {
        tracing::info!(took_ms, "FSR 4: offered by AMD for this card, nothing to unlock");
        return;
    }
    let Some(wanted) = card.programs(model) else {
        tracing::warn!(
            ?card,
            ?model,
            "FSR 4: this model is not for this card, which has not what its programs need, shows a black picture with them \
             or, outside AMD's cards, whose driver takes too long to make the full one's: nothing is unlocked"
        );
        return;
    };
    match offer_only(pinned.upscaler, wanted) {
        Ok(()) => tracing::info!(
            model = wanted.name(),
            took_ms,
            "FSR 4: unlocked for this card in this process's memory only, AMD's signed file and the driver are not changed \
             (COROQ_FSR_VERSION=3.1 leaves it closed)"
        ),
        Err(why) => tracing::warn!(why, "FSR 4: not unlocked"),
    }
}

pub(in crate::presentation::upscale) fn on_this_card() -> OnCard {
    static FOUND: OnceLock<OnCard> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let shipped = loaded_upscaler().is_some_and(|base| same_image(&Loaded::new(base), &UPSCALER.identity).is_ok());
        let card = Card::here().filter(|_| shipped);
        let runs = |model| card.is_some_and(|card| card.programs(model).is_some());
        let integrated = crate::host::host().and_then(|host| host.uma()).unwrap_or_default();
        let advised = if integrated { Model::Light } else { Model::Full };
        let (full, light) = (runs(Model::Full), runs(Model::Light));
        let by_amd = full && LISTED_BY_AMD.get().copied().unwrap_or_default();
        OnCard { full, light, advised: by_amd.then_some(advised) }
    })
}

fn loaded_upscaler() -> Option<usize> {
    let name = super::wide("amd_fidelityfx_upscaler_dx12.dll");
    let module = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) };
    (!module.is_null()).then_some(module as usize)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    const ANY: Compute = Compute { shader_model: 0x66, native_16: true, wave_ops: true };

    fn picks(vendor: u32, device: u32, compute: Compute) -> [Option<Programs>; 2] {
        [Model::Full, Model::Light].map(|model| Card { vendor, device, compute }.programs(model))
    }

    #[test]
    fn each_card_gets_the_programs_made_for_it() {
        let both = |full| [Some(full), Some(Programs::Light)];
        assert_eq!(picks(AMD, 0x73DF, ANY), both(Programs::Rdna2), "RX 6700 XT");
        assert_eq!(picks(AMD, 0x13C0, ANY), both(Programs::Rdna2), "a chip of a Ryzen");
        assert_eq!(picks(AMD, 0x747E, ANY), both(Programs::Rdna3), "RX 7800 XT");
        assert_eq!(picks(AMD, 0x15BF, ANY), both(Programs::Rdna3), "a chip of a laptop");
        let older = Compute { shader_model: 0x65, ..ANY };
        assert_eq!(picks(AMD, 0x747E, older), both(Programs::Rdna2), "a driver without shader model 6.6");
        for (vendor, device, card) in [(0x10DE, 0x2182, "GTX 1660 Ti"), (0x10DE, 0x2C02, "RTX 5080"), (0x8086, 0xE20B, "Arc B580")] {
            assert_eq!(picks(vendor, device, ANY), [None, Some(Programs::Light)], "{card}");
        }
    }

    #[test]
    fn a_card_that_cannot_run_them_or_has_its_own_gets_none() {
        for (device, card) in [(0x7550, "RX 9070"), (0x731F, "RX 5700"), (0x687F, "Vega"), (0x67DF, "RX 580")] {
            assert_eq!(picks(AMD, device, ANY), [None; 2], "{card}");
        }
        for compute in [
            Compute { native_16: false, ..ANY },
            Compute { wave_ops: false, ..ANY },
            Compute { shader_model: 0x63, ..ANY },
        ] {
            assert_eq!(picks(0x10DE, 0x1B80, compute), [None; 2], "GTX 1080: {compute:?}");
        }
    }

    fn shipped(base: usize) -> HashMap<u32, usize> {
        let mut words = HashMap::new();
        let mut place = |at: u32, i: usize, rva: u32| words.insert(at + 8 * i as u32, base + rva as usize);
        for (i, object) in UPSCALER.fsr4.iter().map(|p| p.object).chain(UPSCALER.older).enumerate() {
            place(UPSCALER.list, i, object);
        }
        for provider in &UPSCALER.fsr4 {
            place(provider.object, 0, provider.table);
            for (i, function) in UPSCALER.functions(provider).into_iter().enumerate() {
                place(provider.table, i, function);
            }
        }
        words
    }

    #[test]
    fn one_address_that_is_not_the_shipped_one_closes_everything() {
        let base = 0x7FF8_0000_0000;
        let words = shipped(base);
        assert_eq!(as_shipped(&UPSCALER, base, |rva| words.get(&rva).copied()), Ok(()));
        assert!(as_shipped(&UPSCALER, base + 0x10000, |rva| words.get(&rva).copied()).is_err(), "another place in memory");
        assert_eq!(words.len(), 6 + 4 * (1 + FUNCTIONS));
        for changed in words.keys() {
            let read = |rva: u32| words.get(&rva).map(|&word| if rva == *changed { word + 16 } else { word });
            assert!(as_shipped(&UPSCALER, base, read).is_err(), "{changed:#x}");
            let read = |rva: u32| words.get(&rva).filter(|_| rva != *changed).copied();
            assert!(as_shipped(&UPSCALER, base, read).is_err(), "{changed:#x} not readable");
        }
    }
}
