//! The workflows of a repository, which anyone who can push may have written, and what zizmor says about them.

#![no_main]

use guardian_github::workflows::{read_workflow, read_zizmor};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    // What can go into a command holds nothing that a shell would read.
    for u in read_workflow(&text).uses.iter().filter(|u| u.plain()) {
        assert!(!format!("{}@{}", u.action, u.reference).contains(['\'', '"', '`', '$', ';', '&', '|', ' ', '\\']));
    }
    let _ = read_zizmor(&text);
});
