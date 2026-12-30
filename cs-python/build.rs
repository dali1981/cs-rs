// macOS: let the extension module leave libpython symbols for the interpreter to
// resolve at import time (`-undefined dynamic_lookup`); a no-op elsewhere.
fn main() {
    pyo3_build_config::add_extension_module_link_args();
}
