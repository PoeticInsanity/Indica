// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

pub(crate) fn capture_quality_bias(words: &mut [u32; 27]) {
    if words[12] == 0 {
        return;
    }
    let original = f32::from_bits(words[12]);
    if let Some(target) = crate::presentation::upscale::dlss::sampler_bias()
        && upscaler_bias() == UpscalerBias::Sharp
        && adjust_quality(words, target)
    {
        static FIRST: std::sync::Once = std::sync::Once::new();
        FIRST.call_once(|| {
            tracing::info!(
                original,
                target,
                "samplers: DLSS Quality secondary LOD bias applied"
            );
        });
    }
}

fn adjust_quality(words: &mut [u32; 27], target: f32) -> bool {
    let second = f32::from_bits(words[12]);
    if words[3] != 0 && (second - (target - 1.0)).abs() <= 1e-6 {
        words[12] = target.to_bits();
        return true;
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    mag: u32,
    min: u32,
    mip: u32,
    mode: u32,
    address: [u32; 3],
    anisotropy: u32,
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

fn anisotropic(mag: u32, min: u32, anisotropy: u32, exact_point: bool) -> bool {
    if !exact_point {
        return mag >= 2 || min >= 2;
    }
    mag == 3 || min == 3 || ((mag == 2 || min == 2) && anisotropy > 1)
}

fn exact_point() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_ANISO_POINT_EXACT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "samplers: the console's anisotropic point filter with an anisotropy of 1 samples exact points \
             (COROQ_ANISO_POINT_EXACT=0: anisotropic, as before)"
        );
        on
    })
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        self.host_with(exact_point())
    }

    fn host_with(&self, exact_point: bool) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = anisotropic(self.mag, self.min, self.anisotropy, exact_point);
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        let min_lod = finite_lod(self.min_lod, 0.0);
        let max_lod = if self.mip == 0 {
            min_lod
        } else {
            finite_lod(self.max_lod, min_lod).max(min_lod)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: address_mode(self.address[0]),
            AddressV: address_mode(self.address[1]),
            AddressW: address_mode(self.address[2]),
            MipLODBias: if self.bias.is_nan() {
                0.0
            } else {
                self.bias.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
            },
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: if reduction == 1 {
                comparison_func(self.compare)
            } else {
                D3D12_COMPARISON_FUNC_NEVER
            },
            BorderColor: self.border.map(border_component),
            MinLOD: min_lod,
            MaxLOD: max_lod,
        }
    }
}

fn address_mode(mode: u32) -> D3D12_TEXTURE_ADDRESS_MODE {
    match mode {
        1..=5 => D3D12_TEXTURE_ADDRESS_MODE(mode as i32),
        _ => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    }
}

fn comparison_func(func: u32) -> D3D12_COMPARISON_FUNC {
    match func {
        1..=8 => D3D12_COMPARISON_FUNC(func as i32),
        _ => D3D12_COMPARISON_FUNC_NEVER,
    }
}

fn finite_lod(value: f32, fallback: f32) -> f32 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(-D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX)
    }
}

fn border_component(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(D3D12_MIN_BORDER_COLOR_COMPONENT, D3D12_MAX_BORDER_COLOR_COMPONENT)
    }
}

fn aniso_point_mip() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if let Some(&supported) = SUPPORTED.get() {
        return supported;
    }
    let Some(host) = crate::host::host() else {
        return false;
    };
    *SUPPORTED.get_or_init(|| {
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS19::default();
        let supported = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS19,
                (&raw mut options).cast(),
                size_of_val(&options) as u32,
            )
        }
        .is_ok()
            && options.AnisoFilterWithPointMipSupported.as_bool();
        let on = point_mips_asked();
        tracing::info!(
            supported,
            on,
            "samplers: anisotropic filtering with point mips where the console asks for them {}              (COROQ_ANISO_POINT_MIP=0 keeps linear mips)",
            match (on, supported) {
                (true, true) => "on",
                (true, false) => "not supported by the host: linear mips",
                (false, _) => "off: linear mips",
            }
        );
        supported
    })
}

fn point_mips_asked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_ANISO_POINT_MIP").map_or(true, |v| v.trim() != "0"))
}

pub(crate) fn with_point_mips(words: &[u32; 27], desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    const ANISOTROPIC: i32 = 0x55;
    let aniso = anisotropic(words[1], words[2], words[13], exact_point());
    if !aniso || words[3] == 2 || desc.Filter.0 & 0x7F != ANISOTROPIC || !point_mips_asked() || !aniso_point_mip() {
        return desc;
    }
    D3D12_SAMPLER_DESC {
        Filter: D3D12_FILTER(desc.Filter.0 & !0x7F | (ANISOTROPIC - 1)),
        ..desc
    }
}

pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    {
        static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let second = words[12];
        if second != 0 && LAST.swap(second, std::sync::atomic::Ordering::Relaxed) != second {
            let (first, second) = (f32::from_bits(words[11]), f32::from_bits(second));
            tracing::info!(
                first,
                second,
                "samplers: a console sampler with a secondary LOD bias"
            );
        }
    }
    descriptor(words, upscaler_bias())
}

fn descriptor(words: &[u32; 27], mode: UpscalerBias) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: level_bias(f(11), f(12), mode),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpscalerBias {
    Off,
    Soft,
    Sharp,
}

impl UpscalerBias {
    const DEFAULT: Self = Self::Sharp;

    fn named(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "0" | "off" => Some(Self::Off),
            "soft" => Some(Self::Soft),
            "1" | "sharp" => Some(Self::Sharp),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Soft => "soft",
            Self::Sharp => "sharp",
        }
    }

    fn of(self, second: f32) -> f32 {
        const SECOND: (f32, f32) = (-2.0, 1.9375);
        let second = if second.is_finite() { second } else { 0.0 };
        match self {
            Self::Off => 0.0,
            Self::Soft if second < 0.0 => (second + 1.0).clamp(SECOND.0, 0.0),
            Self::Soft | Self::Sharp => second.clamp(SECOND.0, SECOND.1),
        }
    }
}

fn level_bias(first: f32, second: f32, mode: UpscalerBias) -> f32 {
    let first = if first.is_finite() { first } else { 0.0 };
    (first + mode.of(second)).clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
}

fn upscaler_bias() -> UpscalerBias {
    static MODE: std::sync::OnceLock<UpscalerBias> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = std::env::var("COROQ_SECOND_LOD_BIAS")
            .ok()
            .and_then(|v| UpscalerBias::named(&v))
            .unwrap_or(UpscalerBias::DEFAULT);
        tracing::info!(
            mode = mode.name(),
            "samplers: the sharper texture levels the title asks for its upscaler (COROQ_SECOND_LOD_BIAS: sharp, as the \
             title asks, by default; soft, one level coarser, those of the output's size; 0 off)"
        );
        mode
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(mag: u32, min: u32, mip: u32, anisotropy: u32) -> Fields {
        Fields {
            mag,
            min,
            mip,
            mode: 0,
            address: [1, 1, 1],
            anisotropy,
            compare: 1,
            min_lod: 0.0,
            max_lod: 12.0,
            bias: 0.0,
            border: [0.0; 4],
        }
    }

    #[test]
    fn anisotropic_point_with_one_tap_is_exact_point() {
        let point = fields(2, 2, 1, 1).host_with(true);
        assert_eq!(point.Filter, D3D12_FILTER_MIN_MAG_MIP_POINT);
        assert_eq!(point.MaxAnisotropy, 1);
        let before = fields(2, 2, 1, 1).host_with(false);
        assert_eq!(before.Filter, D3D12_FILTER_ANISOTROPIC);
    }

    #[test]
    fn anisotropic_point_with_more_taps_and_anisotropic_linear_stay_anisotropic() {
        let point = fields(2, 2, 2, 4).host_with(true);
        assert_eq!(point.Filter, D3D12_FILTER_ANISOTROPIC);
        assert_eq!(point.MaxAnisotropy, 4);
        let linear = fields(3, 3, 2, 1).host_with(true);
        assert_eq!(linear.Filter, D3D12_FILTER_ANISOTROPIC);
        let mixed = fields(1, 2, 2, 1).host_with(true);
        assert_eq!(mixed.Filter, D3D12_FILTER_MIN_POINT_MAG_MIP_LINEAR);
        assert_eq!(mixed.MaxAnisotropy, 1);
    }

    fn asked_by_the_title(scale: f32) -> f32 {
        scale.log2() - 1.0
    }

    #[test]
    fn soft_takes_the_levels_of_the_outputs_size() {
        for (scale, soft, sharp) in [
            (1.0, 0.0, -1.0),
            (0.77, -0.377, -1.377),
            (2.0 / 3.0, -0.585, -1.585),
            (0.5, -1.0, -2.0),
            (1.0 / 3.0, -1.585, -2.0),
        ] {
            let second = asked_by_the_title(scale);
            for (mode, expected) in [(UpscalerBias::Off, 0.0), (UpscalerBias::Soft, soft), (UpscalerBias::Sharp, sharp)] {
                let bias = level_bias(0.0, second, mode);
                assert!((bias - expected).abs() < 1e-3, "{mode:?} at {scale}: {bias}, not {expected}");
            }
        }
    }

    #[test]
    fn a_bias_that_is_not_the_upscalers_stays_as_the_title_gives_it() {
        assert_eq!(level_bias(0.5, 0.0, UpscalerBias::Soft), 0.5);
        assert_eq!(level_bias(0.5, 1.0, UpscalerBias::Soft), 1.5);
        assert_eq!(level_bias(0.0, -0.5, UpscalerBias::Soft), 0.0);
        assert_eq!(level_bias(f32::NAN, f32::INFINITY, UpscalerBias::Sharp), 0.0);
        assert_eq!(level_bias(-15.5, -2.0, UpscalerBias::Sharp), D3D12_MIP_LOD_BIAS_MIN);
    }

    #[test]
    fn the_switch_names_the_three_modes() {
        for mode in [UpscalerBias::Off, UpscalerBias::Soft, UpscalerBias::Sharp] {
            assert_eq!(UpscalerBias::named(mode.name()), Some(mode));
        }
        assert_eq!(UpscalerBias::named(" 1 "), Some(UpscalerBias::Sharp));
        assert_eq!(UpscalerBias::named("0"), Some(UpscalerBias::Off));
        assert_eq!(UpscalerBias::named(""), None);
        assert_eq!(UpscalerBias::DEFAULT, UpscalerBias::Sharp);
    }
}
