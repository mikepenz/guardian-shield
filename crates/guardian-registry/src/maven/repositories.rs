//! The repositories that builds of Gradle and Maven get packages from. Targets that are only published to do not count.
//!
//! A Gradle script is a program, so only the usual ways to write a repository are read. An address that is put
//! together from variables is left out.

use crate::{Address, addresses};
use guardian_format::{elements, script, xml};

pub(super) const HOME: &[&str] = &[".m2/settings.xml", ".gradle/init.gradle", ".gradle/init.gradle.kts", ".gradle/init.d"];
/// The settings of Maven that a project brings along.
pub(super) const HIDDEN: &[&str] = &[".mvn/settings.xml"];

fn is_script(file: &str) -> bool {
    file.ends_with(".gradle") || file.ends_with(".gradle.kts")
}

pub(super) fn is_settings(file: &str) -> bool {
    is_script(file) || file == "pom.xml" || file == "settings.xml"
}

pub(super) fn repositories(file: &str, body: &[u8]) -> Vec<Address> {
    let text = std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    match file {
        "pom.xml" | "settings.xml" => maven(text),
        _ if is_script(file) => addresses(gradle(&script(text))),
        _ => Vec::new(),
    }
}

/// `pom.xml` and `settings.xml`. What `distributionManagement` publishes to is not in one of these lists.
fn maven(text: &str) -> Vec<Address> {
    let text = xml(text);
    let lists = [("repositories", "repository"), ("pluginRepositories", "pluginRepository"), ("mirrors", "mirror")];
    let entries = lists.into_iter().flat_map(|(list, entry)| elements(&text, list).flat_map(move |l| elements(l, entry)));
    // A blocked mirror is there to stop downloads.
    let used = entries.filter(|e| elements(e, "blocked").next() != Some("true"));
    addresses(used.filter_map(|e| elements(e, "url").next()))
}

#[derive(Clone, Copy, PartialEq)]
enum Token<'a> {
    Word(&'a str),
    Text(&'a str),
    Sign(char),
}

/// The parts of a script without comments.
fn tokens(code: &str) -> Vec<Token<'_>> {
    let mut all = Vec::new();
    let mut chars = code.char_indices().peekable();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while let Some((at, c)) = chars.next() {
        if c == '"' || c == '\'' {
            let mut escaped = false;
            // A text that is not closed ends with its line.
            let end = chars.find(|&(_, d)| {
                let closes = d == '\n' || d == c && !escaped;
                escaped = !escaped && d == '\\';
                closes
            });
            all.push(Token::Text(&code[at + 1..end.map_or(code.len(), |(i, _)| i)]));
        } else if word(c) {
            let mut end = at + c.len_utf8();
            while let Some((i, d)) = chars.next_if(|(_, d)| word(*d)) {
                end = i + d.len_utf8();
            }
            all.push(Token::Word(&code[at..end]));
        } else if c == '\n' && all.last() != Some(&Token::Sign('\n')) || !c.is_whitespace() {
            // Empty lines count once, so looking past a line end is one step.
            all.push(Token::Sign(c));
        }
    }
    all
}

/// No statement that names a repository is longer. Looking no further keeps the time in step with the size.
const STATEMENT: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Block {
    Maven,
    Publishing,
    Other,
}

fn publishes(tokens: &[Token]) -> bool {
    tokens.iter().any(|t| {
        matches!(t, Token::Word(w) if w.starts_with("publish") || w.contains("Publish") || matches!(*w, "publications" | "uploadArchives" | "pom"))
    })
}

/// What the block is that the statement before a `{` opens.
fn block(head: &[Token]) -> Block {
    if publishes(head) {
        return Block::Publishing;
    }
    let mut depth = 0usize;
    // The last word outside of parentheses is what is called.
    let called = head.iter().rev().find_map(|t| match t {
        Token::Sign(')') => {
            depth += 1;
            None
        }
        Token::Sign('(') => {
            depth = depth.saturating_sub(1);
            None
        }
        Token::Word(w) if depth == 0 => Some(*w),
        _ => None,
    });
    if called == Some("maven") { Block::Maven } else { Block::Other }
}

/// The texts of the statement or of the parentheses at the start, without those that something is added to.
fn texts<'a>(tokens: &[Token<'a>]) -> impl Iterator<Item = &'a str> {
    let tokens = &tokens[..tokens.len().min(STATEMENT)];
    let mut depth = 0usize;
    let end = tokens.iter().position(|t| match t {
        Token::Sign('(') => {
            depth += 1;
            false
        }
        Token::Sign(')') if depth > 0 => {
            depth -= 1;
            false
        }
        Token::Sign(')' | '{' | '}') => true,
        Token::Sign('\n' | ';') => depth == 0,
        _ => false,
    });
    let part = &tokens[..end.unwrap_or(tokens.len())];
    part.iter().enumerate().filter_map(move |(i, t)| {
        let added = |at: Option<usize>| at.and_then(|at| part.get(at)) == Some(&Token::Sign('+'));
        match t {
            Token::Text(text) if !added(i.checked_sub(1)) && !added(Some(i + 1)) => Some(*text),
            _ => None,
        }
    })
}

/// The addresses of the `maven` blocks and calls of a script.
fn gradle(code: &str) -> Vec<&str> {
    let tokens = tokens(code);
    let (mut found, mut open, mut head, mut parens) = (Vec::new(), Vec::new(), 0, 0usize);
    for (i, token) in tokens.iter().enumerate() {
        // What a block is in counts for all in it.
        let inside = open.last().copied().unwrap_or(Block::Other);
        let publishing = || inside == Block::Publishing || publishes(&tokens[head.max(i.saturating_sub(STATEMENT))..i]);
        match token {
            Token::Sign('{') => {
                let new = block(&tokens[head..i]);
                open.push(if inside == Block::Other || new == Block::Publishing { new } else { inside });
                (head, parens) = (i + 1, 0);
            }
            Token::Sign('}') => {
                open.pop();
                (head, parens) = (i + 1, 0);
            }
            Token::Sign('(') => parens += 1,
            Token::Sign(')') => parens = parens.saturating_sub(1),
            Token::Sign(';') => head = i + 1,
            // The brace of a block can be on the next line.
            Token::Sign('\n') if parens == 0 && tokens.get(i + 1) != Some(&Token::Sign('{')) => head = i + 1,
            Token::Word("maven") if tokens.get(i + 1) == Some(&Token::Sign('(')) && !publishing() => {
                found.extend(texts(&tokens[i + 1..]));
            }
            Token::Word("url" | "setUrl") if inside == Block::Maven && !publishing() => {
                found.extend(texts(&tokens[i + 1..]));
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        repositories(file, body.as_bytes()).iter().map(Address::to_string).collect()
    }

    #[test]
    fn ways_to_write_a_repository() {
        for (script, expected) in [
            ("maven { url = uri(\"https://a.test/m2\") }", &["https://a.test/m2/"][..]),
            ("maven { url \"https://a.test\" }", &["https://a.test/"]),
            ("maven { url 'https://a.test' }", &["https://a.test/"]),
            ("maven { url = 'https://a.test'; allowInsecureProtocol = true }", &["https://a.test/"]),
            ("maven(\"https://a.test\")", &["https://a.test/"]),
            ("maven(url = \"https://a.test\")\nmaven(url = uri('https://b.test'))", &["https://a.test/", "https://b.test/"]),
            ("maven(\n  url = \"https://a.test\"\n)\n{\n  name = \"a\"\n}", &["https://a.test/"]),
            ("maven\n{\n  setUrl(\"https://a.test\")\n}", &["https://a.test/"]),
            ("repositories.maven { url.set(uri(\"https://a.test\")) }", &["https://a.test/"]),
            ("maven { url = java.net.URI.create(\"https://a.test\") }", &["https://a.test/"]),
            ("maven { url = uri(System.getenv(\"REPO\") ?: \"https://a.test\") }", &["https://a.test/"]),
            (
                "maven {\n  credentials {\n    username = \"u\"\n    password = \"}\"\n  }\n  url = uri(\"https://a.test\")\n  content { includeGroup(\"a\") }\n}",
                &["https://a.test/"],
            ),
            ("exclusiveContent { forRepository { maven { url 'https://a.test' } }\n filter { includeGroup 'a' } }", &["https://a.test/"]),
            (
                "// maven { url 'https://no.test' }\n/* maven(\"https://no.test\") */\nmaven { url 'https://a.test' } // {\nmaven { url 'https://b.test' }",
                &["https://a.test/", "https://b.test/"],
            ),
            (
                "maven { url \"https://$host/m2\" }\nmaven { url \"https://a.test/${path}\" }\nmaven { url = uri(repo) }\nmaven { url \"https://no.test/\" + path }",
                &[],
            ),
            ("maven { url = uri(layout.buildDirectory.dir(\"repo\")) }\nmaven { url \"file:///x\" }\nmavenCentral()\ngoogle()", &[]),
            ("ivy { url 'https://no.test' }\nlicense { url = 'https://no.test' }\napply from: 'https://no.test/a.gradle'", &[]),
        ] {
            assert_eq!(found("build.gradle", &format!("repositories {{\n{script}\n}}")), expected, "{script}");
        }
    }

    #[test]
    fn a_whole_script_without_what_it_publishes_to() {
        let script = r#"
pluginManagement {
    repositories {
        gradlePluginPortal()
        maven("https://a.test/plugins") { name = "a" }
    }
}
publishing {
    publications { create<MavenPublication>("maven") { pom { url.set("https://no.test") } } }
    repositories {
        maven { url = uri("https://no.test/releases") }
        maven("https://no.test/snapshots")
    }
}
publishing.repositories.maven { url = uri("https://no.test") }
publishing.repositories.maven(url = "https://no.test")
configure<PublishingExtension> { repositories { maven { setUrl("https://no.test") } } }
uploadArchives { repositories { maven { url 'https://no.test' } } }
afterEvaluate { publications { maven(MavenPublication) { pom { url = 'https://no.test' } } } }
dependencyResolutionManagement {
    repositories { maven { url = uri("https://b.test/m2") } }
}
"#;
        assert_eq!(found("settings.gradle.kts", script), ["https://a.test/plugins/", "https://b.test/m2/"]);
    }

    #[test]
    fn files_of_maven() {
        let pom = "<project xmlns=\"http://maven.apache.org/POM/4.0.0\"><url>https://no.test</url>
            <repositories><repository><id>a</id><releases><enabled>true</enabled></releases><url>
                https://a.test/maven2 </url></repository></repositories>
            <pluginRepositories><pluginRepository><url>https://b.test</url></pluginRepository></pluginRepositories>
            <profiles><profile><repositories><repository><url>http://c.test</url></repository></repositories></profile></profiles>
            <!-- <repositories><repository><url>https://no.test</url></repository></repositories> -->
            <distributionManagement><repository><url>https://no.test/releases</url></repository>
                <snapshotRepository><url>https://no.test/snapshots</url></snapshotRepository></distributionManagement>
            <repositories><repository><url>${repo}</url></repository></repositories></project>";
        assert_eq!(found("pom.xml", pom), ["http://c.test/", "https://a.test/maven2/", "https://b.test/"]);
        let settings = "<settings><servers><server><password>x</password></server></servers>
            <mirrors><mirror><mirrorOf>*</mirrorOf><url>https://a.test</url></mirror>
                <mirror><url>http://0.0.0.0/</url><blocked>true</blocked></mirror></mirrors>
            <profiles><profile><repositories><repository><url>https://b.test</url></repository></repositories></profile></profiles></settings>";
        assert_eq!(found("settings.xml", settings), ["https://a.test/", "https://b.test/"]);
    }
}
