//! Settings of editors and agents in a folder, and the commands in them. Anyone who wrote a repository that was cloned
//! wrote these.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|body: &[u8]| guardian_autorun::read_any(body));
