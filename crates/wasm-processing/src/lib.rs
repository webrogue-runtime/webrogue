mod compose;
mod validate;

pub use compose::compose;
pub use validate::validate;

cfg_select! {
    feature = "wasm-opt" => {
        mod optimize;
        pub use optimize::*;
    }
    _ => {
        mod optimize_stub;
        pub use optimize_stub::*;
    }
}
