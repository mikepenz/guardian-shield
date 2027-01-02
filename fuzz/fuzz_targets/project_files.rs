//! Files of a project and of a tool's cache. Anyone who wrote a repository that was cloned wrote these.
#![no_main]

use guardian_registry::ALL;
use libfuzzer_sys::fuzz_target;

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fuzz_target!(|body: &[u8]| {
    guardian_sweep::read_any(body);
    let text = String::from_utf8_lossy(body);
    for eco in ALL {
        let named = eco.lockfiles().iter().chain(eco.manifests()).chain(eco.hidden_settings()).chain(eco.home_settings());
        for file in named.map(|path| file_name(path)) {
            eco.locked(file, body);
            eco.stamps(file, body);
            eco.repositories(file, body);
        }
        for cache in eco.caches() {
            eco.cached(cache, &text, body);
        }
        eco.downloaded(&text, &[]);
        eco.normalize(&text);
        eco.is_version(&text);
        eco.compare(&text, "1.0.0");
    }
});
