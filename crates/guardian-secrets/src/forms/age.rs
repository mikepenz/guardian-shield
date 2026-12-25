//! age: its secret keys, also those made for after quantum computers. They end in a checksum.

use super::*;

/// The 32 characters that the keys are written in.
const DIGITS: &str = "QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L";

/// The checksum of the Bech32 form, 1 if it is right. `start` ends with the `1` that parts the name from the data.
pub(super) fn sum(start: &str, data: &str) -> u32 {
    const GENERATOR: [u32; 5] = [0x3b6a_57b2, 0x2650_8e6d, 0x1ea1_19fa, 0x3d42_33dd, 0x2a14_62b3];
    let name = start.trim_end_matches('1').bytes().map(|b| b.to_ascii_lowercase());
    let spread = name.clone().map(|b| b >> 5).chain([0]).chain(name.map(|b| b & 31));
    let values = spread.chain(data.chars().filter_map(|c| DIGITS.find(c).map(|i| i as u8)));
    values.fold(1, |sum: u32, value| {
        let top = sum >> 25;
        let next = ((sum & 0x1ff_ffff) << 5) ^ u32::from(value);
        GENERATOR.iter().enumerate().fold(next, |n, (i, g)| if top >> i & 1 == 1 { n ^ g } else { n })
    })
}

pub(super) const ISSUER: Issuer = Issuer::stops(
    "",
    &[Form::token(
        "age secret key",
        &["AGE-SECRET-KEY-1", "AGE-SECRET-KEY-PQ-1"],
        |b| DIGITS.as_bytes().contains(&b),
        |t| (t.rest.len() == 58).then(|| sum(t.start, t.rest) == 1),
    )],
);
