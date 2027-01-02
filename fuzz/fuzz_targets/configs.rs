//! Settings of editors and of Git. Anyone who wrote a repository that was cloned wrote these.
#![no_main]

use guardian_format::{gitconfig, jsonc};
use libfuzzer_sys::fuzz_target;
use std::path::Path;

fuzz_target!(|body: &[u8]| {
    let text = String::from_utf8_lossy(body);
    let file = jsonc::Document::new(&text);
    assert_eq!(file.json().len(), text.len());
    assert_eq!(file.line(file.json()), Some(1));
    let _ = jsonc::parse(&text);
    for entry in gitconfig::read(&text).entries {
        let _ = (entry.key(), entry.bool());
        if let Some(include) = entry.include() {
            include.file(Path::new("/repo/.git/config"), Path::new("/home"));
        }
    }
});
