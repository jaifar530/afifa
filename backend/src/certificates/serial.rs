// SPDX-License-Identifier: AGPL-3.0-or-later

//! Certificate serials: `AF-` + 10 characters of Crockford base32 (no I, L, O, U) carrying
//! 50 random bits, shown as `AF-XXXXX-XXXXX`. Not sequential, so serials cannot be enumerated.
//!
//! Stored form: upper case without hyphens, `AFXXXXXXXXXX` (12 characters).
//! Input typed on the public page is normalised: case-insensitive, hyphens and spaces ignored,
//! `O` → `0`, `I`/`L` → `1`, Arabic-Indic digits accepted.

use rand::RngCore;

pub const PREFIX: &str = "AF";
pub const BODY_CHARS: usize = 10;
pub const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A new random serial in stored form (`AFXXXXXXXXXX`).
pub fn generate() -> String {
    generate_with(&mut rand::rngs::OsRng)
}

/// Same as [`generate`] with a given source of randomness (tests).
pub fn generate_with<R: RngCore + ?Sized>(rng: &mut R) -> String {
    let bits = rng.next_u64() & ((1u64 << 50) - 1);
    let mut out = String::with_capacity(PREFIX.len() + BODY_CHARS);
    out.push_str(PREFIX);
    for i in (0..BODY_CHARS).rev() {
        let idx = ((bits >> (i * 5)) & 0x1F) as usize;
        out.push(ALPHABET[idx] as char);
    }
    out
}

/// `AFK7QXM2PD4T` → `AF-K7QXM-2PD4T`. Input that is not a stored serial is returned unchanged.
pub fn display(stored: &str) -> String {
    match normalize(stored) {
        Some(s) => format!("{}-{}-{}", &s[..2], &s[2..7], &s[7..]),
        None => stored.to_string(),
    }
}

/// Normalise a typed serial to its stored form, or `None` if it cannot be one.
/// The `AF` prefix is optional on input.
pub fn normalize(input: &str) -> Option<String> {
    let mut chars = String::with_capacity(16);
    for c in input.chars() {
        let c = match c {
            '٠'..='٩' => char::from_u32('0' as u32 + (c as u32 - '٠' as u32))?,
            '۰'..='۹' => char::from_u32('0' as u32 + (c as u32 - '۰' as u32))?,
            _ => c,
        };
        if c.is_whitespace()
            || matches!(
                c,
                '-' | '‐' | '‑' | '–' | '—' | '_' | '\u{200E}' | '\u{200F}'
            )
        {
            continue;
        }
        let c = c.to_ascii_uppercase();
        let c = match c {
            'O' => '0',
            'I' | 'L' => '1',
            _ => c,
        };
        if !c.is_ascii() {
            return None;
        }
        chars.push(c);
    }
    let body = if chars.len() == PREFIX.len() + BODY_CHARS && chars.starts_with(PREFIX) {
        &chars[PREFIX.len()..]
    } else if chars.len() == BODY_CHARS {
        &chars[..]
    } else {
        return None;
    };
    if !body.bytes().all(|b| ALPHABET.contains(&b)) {
        return None;
    }
    Some(format!("{PREFIX}{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn generated_serials_have_the_documented_shape() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2000 {
            let s = generate_with(&mut rng);
            assert_eq!(s.len(), 12, "{s}");
            assert!(s.starts_with("AF"));
            for b in s[2..].bytes() {
                assert!(ALPHABET.contains(&b), "{s}");
                assert!(!b"ILOU".contains(&b), "{s}");
            }
            assert_eq!(normalize(&s).as_deref(), Some(s.as_str()));
            assert!(seen.insert(s));
        }
        // OS randomness works too.
        assert_eq!(generate().len(), 12);
    }

    #[test]
    fn fifty_bits_map_onto_ten_characters() {
        struct Fixed(u64);
        impl RngCore for Fixed {
            fn next_u32(&mut self) -> u32 {
                self.0 as u32
            }
            fn next_u64(&mut self) -> u64 {
                self.0
            }
            fn fill_bytes(&mut self, _: &mut [u8]) {}
            fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), rand::Error> {
                Ok(())
            }
        }
        assert_eq!(generate_with(&mut Fixed(0)), "AF0000000000");
        assert_eq!(generate_with(&mut Fixed(u64::MAX)), "AFZZZZZZZZZZ");
        assert_eq!(generate_with(&mut Fixed(31)), "AF000000000Z");
        assert_eq!(generate_with(&mut Fixed(32)), "AF0000000010");
    }

    #[test]
    fn display_form() {
        assert_eq!(display("AFK7QXM2PD4T"), "AF-K7QXM-2PD4T");
        assert_eq!(display("af-k7qxm-2pd4t"), "AF-K7QXM-2PD4T");
        assert_eq!(display("hello"), "hello");
        // Ten letters can be a serial once look-alikes are mapped: «not a serial» is one.
        assert_eq!(display("not a serial"), "AF-N0TAS-ER1A1");
    }

    #[test]
    fn typed_input_is_normalised() {
        let want = Some("AFK7QXM2PD4T".to_string());
        assert_eq!(normalize("AF-K7QXM-2PD4T"), want);
        assert_eq!(normalize("af-k7qxm-2pd4t"), want);
        assert_eq!(normalize(" AF K7QXM 2PD4T "), want);
        assert_eq!(normalize("K7QXM2PD4T"), want);
        assert_eq!(normalize("k7qxm-2pd4t"), want);
        assert_eq!(normalize("AF–K7QXM–2PD4T"), want); // en dashes from a phone keyboard
                                                       // Look-alikes: O → 0, I and L → 1.
        assert_eq!(normalize("AF-ABCDO-1I1L0"), Some("AFABCD011110".into()));
        // Arabic-Indic digits.
        assert_eq!(normalize("AF-K٧QXM-٢PD٤T"), want);
    }

    #[test]
    fn malformed_input_is_refused() {
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("AF-K7QXM-2PD4"), None); // 9 characters
        assert_eq!(normalize("AF-K7QXM-2PD4TT"), None); // 11 characters
        assert_eq!(normalize("AF-K7QXM-2PD4U"), None); // U is not in the alphabet
        assert_eq!(normalize("BF-K7QXM-2PD4T"), None);
        assert_eq!(normalize("AF-K7QXM-2PD4*"), None);
        assert_eq!(normalize("AF-ك7QXM-2PD4T"), None);
        // The builder's sample serial can never be a real one (L is not in the alphabet,
        // and normalising it yields a different, unrelated body).
        assert_ne!(normalize("AF-SAMPL-E0000"), Some("AFSAMPLE0000".into()));
    }
}
