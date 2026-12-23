#[derive(Debug, Clone, Copy)]
pub struct PlayerOption {
    pub key: &'static str,
    pub page: OptionPage,
    pub label: &'static str,
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [OptionValue],
    pub when: TakesEffect,
    pub env: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionPage {
    Picture,
    Untested,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Field {
        at: usize,
        kind: Kind,
    },
    UpscalerScale,
    RenderScale,
    Reflex,
    Upscaler,
    Sharpening,
    FrameGeneration,
    FrameGenerator,
    TextureDetail,
    DrawDistance,
    CrowdDensity,
    TrafficDensity,
    OutputSize {
        width_at: usize,
        height_at: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    U32,
    I32,
    F32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OptionValue {
    pub text: &'static str,
    pub value: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakesEffect {
    Now,
    Reset,
    Start(&'static str),
}

impl Target {
    pub const fn describe_engine_default(self) -> Option<&'static str> {
        match self {
            Self::Field { .. } => None,
            Self::UpscalerScale => Some("quality"),
            Self::RenderScale => Some("75%"),
            Self::Reflex => Some("on"),
            Self::Upscaler => Some("DLSS where the card has it, XeSS on Intel Arc, else FSR"),
            Self::Sharpening => Some("off"),
            Self::FrameGeneration => Some("off"),
            Self::FrameGenerator => Some("DLSS where the card has it, XeSS on Intel Arc, else FSR"),
            Self::TextureDetail => Some("full"),
            Self::DrawDistance => Some("100%"),
            Self::CrowdDensity => Some("100%"),
            Self::TrafficDensity => Some("100%"),
            Self::OutputSize { .. } => None,
        }
    }
}
