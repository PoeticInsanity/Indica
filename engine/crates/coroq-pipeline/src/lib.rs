mod cache;
pub mod packfile;

pub use cache::{Cache, CacheKey};
pub use packfile::{
    CompactStats, OpenStats, PackfileOptions, PackfileShardWriter, PackfileStore, ProcessAccess, ReadOutcome,
    WriterHook, packfile_cache_enabled, packfile_cache_switch, process_access, set_process_access,
};

pub trait Converter: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> u32;
    fn convert(&self, input: &[u8]) -> anyhow::Result<Vec<u8>>;
}
