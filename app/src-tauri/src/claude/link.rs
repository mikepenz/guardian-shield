//! The `claude-cli://` link, which opens Claude Code in the terminal that it was last used in.

use crate::bridge;

pub async fn open(line: &str, repository: Option<&str>, folder: Option<&str>) -> Result<(), String> {
    // macOS says no if nothing on this Mac opens such a link.
    bridge::call("open", &link(line, repository, folder)).await.map(drop).map_err(|_| "claude-missing".into())
}

fn link(line: &str, repository: Option<&str>, folder: Option<&str>) -> String {
    let mut link = format!("claude-cli://open?q={}", encode(line));
    if let Some(name) = repository {
        link += &format!("&repo={name}");
    } else if let Some(path) = folder {
        link += &format!("&cwd={}", encode(path));
    }
    link
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_a_line_or_path_adds_to_the_link() {
        let made = link("a&cwd=/x #", None, Some("/Users/me/my app"));
        assert_eq!(made, "claude-cli://open?q=a%26cwd%3D%2Fx%20%23&cwd=%2FUsers%2Fme%2Fmy%20app");
        assert_eq!(link("a", Some("me/app"), Some("/x")), "claude-cli://open?q=a&repo=me/app");
    }
}
