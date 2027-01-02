//! A command or a setting as it may be shown: what reads as a secret in it is replaced.

use crate::{
    engine::{self, Forms, Rules},
    values,
};

const HIDDEN: &str = "…";

/// `text` with every token of a known form and every value that its name says is a secret replaced by `…`. It goes by
/// forms and names, so a secret that looks like any other word stays.
pub fn mask(text: &str) -> String {
    let mut spans: Vec<(usize, usize, &'static str)> = engine::detect(text, &[&Forms { locked_keys: true }, &Rules])
        .into_iter()
        .map(|d| (d.at, d.end, values::prefix(&d.secret).unwrap_or_default()))
        .collect();
    named(text, &mut spans);
    spans.sort_unstable();
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for (from, to, start) in spans {
        // One that is inside what was hidden already, or a place that is not between two characters.
        let Some(before) = text.get(done..from.max(done)) else { continue };
        if to <= done || !text.is_char_boundary(to) {
            continue;
        }
        if from >= done {
            out.push_str(before);
            out.push_str(start);
            out.push_str(HIDDEN);
        }
        done = to;
    }
    out.push_str(&text[done..]);
    out
}

/// The words of a command with where they start, cut at white space, quotes and what separates commands.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| c.is_whitespace() || "\"';|&()".contains(c))
        .filter(|w| !w.is_empty())
        .map(|w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
}

/// `TOKEN=value`, `--password value`, `Authorization: Bearer value` and `X-Api-Key: value`.
fn named(text: &str, spans: &mut Vec<(usize, usize, &'static str)>) {
    // The name that the next word is the value of.
    let mut waiting: Option<&str> = None;
    for (at, word) in words(text) {
        let mut hide = |name: &str, at: usize, value: &str| {
            if let Some((_, secret)) = values::judge(name, value) {
                let from = at + (secret.as_ptr() as usize - value.as_ptr() as usize);
                spans.push((from, from + secret.len(), values::prefix(secret).unwrap_or_default()));
            }
        };
        if let Some(name) = waiting.take() {
            if name.eq_ignore_ascii_case("authorization")
                && ["bearer", "token", "basic", "apikey"].iter().any(|s| word.eq_ignore_ascii_case(s))
            {
                waiting = Some(name);
                continue;
            }
            hide(name, at, word);
        }
        // The password of `https://user:password@host`, which `judge` tells in any value that is an address.
        if word.contains("://") {
            hide("address", at, word);
        }
        if let Some((name, value)) = word.split_once('=') {
            let name = name.trim_start_matches('-');
            if !value.is_empty() {
                hide(name, at + word.len() - value.len(), value);
            } else if let Some((from, value)) = quoted(text, at + word.len()) {
                hide(name, from, value);
            }
        } else if let Some(flag) = word.strip_prefix("--") {
            waiting = Some(flag);
        } else if let Some(header) = word.strip_suffix(':') {
            waiting = Some(header);
        }
    }
}

/// What stands in the quotes that open at `at`, and where it starts: in `NAME="value"` the word ends before the value.
fn quoted(text: &str, at: usize) -> Option<(usize, &str)> {
    let mut rest = text[at..].chars();
    let quote = rest.next().filter(|c| matches!(c, '"' | '\''))?;
    let value = rest.as_str().split(quote).next()?;
    // A quote that closes, as in `grep "name=" file`, is followed by a blank.
    (!value.starts_with(char::is_whitespace)).then_some((at + 1, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_what_reads_as_a_secret() {
        // Built from parts, so that this file holds no token.
        let token = format!("{}{}", concat!("gh", "p_"), "Qz7vK9mWp2Rt4Yb8Nc3Hd6Jf1Ls5Xg0Tex7Q");
        let value = concat!("Vw3nP8kZ", "q1Mx6Bd9Ty2R");
        for (text, wanted) in [
            (format!("curl -H 'X-Y: {token}' https://example.org"), "curl -H 'X-Y: ghp_…' https://example.org"),
            (format!("API_TOKEN={value} make"), "API_TOKEN=… make"),
            (format!("export API_TOKEN=\"{value}\""), "export API_TOKEN=\"…\""),
            (format!("DB_PASSWORD='{value} {value}' make"), "DB_PASSWORD='…' make"),
            (format!("deploy --password=\"{value}\" x"), "deploy --password=\"…\" x"),
            (format!("deploy --password '{value}' --name x"), "deploy --password '…' --name x"),
            (format!("curl -H \"Authorization: Bearer {value}\" u"), "curl -H \"Authorization: Bearer …\" u"),
            (format!("git clone https://me:{value}@example.org/r"), "git clone https://me:…@example.org/r"),
        ] {
            assert_eq!(mask(&text), wanted, "{text}");
        }
    }

    #[test]
    fn leaves_an_ordinary_command_as_it_is() {
        for text in [
            "npm run build -- --watch",
            "TOKEN=$CI_TOKEN ./release.sh --token-file ~/.t",
            "TOKEN=\"$CI_TOKEN\" PASSWORD='' ./release.sh",
            "grep \"password=\" notes.txt",
            "git -c core.hooksPath=.husky commit",
            "é --x= ünï: 😀",
            "",
        ] {
            assert_eq!(mask(text), text);
        }
    }
}
