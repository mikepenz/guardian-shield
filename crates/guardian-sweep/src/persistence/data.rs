//! Reads `indicators.toml`. The file is our own, so this takes only the few forms of TOML that it uses and rejects
//! everything else, also a match that reaches further than it may.

/// What one report says a malware leaves behind.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Indicator {
    pub id: String,
    pub name: String,
    pub seen: String,
    /// It watches a stolen token and runs a command once that is revoked.
    pub token_watcher: bool,
    /// It gave someone a way to run what they like.
    pub remote_access: bool,
    pub steals: String,
    pub sources: Vec<String>,
    pub matches: Vec<Match>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Match {
    pub what: What,
    pub contains: Vec<String>,
    pub sha256: Option<String>,
    pub only_if_content: bool,
}

/// The sorts of things that can be matched. A closed list.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) enum What {
    #[default]
    Nothing,
    File(At),
    Folder(At),
    /// The label of a startup item.
    Label(String),
    /// Words that a command line holds, all of them.
    Process(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum At {
    Home(String),
    Project(String),
    Site(String),
    /// Below `/`.
    System(String),
}

/// The only places outside home that a match can name.
const SYSTEM: &[&str] = &["Library/Caches/", "Library/LaunchAgents/", "Library/LaunchDaemons/", "var/tmp/", "tmp/"];

enum Value {
    Text(String),
    Flag(bool),
    List(Vec<String>),
}

pub(crate) fn parse(text: &str) -> Result<Vec<Indicator>, String> {
    let mut all: Vec<Indicator> = Vec::new();
    let mut in_match = false;
    let mut lines = text.lines().map(str::trim).enumerate();
    while let Some((n, line)) = lines.next() {
        let wrong = |what: &str| format!("line {}: {what}", n + 1);
        match line {
            "" => {}
            _ if line.starts_with('#') => {}
            "[[indicator]]" => {
                all.push(Indicator::default());
                in_match = false;
            }
            "[[indicator.match]]" => {
                all.last_mut().ok_or_else(|| wrong("a match without an indicator"))?.matches.push(Match::default());
                in_match = true;
            }
            _ => {
                let (key, value) = line.split_once('=').ok_or_else(|| wrong("not a name and a value"))?;
                let mut value = value.trim().to_owned();
                // A list can go over several lines.
                while value.starts_with('[') && !value.ends_with(']') {
                    value += lines.next().ok_or_else(|| wrong("a list without its end"))?.1;
                }
                let value = read(&value).ok_or_else(|| wrong("a value of another form"))?;
                let indicator = all.last_mut().ok_or_else(|| wrong("a value without an indicator"))?;
                let set = match in_match.then(|| indicator.matches.last_mut()).flatten() {
                    Some(m) => set_match(m, key.trim(), value),
                    None => set(indicator, key.trim(), value),
                };
                set.map_err(|e| wrong(&e))?;
            }
        }
    }
    for i in &all {
        let complete = [&i.id, &i.name, &i.seen, &i.steals].iter().all(|t| !t.is_empty())
            && !i.sources.is_empty()
            && i.sources.iter().all(|s| s.starts_with("https://"))
            && !i.matches.is_empty();
        let sound =
            i.matches.iter().all(|m| m.what != What::Nothing && (!m.only_if_content || m.sha256.is_some() || !m.contains.is_empty()));
        if !complete || !sound {
            return Err(format!("{}: something is missing", i.id));
        }
    }
    Ok(all)
}

fn read(value: &str) -> Option<Value> {
    let text = |v: &str| {
        let inner = v.trim().strip_prefix('"')?.strip_suffix('"')?;
        (!inner.contains(['"', '\\'])).then(|| inner.to_owned())
    };
    Some(match value {
        "true" => Value::Flag(true),
        "false" => Value::Flag(false),
        _ => match value.strip_prefix('[') {
            Some(list) => {
                let list = list.strip_suffix(']')?.split(',').map(str::trim).filter(|v| !v.is_empty());
                Value::List(list.map(text).collect::<Option<_>>()?)
            }
            None => Value::Text(text(value)?),
        },
    })
}

fn set(i: &mut Indicator, key: &str, value: Value) -> Result<(), String> {
    match (key, value) {
        ("id", Value::Text(v)) => i.id = v,
        ("name", Value::Text(v)) => i.name = v,
        ("seen", Value::Text(v)) => i.seen = v,
        ("steals", Value::Text(v)) => i.steals = v,
        ("token_watcher", Value::Flag(v)) => i.token_watcher = v,
        ("remote_access", Value::Flag(v)) => i.remote_access = v,
        ("sources", Value::List(v)) => i.sources = v,
        _ => return Err(format!("unknown: {key}")),
    }
    Ok(())
}

fn set_match(m: &mut Match, key: &str, value: Value) -> Result<(), String> {
    match (key, value) {
        ("path", Value::Text(v)) => m.what = What::File(at(&v)?),
        ("folder", Value::Flag(true)) => match std::mem::take(&mut m.what) {
            What::File(at) => m.what = What::Folder(at),
            _ => return Err("folder comes after a path".into()),
        },
        ("label", Value::Text(v)) if v.len() > 8 => m.what = What::Label(v),
        // Short words would be in many command lines.
        ("process", Value::List(v)) if !v.is_empty() && v.iter().all(|w| w.len() > 8) => m.what = What::Process(v),
        ("contains", Value::List(v)) => m.contains = v,
        ("sha256", Value::Text(v)) if v.len() == 64 && v.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => m.sha256 = Some(v),
        ("only_if_content", Value::Flag(v)) => m.only_if_content = v,
        _ => return Err(format!("unknown or not allowed: {key}")),
    }
    Ok(())
}

/// A place, only where a match may look.
fn at(path: &str) -> Result<At, String> {
    let (start, below): (fn(String) -> At, &str) = match path {
        p if p.starts_with("~/") => (At::Home, &p[2..]),
        p if p.starts_with("project:") => (At::Project, &p[8..]),
        p if p.starts_with("site:") => (At::Site, &p[5..]),
        p if p.starts_with('/') && SYSTEM.iter().any(|s| p[1..].starts_with(s)) => (At::System, &p[1..]),
        _ => return Err(format!("not a place a match may name: {path}")),
    };
    let plain = !below.contains(['*', '?']) && below.split('/').all(|part| !matches!(part, "" | "." | ".."));
    plain.then(|| start(below.to_owned())).ok_or_else(|| format!("not a plain path: {path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_reads() {
        let all = parse(super::super::SHIPPED).unwrap();
        assert!(all.len() >= 6);
        let mut ids: Vec<_> = all.iter().map(|i| i.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn data_cannot_reach_further_than_it_may() {
        let head = "[[indicator]]\nid = \"x\"\nname = \"x\"\nseen = \"x\"\nsteals = \"x\"\nsources = [\"https://example.com\"]\n[[indicator.match]]\n";
        assert!(parse(&format!("{head}path = \"~/a\"")).is_ok());
        for bad in [
            "path = \"/etc/passwd\"",
            "path = \"/Users/me/x\"",
            "path = \"~/../x\"",
            "path = \"~/a/*\"",
            "path = \"project:/x\"",
            "path = \"relative\"",
            "path = \"~/\"",
            "process = [\"sh\"]",
            "label = \"a\"",
            "sha256 = \"abc\"",
            "command = \"rm\"",
            "path = \"~/a\"\nonly_if_content = true",
            "",
        ] {
            assert!(parse(&format!("{head}{bad}")).is_err(), "{bad}");
        }
        for bad in ["[[indicator.match]]", "id = \"x\"", "[indicator]", "[[indicator]]\nid = 'x'", "[[indicator]]\nsources = [\"a\""] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
