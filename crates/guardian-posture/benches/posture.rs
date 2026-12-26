//! How long "This Mac" takes to check. Most of it is programs of macOS that have to be started and waited for.

use guardian_bench::Suite;
use guardian_posture::{MAC, Mac, TOOLS, look, mine};

fn main() {
    let mut s = Suite::new("guardian-posture");
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    s.bench("posture/this Mac and the tools of a person", || mine(&home, 7));
    s.bench("posture/macOS settings only", || look(&Mac::this(), MAC));
    s.bench("posture/tools only", || look(&Mac::of(&home, 7), TOOLS));
    s.finish();
}
