//! A link that opens Claude Code with a prompt filled in. It is not sent: the person reads it and presses Return.

use crate::bridge;

/// The longest prompt that a link takes.
const LIMIT: usize = 5000;

/// Opens it in the clone of `repository`, or in `folder`, as far as given.
#[tauri::command]
pub async fn send_to_claude(prompt: String, repository: Option<String>, folder: Option<String>) -> Result<(), String> {
    let link = link(&prompt, repository.as_deref(), folder.as_deref())?;
    // macOS says no if nothing on this Mac opens such a link.
    bridge::call("open", &link).await.map(drop).map_err(|_| "claude-missing".into())
}

fn link(prompt: &str, repository: Option<&str>, folder: Option<&str>) -> Result<String, String> {
    // What is not seen in the field must not be in it either: parts of a prompt are written by other people.
    let prompt: String = prompt.chars().filter(|c| *c == '\n' || !hidden(*c)).collect();
    if prompt.chars().count() > LIMIT {
        return Err("claude-too-long".into());
    }
    let mut link = format!("claude-cli://open?q={}", encode(&prompt));
    let part = |p: &str| !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if let Some(name) = repository.filter(|n| n.split_once('/').is_some_and(|(owner, repo)| part(owner) && part(repo))) {
        link += &format!("&repo={name}");
    } else if let Some(path) = folder.filter(|p| p.starts_with('/') && !p.chars().any(hidden) && p.split('/').all(|part| part != "..")) {
        link += &format!("&cwd={}", encode(path));
    }
    Ok(link)
}

/// Control characters and the ones that reorder or hide text.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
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
    fn a_prompt_cannot_add_to_the_link() {
        let made = link("a&cwd=/x #\nb é", None, None).unwrap();
        assert_eq!(made, "claude-cli://open?q=a%26cwd%3D%2Fx%20%23%0Ab%20%C3%A9");
    }

    #[test]
    fn hidden_characters_are_left_out_and_long_prompts_refused() {
        assert_eq!(link("a\u{202e}b\u{1b}c\u{e0041}", None, None).unwrap(), "claude-cli://open?q=abc");
        assert!(link(&"é".repeat(LIMIT), None, None).is_ok());
        assert_eq!(link(&"a".repeat(LIMIT + 1), None, None).unwrap_err(), "claude-too-long");
    }

    #[test]
    fn only_a_whole_name_or_path_says_where_to_start() {
        assert!(link("a", Some("me/app.rs"), None).unwrap().ends_with("&repo=me/app.rs"));
        assert!(link("a", None, Some("/Users/me/my app")).unwrap().ends_with("&cwd=%2FUsers%2Fme%2Fmy%20app"));
        for (repository, folder) in [(Some("me/app&q=x"), None), (Some("../app"), None), (None, Some("app")), (None, Some("/a/../b"))] {
            assert_eq!(link("a", repository, folder).unwrap(), "claude-cli://open?q=a");
        }
    }
}
