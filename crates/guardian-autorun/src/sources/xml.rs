//! The tags of an XML file with their attributes and lines, as much as the settings of IDEs need.

pub struct Tag<'a> {
    pub name: &'a str,
    /// `</name>`, or the end that a tag such as `<name/>` has in itself.
    pub closing: bool,
    /// From 1.
    pub line: usize,
    attributes: &'a str,
    after: &'a str,
}

/// With the signs that XML writes as names or numbers.
fn decoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split('&');
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let known = part.split_once(';').and_then(|(name, rest)| {
            let char = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix('x') {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((char, rest))
        });
        match known {
            Some((char, rest)) => {
                out.push(char);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

impl Tag<'_> {
    /// What stands between the tag and the next one.
    pub fn text(&self) -> String {
        decoded(self.after)
    }

    pub fn attribute(&self, wanted: &str) -> Option<String> {
        let mut rest = self.attributes;
        loop {
            let (name, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, after) = after[1..].split_once(quote)?;
            if name.trim() == wanted {
                return Some(decoded(value));
            }
            rest = after;
        }
    }
}

/// Where a tag ends: the next `>` that is not in quotes.
fn end(text: &str) -> usize {
    let mut quote = None;
    let found = text.char_indices().find(|&(_, c)| {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return true,
            _ => {}
        }
        false
    });
    found.map_or(text.len(), |(at, _)| at)
}

pub fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let (mut rest, mut line) = (text, 1);
    let mut closed = None;
    std::iter::from_fn(move || {
        if let Some(tag) = closed.take() {
            return Some(tag);
        }
        loop {
            let (before, after) = rest.split_once('<')?;
            line += before.matches('\n').count();
            // Comments and the like hold no tags.
            let skipped = [("!--", "-->"), ("![CDATA[", "]]>")].iter().find(|(start, _)| after.starts_with(start));
            let length = match skipped {
                Some((_, close)) => after.find(close).map_or(after.len(), |at| at + close.len()),
                None => (end(after) + 1).min(after.len()),
            };
            let (inside, next) = after.split_at(length);
            let at = line;
            line += inside.matches('\n').count();
            rest = next;
            if skipped.is_some() || inside.starts_with(['?', '!']) {
                continue;
            }
            let inside = inside.strip_suffix('>').unwrap_or(inside);
            let (closing, inside) = match inside.strip_prefix('/') {
                Some(inside) => (true, inside),
                None => (false, inside),
            };
            let (inside, empty) = match inside.strip_suffix('/') {
                Some(inside) => (inside, true),
                None => (inside, false),
            };
            let (name, attributes) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
            if empty && !closing {
                closed = Some(Tag { name, closing: true, line: at, attributes: "", after: "" });
            }
            let after = match empty {
                true => "",
                false => rest.split('<').next().unwrap_or_default(),
            };
            return Some(Tag { name, closing, line: at, attributes, after });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tags_and_their_attributes() {
        let text = "<?xml?>\n<a>\n  <!-- <no/> -->\n  <b x = \"1 > 2 &amp; &#10;&bad;\" y='z'/>\n</a>";
        let told: Vec<_> = tags(text).map(|t| (t.name, t.closing, t.line, t.attribute("x"), t.attribute("y"))).collect();
        let x = Some("1 > 2 & \n&bad;".to_owned());
        assert_eq!(
            told,
            [("a", false, 2, None, None), ("b", false, 4, x, Some("z".to_owned())), ("b", true, 4, None, None), ("a", true, 5, None, None)]
        );
    }

    #[test]
    fn stands_hostile_files() {
        for part in ["<", "<a ", "<a x=\"", "<!--", "&", "&#", "<a x=é ", "</", "/>"] {
            for tag in tags(&part.repeat(50_000)) {
                let _ = (tag.attribute("x"), tag.name);
            }
        }
    }
}
