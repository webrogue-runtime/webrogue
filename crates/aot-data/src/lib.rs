#[macro_export]
macro_rules! define_webrogue_aot_component {
    ($symbol:ident) => {
        unsafe extern "C" {
            static $symbol: u8;
        }

        fn embedded_aot_data() -> &'static [u8] {
            unsafe {
                let mut raw_bytes: [u8; 8] = [0; 8];
                ::std::ptr::copy_nonoverlapping((&$symbol) as *const u8, raw_bytes.as_mut_ptr(), 8);
                let len = u64::from_le_bytes(raw_bytes);

                let mut raw_bytes: [u8; 8] = [0; 8];
                ::std::ptr::copy_nonoverlapping(
                    ((&$symbol) as *const u8).offset(8),
                    raw_bytes.as_mut_ptr(),
                    8,
                );
                let page_size = u64::from_le_bytes(raw_bytes);

                &::std::slice::from_raw_parts(&$symbol, (len + page_size) as usize)
                    [(page_size as usize)..]
            }
        }

        fn embedded_aot_component(
            engine: &::wasmtime::Engine,
        ) -> ::wasmtime::Result<::wasmtime::component::Component> {
            unsafe {
                ::wasmtime::component::Component::deserialize_raw(
                    engine,
                    embedded_aot_data().into(),
                )
            }
        }
    };
}

pub struct StaticCodeMemory {}

impl wasmtime::CustomCodeMemory for StaticCodeMemory {
    fn required_alignment(&self) -> usize {
        1
    }

    fn publish_executable(&self, _ptr: *const u8, _len: usize) -> wasmtime::Result<()> {
        Ok(())
    }

    fn unpublish_executable(&self, _ptr: *const u8, _len: usize) -> wasmtime::Result<()> {
        Ok(())
    }
}
