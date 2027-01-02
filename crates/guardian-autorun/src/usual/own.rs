//! What Guardian Shield itself wrote, known by the exact text of the line.

pub fn look(written: &str, own: &[String]) -> Option<&'static str> {
    own.iter().any(|line| line == written).then_some("Guardian Shield's own")
}
