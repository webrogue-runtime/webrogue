mod android;
mod aot_artifacts;
mod cli;
#[cfg(feature = "internal-commands")]
mod internal_commands;
mod linux;
mod utils;
mod windows;
mod xcode;

pub use cli::*;

#[cfg(feature = "internal-commands")]
pub use internal_commands::InternalCommands;

#[cfg(not(feature = "internal-commands"))]
pub(crate) use utils::process_wasm;
#[cfg(feature = "internal-commands")]
pub use utils::process_wasm;
