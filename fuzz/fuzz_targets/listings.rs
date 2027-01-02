//! What registries and mirrors answer, read by every ecosystem, and the addresses that tools ask for.
#![no_main]

use guardian_registry::{ALL, classify, classify_below};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|body: &[u8]| {
    let text = String::from_utf8_lossy(body);
    guardian_registry::exploited::parse(body);
    for feed in guardian_registry::news::ALL {
        feed.parse(body);
    }
    for eco in ALL {
        // Through the functions that the proxy asks, which refuse odd paths before an ecosystem sees them.
        for host in eco.hosts() {
            classify(*eco, host, &text);
        }
        classify_below(*eco, "/repository/", &text);
        eco.contents(body);
        eco.etag(body);
        eco.present(body, "application/json");
        eco.localize(body);
        eco.mirror_file(body, "1.0.0", "a-1.0.0.tgz");
        eco.listed(body);
        for list in eco.warning_lists() {
            (list.read)(body);
        }
        let Some(uniform) = eco.uniform(body) else { continue };
        let Some(listing) = eco.parse(&uniform) else { continue };
        for release in listing.releases.iter().take(8) {
            eco.proof(&uniform, "a", &release.version, release.file.as_deref().unwrap_or("a-1.0.0.tgz"));
        }
        // A hidden release is how a version is made to wait, so none may stay.
        if let Some(rest) = eco.hide(&uniform, &vec![true; listing.releases.len()]) {
            let left = eco.parse(&rest).map_or(0, |l| l.releases.len());
            assert_eq!(left, 0, "{} still shows a hidden release", eco.id());
        }
    }
});
