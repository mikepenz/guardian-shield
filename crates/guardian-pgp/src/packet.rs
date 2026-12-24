//! Armor and packet framing.

use base64::{Engine, engine::general_purpose::STANDARD};
use std::borrow::Cow;

/// The binary form of `input`, which is binary already or one or more armored blocks of the kind `label`.
pub fn binary<'a>(input: &'a [u8], label: &str) -> Option<Cow<'a, [u8]>> {
    // Every packet starts with the high bit set, armor is ASCII.
    if input.first().is_some_and(|b| b & 0x80 != 0) {
        return Some(input.into());
    }
    let (begin, end) = (format!("-----BEGIN PGP {label}-----"), format!("-----END PGP {label}-----"));
    let mut out = Vec::new();
    let mut lines = input.split(|b| *b == b'\n').map(<[u8]>::trim_ascii);
    while lines.any(|l| l == begin.as_bytes()) {
        // Armor headers end at the first empty line.
        lines.find(|l| l.is_empty())?;
        let mut text = Vec::new();
        loop {
            let line = lines.next()?;
            if line == end.as_bytes() {
                break;
            }
            // The optional CRC proves nothing.
            if !line.starts_with(b"=") {
                text.extend_from_slice(line);
            }
        }
        STANDARD.decode_vec(&text, &mut out).ok()?;
    }
    (!out.is_empty()).then(|| out.into())
}

/// Reads big-endian fields. Everything is `None` when the input ends too early.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array().map(u8::from_be_bytes)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_be_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_be_bytes)
    }

    /// A multiprecision integer without its leading zeros.
    pub fn mpi(&mut self) -> Option<&'a [u8]> {
        let bits = usize::from(self.u16()?);
        let value = self.take(bits.div_ceil(8))?;
        Some(&value[value.iter().take_while(|b| **b == 0).count()..])
    }

    /// The next packet's tag and body. Partial and open-ended lengths belong to messages, not to keys or signatures.
    pub fn packet(&mut self) -> Option<(u8, &'a [u8])> {
        let head = self.u8()?;
        if head & 0x80 == 0 {
            return None;
        }
        let (tag, length) = if head & 0x40 != 0 {
            let length = match self.u8()? {
                first @ 0..=191 => u32::from(first),
                first @ 192..=223 => (u32::from(first - 192) << 8) + u32::from(self.u8()?) + 192,
                255 => self.u32()?,
                _ => return None,
            };
            (head & 0x3f, length)
        } else {
            let length = match head & 3 {
                0 => u32::from(self.u8()?),
                1 => u32::from(self.u16()?),
                2 => self.u32()?,
                _ => return None,
            };
            ((head >> 2) & 0x0f, length)
        };
        Some((tag, self.take(usize::try_from(length).ok()?)?))
    }

    /// The next signature subpacket, type byte included. Its lengths are not the ones packets use.
    pub fn subpacket(&mut self) -> Option<&'a [u8]> {
        let length = match self.u8()? {
            first @ 0..=191 => u32::from(first),
            255 => self.u32()?,
            first => (u32::from(first - 192) << 8) + u32::from(self.u8()?) + 192,
        };
        self.take(usize::try_from(length).ok()?)
    }
}
