//! Android itself downloads parts from Google inside the emulator, and accepts no certificate but Google's there.
//! What is lost: packages from Google's Maven repository that are fetched inside an emulator are not checked.

use super::Exception;

pub const EXCEPTION: Exception = Exception {
    name: "Android emulator",
    // Google LLC
    team: "EQHXZ8M8AV",
    programs: &[
        "qemu-system-aarch64",
        "qemu-system-aarch64-headless",
        "qemu-system-armel",
        "qemu-system-armel-headless",
        "qemu-system-x86_64",
        "qemu-system-x86_64-headless",
    ],
    hosts: &["dl.google.com"],
};
