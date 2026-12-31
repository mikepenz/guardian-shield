//! Finding secrets in a text. Everything that looks for them asks here: the files, the conversations with AI agents and
//! the check before commits. Each way of telling a secret is a detector of its own, and each caller says which it wants.
//! A new way, such as another set of rules, is another detector, and every caller can use it.

use crate::{Kind, forms, keys, named, rules};

/// Something in a text that is, or may be, a secret.
pub struct Detection {
    /// What to point a person to.
    pub at: usize,
    /// Where the secret ends. It overlaps another detection if their stretches from `at` to here do.
    pub end: usize,
    /// What sort it is, as in "GitHub token". Empty if only its value told it.
    pub label: &'static str,
    pub kind: Kind,
    /// Enough for a person to know which one is meant: a masked secret, or the name of its setting.
    pub hint: String,
    /// Sure enough to stop a commit. Otherwise it is only worth a warning.
    pub sure: bool,
    /// Never print this. Empty where the detector does not pass it on.
    pub secret: String,
    /// The known value that this is, if it is one. See [`crate::conversations`].
    pub(crate) known: Option<u64>,
}

pub trait Detector: Sync {
    fn detect(&self, text: &str) -> Vec<Detection>;
}

/// Every detection of every detector, in the order of the text. A stretch is told once, by the first detector that
/// names it, which takes over what a later one knows about it.
pub fn detect(text: &str, detectors: &[&dyn Detector]) -> Vec<Detection> {
    let mut all: Vec<Detection> = Vec::new();
    for detector in detectors {
        let found = detector.detect(text);
        // Those of one detector do not hide each other.
        let before = all.len();
        for new in found {
            // The earlier ones are in the order of the text and do not overlap.
            let next = all[..before].partition_point(|d| d.end <= new.at);
            match all[..before].get_mut(next).filter(|d| d.at < new.end) {
                Some(same) => same.known = same.known.or(new.known),
                None => all.push(new),
            }
        }
        all.sort_by_key(|d| d.at);
    }
    all
}

/// Secrets of a known form, see [`forms`].
pub struct Forms {
    /// Also private keys that have a passphrase. They are no secret in plain text, but do not belong in a repository.
    pub locked_keys: bool,
}

impl Detector for Forms {
    fn detect(&self, text: &str) -> Vec<Detection> {
        forms::find(text)
            .into_iter()
            .filter(|m| self.locked_keys || m.kind != "private key" || text.get(m.at..).is_some_and(keys::is_open_in))
            .map(|m| Detection {
                at: m.at,
                end: m.at + m.secret.len(),
                label: m.kind,
                kind: kind_of(m.kind),
                hint: m.hint(),
                sure: m.sure,
                secret: m.secret,
                known: None,
            })
            .collect()
    }
}

fn kind_of(form: &str) -> Kind {
    match form {
        "private key" | "age secret key" => Kind::PrivateKey,
        "password in an address" => Kind::Password,
        "signed web token" => Kind::SessionToken,
        form if form.ends_with("access key") => Kind::AccessKey,
        _ => Kind::Token,
    }
}

/// Secrets of services that have no form of their own here, by rules that are kept as data. They only warn.
pub struct Rules;

impl Detector for Rules {
    fn detect(&self, text: &str) -> Vec<Detection> {
        rules::find(text)
            .into_iter()
            .map(|f| Detection {
                at: f.at,
                end: f.at + f.secret.len(),
                label: f.label,
                kind: if f.label.contains("password") { Kind::Password } else { Kind::Token },
                hint: String::new(),
                sure: false,
                secret: f.secret,
                known: None,
            })
            .collect()
    }
}

/// Secrets that only their name gives away, see [`named`]. The path says how the text is read. Their values go nowhere.
pub struct Names<'a>(pub &'a str);

impl Detector for Names<'_> {
    fn detect(&self, text: &str) -> Vec<Detection> {
        named::find(self.0, text)
            .into_iter()
            .map(|n| Detection {
                // The name is pointed to, and the value is what another detector may have told already.
                at: n.at,
                end: n.value.end,
                label: if n.password { "possible password" } else { "possible secret" },
                kind: if n.password { Kind::Password } else { Kind::Secret },
                hint: n.name.to_owned(),
                sure: false,
                secret: String::new(),
                known: None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_detector_tells_what_two_find() {
        // Built from parts, so that this file holds no token.
        let token = format!("{}{}", concat!("gh", "p_"), "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0Tex7Q");
        let text = format!("password = \"{token}\"\napi_secret = \"Vw3nP8kZq1Mx6Bd9Ty2R\"\n");
        let found = detect(&text, &[&Forms { locked_keys: false }, &Names("src/a.rs")]);
        let told: Vec<_> = found.iter().map(|d| (d.label, d.hint.as_str())).collect();
        assert_eq!(told.len(), 2, "{told:?}");
        assert_eq!(told[0].0, "GitHub token");
        assert_eq!(told[1], ("possible secret", "api_secret"));
        assert!(found[1].secret.is_empty());
    }
}
