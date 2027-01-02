//! What extensions, plugins and editors wrote on this Mac: their own descriptions, and the jars of plugins.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|body: &[u8]| guardian_import::editors::fuzz(body));
