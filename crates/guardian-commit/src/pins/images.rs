//! Container images: the ones a Dockerfile builds on, the ones Compose runs, and the ones a workflow runs in or next
//! to. Only a digest pins one, since a tag can be moved to another image.
//!
//! A reference that writes a name or a tag needs a digest. One that is nothing but variables, or takes its digest from
//! one, says nothing that can be judged here.

use super::{Rule, actions::is_workflow};
use guardian_registry::{
    Open,
    yaml::{self, Line},
};
use std::collections::{HashMap, HashSet};

pub struct Images;

impl Rule for Images {
    fn kind(&self) -> &'static str {
        "unpinned image"
    }
    fn reads(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or_default();
        is_dockerfile(name) || is_compose(name) || is_workflow(path)
    }
    fn open(&self, path: &str, text: &str) -> Vec<Open> {
        let name = path.rsplit('/').next().unwrap_or_default();
        if is_dockerfile(name) {
            dockerfile(text)
        } else if is_compose(name) {
            compose(text)
        } else {
            workflow(text)
        }
    }
}

pub fn is_dockerfile(name: &str) -> bool {
    matches!(name, "Dockerfile" | "Containerfile")
        || name.starts_with("Dockerfile.")
        || name.starts_with("Containerfile.")
        || [".dockerfile", ".Dockerfile", ".containerfile", ".Containerfile"].iter().any(|e| name.ends_with(e))
}

fn is_compose(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(stem) = name.strip_suffix(".yml").or_else(|| name.strip_suffix(".yaml")) else { return false };
    stem == "compose" || stem.ends_with(".compose") || ["compose.", "compose-", "docker-compose"].iter().any(|s| stem.starts_with(s))
}

/// Whether an image is named by what is in it.
pub fn has_digest(image: &str) -> bool {
    image.rsplit_once('@').is_some_and(|(_, digest)| {
        let hex = |d: &str, len| d.len() == len && d.bytes().all(|b| b.is_ascii_hexdigit());
        digest.strip_prefix("sha256:").is_some_and(|d| hex(d, 64)) || digest.strip_prefix("sha512:").is_some_and(|d| hex(d, 128))
    })
}

/// Stands for a variable that nothing in the file says anything about.
const UNKNOWN: char = '\u{1}';

/// Puts in what the file says variables are: `$A`, `${A}`, `${A:-otherwise}` and `${{ … }}` of workflows.
fn expand(text: &str, vars: &HashMap<String, String>, depth: usize) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(expression) = rest.strip_prefix("{{") {
            out.push(UNKNOWN);
            rest = expression.split_once("}}").map_or("", |e| e.1);
        } else if let Some(braced) = rest.strip_prefix('{') {
            // Up to its own bracket, since what stands in otherwise may be a variable too.
            let mut open = 1;
            let end = braced.find(|c| {
                open += i32::from(c == '{') - i32::from(c == '}');
                open == 0
            });
            let inner = &braced[..end.unwrap_or(braced.len())];
            rest = end.map_or("", |e| &braced[e + 1..]);
            let name = &inner[..inner.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(inner.len())];
            let other = &inner[name.len()..];
            match (vars.get(name), other.strip_prefix(":-").or_else(|| other.strip_prefix('-'))) {
                (Some(value), _) => out.push_str(value),
                (None, Some(otherwise)) if depth < 4 => out.push_str(&expand(otherwise, vars, depth + 1)),
                _ => out.push(UNKNOWN),
            }
        } else {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
            if end == 0 {
                out.push('$');
                continue;
            }
            match vars.get(&rest[..end]) {
                Some(value) => out.push_str(value),
                None => out.push(UNKNOWN),
            }
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

/// What is open about one written reference, whose variables are filled in already.
fn open(line: usize, image: &str) -> Option<Open> {
    let digest_elsewhere = image.rsplit_once('@').is_some_and(|(_, digest)| digest.contains(UNKNOWN));
    // Without the variables, something has to be left that names an image.
    let written = image.chars().any(|c| c.is_ascii_alphanumeric());
    if !written || digest_elsewhere || has_digest(image) || image == "scratch" {
        return None;
    }
    let shown = image.replace(UNKNOWN, "$…");
    let (name, tag) = match shown.split_once('@') {
        Some((name, digest)) => (name, format!("@{digest}")),
        None => match shown.rsplit_once(':') {
            // A colon before the last `/` is that of a port.
            Some((name, tag)) if !tag.contains('/') => (name, tag.to_owned()),
            _ => (shown.as_str(), "without a tag".to_owned()),
        },
    };
    Some(Open::new(line, name, tag))
}

/// Instructions with their first line, joined where `\` continues them.
fn instructions(text: &str) -> Vec<(usize, String)> {
    let mut all: Vec<(usize, String)> = Vec::new();
    let mut going_on = false;
    // The words that end the here-documents of the instruction before, whose lines are not instructions.
    let mut until: Vec<String> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(end) = until.first() {
            if line == end {
                until.remove(0);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (part, more) = line.strip_suffix('\\').map_or((line, false), |p| (p, true));
        match all.last_mut().filter(|_| going_on) {
            Some((_, whole)) => {
                whole.push(' ');
                whole.push_str(part);
            }
            None => all.push((at + 1, part.to_owned())),
        }
        going_on = more;
        if !going_on && let Some((_, whole)) = all.last() {
            let word = whole.split_whitespace().next().unwrap_or_default();
            if ["RUN", "COPY", "ADD"].iter().any(|w| word.eq_ignore_ascii_case(w)) {
                until = here_documents(whole);
            }
        }
    }
    all
}

/// The words after `<<` that end a here-document.
fn here_documents(instruction: &str) -> Vec<String> {
    instruction
        .split("<<")
        .skip(1)
        .filter_map(|after| {
            let after = after.strip_prefix('-').unwrap_or(after);
            let word = after.trim_start_matches(['"', '\'']);
            let word = &word[..word.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(word.len())];
            // `1<<20` is arithmetic.
            word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_').then(|| word.to_owned())
        })
        .collect()
}

fn dockerfile(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    // Only what `ARG` says before the first stage counts for `FROM`.
    let mut args: HashMap<String, String> = HashMap::new();
    let mut stages: HashSet<String> = HashSet::new();
    let mut staged = false;
    for (line, instruction) in instructions(text) {
        let mut words = instruction.split_whitespace();
        let Some(word) = words.next() else { continue };
        let images: Vec<&str> = match word.to_ascii_uppercase().as_str() {
            "ARG" if !staged => {
                for word in words {
                    if let Some((name, value)) = word.split_once('=') {
                        let value = expand(value.trim_matches(['"', '\'']), &args, 0);
                        args.insert(name.to_owned(), value);
                    }
                }
                continue;
            }
            "FROM" => {
                staged = true;
                let mut words = words.filter(|w| !w.starts_with("--"));
                let Some(image) = words.next() else { continue };
                let image = expand(image, &args, 0);
                if !stages.contains(&image.to_ascii_lowercase()) {
                    found.extend(open(line, &image));
                }
                if let (Some(word), Some(stage)) = (words.next(), words.next())
                    && word.eq_ignore_ascii_case("as")
                {
                    stages.insert(stage.to_ascii_lowercase());
                }
                continue;
            }
            "COPY" => words.filter_map(|w| w.strip_prefix("--from=")).collect(),
            "RUN" => words
                .take_while(|w| w.starts_with("--"))
                .filter_map(|w| w.strip_prefix("--mount="))
                .filter_map(|m| m.split(',').find_map(|p| p.strip_prefix("from=")))
                .collect(),
            _ => continue,
        };
        for image in images {
            let image = expand(image.trim_matches(['"', '\'']), &args, 0);
            // A number is the stage at that place.
            if !stages.contains(&image.to_ascii_lowercase()) && !image.bytes().all(|b| b.is_ascii_digit()) {
                found.extend(open(line, &image));
            }
        }
    }
    found
}

/// The lines of a YAML file, each with the keys down to it. What a block of text holds is passed over.
fn nested(text: &str) -> Vec<(Vec<&str>, Line<'_>)> {
    let mut all = Vec::new();
    let mut keys: Vec<(usize, &str)> = Vec::new();
    let mut block: Option<usize> = None;
    for line in yaml::lines(text) {
        if block.is_some_and(|indent| line.indent > indent) {
            continue;
        }
        block = line.value.starts_with(['|', '>']).then_some(line.indent);
        keys.retain(|k| k.0 < line.indent);
        if !line.key.is_empty() {
            keys.push((line.indent, line.key));
        }
        all.push((keys.iter().map(|k| k.1).collect(), line));
    }
    all
}

/// A value without the name it is given for use elsewhere, `&name`.
fn plain(value: &str) -> &str {
    let value = value.strip_prefix('&').map_or(value, |v| v.split_once(' ').map_or("", |v| v.1.trim_start()));
    value.trim_matches(['"', '\''])
}

/// The image of `{ image: …, other: … }` on one line.
fn in_braces(value: &str) -> Option<&str> {
    let rest = value.strip_prefix('{')?.split_once("image:")?.1.trim_start();
    // A variable has brackets of its own, so the value ends at a comma or at the last bracket.
    let rest = rest.split(',').next().unwrap_or_default().trim_end();
    let rest = if rest.matches('}').count() > rest.matches('{').count() { rest.strip_suffix('}').unwrap_or(rest) } else { rest };
    Some(plain(rest.trim_end()))
}

/// A value that names an image in a YAML file.
fn named(line: usize, value: &str) -> Option<Open> {
    let value = plain(value);
    // `*name` is judged where it is written, and `docker://` belongs to the rule for actions.
    if value.is_empty() || value.starts_with(['*', '{', '[', '|', '>']) || value.starts_with("docker://") {
        return None;
    }
    open(line, &expand(value, &HashMap::new(), 0))
}

fn workflow(text: &str) -> Vec<Open> {
    nested(text)
        .into_iter()
        .filter_map(|(path, line)| {
            if line.key.is_empty() {
                return None;
            }
            let value = match path[..] {
                // The image itself, or all that is said about the container on one line.
                ["jobs", _, "container"] => in_braces(line.value).unwrap_or(line.value),
                ["jobs", _, "services", _] => in_braces(line.value)?,
                ["jobs", _, "container", "image"] | ["jobs", _, "services", _, "image"] => line.value,
                _ => return None,
            };
            named(line.number, value)
        })
        .collect()
}

/// One service, or a block that services take over with `<<: *name`.
#[derive(Default)]
struct Service<'a> {
    images: Vec<(usize, &'a str)>,
    builds: bool,
    anchor: Option<&'a str>,
    takes: Vec<&'a str>,
}

fn compose(text: &str) -> Vec<Open> {
    let mut services: Vec<(Vec<&str>, Service<'_>)> = Vec::new();
    for (path, line) in nested(text) {
        // A service, or a top-level block of one's own, `x-…`.
        let depth = match path.first() {
            Some(&"services") if path.len() > 1 => 2,
            Some(first) if first.starts_with("x-") => 1,
            _ => continue,
        };
        let block = path[..depth].to_vec();
        if services.last().is_none_or(|s| s.0 != block) {
            services.push((block, Service::default()));
        }
        let Some((_, service)) = services.last_mut() else { continue };
        if path.len() == depth {
            service.anchor = line.value.strip_prefix('&').map(|a| a.split(' ').next().unwrap_or(a));
            if let Some(image) = in_braces(line.value) {
                service.images.push((line.number, image));
                service.builds = line.value.contains("build:");
            }
            continue;
        }
        // Deeper keys of the same name mean something else, such as a variable called `image`.
        let own = path.len() == depth + 1 || depth == 1;
        match line.key {
            "image" if own => service.images.push((line.number, line.value)),
            "build" if own => service.builds = true,
            "<<" => service.takes.extend(line.value.split(['[', ']', ',', ' ']).filter_map(|v| v.strip_prefix('*'))),
            _ => {}
        }
    }
    let building: HashSet<&str> = services.iter().filter(|s| s.1.builds).filter_map(|s| s.1.anchor).collect();
    let builds = |s: &Service<'_>| s.builds || s.takes.iter().any(|t| building.contains(t));
    // What one service builds, others can run by its name.
    let built: HashSet<&str> = services.iter().filter(|s| builds(&s.1)).flat_map(|s| s.1.images.iter().map(|i| plain(i.1))).collect();
    services
        .iter()
        .filter(|s| !builds(&s.1))
        .flat_map(|s| s.1.images.iter())
        .filter(|i| !built.contains(plain(i.1)))
        .filter_map(|&(line, image)| named(line, image))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "sha256:0123456789012345678901234567890123456789012345678901234567890123";

    fn found(path: &str, text: &str) -> Vec<(usize, String, String)> {
        assert!(Images.reads(path), "{path}");
        Images.open(path, text).into_iter().map(|o| (o.line, o.name, o.spec)).collect()
    }

    fn image(line: usize, name: &str, spec: &str) -> (usize, String, String) {
        (line, name.to_owned(), spec.to_owned())
    }

    #[test]
    fn knows_its_files() {
        for path in [
            "Dockerfile",
            "a/Containerfile",
            "Dockerfile.dev",
            "api.Dockerfile",
            "compose.yaml",
            "deploy/docker-compose.prod.yml",
            "test.compose.yml",
            ".github/workflows/a.yml",
        ] {
            assert!(Images.reads(path), "{path}");
        }
        assert!(!Images.reads("chart/values.yaml") && !Images.reads("decompose.yml") && !Images.reads("action.md"));
    }

    #[test]
    fn a_dockerfile_builds_on_digests() {
        let text = format!(
            r#"# syntax=docker/dockerfile:1
ARG NODE=22
ARG BASE=node:${{NODE}}-slim
ARG PINNED=alpine@{DIGEST}
FROM --platform=$BUILDPLATFORM $BASE AS build
from build as test
FROM ${{PINNED}}
FROM scratch
FROM localhost:5000/tool
FROM $IMAGE
FROM ${{REGISTRY}}/${{NAME}}:${{TAG}}
FROM golang:${{GO_VERSION}}
FROM ${{OTHER:-debian:12}}
FROM python@${{PYTHON_DIGEST}}
FROM rust:1.90@{DIGEST}
FROM rust@sha256:abc
ARG LATE=1
COPY --from=build /a /a
COPY --from=0 /a /a
COPY --from=nginx:1.27 /etc/nginx.conf /
RUN --mount=type=bind,from=busybox,target=/b true
RUN echo a \
    from here
RUN <<EOF
from os import path
EOF
FROM Test
"#
        );
        assert_eq!(
            found("Dockerfile", &text),
            [
                image(5, "node", "22-slim"),
                image(9, "localhost:5000/tool", "without a tag"),
                image(12, "golang", "$…"),
                image(13, "debian", "12"),
                image(16, "rust", "@sha256:abc"),
                image(20, "nginx", "1.27"),
                image(21, "busybox", "without a tag"),
            ]
        );
    }

    #[test]
    fn compose_runs_digests_unless_it_builds_the_image() {
        let text = format!(
            r#"x-base: &base
  build: .
x-run: &run
  image: redis:7
services:
  web:
    image: nginx:1.27
  api:
    build:
      context: .
    image: my/api:dev
  worker:
    image: my/api:dev
  job:
    <<: *base
    image: my/job
  db:
    image: "postgres:${{TAG:-17}}"
    environment:
      image: not-one
  pinned:
    image: nginx@{DIGEST}
  chosen:
    image: ${{IMAGE}}
  cache: {{ image: valkey, restart: always }}
  again:
    <<: *run
  short: {{image: "${{IMAGE}}"}}
"#
        );
        assert_eq!(
            found("compose.yaml", &text),
            [image(4, "redis", "7"), image(7, "nginx", "1.27"), image(18, "postgres", "17"), image(25, "valkey", "without a tag")]
        );
    }

    #[test]
    fn a_workflow_runs_in_and_next_to_digests() {
        let text = format!(
            r#"jobs:
  a:
    runs-on: ubuntu-latest
    container: node:22
    services:
      db:
        image: postgres:17
      cache: {{ image: redis }}
  b:
    container:
      image: alpine@{DIGEST}
      options: --cpus 1
      volumes:
        image: not-one
  c:
    container: ${{{{ matrix.image }}}}
    strategy:
      matrix:
        image: [a, b]
    steps:
      - run: |
          container: not-yaml
      - uses: x/y@v1
        with:
          image: not-one
  d:
    container: node:${{{{ matrix.node }}}}
"#
        );
        assert_eq!(
            found(".github/workflows/ci.yml", &text),
            [image(4, "node", "22"), image(7, "postgres", "17"), image(8, "redis", "without a tag"), image(27, "node", "$…")]
        );
    }
}
