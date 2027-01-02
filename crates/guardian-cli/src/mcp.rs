//! The same answers for coding agents, over the Model Context Protocol: one JSON-RPC message per line.
//!
//! An agent can look and ask. Approving, trusting and switching off stay with the person, in the app.

use serde_json::{Value, json};
use std::{
    error::Error,
    io::{BufRead, Write},
};

fn tools() -> Value {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let package = json!({
        "ecosystem": { "type": "string", "enum": ["npm", "maven", "cargo", "pypi", "go", "nuget", "pub", "cran", "hex", "hackage", "composer", "homebrew", "rubygems", "swift"], "description": "maven is also used by Gradle" },
        "package": text("Package name. For maven group:artifact"),
        "version": text("Exact version"),
    });
    let mut request = package.clone();
    request["reason"] = text("Why this version is needed now, in one sentence. The person reads it");
    // Extensions and plugins can be asked about, but nothing of them waits for an approval.
    let mut explained = package;
    if let Some(ecosystems) = explained["ecosystem"]["enum"].as_array_mut() {
        ecosystems.extend(["vscode", "openvsx", "jetbrains"].map(Value::from));
    }
    explained["ecosystem"]["description"] =
        "maven is also used by Gradle. vscode and openvsx are extensions of editors, jetbrains plugins of IDEs".into();
    let tool = |name: &str, description: &str, properties: Value, required: Value, read: bool| {
        json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
            "annotations": { "readOnlyHint": read, "destructiveHint": false, "openWorldHint": false } })
    };
    json!([
        tool("status", "Whether package downloads on this Mac are checked, and how long new versions wait.", json!({}), json!([]), true),
        tool(
            "list_vulnerabilities",
            "Known problems in packages that were downloaded on this Mac, and in extensions and plugins that its editors have installed, worst first, with the version that fixes each.",
            json!({ "project": text("Absolute path of a project folder. Without it, all projects") }),
            json!([]),
            true
        ),
        tool(
            "explain_block",
            "Why a package version was refused or is missing, and which version can be used instead. Use this when an install fails with 403 or cannot find a version. Also says what is known about a version of an editor extension or IDE plugin.",
            explained,
            json!(["ecosystem", "package", "version"]),
            true
        ),
        tool(
            "whats_new",
            "Alerts, blocked downloads, new packages and tools that are not set up, for the last days.",
            json!({ "days": { "type": "integer", "minimum": 1, "maximum": 90, "description": "Default 1" } }),
            json!([]),
            true
        ),
        tool(
            "check_mac",
            "How well macOS and the package managers of this person are set up, with what to change. Explain what you find. Leave settings of macOS to the person, and change a settings file of a tool only if they ask for it.",
            json!({}),
            json!([]),
            true
        ),
        tool(
            "request_approval",
            "Asks the person to allow a version that waits. This does not allow it. Prefer an older version whenever one works.",
            request,
            json!(["ecosystem", "package", "version", "reason"]),
            false
        ),
    ])
}

fn question(name: &str, a: &Value) -> Option<Value> {
    Some(match name {
        "status" => json!({ "command": "status" }),
        "list_vulnerabilities" => json!({ "command": "vulnerabilities", "project": a["project"] }),
        "explain_block" => json!({ "command": "explain", "ecosystem": a["ecosystem"], "package": a["package"], "version": a["version"] }),
        "whats_new" => json!({ "command": "whats-new", "since": crate::now() - a["days"].as_i64().unwrap_or(1).clamp(1, 90) * 86_400 }),
        "check_mac" => json!({ "command": "check" }),
        "request_approval" => {
            json!({ "command": "request-approval", "ecosystem": a["ecosystem"], "package": a["package"], "version": a["version"], "reason": a["reason"] })
        }
        _ => return None,
    })
}

/// The answer to one message, or nothing for a notification.
fn reply(message: &Value, ask: impl Fn(&Value) -> Result<Value, Box<dyn Error>>) -> Option<Value> {
    let id = message.get("id")?;
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": message["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "guardian-shield", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Guardian Shield checks package downloads on this Mac. New versions wait some days, known malware is always blocked. If an install is refused, call explain_block and use the version it names. Do not try to get around a block. If an answer carries revoke_warning, tell the person what it says before anyone revokes a token.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let Some(q) = question(message["params"]["name"].as_str().unwrap_or_default(), &message["params"]["arguments"]) else {
                return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": "unknown tool" } }));
            };
            match ask(&q) {
                Ok(a) => json!({ "content": [{ "type": "text", "text": a.to_string() }], "structuredContent": a }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e.to_string() }], "isError": true }),
            }
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown method" } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub fn serve() -> Result<(), Box<dyn Error>> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let answer = match serde_json::from_str(&line?) {
            Ok(message) => reply(&message, crate::answer),
            Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not JSON" } })),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_can_ask_but_no_tool_can_allow_anything() {
        let list = reply(&json!({ "id": 1, "method": "tools/list" }), |_| unreachable!()).unwrap();
        for t in list["result"]["tools"].as_array().unwrap() {
            let name = t["name"].as_str().unwrap();
            let command = question(name, &json!({})).unwrap()["command"].clone();
            assert!(
                ["status", "vulnerabilities", "explain", "whats-new", "check", "request-approval"].contains(&command.as_str().unwrap()),
                "{name} sends {command}"
            );
        }
        for name in ["allow", "trust", "protection", "set"] {
            let r = reply(&json!({ "id": 1, "method": "tools/call", "params": { "name": name } }), |_| unreachable!()).unwrap();
            assert!(r["error"].is_object());
        }
    }

    #[test]
    fn speaks_the_protocol() {
        assert_eq!(reply(&json!({ "method": "notifications/initialized" }), |_| unreachable!()), None);
        let r =
            reply(&json!({ "id": 7, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }), |_| unreachable!()).unwrap();
        assert_eq!((&r["id"], &r["result"]["protocolVersion"]), (&json!(7), &json!("2025-03-26")));
        let r = reply(&json!({ "id": 8, "method": "tools/call", "params": { "name": "status" } }), |_| Err("not running".into())).unwrap();
        assert_eq!((&r["result"]["isError"], &r["result"]["content"][0]["text"]), (&json!(true), &json!("not running")));
    }
}
