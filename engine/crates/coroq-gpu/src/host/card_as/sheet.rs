// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Feature {
    Barriers,
    Casts,
    Mesh,
    Barycentrics,
    Doubles,
    Native16,
    Small16,
    StencilRef,
    OrderedViews,
    TypedAtomics,
    GroupAtomics,
    HeapAtomics,
    TextureOps,
    MsaaWrites,
    UploadHeaps,
    ByteOffsets,
    TightAlignment,
    MoreRates,
}

impl Feature {
    pub(crate) const ALL: [Feature; 18] = [
        Feature::Barriers,
        Feature::Casts,
        Feature::Mesh,
        Feature::Barycentrics,
        Feature::Doubles,
        Feature::Native16,
        Feature::Small16,
        Feature::StencilRef,
        Feature::OrderedViews,
        Feature::TypedAtomics,
        Feature::GroupAtomics,
        Feature::HeapAtomics,
        Feature::TextureOps,
        Feature::MsaaWrites,
        Feature::UploadHeaps,
        Feature::ByteOffsets,
        Feature::TightAlignment,
        Feature::MoreRates,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Feature::Barriers => "enhanced barriers",
            Feature::Casts => "relaxed format casts",
            Feature::Mesh => "mesh shaders",
            Feature::Barycentrics => "barycentrics",
            Feature::Doubles => "64-bit floats",
            Feature::Native16 => "native 16-bit types",
            Feature::Small16 => "16-bit minimum precision",
            Feature::StencilRef => "the stencil value from the pixel shader",
            Feature::OrderedViews => "rasterizer ordered views",
            Feature::TypedAtomics => "64-bit atomics on typed views",
            Feature::GroupAtomics => "64-bit atomics on group memory",
            Feature::HeapAtomics => "64-bit atomics through the descriptor heap",
            Feature::TextureOps => "advanced texture operations",
            Feature::MsaaWrites => "writes to multisampled textures",
            Feature::UploadHeaps => "GPU upload heaps",
            Feature::ByteOffsets => "views by byte offset",
            Feature::TightAlignment => "tight alignment",
            Feature::MoreRates => "the 2x4, 4x2 and 4x4 shading rates",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Features(u32);

impl Features {
    pub(crate) const NONE: Self = Self(0);
    pub(crate) const EVERY: Self = Self((1 << Feature::ALL.len()) - 1);

    const fn without(self, gone: &[Feature]) -> Self {
        let (mut left, mut at) = (self.0, 0);
        while at < gone.len() {
            left &= !(1 << gone[at] as u32);
            at += 1;
        }
        Self(left)
    }

    pub(crate) fn with(self, feature: Feature, there: bool) -> Self {
        if there { Self(self.0 | 1 << feature as u32) } else { self }
    }

    pub(crate) fn has(self, feature: Feature) -> bool {
        self.0 & 1 << feature as u32 != 0
    }

    pub(crate) fn both(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub(crate) fn names(self) -> impl Iterator<Item = &'static str> {
        Feature::ALL.into_iter().filter(move |&feature| self.has(feature)).map(Feature::name)
    }

    pub(crate) fn less(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) features: Features,
    pub(crate) shader_model: i32,
    pub(crate) ray_tracing: i32,
    pub(crate) resource_heaps: i32,
    pub(crate) tiled: i32,
    pub(crate) conservative: i32,
    pub(crate) shading_rates: i32,
    pub(crate) feedback: i32,
    pub(crate) waves: [u32; 2],
    pub(crate) samplers: [u32; 2],
    pub(crate) views: u32,
    pub(crate) shared_memory: bool,
}

impl Offer {
    pub(crate) fn met_by(self, card: &Offer) -> Offer {
        let waves = [self.waves[0].max(card.waves[0]), self.waves[1].min(card.waves[1])];
        Offer {
            features: self.features.both(card.features),
            shader_model: self.shader_model.min(card.shader_model),
            ray_tracing: self.ray_tracing.min(card.ray_tracing),
            resource_heaps: self.resource_heaps.min(card.resource_heaps),
            tiled: self.tiled.min(card.tiled),
            conservative: self.conservative.min(card.conservative),
            shading_rates: self.shading_rates.min(card.shading_rates),
            feedback: self.feedback.min(card.feedback),
            waves: if waves[0] <= waves[1] { waves } else { self.waves },
            samplers: [0, 1].map(|at| self.samplers[at].min(card.samplers[at])),
            views: self.views.min(card.views),
            shared_memory: card.shared_memory,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Sheet {
    pub(crate) word: &'static str,
    pub(crate) name: &'static str,
    pub(crate) vendor: u32,
    pub(crate) device: u32,
    pub(crate) architecture: [u32; 2],
    pub(crate) own_mb: u64,
    pub(crate) shared_mb: u64,
    pub(crate) budget_mb: u64,
    pub(crate) offer: Offer,
    pub(crate) unsure: &'static str,
}

const NOWHERE: [u32; 2] = [0; 2];
const TURING: Offer = Offer {
    features: Features::EVERY.without(&[Feature::StencilRef]),
    shader_model: 0x69,
    ray_tracing: 12,
    resource_heaps: 2,
    tiled: 4,
    conservative: 3,
    shading_rates: 2,
    feedback: 90,
    waves: [32, 32],
    samplers: [4080, 2048],
    views: 1_000_000,
    shared_memory: false,
};

const RTX_20: Offer = Offer { features: TURING.features.without(&[Feature::UploadHeaps]), ..TURING };

const GTX_16: Offer = Offer { ray_tracing: 10, ..RTX_20 };

const PASCAL: Offer = Offer {
    features: Features::EVERY.without(&[
        Feature::StencilRef,
        Feature::Mesh,
        Feature::Barycentrics,
        Feature::Native16,
        Feature::Small16,
        Feature::UploadHeaps,
        Feature::ByteOffsets,
        Feature::TightAlignment,
        Feature::MoreRates,
    ]),
    shader_model: 0x68,
    ray_tracing: 10,
    resource_heaps: 1,
    tiled: 3,
    conservative: 2,
    shading_rates: 0,
    feedback: 0,
    ..TURING
};

const RDNA_4: Offer = Offer {
    features: Features::EVERY.without(&[Feature::MoreRates]),
    shader_model: 0x69,
    ray_tracing: 11,
    resource_heaps: 2,
    tiled: 4,
    conservative: 3,
    shading_rates: 2,
    feedback: 100,
    waves: [32, 64],
    samplers: [4096, 4096],
    views: 33_554_432,
    shared_memory: false,
};

const RDNA_2: Offer = Offer { features: RDNA_4.features.without(&[Feature::ByteOffsets]), shader_model: 0x68, ..RDNA_4 };

const RDNA_1: Offer = Offer {
    features: RDNA_2.features.without(&[Feature::Mesh, Feature::Barycentrics]),
    ray_tracing: 0,
    shading_rates: 0,
    feedback: 0,
    ..RDNA_2
};

const POLARIS: Offer = Offer {
    features: RDNA_1.features.without(&[
        Feature::Barriers,
        Feature::Casts,
        Feature::Native16,
        Feature::Small16,
        Feature::OrderedViews,
        Feature::TextureOps,
        Feature::UploadHeaps,
        Feature::TightAlignment,
    ]),
    shader_model: 0x67,
    tiled: 2,
    conservative: 0,
    waves: [64, 64],
    ..RDNA_1
};

const BATTLEMAGE: Offer = Offer {
    features: Features::EVERY.without(&[Feature::GroupAtomics, Feature::MsaaWrites]),
    shader_model: 0x69,
    ray_tracing: 11,
    resource_heaps: 2,
    tiled: 4,
    conservative: 3,
    shading_rates: 2,
    feedback: 100,
    waves: [16, 32],
    samplers: [4000, 2048],
    views: 1_000_000,
    shared_memory: false,
};

const ALCHEMIST: Offer = Offer {
    features: BATTLEMAGE.features.without(&[
        Feature::Barycentrics,
        Feature::Doubles,
        Feature::TypedAtomics,
        Feature::TextureOps,
        Feature::ByteOffsets,
        Feature::TightAlignment,
    ]),
    shader_model: 0x67,
    resource_heaps: 1,
    feedback: 90,
    waves: [8, 32],
    ..BATTLEMAGE
};

const NVIDIA_CARD: Sheet = Sheet {
    word: "",
    name: "",
    vendor: NVIDIA,
    device: 0,
    architecture: NOWHERE,
    own_mb: 0,
    shared_mb: 0,
    budget_mb: 0,
    offer: TURING,
    unsure: "",
};
const AMD_CARD: Sheet = Sheet { vendor: AMD, offer: RDNA_4, ..NVIDIA_CARD };
const INTEL_CARD: Sheet = Sheet { vendor: INTEL, offer: BATTLEMAGE, ..NVIDIA_CARD };

pub(crate) static SHEETS: [Sheet; 24] = [
    Sheet {
        word: "gtx1060",
        name: "NVIDIA GeForce GTX 1060 6GB",
        device: 0x1c03,
        architecture: [0x130, 6],
        own_mb: 6029,
        budget_mb: 5261,
        offer: PASCAL,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "gtx1080ti",
        name: "NVIDIA GeForce GTX 1080 Ti",
        device: 0x1b06,
        architecture: [0x130, 2],
        own_mb: 11106,
        budget_mb: 10338,
        offer: PASCAL,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "gtx1650",
        name: "NVIDIA GeForce GTX 1650",
        device: 0x1f82,
        architecture: [0x160, 7],
        own_mb: 3965,
        budget_mb: 3370,
        offer: Offer { ray_tracing: 0, ..GTX_16 },
        unsure: "no public report: the GTX 1660's features, no ray tracing under 6 GB, its memory rounded",
        ..NVIDIA_CARD
    },
    Sheet {
        word: "gtx1660",
        name: "NVIDIA GeForce GTX 1660",
        device: 0x2184,
        architecture: [0x160, 8],
        own_mb: 5966,
        budget_mb: 5198,
        offer: GTX_16,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx2060",
        name: "NVIDIA GeForce RTX 2060",
        device: 0x1f08,
        architecture: [0x160, 6],
        own_mb: 5955,
        budget_mb: 5187,
        offer: RTX_20,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx3050",
        name: "NVIDIA GeForce RTX 3050 6GB",
        device: 0x2584,
        architecture: [0x170, 7],
        own_mb: 5955,
        budget_mb: 5187,
        unsure: "no public report: the features of another card with its chip, its memory rounded",
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx3070",
        name: "NVIDIA GeForce RTX 3070",
        device: 0x2484,
        architecture: [0x170, 4],
        own_mb: 8017,
        budget_mb: 7249,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx4060",
        name: "NVIDIA GeForce RTX 4060",
        device: 0x2882,
        architecture: [0x190, 7],
        own_mb: 7957,
        budget_mb: 7189,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx4090",
        name: "NVIDIA GeForce RTX 4090",
        device: 0x2684,
        architecture: [0x190, 2],
        own_mb: 24138,
        budget_mb: 23370,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx5060",
        name: "NVIDIA GeForce RTX 5060",
        device: 0x2d05,
        architecture: [0x1b0, 6],
        own_mb: 7957,
        budget_mb: 7189,
        unsure: "no public report: the RTX 5060 Ti's features, its memory rounded",
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rtx5080",
        name: "NVIDIA GeForce RTX 5080",
        device: 0x2c02,
        architecture: [0x1b0, 3],
        own_mb: 15977,
        budget_mb: 15209,
        ..NVIDIA_CARD
    },
    Sheet {
        word: "rx580",
        name: "Radeon RX 580 Series",
        device: 0x67df,
        own_mb: 8135,
        budget_mb: 7367,
        offer: POLARIS,
        ..AMD_CARD
    },
    Sheet {
        word: "rx5700xt",
        name: "AMD Radeon RX 5700 XT",
        device: 0x731f,
        own_mb: 8150,
        budget_mb: 7382,
        offer: RDNA_1,
        ..AMD_CARD
    },
    Sheet {
        word: "rx6600",
        name: "AMD Radeon RX 6600",
        device: 0x73ff,
        own_mb: 8146,
        budget_mb: 7378,
        offer: RDNA_2,
        ..AMD_CARD
    },
    Sheet {
        word: "rx6700xt",
        name: "AMD Radeon RX 6700 XT",
        device: 0x73df,
        own_mb: 12242,
        budget_mb: 11474,
        offer: RDNA_2,
        ..AMD_CARD
    },
    Sheet { word: "rx7600", name: "AMD Radeon RX 7600", device: 0x7480, own_mb: 8133, budget_mb: 7365, ..AMD_CARD },
    Sheet {
        word: "rx7900xtx",
        name: "AMD Radeon RX 7900 XTX",
        device: 0x744c,
        own_mb: 24492,
        budget_mb: 23724,
        offer: RDNA_2,
        ..AMD_CARD
    },
    Sheet { word: "rx9060xt", name: "AMD Radeon RX 9060 XT", device: 0x7590, own_mb: 16191, budget_mb: 15419, ..AMD_CARD },
    Sheet { word: "rx9070xt", name: "AMD Radeon RX 9070 XT", device: 0x7550, own_mb: 16191, budget_mb: 15419, ..AMD_CARD },
    Sheet {
        word: "a380",
        name: "Intel(R) Arc(TM) A380 Graphics",
        device: 0x56a5,
        own_mb: 5978,
        budget_mb: 5210,
        offer: ALCHEMIST,
        unsure: "no public report: the Arc A770's features, its memory rounded",
        ..INTEL_CARD
    },
    Sheet {
        word: "a750",
        name: "Intel(R) Arc(TM) A750 Graphics",
        device: 0x56a1,
        own_mb: 8128,
        budget_mb: 7360,
        offer: ALCHEMIST,
        unsure: "no public report: the Arc A770's features, its memory rounded",
        ..INTEL_CARD
    },
    Sheet { word: "b580", name: "Intel(R) Arc(TM) B580 Graphics", device: 0xe20b, own_mb: 12118, budget_mb: 11349, ..INTEL_CARD },
    Sheet {
        word: "780m",
        name: "AMD Radeon 780M Graphics",
        device: 0x1900,
        own_mb: 421,
        shared_mb: 7829,
        budget_mb: 7582,
        offer: Offer { shared_memory: true, ..RDNA_4 },
        unsure: "its memory is the PC's: these figures are those of a PC with 16 GB",
        ..AMD_CARD
    },
    Sheet {
        word: "140v",
        name: "Intel(R) Arc(TM) 140V GPU (16GB)",
        device: 0x64a0,
        own_mb: 128,
        shared_mb: 18349,
        budget_mb: 17581,
        offer: Offer { shared_memory: true, ..BATTLEMAGE },
        unsure: "its memory is the PC's: these figures are those of a PC with 32 GB",
        ..INTEL_CARD
    },
];

pub(crate) fn named(value: &str) -> Option<&'static Sheet> {
    let word: String = value.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
    SHEETS.iter().find(|sheet| sheet.word == word)
}

pub(crate) fn words() -> String {
    SHEETS.each_ref().map(|sheet| sheet.word).join(", ")
}
