//! What `pom.xml`, Gradle scripts and version catalogs leave open: ranges, `+`, `LATEST`, `RELEASE` and snapshots. A
//! dependency without a version takes it from a platform, and one with `$…` from where that is written.

use crate::{
    pins::{Open, line_of},
    toml::{self, Value},
};

pub(super) fn declares(name: &str) -> bool {
    name == "pom.xml" || name.ends_with(".gradle") || name.ends_with(".gradle.kts") || name.ends_with(".versions.toml")
}

pub(super) fn unpinned(path: &str, text: &str) -> Vec<Open> {
    if path.ends_with(".xml") {
        pom(text)
    } else if path.ends_with(".toml") {
        catalog(text)
    } else {
        script(text)
    }
}

fn is_open(version: &str) -> bool {
    // `1.7!!` holds Gradle to it, and before `!!` stands what is strict.
    let version = version.split("!!").next().unwrap_or_default().trim();
    if version.is_empty() || version.contains('$') {
        return false;
    }
    // `[1.2]` is exactly that version.
    if version.starts_with(['[', '(', ']']) {
        return version.contains(',');
    }
    let lower = version.to_ascii_lowercase();
    lower.ends_with('+') || lower == "latest" || lower == "release" || lower.starts_with("latest.") || lower.ends_with("-snapshot")
}

fn pom(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    // The elements that are open, each with the text of the elements in it.
    let mut open: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let skip = [("!--", "-->"), ("![CDATA[", "]]>")].into_iter().find(|(start, _)| rest.starts_with(start));
        let end = skip.map_or(">", |s| s.1);
        let Some(close) = rest.find(end) else { break };
        let tag = &rest[..close];
        rest = &rest[close + end.len()..];
        if skip.is_some() || tag.starts_with(['?', '!']) || tag.ends_with('/') {
            continue;
        }
        if tag.starts_with('/') {
            let Some((name, children)) = open.pop() else { continue };
            if !matches!(name, "dependency" | "plugin" | "extension" | "parent") {
                continue;
            }
            let child = |n: &str| children.iter().find(|c| c.0 == n).map(|c| c.1);
            let Some(version) = child("version").filter(|v| is_open(v)) else { continue };
            // A parent that is a snapshot is the project around this one.
            if name == "parent" && version.to_ascii_uppercase().ends_with("-SNAPSHOT") {
                continue;
            }
            let [group, artifact] = ["groupId", "artifactId"].map(|n| child(n).unwrap_or_default());
            found.push(Open::new(line_of(text, version), format!("{group}:{artifact}"), version));
            continue;
        }
        let name = tag.split_whitespace().next().unwrap_or_default();
        let content = rest.split('<').next().unwrap_or_default().trim();
        if !content.is_empty()
            && let Some(parent) = open.last_mut()
        {
            parent.1.push((name, content));
            if parent.0 == "properties" && name.to_ascii_lowercase().ends_with("version") && is_open(content) {
                found.push(Open::new(line_of(text, content), name, content));
            }
        }
        open.push((name, Vec::new()));
    }
    found
}

/// The strings on a line, each with what stands before it.
fn strings(line: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = line[at..].find(['"', '\'']).map(|i| at + i) {
        let Some(end) = line[start + 1..].find(line.as_bytes()[start] as char).map(|i| start + 1 + i) else { break };
        found.push((&line[..start], &line[start + 1..end]));
        at = end + 1;
    }
    found
}

/// Whether text is `group:artifact:version`, and then its parts.
fn coordinates(text: &str) -> Option<(&str, &str)> {
    let mut parts = text.splitn(3, ':');
    let (group, artifact, version) = (parts.next()?, parts.next()?, parts.next()?);
    let plain = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_${}".contains(&b));
    let version = version.split([':', '@']).next()?;
    (plain(group) && plain(artifact)).then(|| (&text[..group.len() + 1 + artifact.len()], version))
}

fn script(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    let mut comment = false;
    for (at, line) in text.lines().enumerate() {
        let line = line.trim();
        if comment || line.starts_with("/*") {
            comment = !line.contains("*/");
            continue;
        }
        if line.starts_with("//") {
            continue;
        }
        let all = strings(line);
        // What the name of a version given on its own is, from the plugin or the map it stands in.
        let subject = all
            .iter()
            .find(|(before, _)| {
                let before = before.trim_end().trim_end_matches(['(', ':', '=']).trim_end();
                ["id", "kotlin", "name"].iter().any(|k| before.ends_with(k))
            })
            .map(|s| s.1);
        for (before, value) in all {
            if let Some((name, version)) = coordinates(value) {
                if is_open(version) {
                    found.push(Open::new(at + 1, name, version));
                }
                continue;
            }
            let before = before.trim_end().trim_end_matches(['(', ':', '=']).trim_end();
            let rich = ["strictly", "require", "prefer"].iter().any(|k| before.ends_with(k));
            if (rich || (before.ends_with("version") && subject.is_some())) && is_open(value) {
                found.push(Open::new(at + 1, subject.unwrap_or("a version"), value));
            }
        }
    }
    found
}

fn catalog(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    for leaf in toml::leaves(text) {
        let Value::Text(value) = &leaf.value else { continue };
        let path: Vec<&str> = leaf.path.iter().map(String::as_str).collect();
        let (name, version) = match path[..] {
            ["versions", name] | ["versions", name, "strictly" | "require" | "prefer"] => (name, value.as_str()),
            // `"group:artifact:version"` and `"plugin:version"`.
            ["libraries", name] => (name, value.splitn(3, ':').nth(2).unwrap_or_default()),
            ["plugins", name] => (name, value.split_once(':').map_or("", |p| p.1)),
            ["libraries" | "plugins", name, "version"] | ["libraries" | "plugins", name, "version", "strictly" | "require" | "prefer"] => {
                (name, value.as_str())
            }
            _ => continue,
        };
        if is_open(version) {
            found.push(Open::new(leaf.line, name, version));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(path: &str, text: &str) -> Vec<(usize, String, String)> {
        unpinned(path, text).into_iter().map(|o| (o.line, o.name, o.spec)).collect()
    }

    fn open(line: usize, name: &str, spec: &str) -> (usize, String, String) {
        (line, name.to_owned(), spec.to_owned())
    }

    #[test]
    fn knows_what_is_open() {
        for v in ["1.+", "+", "latest.release", "LATEST", "RELEASE", "1.0-SNAPSHOT", "[1.0,2.0)", "(,1.0]", "]1,2[", "[1.0,)!!1.5"] {
            assert!(is_open(v), "{v}");
        }
        for v in ["1.2.3", "[1.2.3]", "31.0-jre", "2024.01.00", "1.0!!", "$v", "${x.version}", "", "1.0.0+build5"] {
            assert!(!is_open(v), "{v}");
        }
    }

    #[test]
    fn reads_a_pom() {
        let text = r#"<project>
  <version>1.0-SNAPSHOT</version>
  <parent><groupId>g</groupId><artifactId>p</artifactId><version>1.0-SNAPSHOT</version></parent>
  <properties>
    <lib.version>[1,2)</lib.version>
    <java.version>21</java.version>
  </properties>
  <dependencies>
    <dependency>
      <groupId>org.a</groupId><artifactId>a</artifactId>
      <version>LATEST</version>
      <exclusions><exclusion><groupId>x</groupId><artifactId>y</artifactId></exclusion></exclusions>
    </dependency>
    <dependency><groupId>org.b</groupId><artifactId>b</artifactId><version>${lib.version}</version></dependency>
    <!-- <dependency><version>RELEASE</version></dependency> -->
    <dependency><groupId>org.c</groupId><artifactId>c</artifactId></dependency>
  </dependencies>
  <build><plugins><plugin><artifactId>q</artifactId><version>2.0-SNAPSHOT</version></plugin></plugins></build>
</project>"#;
        assert_eq!(
            found("pom.xml", text),
            [open(5, "lib.version", "[1,2)"), open(11, "org.a:a", "LATEST"), open(18, ":q", "2.0-SNAPSHOT")]
        );
    }

    #[test]
    fn reads_scripts() {
        let text = r#"version = "1.0-SNAPSHOT"
plugins {
    id("org.x.plugin") version "1.+"
    kotlin("jvm") version "2.0.0"
}
dependencies {
    implementation("g:a:1.2.3")
    implementation 'g:b:1.+'
    api("g:c:[1.0, 2.0[")
    testImplementation(libs.junit)
    implementation(project(":core"))
    implementation(platform("g:bom:latest.release"))
    implementation group: 'g', name: 'd', version: '2.+'
    implementation("g:e:$eVersion")
    implementation("g:f") { version { strictly("[1,2)") } }
    // implementation("g:z:+")
}"#;
        assert_eq!(
            found("build.gradle.kts", text),
            [
                open(3, "org.x.plugin", "1.+"),
                open(8, "g:b", "1.+"),
                open(9, "g:c", "[1.0, 2.0["),
                open(12, "g:bom", "latest.release"),
                open(13, "d", "2.+"),
                open(15, "a version", "[1,2)"),
            ]
        );
    }

    #[test]
    fn reads_a_catalog() {
        let text = r#"[versions]
kotlin = "2.0.0"
okio = "3.+"
ktor = { strictly = "[2,3[", prefer = "2.3.1" }

[libraries]
a = "g:a:1.0-SNAPSHOT"
b = { module = "g:b", version.ref = "okio" }
c = { group = "g", name = "c", version = "latest.release" }

[plugins]
d = "org.d:+"
e = { id = "org.e", version = "1.0.0" }
"#;
        assert_eq!(
            found("gradle/libs.versions.toml", text),
            [
                open(3, "okio", "3.+"),
                open(4, "ktor", "[2,3["),
                open(7, "a", "1.0-SNAPSHOT"),
                open(9, "c", "latest.release"),
                open(12, "d", "+")
            ]
        );
    }
}
