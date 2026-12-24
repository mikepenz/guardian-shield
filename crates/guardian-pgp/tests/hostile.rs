//! Damaged input must be refused or ignored, never crash.

use guardian_pgp::{Key, Signature, Verifier};

/// Signature and key file.
const PAIRS: &[(&str, &str)] = &[
    ("rsa2048", "rsa2048"),
    ("rsa1024", "rsa1024"),
    ("dsa2048", "dsa2048"),
    ("dsa1024", "dsa1024"),
    ("ed25519", "ed25519"),
    ("nistp256", "nistp256"),
    ("nistp521", "nistp521"),
    ("subkey", "subkey"),
    ("revsub", "revsub"),
    ("inside", "expiry"),
];

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn dearmored(name: &str) -> Vec<u8> {
    use base64::Engine;
    let text = String::from_utf8(file(name)).unwrap();
    let lines = text.lines().skip_while(|l| !l.is_empty()).filter(|l| !l.starts_with(['-', '=']));
    base64::engine::general_purpose::STANDARD.decode(lines.collect::<String>()).unwrap()
}

/// Small and repeatable, so a failure can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn mutate(input: &[u8], random: &mut Random) -> Vec<u8> {
    let mut out = input.to_vec();
    for _ in 0..=random.below(4) {
        if out.is_empty() {
            break;
        }
        let at = random.below(out.len());
        match random.below(6) {
            0 => out.truncate(at),
            1 => out[at] ^= 1 << random.below(8),
            // Lengths are where parsers break.
            2 => out[at] = [0, 1, 0x7f, 0x80, 0xc0, 0xfe, 0xff][random.below(7)],
            3 => {
                let end = (at + random.below(64)).min(out.len());
                out.drain(at..end);
            }
            4 => {
                let end = (at + random.below(64)).min(out.len());
                let piece = out[at..end].to_vec();
                out.splice(at..at, piece);
            }
            _ => out.insert(at, random.below(256) as u8),
        }
    }
    out
}

/// Parses whatever survives and runs it all the way through a check.
fn run(signature: &[u8], key: &[u8]) {
    let keys = Key::parse(key);
    let Ok(signatures) = Signature::parse(signature) else { return };
    for signature in &signatures {
        keys.iter().for_each(|k| {
            k.matches(signature);
            k.bits(signature);
        });
        if let Ok(mut verifier) = Verifier::new(signature) {
            verifier.update(b"guardian fixture\nsecond line\n");
            let _ = verifier.finish(&keys);
        }
    }
}

#[test]
fn truncated_and_mutated() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for (signed, signer) in PAIRS {
        let (signature, key) = (dearmored(&format!("{signed}.sig.asc")), dearmored(&format!("{signer}.key.asc")));
        for end in 0..signature.len() {
            run(&signature[..end], &key);
        }
        for end in (0..key.len()).step_by(3) {
            run(&signature, &key[..end]);
        }
        for _ in 0..600 {
            run(&mutate(&signature, &mut random), &key);
            run(&signature, &mutate(&key, &mut random));
        }
        for _ in 0..100 {
            run(&mutate(&file(&format!("{signed}.sig.asc")), &mut random), &mutate(&file(&format!("{signer}.key.asc")), &mut random));
        }
    }
    for _ in 0..2000 {
        let noise: Vec<u8> = (0..random.below(400)).map(|i| if i == 0 { 0xc2 } else { random.below(256) as u8 }).collect();
        run(&noise, &noise);
    }
}

#[test]
fn size_limits() {
    let signature = file("ed25519.sig.asc");
    assert!(Signature::parse(&[signature.as_slice(), &[b'\n'; 70_000]].concat()).is_err());
    assert!(Signature::parse(&signature.repeat(9)).is_err());
    assert_eq!(Signature::parse(&signature.repeat(8)).unwrap().len(), 8);
    let key = dearmored("ed25519.key.asc");
    // Marker packets, more than are read.
    assert!(Key::parse(&[key.as_slice(), &[0xca, 0].repeat(20_001)].concat()).is_empty());
    assert!(Key::parse(&key.repeat(17)).is_empty());
    assert!(Key::parse(&vec![0xca; 5 * 1024 * 1024]).is_empty());
}
