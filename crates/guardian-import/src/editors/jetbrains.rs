//! IntelliJ IDEA, Android Studio and the other IDEs of that family.
//!
//! Each version of an IDE keeps the plugins that a person installed in a folder of its own. A plugin is one jar, or a
//! folder with jars in `lib`, and one of them has `META-INF/plugin.xml`. What is built into an IDE is not read.

use super::{Editor, Extension, Folder, LINK, MOST, Origin, Places, Skipped, changed, named, readable};
use crate::entries;
use guardian_registry::by_id;
use std::{
    fs::{self, File},
    io::{BufReader, Read, Seek},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

const ECOSYSTEM: &str = "jetbrains";
const DESCRIPTOR: &str = "META-INF/plugin.xml";
const MAX_JAR: u64 = 256 << 20;
const MAX_ENTRIES: usize = 100_000;
const MAX_DESCRIPTOR: u64 = 4 << 20;
/// Jars of one plugin that are opened while looking for its descriptor.
const MAX_JARS: usize = 300;

struct Ide {
    name: String,
    plugins: PathBuf,
}

/// Whether a folder belongs to one version of an IDE, such as `IntelliJIdea2026.3`.
fn versioned(name: &str) -> bool {
    let number = name.trim_start_matches(|c: char| !c.is_ascii_digit());
    name.len() > number.len()
        && number.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        && number.split('.').count() > 1
}

pub(super) fn folders(places: &Places) -> Vec<Box<dyn Folder>> {
    let support = places.home.join("Library/Application Support");
    // Google keeps other programs beside Android Studio, so only its folders with this start are looked at.
    let mut found = Vec::new();
    for (maker, start) in [("JetBrains", ""), ("Google", "AndroidStudio")] {
        let mut names: Vec<String> = entries(&support.join(maker))
            .into_iter()
            .filter(|(_, kind)| kind.is_dir())
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| versioned(name) && name.starts_with(start))
            .collect();
        names.sort();
        for name in names {
            let plugins = support.join(maker).join(&name).join("plugins");
            if readable(&plugins) != Ok(false) {
                found.push(Box::new(Ide { name, plugins }) as Box<dyn Folder>);
            }
        }
    }
    found
}

/// The jars of a plugin in the order to open them: those named like the plugin first, as its descriptor is usually there.
fn jars(plugin: &Path, name: &str) -> Vec<PathBuf> {
    let lib = plugin.join("lib");
    // A link would lead out of the folder.
    if !fs::symlink_metadata(&lib).is_ok_and(|m| m.is_dir()) {
        return Vec::new();
    }
    let plain = |name: &str| name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let like = plain(name);
    let mut all: Vec<(bool, String)> = entries(&lib)
        .into_iter()
        .filter(|(_, kind)| kind.is_file())
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(|name| name.ends_with(".jar"))
        .map(|jar| (!plain(&jar).starts_with(&like), jar))
        .collect();
    all.sort();
    all.into_iter().take(MAX_JARS).map(|(_, jar)| lib.join(jar)).collect()
}

/// The descriptor in a jar, if it has one.
fn descriptor(jar: &Path) -> Option<String> {
    fs::symlink_metadata(jar).ok().filter(|m| m.is_file() && m.len() <= MAX_JAR)?;
    within(BufReader::new(File::open(jar).ok()?))
}

fn within(jar: impl Read + Seek) -> Option<String> {
    let mut zip = zip::ZipArchive::new(jar).ok()?;
    if zip.len() > MAX_ENTRIES {
        return None;
    }
    let entry = zip.by_name(DESCRIPTOR).ok()?;
    let mut text = String::new();
    // The size that the jar names is not taken on trust.
    entry.take(MAX_DESCRIPTOR + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MAX_DESCRIPTOR).then_some(text)
}

/// The ID and version that a descriptor gives. Without an ID, the name stands for it, as in the IDE itself.
fn plugin(xml: &str) -> Option<(String, String)> {
    let [id, version, name] = children(xml, "idea-plugin", ["id", "version", "name"])?;
    let id = id.filter(|id| !id.is_empty()).or(name)?;
    let version = version?;
    (named(&id) && by_id(ECOSYSTEM)?.is_version(&version)).then_some((id, version))
}

/// The text of the first elements of these names that are directly in the root. What lies deeper, in comments or in
/// `CDATA` is not mistaken for one of them.
fn children<const N: usize>(xml: &str, root: &str, names: [&str; N]) -> Option<[Option<String>; N]> {
    let mut found: [Option<String>; N] = std::array::from_fn(|_| None);
    let (mut depth, mut capture, mut rooted, mut rest) = (0usize, None::<(usize, String)>, false, xml);
    while let Some(at) = rest.find('<') {
        let (text, tag) = rest.split_at(at);
        if depth == 2
            && let Some((_, into)) = &mut capture
        {
            decode(text, into);
        }
        // What is not an element ends with its own mark.
        let skip = |open: &str, close: &str| tag.strip_prefix(open).map(|t| t.split_once(close));
        if let Some(comment) = skip("<!--", "-->") {
            rest = comment?.1;
        } else if let Some(data) = skip("<![CDATA[", "]]>") {
            let (data, after) = data?;
            if depth == 2
                && let Some((_, into)) = &mut capture
            {
                into.push_str(data);
            }
            rest = after;
        } else if let Some(instruction) = skip("<?", "?>") {
            rest = instruction?.1;
        } else if let Some(declaration) = skip("<!", ">") {
            rest = declaration?.1;
        } else if let Some(closing) = skip("</", ">") {
            rest = closing?.1;
            depth = depth.checked_sub(1)?;
            if depth == 1
                && let Some((i, text)) = capture.take()
            {
                found[i] = Some(text.trim().to_owned());
            }
            if depth == 0 {
                break;
            }
        } else {
            let end = closing_bracket(tag)?;
            let element = &tag[1..end];
            rest = &tag[end + 1..];
            let alone = element.ends_with('/');
            let name = element.split(|c: char| c.is_whitespace() || c == '/').next()?;
            match depth {
                0 if name == root && !rooted => rooted = true,
                0 => return None,
                1 if !alone => capture = names.iter().position(|n| *n == name).filter(|&i| found[i].is_none()).map(|i| (i, String::new())),
                _ => {}
            }
            depth += usize::from(!alone);
        }
    }
    rooted.then_some(found)
}

/// Where the tag that `tag` starts with ends. A `>` in a quoted value does not end it.
fn closing_bracket(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in tag.bytes().enumerate() {
        match (quote, b) {
            (None, b'>') => return Some(i),
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            _ => {}
        }
    }
    None
}

/// Text with the five entities that XML itself has, and characters given by number.
fn decode(text: &str, into: &mut String) {
    let mut parts = text.split('&');
    into.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let known = part.split_once(';').and_then(|(name, rest)| {
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?)?
                }
            };
            Some((c, rest))
        });
        match known {
            Some((c, rest)) => {
                into.push(c);
                into.push_str(rest);
            }
            None => {
                into.push('&');
                into.push_str(part);
            }
        }
    }
}

/// What reads the files of these IDEs, for the fuzzer.
pub(super) fn fuzz(body: &[u8]) {
    within(std::io::Cursor::new(body));
    plugin(&String::from_utf8_lossy(body));
}

impl Folder for Ide {
    fn watched(&self) -> Vec<PathBuf> {
        vec![self.plugins.clone()]
    }

    fn read(&self, stop: &AtomicBool) -> Editor {
        let mut editor = Editor {
            name: self.name.clone(),
            folder: self.plugins.clone(),
            ecosystems: vec![ECOSYSTEM],
            extensions: Vec::new(),
            skipped: Vec::new(),
            read: true,
        };
        if let Err(why) = readable(&self.plugins) {
            editor.skipped.push(Skipped { path: self.plugins.clone(), why });
            editor.read = false;
            return editor;
        }
        for (count, (name, kind)) in entries(&self.plugins).into_iter().enumerate() {
            let path = self.plugins.join(&name);
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            if stop.load(Relaxed) || count >= MOST {
                editor.skipped.push(Skipped { path: self.plugins.clone(), why: "not all of it was looked at" });
                editor.read = false;
                break;
            }
            if kind.is_symlink() {
                editor.skipped.push(Skipped { path, why: LINK });
                continue;
            }
            let jars = if kind.is_dir() {
                jars(&path, &name)
            } else if name.ends_with(".jar") {
                vec![path.clone()]
            } else {
                continue;
            };
            let Some((id, version)) = jars.iter().find_map(|jar| descriptor(jar)).and_then(|xml| plugin(&xml)) else {
                editor.skipped.push(Skipped { path, why: "no plugin.xml that names it and its version" });
                continue;
            };
            editor.extensions.push(Extension {
                id,
                version,
                ecosystems: vec![ECOSYSTEM],
                // The IDE keeps no note of where a plugin came from.
                origin: Origin::Unknown,
                installed: changed(&path),
                path,
            });
        }
        editor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_descriptor_says_about_itself() {
        let xml = r#"<?xml version="1.0"?><!-- <id>no</id> --><!DOCTYPE x>
            <idea-plugin url="a>b" x='<id>'>
              <vendor><id>not-this</id></vendor>
              <description><![CDATA[<version>9</version></idea-plugin>]]></description>
              <depends optional="true"/>
              <id> org.example.Plugin </id>
              <version>1.0 &amp; &#49;&#x41; &nope;</version>
              <name>Example</name>
              <id>second</id>
            </idea-plugin>"#;
        assert_eq!(plugin(xml), Some(("org.example.Plugin".into(), "1.0 & 1A &nope;".into())));
        let named = "<idea-plugin><name><![CDATA[My Plugin]]></name><version>2</version></idea-plugin>";
        assert_eq!(plugin(named), Some(("My Plugin".into(), "2".into())), "the name stands for a missing ID");
        for other in [
            "",
            "<other><id>a</id><version>1</version></other>",
            "<idea-plugin><id>a</id></idea-plugin>",
            "<idea-plugin><version>1</version></idea-plugin>",
            "<idea-plugin><id>a\nb</id><version>1</version></idea-plugin>",
            "<idea-plugin><!-- <id>a</id><version>1</version>",
            "</idea-plugin>",
        ] {
            assert_eq!(plugin(other), None, "{other}");
        }
    }

    #[test]
    fn knows_the_folders_of_ide_versions() {
        for yes in ["IntelliJIdea2026.3", "PyCharm2025.1", "AndroidStudio2025.1.1", "AndroidStudioPreview2025.2"] {
            assert!(versioned(yes), "{yes}");
        }
        for no in ["Toolbox", "consentOptions", "IntelliJIdea2026.3-backup", "2026.3", "Rider2026", "acp-agents"] {
            assert!(!versioned(no), "{no}");
        }
    }
}
