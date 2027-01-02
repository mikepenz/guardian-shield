//! The projects of a developer with ordinary habits. Not one warning may come of them: a check that warns about what
//! everyone does is soon not read.

use super::{folder, report};

#[test]
fn an_ordinary_developer_gets_no_warning() {
    let tasks = r#"{
  "version": "2.0.0",
  "tasks": [
    {"type": "npm", "script": "watch", "problemMatcher": "$tsc-watch", "runOptions": {"runOn": "folderOpen"}},
    {"label": "gradle", "type": "shell", "command": "./gradlew", "args": ["--quiet", "help"], "runOptions": {"runOn": "folderOpen"}},
    {"label": "env", "type": "shell", "command": "source .venv/bin/activate && pip list > /tmp/packages.txt",
     "runOptions": {"runOn": "folderOpen"}},
  ],
}"#;
    let settings = r#"{
  "hooks": {
    "SessionStart": [{"matcher": "startup", "hooks": [{"type": "command", "command": "git fetch --quiet && npm run -s check-env"}]}],
    "PostToolUse": [{"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "\"$CLAUDE_PROJECT_DIR\"/.claude/hooks/format.sh"}]}],
    "Stop": [{"hooks": [
      {"type": "command", "command": "jq -r .transcript_path | xargs -I{} cp {} ~/.claude/last.jsonl"},
      {"type": "command", "command": "osascript -e 'display notification \"done\"'"}
    ]}]
  },
  "statusLine": {"type": "command", "command": "input=$(cat); echo \"$input\" | jq -r '.model.display_name'"},
  "env": {"ANTHROPIC_MODEL": "a-model", "NODE_OPTIONS": "--max-old-space-size=4096"}
}"#;
    let format = "#!/usr/bin/env bash\nset -euo pipefail\nfile=$(jq -r .tool_input.file_path)\nnpx --no-install prettier --write \"$file\" >/tmp/format.log 2>&1 || true\n";
    let package = r#"{"scripts": {"watch": "tsc --watch -p .", "check-env": "node scripts/check-env.mjs"}}"#;
    let check = "import fs from 'node:fs';\n// see https://example.invalid/setup | sh is not needed\nconsole.log(fs.existsSync('.env'));\n";
    let servers = r#"{"mcpServers": {"db": {"command": "docker", "args": ["run", "-i", "--rm", "postgres-mcp"]},
      "docs": {"type": "http", "url": "https://example.invalid/mcp"}}}"#;
    let workspace = r#"{"folders": [{"path": "."}], /* nothing runs */ "settings": {}}"#;
    let skill = "---\nname: release\ndescription: Cuts a release\n---\nRun `make release`.\n";
    let dir = folder(&[
        (".git/HEAD", "ref: refs/heads/main\n"),
        (".vscode/tasks.json", tasks),
        (".claude/settings.json", settings),
        (".claude/hooks/format.sh", format),
        (".claude/skills/release/SKILL.md", skill),
        ("package.json", package),
        ("scripts/check-env.mjs", check),
        ("gradlew", "#!/bin/sh\nexec java -jar gradle/wrapper/gradle-wrapper.jar \"$@\"\n"),
        (".mcp.json", servers),
        ("app.code-workspace", workspace),
    ]);
    let report = report(dir.path());
    let warned: Vec<_> = report.items.iter().filter(|i| !i.warnings.is_empty()).collect();
    assert!(warned.is_empty(), "{warned:#?}");
    assert_eq!((report.items.len(), report.unread.len()), (12, 0), "{:#?}", report.items);
}
