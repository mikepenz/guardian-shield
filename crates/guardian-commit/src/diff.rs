//! What a change adds, read from the patch that Git makes of it.

use crate::git::Git;
use std::io;

/// Larger files count as binary, so one huge file cannot hold up a commit.
const BIG: u64 = 2 << 20;
/// Of one patch. A commit with more is checked up to here.
const MOST: u64 = 16 << 20;
/// New files that Git calls binary, but which may only be marked so.
const BINARIES: usize = 50;

#[derive(Debug, Default)]
pub struct File {
    /// As Git names it, so it can be asked for again.
    pub path: String,
    pub new: bool,
    binary: bool,
    pub blob: String,
    /// What the file was before. Only zeros for a new one.
    pub before: String,
    /// Added lines that stand together, and the number of the first one.
    pub added: Vec<(usize, String)>,
}

#[derive(Debug, Default)]
pub struct Change {
    pub files: Vec<File>,
    /// What could not be looked at.
    pub notes: Vec<String>,
}

/// `command` says which change: `diff --cached`, or `diff-tree` with one or two commits.
pub fn read(git: &Git, command: &[&str]) -> io::Result<Change> {
    let threshold = format!("core.bigFileThreshold={BIG}");
    let mut args = vec!["-c", "core.quotePath=false", "-c", &threshold, command[0]];
    args.extend([
        "-p",
        "-U0",
        "-M",
        "--inter-hunk-context=0",
        "--full-index",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--submodule=short",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--diff-filter=ACMRT",
    ]);
    args.extend(&command[1..]);
    let (patch, cut) = git.read(&args, Vec::new(), MOST)?;
    let mut change = Change { files: parse(&patch), notes: Vec::new() };
    if cut {
        change.notes.push("The change is very large, so only its first 16 MB were checked.".into());
    }
    binaries(git, &mut change)?;
    Ok(change)
}

/// A new file that is only binary by a setting of the repository is text all the same.
fn binaries(git: &Git, change: &mut Change) -> io::Result<()> {
    let wanted: Vec<usize> =
        (0..change.files.len()).filter(|&i| change.files[i].binary && change.files[i].blob.len() >= 40).take(BINARIES).collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let ids: String = wanted.iter().map(|&i| format!("{}\n", change.files[i].blob)).collect();
    let (sizes, _) = git.read(&["cat-file", "--batch-check"], ids.into_bytes(), 1 << 20)?;
    let mut large = 0;
    // The files to read, with their sizes, so that all are fetched with a single run of Git.
    let mut fetch: Vec<(usize, u64)> = Vec::new();
    for (&i, line) in wanted.iter().zip(String::from_utf8_lossy(&sizes).lines()) {
        match line.rsplit(' ').next().and_then(|s| s.parse::<u64>().ok()) {
            Some(size) if size > BIG => large += 1,
            Some(size) if change.files[i].new => fetch.push((i, size)),
            _ => {}
        }
    }
    // As many at once as fit in what one change may read, so that memory stays bounded.
    let mut rest = fetch.as_slice();
    while !rest.is_empty() {
        let (mut count, mut total) = (0, 0);
        while let Some(&(_, size)) = rest.get(count) {
            if count > 0 && total + size + 128 > MOST {
                break;
            }
            (count, total) = (count + 1, total + size + 128);
        }
        let (now, later) = rest.split_at(count);
        rest = later;
        let ids: String = now.iter().map(|&(i, _)| format!("{}\n", change.files[i].blob)).collect();
        let (out, _) = git.read(&["cat-file", "--batch"], ids.into_bytes(), total + 1024)?;
        let mut at = 0;
        for &(i, size) in now {
            // `<id> blob <size>` and a line break, the content, and a line break.
            let Some(header) = out[at..].iter().position(|&b| b == b'\n') else { break };
            let said = std::str::from_utf8(&out[at..at + header]).ok().and_then(|h| h.rsplit(' ').next()?.parse::<u64>().ok());
            let (start, end) = (at + header + 1, at + header + 1 + size as usize);
            if said != Some(size) || end > out.len() {
                break;
            }
            at = end + 1;
            if !out[start..end].contains(&0) {
                change.files[i].added.push((1, String::from_utf8_lossy(&out[start..end]).into_owned()));
            }
        }
    }
    if large > 0 {
        change.notes.push(format!("Not looked at, because larger than 2 MB: {large} {}.", if large == 1 { "file" } else { "files" }));
    }
    Ok(())
}

/// Takes the quotes off a name that holds odd characters.
fn unquote(name: &str) -> String {
    let Some(inner) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else { return name.to_owned() };
    let mut bytes = inner.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(b't') => out.push(b'\t'),
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(first @ b'0'..=b'7') => out.push(
                [first, bytes.next().unwrap_or(b'0'), bytes.next().unwrap_or(b'0')]
                    .iter()
                    .fold(0u8, |n, d| n.wrapping_mul(8).wrapping_add(d.wrapping_sub(b'0'))),
            ),
            Some(other) => out.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The name after `b/`. Git puts a tab behind names with spaces.
fn name(after: &str) -> String {
    let name = unquote(after.trim_end_matches('\t'));
    name.strip_prefix("b/").unwrap_or(&name).to_owned()
}

fn parse(patch: &[u8]) -> Vec<File> {
    let mut files: Vec<File> = Vec::new();
    // Lines of the present hunk that are still to come: removed and added ones.
    let (mut removed, mut added) = (0usize, 0usize);
    for line in patch.split(|&b| b == b'\n') {
        let line = String::from_utf8_lossy(line);
        let Some(file) = files.last_mut().filter(|_| !line.starts_with("diff --git ")) else {
            if let Some(names) = line.strip_prefix("diff --git ") {
                let at = names.rfind(" b/").or_else(|| names.rfind(" \"b/"));
                files.push(File { path: at.map(|i| name(&names[i + 1..])).unwrap_or_default(), ..File::default() });
                (removed, added) = (0, 0);
            }
            continue;
        };
        if removed + added > 0 {
            if let Some(text) = line.strip_prefix('+') {
                if let Some((_, hunk)) = file.added.last_mut() {
                    hunk.push_str(text);
                    hunk.push('\n');
                }
                added = added.saturating_sub(1);
            } else if line.starts_with('-') {
                removed = removed.saturating_sub(1);
            }
        } else if line.starts_with("new file mode") {
            file.new = true;
        } else if let Some(ids) = line.strip_prefix("index ") {
            let mut ids = ids.split(['.', ' ']).filter(|p| !p.is_empty());
            file.before = ids.next().unwrap_or_default().to_owned();
            file.blob = ids.next().unwrap_or_default().to_owned();
        } else if let Some(after) = line.strip_prefix("+++ ").filter(|a| *a != "/dev/null") {
            file.path = name(after);
        } else if line.starts_with("Binary files ") {
            file.binary = true;
        } else if let Some(ranges) = line.strip_prefix("@@ -") {
            let range = |r: &str| {
                r.split_once(',').map_or_else(|| (r.parse().unwrap_or(0), 1), |(at, n)| (at.parse().unwrap_or(0), n.parse().unwrap_or(0)))
            };
            let mut parts = ranges.split(' ');
            removed = range(parts.next().unwrap_or_default()).1;
            let (number, lines) = range(parts.next().unwrap_or_default().trim_start_matches('+'));
            added = lines;
            if added > 0 {
                file.added.push((number, String::new()));
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_added_lines_with_their_numbers() {
        let patch = "diff --git a/a b b/a b\nindex 1111..2222 100644\n--- a/a b\t\n+++ b/a b\t\n@@ -2 +2,2 @@ fn x()\n-old\n+++ b/not a name\n+two\n@@ -9,0 +11 @@\n+last\n\\ No newline at end of file\ndiff --git \"a/q\\\"x\" \"b/q\\\"x\"\nnew file mode 100644\nindex 000..333\nBinary files /dev/null and \"b/q\\\"x\" differ\n";
        let files = parse(patch.as_bytes());
        assert_eq!((files[0].path.as_str(), files[0].new), ("a b", false));
        assert_eq!(files[0].added, [(2, "++ b/not a name\ntwo\n".to_owned()), (11, "last\n".to_owned())]);
        assert_eq!((files[1].path.as_str(), files[1].new, files[1].binary, files[1].blob.as_str()), ("q\"x", true, true, "333"));
    }
}
