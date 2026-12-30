use super::host::{GraphicsState, HostPipeline, Refusal};
use super::{Shader, Slot, Translated};
use coroq_shader::emit::HostShader;
use std::sync::{Arc, LazyLock, OnceLock};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_INVALID_CALL, DXGI_ERROR_UNSUPPORTED};

pub(super) fn enabled() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("COROQ_SHADER_REPLACE_RETRY").map_or(true, |s| s.trim() != "0")
    });
    *ON
}

impl Shader {
    pub(super) fn keep_original(&self, source: &Translated, host: HostShader) {
        let translated = Translated {
            host,
            used: source.used.clone(),
            stores: source.stores,
            stores_by_address: source.stores_by_address,
            stores_images: source.stores_images,
            threads: source.threads,
            replaced: false,
            code: Slot::InPlace(None),
        };
        let _ = self.original.set(Arc::new(Self {
            stage: self.stage,
            hash: self.hash.clone(),
            container: self.container.clone(),
            prune: self.prune.clone(),
            fp16: self.fp16,
            fixed_rows: self.fixed_rows,
            effects: self.effects,
            carries: OnceLock::new(),
            translated: OnceLock::from(Some(translated)),
            original: OnceLock::new(),
            quad: OnceLock::new(),
            lean: Default::default(),
        }));
    }
}

pub(super) type Created<T> = Result<T, Option<Refusal>>;

fn link_check() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        std::env::var("COROQ_REPLACE_LINK_CHECK")
            .map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
    });
    *ON
}

fn unlinked(shaders: &[Arc<Shader>]) -> bool {
    let producer = shaders.iter().find(|s| matches!(s.stage, "vertex" | "mesh"));
    let consumer = shaders.iter().find(|s| s.stage == "pixel");
    let (Some(producer), Some(consumer)) = (producer, consumer) else {
        return false;
    };
    let (Some(made), Some(read)) = (producer.translated(), consumer.translated()) else {
        return false;
    };
    if !made.replaced && !read.replaced {
        return false;
    }
    let (Some(made), Some(read)) = (producer.code(false, false), consumer.code(false, false)) else {
        return false;
    };
    !super::shader_replace::stages_link(&made, &read, producer.stage == "mesh")
}

pub(super) fn retry<T>(
    shaders: &[Arc<Shader>],
    mut create: impl FnMut(&[Arc<Shader>], bool) -> Created<T>,
) -> Created<T> {
    if enabled()
        && link_check()
        && shaders.iter().any(|s| s.stage != "compute")
        && unlinked(shaders)
        && shaders.iter().any(|s| s.original.get().is_some())
    {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                ?shaders,
                "shader replacements: a replaced stage's signature does not link with the next stage's, the \
                 pipeline is made with the original shader translations (COROQ_REPLACE_LINK_CHECK; said once)"
            );
        });
        let originals: Vec<_> = shaders.iter().map(|s| s.original.get().unwrap_or(s).clone()).collect();
        return create(&originals, true);
    }
    let first = create(shaders, false);
    let Err(Some(Refusal::Host { what, error, .. })) = &first else {
        return first;
    };
    if !enabled()
        || !matches!(
            error.code(),
            E_FAIL | E_INVALIDARG | DXGI_ERROR_INVALID_CALL | DXGI_ERROR_UNSUPPORTED
        )
        || (*what != "root signature" && super::guard::stopped() && !super::make::by_hand::among(shaders))
        || !shaders.iter().any(|s| s.original.get().is_some())
    {
        return first;
    }
    let originals: Vec<_> = shaders
        .iter()
        .map(|s| s.original.get().unwrap_or(s).clone())
        .collect();
    tracing::warn!(?shaders, %what, %error, "retrying a refused pipeline with its original shader translations");
    create(&originals, true)
}

impl HostPipeline {
    pub(crate) fn is_by_hand(&self) -> bool {
        super::make::by_hand::runs(self)
    }

    pub(crate) fn by_hand_in_use() -> Vec<&'static str> {
        super::make::by_hand::in_use()
    }

    #[cfg(test)]
    pub(crate) fn by_hand_here() -> Vec<&'static str> {
        super::make::by_hand::taken_here().map(|(program, _)| program).collect()
    }

    pub(crate) fn of_the_light_at_rest() -> Option<&'static HostPipeline> {
        super::make::by_hand::light_at_rest()
    }

    pub(crate) fn of_the_mirrors_at_rest() -> Option<&'static HostPipeline> {
        super::make::by_hand::MIRRORS_AT_REST.made()
    }

    pub(crate) fn of_a_run(&self) -> Option<&'static HostPipeline> {
        super::make::by_hand::of_a_run(self)
    }

    pub(crate) fn launches_run_together() -> bool {
        super::make::by_hand::launches_run_together()
    }

    #[cfg(test)]
    pub(crate) fn of_a_run_of_ours_for_test(at: usize) -> (crate::device::object::This, [&'static str; 4]) {
        let (ours, lists) = super::make::by_hand::a_run_of_ours(at);
        (Shader::pipeline_for_test(vec![ours], None).expect("a pipeline"), lists)
    }

    #[cfg(test)]
    pub(crate) fn of_a_run_for_test(codes: [Vec<u8>; 2], stores: &'static str) -> crate::device::object::This {
        let ours = super::make::by_hand::a_run_of(codes, stores);
        Shader::pipeline_for_test(vec![ours], None).expect("a pipeline")
    }

    #[cfg(test)]
    pub(crate) fn at_rest_for_test() -> [&'static HostPipeline; 2] {
        use super::make::by_hand::{LIGHT_AT_REST, MIRRORS_AT_REST, made_at_rest};
        [&LIGHT_AT_REST, &MIRRORS_AT_REST].map(made_at_rest)
    }

    pub(in crate::pipeline) fn with_replacements(
        shaders: &[Arc<Shader>],
        graphics: Option<&GraphicsState>,
        quad: bool,
    ) -> Created<Self> {
        if super::amd::glass_prepass_left_out(shaders) {
            return Err(Some(Refusal::Unsupported(
                "the breakable glass prepass on this AMD card (COROQ_AMD_GLASS_PREPASS=1 makes it)",
            )));
        }
        let _scope = super::shader_gate::scope(shaders);
        let ours = super::make::by_hand::in_place_of(shaders);
        let shaders = ours.as_ref().map_or(shaders, |ours| &ours[..]);
        let kept = super::direct_guard::kept_on_lists(shaders);
        let shaders = kept.as_deref().unwrap_or(shaders);
        super::host::emulated::pipeline(shaders, graphics, quad)
            .unwrap_or_else(|| Self::of_stages(shaders, graphics, quad))
    }

    pub(super) fn of_stages(
        shaders: &[Arc<Shader>],
        graphics: Option<&GraphicsState>,
        quad: bool,
    ) -> Result<Self, Option<Refusal>> {
        retry(shaders, |stages, fallback| {
            let mut pipeline =
                Self::new(stages, graphics, quad).ok_or_else(super::host::take_refusal)?;
            if fallback {
                for stage in &mut pipeline.stages {
                    if stage.heap_structures && !stage.translated().replaced {
                        stage.heap_structures = false;
                    }
                }
            }
            Ok(pipeline)
        })
    }
}
