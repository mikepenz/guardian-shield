//! Prints how macOS is set up, as the app would show it.

fn main() {
    let start = std::time::Instant::now();
    for f in guardian_posture::look(&guardian_posture::Mac::this(), guardian_posture::MAC) {
        println!("{:?}  {}: {}", f.outcome.state, f.title, f.outcome.text);
    }
    println!("{:?}", start.elapsed());
}
