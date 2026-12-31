//! The secret finder reads any file of a commit, and the scan any settings file.
#![no_main]

use guardian_secrets::{forms, named};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    forms::find(text);
    guardian_secrets::read_any(text);
    for path in ["a/.env", "a.json", "a.yaml", "a.rs", "a.properties"] {
        for found in named::find(path, text) {
            // The place that is pointed at has to exist.
            assert!(text.get(found.value.clone()).is_some(), "{path}");
        }
    }
});
