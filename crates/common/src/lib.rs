mod app;
mod path_parsing;
mod range_reader;
mod slice;
#[cfg(feature = "webrogue-dir")]
mod webrogue_dir;

pub use app::{is_app_id_valid, is_app_name_valid};
pub use path_parsing::{is_valid_filename, split_path};
pub use range_reader::{RandomAccessReader, RangeReader};
pub use slice::get_safe_range;
#[cfg(feature = "webrogue-dir")]
pub use webrogue_dir::{
    aot_persistent_dir_path, cli_dir, persistent_dir, wrapp_persistent_dir_path,
};

#[derive(Clone, Copy)]
pub struct GraphicsRequirements {
    pub gfx: bool,
    pub webgpu: bool,
    pub vulkan: bool,
    pub software_rendering: bool,
}
