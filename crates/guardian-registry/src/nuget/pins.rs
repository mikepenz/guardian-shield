//! What project files of .NET leave open: `*` and ranges. A version on its own is what NuGet takes, being the lowest
//! that fits, and one written as `$(…)` or not at all comes from elsewhere.

use crate::pins::{Open, line_of};

pub(super) fn declares(name: &str) -> bool {
    [".csproj", ".fsproj", ".vbproj", ".props", ".targets"].iter().any(|e| name.ends_with(e))
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.match_indices(name).find_map(|(at, _)| {
        if !tag[..at].ends_with(char::is_whitespace) {
            return None;
        }
        let value = tag[at + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    })
}

fn is_open(version: &str) -> bool {
    let version = version.trim();
    !version.contains("$(") && (version.contains('*') || (version.starts_with(['[', '(']) && version.contains(',')))
}

pub(super) fn unpinned(text: &str) -> Vec<Open> {
    let mut found = Vec::new();
    // The package whose element is open, for a version written as an element of its own.
    let mut package = None;
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let comment = rest.starts_with("!--");
        let end = if comment { "-->" } else { ">" };
        let Some(close) = rest.find(end) else { break };
        let tag = &rest[..close];
        rest = &rest[close + end.len()..];
        if comment {
            continue;
        }
        let element = tag.split([' ', '\t', '\r', '\n', '/']).next().unwrap_or_default();
        if matches!(element, "PackageReference" | "PackageVersion" | "GlobalPackageReference") {
            let name = attribute(tag, "Include").or_else(|| attribute(tag, "Update")).unwrap_or_default();
            for version in ["Version", "VersionOverride"].iter().filter_map(|a| attribute(tag, a)).filter(|v| is_open(v)) {
                found.push(Open::new(line_of(text, version), name, version));
            }
            package = (!tag.ends_with('/')).then_some(name);
        } else if let Some(name) = package.filter(|_| element == "Version") {
            let version = rest.split('<').next().unwrap_or_default().trim();
            if is_open(version) {
                found.push(Open::new(line_of(text, version), name, version));
            }
        } else if tag.starts_with("/Package") || tag.starts_with("/GlobalPackage") {
            package = None;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_and_ranges_are_open() {
        let text = r#"<Project>
  <ItemGroup>
    <PackageReference Include="A" Version="1.*" />
    <PackageReference Include="B" Version="2.0.0" />
    <PackageReference Include="C" Version="[1.0,2.0)" />
    <PackageReference Include="D" Version="[1.0.0]" />
    <PackageReference Include="E">
      <Version>*</Version>
    </PackageReference>
    <PackageVersion Include="F" Version="$(FVersion)" />
    <!-- <PackageReference Include="G" Version="*" /> -->
    <PackageReference Include="H" />
  </ItemGroup>
</Project>"#;
        let found: Vec<(usize, String, String)> = unpinned(text).into_iter().map(|o| (o.line, o.name, o.spec)).collect();
        let open = |line, name: &str, spec: &str| (line, name.to_owned(), spec.to_owned());
        assert_eq!(found, [open(3, "A", "1.*"), open(5, "C", "[1.0,2.0)"), open(8, "E", "*")]);
    }
}
