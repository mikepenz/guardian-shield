use super::{Hit, Place, Source};
use crate::reach::Rank;
use crate::{
    Finding, Kind,
    plan::{Step, Vault, variable},
    values,
};

pub struct Maven;

/// Comments turned into spaces, so that positions and lines stay.
fn without_comments(text: &str) -> String {
    let blank = |s: &str| s.chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect::<String>();
    let mut parts = text.split("<!--");
    let mut clean = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (comment, after) = part.split_once("-->").unwrap_or((part, ""));
        clean.push_str(&blank(comment));
        clean.push_str(after);
    }
    clean
}

/// Maven's own encrypted form is base64 in braces, maybe with words around it.
fn is_encrypted(value: &str) -> bool {
    let inner = value.split_once('{').and_then(|(_, rest)| rest.split_once('}')).map(|(inner, _)| inner);
    inner.is_some_and(|i| i.len() >= 8 && i.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)))
}

/// The `<id>` of the server or proxy around a position.
fn owner<'a>(before: &'a str, after: &'a str) -> (&'static str, &'a str) {
    let (tag, start) = ["server", "proxy"]
        .into_iter()
        .filter_map(|t| Some((t, before.rfind(&format!("<{t}>"))?)))
        .max_by_key(|&(_, at)| at)
        .unwrap_or(("server", 0));
    let id = |part: &'a str| part.split_once("<id>")?.1.split_once("</id>").map(|(id, _)| id.trim());
    let end = format!("</{tag}>");
    let block_after = after.split(&end).next().unwrap_or_default();
    (tag, before.get(start..).and_then(id).or_else(|| id(block_after)).unwrap_or_default())
}

impl Source for Maven {
    fn id(&self) -> &'static str {
        "maven"
    }
    fn title(&self) -> &'static str {
        "Maven"
    }
    fn places(&self) -> &'static [Place] {
        &[Place::File(".m2/settings.xml")]
    }
    fn find(&self, text: &str) -> Result<Vec<Hit>, &'static str> {
        let text = without_comments(text);
        let mut hits = Vec::new();
        for tag in ["password", "passphrase"] {
            let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
            for (at, _) in text.match_indices(&open) {
                let (Some(before), Some(rest)) = (text.get(..at), text.get(at + open.len()..)) else { continue };
                let Some((value, after)) = rest.split_once(&close) else { continue };
                let value = value.trim();
                let value = value.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(value);
                if values::is_real(value) && !is_encrypted(value) {
                    let (owner, id) = owner(before, after);
                    hits.push(Hit::new(before.matches('\n').count() + 1, format!("{owner}.{id}.{tag}"), Kind::Password, value));
                }
            }
        }
        Ok(hits)
    }
    fn steps(&self, finding: &Finding, vault: Vault) -> Vec<Step> {
        let mut parts = finding.key.splitn(2, '.').skip(1).flat_map(|r| r.rsplitn(2, '.'));
        let (tag, id) = (parts.next().unwrap_or("password"), parts.next().unwrap_or_default());
        let tag = if tag == "passphrase" { "passphrase" } else { "password" };
        let name = variable(&["MAVEN", id, tag]);
        let mut steps = vault.keep_as_variables(finding.project(), &[&name], "mvn deploy");
        steps.insert(
            1,
            Step::copy(format!("In ~/.m2/settings.xml, replace the {tag} with the variable."), format!("<{tag}>${{env.{name}}}</{tag}>")),
        );
        steps
    }
    fn rank(&self) -> Rank {
        Rank::Publish
    }
    fn rotate(&self, _: &Finding) -> Step {
        Step::say(
            "On the repository server or proxy, change the password or make a new token, put it into the item and revoke the old one.",
        )
    }
}
