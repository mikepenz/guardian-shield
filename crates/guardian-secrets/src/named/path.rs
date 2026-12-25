//! Which files are looked through for secrets by their name, and how.

use crate::is_env_file;

/// Folders of tests, examples, translations and of what others or a build made.
const FOLDERS: &[&str] = &[
    "test",
    "tests",
    "testing",
    "testdata",
    "test-data",
    "test_data",
    "__tests__",
    "spec",
    "specs",
    "fixture",
    "fixtures",
    "__fixtures__",
    "mock",
    "mocks",
    "__mocks__",
    "example",
    "examples",
    "sample",
    "samples",
    "demo",
    "demos",
    "e2e",
    "locale",
    "locales",
    "i18n",
    "l10n",
    "lang",
    "langs",
    "translations",
    "node_modules",
    "vendor",
    "dist",
];
/// Lock files, built files and translations.
const ENDS: &[&str] = &[
    ".lock",
    ".lockb",
    ".lockfile",
    "-lock.json",
    "-lock.yaml",
    "go.sum",
    "package.resolved",
    "verification-metadata.xml",
    ".min.js",
    ".min.css",
    "-min.js",
    ".bundle.js",
    ".chunk.js",
    ".map",
    ".po",
    ".pot",
    ".xlf",
    ".xliff",
    ".arb",
    ".strings",
    ".stringsdict",
    "strings.xml",
    ".template",
    ".dist",
];

/// `None` if the file is passed over, else whether it is one of settings, where values need no quotes.
pub fn read(path: &str) -> Option<bool> {
    let (folders, file) = path.rsplit_once('/').unwrap_or(("", path));
    // Also `androidTest` and `app-tests`.
    let of_tests = |f: &str| {
        f.ends_with("Test")
            || f.ends_with("Tests")
            || ["-test", "_test", "-tests", "_tests"].iter().any(|e| f.to_ascii_lowercase().ends_with(e))
    };
    if folders.split('/').any(|f| FOLDERS.contains(&f.to_ascii_lowercase().as_str()) || of_tests(f)) {
        return None;
    }
    let name = file.to_ascii_lowercase();
    let stem = file.split('.').next().unwrap_or_default();
    let test = matches!(stem, "test" | "tests")
        || name.starts_with("test_")
        || ["Test", "Tests", "Spec"].iter().any(|e| stem.ends_with(e))
        || [".test.", ".spec.", "_test.", "_spec.", "-test.", "-spec."].iter().any(|m| name.contains(m));
    if test || ["example", "sample", "fixture", "mock"].iter().any(|m| name.contains(m)) || ENDS.iter().any(|e| name.ends_with(e)) {
        return None;
    }
    let settings = ["env", "properties", "ini", "cfg", "conf", "toml", "yml", "yaml"];
    Some(is_env_file(file) || name.rsplit_once('.').is_some_and(|(_, end)| settings.contains(&end)))
}
