//! The only place that talks to GitHub. It can ask for one thing only, with `GET`, so nothing can be changed. `gh` holds
//! the sign-in of the person, which we never read.

use crate::{
    Problem,
    program::{self, Ran},
};
use serde_json::Value;
use std::{ffi::OsString, io, path::PathBuf, time::Duration};

type Run = dyn Fn(&[&str]) -> io::Result<Ran> + Send + Sync;

pub(crate) struct Gh {
    run: Box<Run>,
}

/// An answer of GitHub, which may be a no.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    /// What GitHub said about a no.
    pub fn message(&self) -> String {
        match self.body["message"].as_str() {
            Some(said) => crate::shown(said).trim_end_matches('.').to_owned(),
            None => format!("GitHub answered with {}", self.status),
        }
    }
}

/// What `gh` needs to find its sign-in and its way to GitHub. Nothing else of our surroundings reaches it.
const PASSED_ON: [&str; 12] = [
    "HOME",
    "USER",
    "LOGNAME",
    "GH_CONFIG_DIR",
    "XDG_CONFIG_HOME",
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "NO_PROXY",
    "no_proxy",
];

impl Gh {
    pub fn at(program: PathBuf) -> Self {
        let mut env: Vec<(&str, OsString)> = PASSED_ON.iter().filter_map(|name| Some((*name, std::env::var_os(name)?))).collect();
        env.extend(
            [("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"), ("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1"), ("NO_COLOR", "1")]
                .map(|(name, value)| (name, value.into())),
        );
        Self::with(move |args| program::run(&program, args, &env, None, Duration::from_secs(30)))
    }

    pub fn with(run: impl Fn(&[&str]) -> io::Result<Ran> + Send + Sync + 'static) -> Self {
        Self { run: Box::new(run) }
    }

    /// `path` is what comes after `https://api.github.com/`. Everything in it has been checked or encoded by the caller.
    pub fn get(&self, path: &str) -> Result<Answer, Problem> {
        let ran = (self.run)(&["api", "--method", "GET", "--hostname", "github.com", "--include", path])
            .map_err(|e| Problem::Failed(format!("`gh` could not be run: {e}")))?;
        read(&ran)
    }
}

/// `gh api --include` prints the status line, the headers, an empty line and the body.
fn read(ran: &Ran) -> Result<Answer, Problem> {
    let status = ran.out.strip_prefix("HTTP/").and_then(|rest| rest.split_whitespace().nth(1)?.parse::<u16>().ok());
    let Some(status) = status else {
        return Err(if ran.err.contains("gh auth login") {
            Problem::SignedOut
        } else {
            Problem::Failed(crate::shown(ran.err.lines().next().unwrap_or("`gh` gave no answer")))
        });
    };
    let mut rest = ran.out.as_str();
    let mut spent = false;
    while let Some((line, after)) = rest.split_once('\n') {
        rest = after;
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        spent |= line.eq_ignore_ascii_case("x-ratelimit-remaining: 0");
    }
    let answer = Answer { status, body: serde_json::from_str(rest.trim()).unwrap_or(Value::Null) };
    let limited = || spent || answer.body["message"].as_str().is_some_and(|m| m.contains("rate limit"));
    match status {
        401 => Err(Problem::SignedOut),
        429 => Err(Problem::RateLimited),
        403 if limited() => Err(Problem::RateLimited),
        500.. => Err(Problem::Failed(answer.message())),
        _ => Ok(answer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(out: &str, err: &str) -> Result<(u16, Value), Problem> {
        read(&Ran { code: Some(0), out: out.into(), err: err.into() }).map(|a| (a.status, a.body))
    }

    #[test]
    fn what_gh_prints_is_understood() {
        assert_eq!(said("HTTP/2.0 200 OK\r\nA: b\r\n\r\n{\"a\":1}", ""), Ok((200, serde_json::json!({ "a": 1 }))));
        assert_eq!(said("HTTP/2.0 204 No Content\nA: b\n\n", ""), Ok((204, Value::Null)));
        assert_eq!(said("HTTP/2.0 404 Not Found\n\n{}", "gh: Not Found (HTTP 404)").map(|a| a.0), Ok(404));
        assert_eq!(said("", "To get started with GitHub CLI, please run:  gh auth login"), Err(Problem::SignedOut));
        assert_eq!(said("HTTP/2.0 401 Unauthorized\n\n{}", ""), Err(Problem::SignedOut));
        assert_eq!(said("HTTP/2.0 403 Forbidden\nX-Ratelimit-Remaining: 0\n\n{}", ""), Err(Problem::RateLimited));
        assert_eq!(
            said("HTTP/2.0 403 Forbidden\n\n{\"message\":\"You have exceeded a secondary rate limit.\"}", ""),
            Err(Problem::RateLimited)
        );
        assert_eq!(said("HTTP/2.0 403 Forbidden\n\n{}", "").map(|a| a.0), Ok(403));
        assert_eq!(said("", "error connecting to api.github.com\nmore"), Err(Problem::Failed("error connecting to api.github.com".into())));
    }
}
