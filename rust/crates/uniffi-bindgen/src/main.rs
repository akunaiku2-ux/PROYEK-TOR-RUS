// UniFFI 0.32.2 removed `uniffi_bindgen::run_main`; the generator entry point is now
// `uniffi::uniffi_bindgen_main()` (enabled by the `cli` feature).
fn main() {
    uniffi::uniffi_bindgen_main()
}
