//! What the extensions of VS Code, and of the editors built on it, have in common, whichever gallery they come from.
//! They are named `publisher.name`.

use crate::AddOn;

pub const ADD_ON: AddOn =
    AddOn { noun: "extension", remove: "In the editor, open Extensions (⇧⌘X), find it, choose Uninstall and restart the editor." };

/// Editors do not tell names apart by case.
pub fn normalize(id: &str) -> String {
    id.trim().to_ascii_lowercase()
}

/// Whether a name of a list is one of an extension.
pub fn is_id(id: &str) -> bool {
    id.len() <= 200
        && id.split_once('.').is_some_and(|(publisher, name)| !publisher.is_empty() && !name.is_empty())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn is_version(version: &str) -> bool {
    !version.is_empty() && version.len() <= 64 && version.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_one_spelling() {
        assert_eq!(normalize(" Nrwl.Angular-Console "), "nrwl.angular-console");
        assert!(is_id("ms-python.python") && is_id("a_b.c.d"));
        for odd in ["", "a", "a.", ".b", "a b.c", "a.b|", "a.b\n"] {
            assert!(!is_id(odd), "{odd}");
        }
        assert!(is_version("2.49.1772192163") && is_version("1.0.0-rc.1"));
        for odd in ["", "1 0", "1.0\n", &"1".repeat(65)] {
            assert!(!is_version(odd), "{odd}");
        }
    }
}
