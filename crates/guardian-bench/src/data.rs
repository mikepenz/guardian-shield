//! Made-up input of the kinds that really occur, the same on every run. Nothing here is a secret or looks like one,
//! unless a benchmark adds one on purpose.

/// A small generator, so a run does not depend on anything.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn word(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.word() >> 11) as usize % n.max(1)
    }
    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
    /// Letters and digits, as in a random token.
    pub fn alphanumeric(&mut self, length: usize) -> String {
        const ALL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        (0..length).map(|_| ALL[self.below(ALL.len())] as char).collect()
    }
    pub fn hex(&mut self, length: usize) -> String {
        (0..length).map(|_| char::from_digit(self.below(16) as u32, 16).unwrap_or('0')).collect()
    }
    pub fn base64(&mut self, length: usize) -> String {
        const ALL: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        (0..length).map(|_| ALL[self.below(ALL.len())] as char).collect()
    }
}

const WORDS: &[&str] = &[
    "let",
    "fn",
    "pub",
    "self",
    "value",
    "result",
    "config",
    "request",
    "response",
    "buffer",
    "index",
    "length",
    "name",
    "path",
    "state",
    "handler",
    "context",
    "error",
    "option",
    "string",
    "items",
    "count",
    "offset",
    "parse",
    "format",
    "render",
    "update",
    "client",
    "server",
    "token_count",
    "password_field",
    "secret_sauce",
    "keyboard",
    "tokenize",
    "api",
    "key",
    "map",
    "filter",
    "collect",
    "iter",
    "into",
];

/// Source code: short lines, identifiers, some words that only sound like secrets. About `bytes` long.
pub fn source_code(bytes: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut out = String::with_capacity(bytes + 100);
    while out.len() < bytes {
        for _ in 0..rng.below(4) {
            out.push_str("    ");
        }
        for i in 0..2 + rng.below(8) {
            if i > 0 {
                out.push([' ', '_', '.', ' ', '('][rng.below(5)]);
            }
            out.push_str(rng.pick(WORDS));
        }
        out.push_str([";\n", " {\n", ",\n", ")\n", "\n"][rng.below(5)]);
    }
    out
}

/// One enormous line, as in a minified script.
pub fn minified(bytes: usize, seed: u64) -> String {
    source_code(bytes, seed).replace('\n', "").replace("    ", "")
}

/// What a lockfile adds for each package: a name, a version and a long checksum.
pub fn lockfile(packages: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut out = String::new();
    for i in 0..packages {
        let name = format!("{}-{}", rng.pick(WORDS), i);
        out.push_str(&format!(
            "    \"node_modules/{name}\": {{\n      \"version\": \"{}.{}.{}\",\n      \"resolved\": \"https://registry.npmjs.org/{name}/-/{name}-1.0.0.tgz\",\n      \"integrity\": \"sha512-{}==\"\n    }},\n",
            rng.below(9),
            rng.below(30),
            rng.below(30),
            rng.base64(86)
        ));
    }
    out
}

/// Settings files full of names that sound like secrets, with values that are not: references, placeholders, paths.
pub fn settings(lines: usize, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let names =
        ["password", "api_key", "secret", "token", "db_password", "private_key_path", "client_secret", "passphrase", "timeout", "name"];
    let values =
        ["${PASSWORD}", "changeme", "<your token here>", "/etc/ssl/key.pem", "true", "30", "process.env.TOKEN", "\"\"", "xxxxxxxx"];
    let mut out = String::new();
    for _ in 0..lines {
        out.push_str(&format!("{}: {}\n", rng.pick(&names), rng.pick(&values)));
    }
    out
}

/// Puts `secret` into `text` every `every` bytes, at the start of a line.
pub fn with_secrets(text: &str, secrets: &[String], every: usize) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / every.max(1) * 64);
    let (mut next, mut n) = (every, 0);
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if out.len() >= next && !secrets.is_empty() {
            out.push_str(&format!("{}\n", secrets[n % secrets.len()]));
            (next, n) = (out.len() + every, n + 1);
        }
    }
    out
}
