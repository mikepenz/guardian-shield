//! The indexes that the settings files and lockfiles of pip, uv, Poetry, PDM and Pipenv name.

use crate::{Address, addresses};
use guardian_format::{list, pip, toml, unquote};
use serde_json::Value;

/// pip reads only one of its two current places, but which one depends on the folders that are there.
pub(super) const HOME: &[&str] =
    &[".config/pip/pip.conf", "Library/Application Support/pip/pip.conf", ".pip/pip.conf", ".config/uv/uv.toml"];

/// The settings of uv that name an index. In `pyproject.toml` they are below `tool.uv`.
const UV: [&str; 5] = ["index[].url", "index-url", "extra-index-url", "pip.index-url", "pip.extra-index-url"];

pub(super) fn is_settings(file: &str) -> bool {
    matches!(file, "pip.conf" | "pip.ini" | "pyproject.toml" | "uv.toml" | "Pipfile") || is_requirements(file)
}

fn is_requirements(file: &str) -> bool {
    file.starts_with("requirements") && file.ends_with(".txt")
}

pub(super) fn repositories(file: &str, body: &[u8]) -> Vec<Address> {
    let text = std::str::from_utf8(body).unwrap_or_default().trim_start_matches('\u{feff}');
    match file {
        "pip.conf" | "pip.ini" => {
            let named = pip(text).filter(|(n, _)| n.ends_with(".index-url") || n.ends_with(".extra-index-url"));
            addresses(named.flat_map(|(_, v)| v.split_whitespace().map(str::to_owned).collect::<Vec<_>>()))
        }
        "pyproject.toml" => tables(text, |name| {
            matches!(name, "tool.poetry.source[].url" | "tool.pdm.source[].url")
                || name.strip_prefix("tool.uv.").is_some_and(|n| UV.contains(&n))
        }),
        "uv.toml" => tables(text, |name| UV.contains(&name)),
        "Pipfile" => tables(text, |name| name == "source[].url"),
        "Pipfile.lock" => pipfile_lock(body),
        "uv.lock" => addresses(text.lines().filter_map(|l| l.strip_prefix("source = { registry = \"")?.split('"').next())),
        "poetry.lock" => addresses(poetry_lock(text)),
        _ if is_requirements(file) => addresses(requirements(text)),
        _ => Vec::new(),
    }
}

fn tables(text: &str, wanted: impl Fn(&str) -> bool) -> Vec<Address> {
    let all = toml(text);
    addresses(all.0.iter().filter(|(name, _)| wanted(name)).flat_map(|(_, value)| list(value)))
}

fn pipfile_lock(body: &[u8]) -> Vec<Address> {
    let doc: Value = serde_json::from_slice(body).unwrap_or_default();
    let sources = doc["_meta"]["sources"].as_array();
    addresses(sources.into_iter().flatten().filter_map(|s| s["url"].as_str()))
}

/// The `url` of each `[package.source]` of an index. `legacy` is Poetry's word for one.
fn poetry_lock(text: &str) -> Vec<&str> {
    let (mut found, mut inside, mut index, mut url) = (Vec::new(), false, false, None);
    // The extra table at the end closes the last one.
    for line in text.lines().chain(["["]) {
        if line.starts_with('[') {
            found.extend(url.take().filter(|_| index));
            (inside, index) = (line.trim_end() == "[package.source]", false);
        } else if let Some((key, value)) = line.split_once(" = ").filter(|_| inside) {
            match key {
                "type" => index = unquote(value) == "legacy",
                "url" => url = Some(unquote(value)),
                _ => {}
            }
        }
    }
    found
}

/// The options that name an index, such as `--index-url=…` and `-i …`.
fn requirements(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|line| {
        let value = ["--index-url", "--extra-index-url", "-i"].iter().find_map(|o| line.trim().strip_prefix(o))?;
        value.trim_start_matches([' ', '\t', '=']).split_whitespace().next().map(unquote)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &str, body: &str) -> Vec<String> {
        repositories(file, body.as_bytes()).iter().map(Address::to_string).collect()
    }

    #[test]
    fn settings_and_lockfiles() {
        for (file, body, expected) in [
            (
                "pip.conf",
                "[global]\n# index-url = https://no.test\nindex-url = https://a.test/simple\nextra_index_url =\n    https://b.test/simple\n    http://c.test:8080/simple\ntrusted-host = no.test\nfind-links = https://no.test\n[install]\nindex-url: https://d.test\n",
                &["http://c.test:8080/simple/", "https://a.test/simple/", "https://b.test/simple/", "https://d.test/"][..],
            ),
            ("pip.ini", "\u{feff}[global]\r\nindex-url=https://a.test\r\n", &["https://a.test/"]),
            (
                "requirements-dev.txt",
                "-i https://a.test/simple # main\n--extra-index-url=https://b.test\n  --index-url \"https://c.test\"\n-ihttps://d.test\n--find-links https://no.test\n-r https://no.test/r.txt\n# -i https://no.test\npkg @ https://no.test/pkg-1.0.tar.gz\n-i https://${HOST}/simple\n",
                &["https://a.test/simple/", "https://b.test/", "https://c.test/", "https://d.test/"],
            ),
            (
                "pyproject.toml",
                "[project]\nurls = { index-url = \"https://no.test\" }\n[[tool.uv.index]]\nname = \"a\"\nurl = \"https://a.test/simple\"\npublish-url = \"https://no.test\"\n[tool.uv]\nindex-url = \"https://b.test\"\nextra-index-url = [\n  \"https://c.test\", # one\n  'https://d.test',\n]\n[tool.uv.pip]\nindex-url = \"https://e.test\"\n[[tool.poetry.source]]\nname = \"f\"\nurl = \"https://f.test\"\n[[tool.pdm.source]]\nurl = \"https://g.test\"\n[tool.poetry.repositories]\nurl = \"https://no.test\"\n",
                &[
                    "https://a.test/simple/",
                    "https://b.test/",
                    "https://c.test/",
                    "https://d.test/",
                    "https://e.test/",
                    "https://f.test/",
                    "https://g.test/",
                ],
            ),
            (
                "uv.toml",
                "extra-index-url = [\"https://a.test\"]\npublish-url = \"https://no.test\"\n[[index]]\nurl = \"https://b.test\"\n[[index]]\nurl = \"./wheels\"\n[pip]\nindex-url = \"https://c.test\"\n",
                &["https://a.test/", "https://b.test/", "https://c.test/"],
            ),
            (
                "Pipfile",
                "[[source]]\nurl = \"https://pypi.org/simple\"\nverify_ssl = true\n[[source]]\nurl = \"https://${USER}:${PASSWORD}@a.test/simple\"\n[packages]\nurl = \"https://no.test\"\n",
                &["https://a.test/simple/", "https://pypi.org/simple/"],
            ),
            (
                "Pipfile.lock",
                r#"{"_meta":{"sources":[{"name":"a","url":"https://a.test/simple"}]},"default":{"x":{"file":"https://no.test/x.tar.gz"}}}"#,
                &["https://a.test/simple/"],
            ),
            (
                "uv.lock",
                "[[package]]\nsource = { registry = \"https://a.test/simple\" }\nwheels = [\n    { url = \"https://no.test/x.whl\" },\n]\n[[package]]\nsource = { git = \"https://no.test/x.git\" }\n[[package]]\nsource = { registry = \"../wheels\" }\n",
                &["https://a.test/simple/"],
            ),
            (
                "poetry.lock",
                "[[package]]\nname = \"x\"\n[package.source]\ntype = \"legacy\"\nurl = \"https://a.test/simple\"\n[[package]]\n[package.source]\ntype = \"git\"\nurl = \"https://no.test/x.git\"\n[[package]]\n[package.source]\nurl = \"https://b.test\"\ntype = \"legacy\"\n",
                &["https://a.test/simple/", "https://b.test/"],
            ),
            ("pdm.lock", "[[package]]\nurl = \"https://no.test/x.tar.gz\"\n", &[]),
        ] {
            assert_eq!(found(file, body), expected, "{file} {body}");
        }
    }

    #[test]
    fn names_of_settings_files() {
        for name in ["pip.conf", "pip.ini", "pyproject.toml", "uv.toml", "Pipfile", "requirements.txt", "requirements_test.txt"] {
            assert!(is_settings(name), "{name}");
        }
        for name in ["setup.py", "constraints.txt", "requirements.in", "dev-requirements.md"] {
            assert!(!is_settings(name), "{name}");
        }
    }
}
