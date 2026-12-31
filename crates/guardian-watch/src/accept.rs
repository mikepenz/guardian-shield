//! What a person's "this is fine" can hold on to. A name cannot: anyone can take one.

use super::{Opening, readers};

/// Programs that do what whoever starts them says. Accepting one would accept everybody who uses it.
const ANYONE: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "node",
    "deno",
    "bun",
    "ruby",
    "perl",
    "php",
    "lua",
    "java",
    "swift",
    "osascript",
    "curl",
    "wget",
    "rsync",
    "tar",
];

/// `team:…` stands for a developer's program, also after its updates. `file:…` stands for exactly this file. An error
/// says why no acceptance could mean anything: what belongs to macOS or runs any script is there for everybody, and what
/// runs inside an installed package or has foreign code in it is not the program that was accepted.
pub fn who(o: &Opening) -> Result<String, &'static str> {
    let name = readers::name(&o.program).to_ascii_lowercase();
    if o.apple {
        Err("it is part of macOS, which anything can run")
    } else if name.starts_with("python") || ANYONE.contains(&name.as_str()) {
        Err("it does what it is told, so approving it would approve whoever uses it")
    } else if o.in_package {
        Err("it ran from inside an installed package")
    } else if o.injected && !o.sealed {
        Err("other code was put into it as it started")
    } else if o.sealed && !o.team.is_empty() {
        Ok(format!("team:{}:{}", o.team, o.signing))
    } else if !o.cdhash.is_empty() {
        Ok(format!("file:{}", o.cdhash))
    } else {
        Err("macOS did not say which code it runs")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proven_program_is_held_by_its_developer_and_anything_else_by_its_bytes() {
        let tool = Opening { program: "/x/op".into(), team: "T".into(), signing: "op".into(), cdhash: "ab".into(), ..Default::default() };
        assert_eq!(who(&tool).unwrap(), "file:ab", "a developer that is only named counts for nothing");
        let proven = Opening { signed: true, sealed: true, ..tool.clone() };
        assert_eq!(who(&proven).unwrap(), "team:T:op");
        for no in [
            Opening { apple: true, ..proven.clone() },
            Opening { in_package: true, ..proven.clone() },
            Opening { program: "/x/node".into(), ..proven.clone() },
            Opening { program: "/x/Python".into(), ..tool.clone() },
            Opening { injected: true, ..tool.clone() },
        ] {
            assert!(who(&no).is_err(), "{no:?}");
        }
    }
}
