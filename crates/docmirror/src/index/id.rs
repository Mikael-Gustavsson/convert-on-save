//! Slumpade ID:n för dokument och assets (FR-12).
//!
//! 128 bitar från operativsystemets CSPRNG (`getrandom`), kodade som 26 tecken gemen
//! Crockford base32 (`0123456789abcdefghjkmnpqrstvwxyz`, utan `i l o u`). Bitarna kodas
//! från den mest signifikanta biten och utfylls med två nollbitar **sist**, så att det
//! första tecknet (och därmed shard-katalogen `_assets/<två tecken>/`) är jämnt fördelat.
//! Ett genererat id slutar därför alltid på ett av `0 4 8 c g m r w`; [`Id::parse`]
//! godtar ändå alla tecken ur alfabetet på sista platsen.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

/// Crockford base32, gemener.
pub const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Fel vid tolkning eller generering av ett id.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IdError {
    /// Fel längd.
    #[error("invalid id `{0}`: expected 26 characters")]
    Length(String),
    /// Tecken utanför alfabetet (även versaler).
    #[error("invalid id `{0}`: only lowercase Crockford base32 (0-9 a-z without i l o u) allowed")]
    Alphabet(String),
    /// Slumptalskällan misslyckades.
    #[error("random number generator failed: {0}")]
    Random(String),
}

/// Ett dokument- eller asset-id: 26 tecken gemen Crockford base32.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id([u8; Id::LEN]);

impl Id {
    /// Antal tecken i ett id.
    pub const LEN: usize = 26;

    /// Genererar ett nytt id från 128 bitar ur operativsystemets CSPRNG.
    pub fn generate() -> Result<Self, IdError> {
        let mut buf = [0u8; 16];
        getrandom::fill(&mut buf).map_err(|e| IdError::Random(e.to_string()))?;
        Ok(Self::from_bits(u128::from_be_bytes(buf)))
    }

    /// Kodar 128 bitar (mest signifikanta först, två nollbitar utfyllnad sist).
    pub fn from_bits(bits: u128) -> Self {
        let mut out = [0u8; Self::LEN];
        for (i, slot) in out.iter_mut().enumerate().take(Self::LEN - 1) {
            let shift = 123 - 5 * i as u32;
            *slot = ALPHABET[((bits >> shift) & 31) as usize];
        }
        out[Self::LEN - 1] = ALPHABET[((bits & 7) << 2) as usize];
        Self(out)
    }

    /// Tolkar och validerar ett id (exakt 26 tecken ur alfabetet, bara gemener).
    pub fn parse(s: &str) -> Result<Self, IdError> {
        let bytes = s.as_bytes();
        if bytes.len() != Self::LEN {
            return Err(IdError::Length(s.to_owned()));
        }
        if !bytes.iter().all(|b| ALPHABET.contains(b)) {
            return Err(IdError::Alphabet(s.to_owned()));
        }
        let mut out = [0u8; Self::LEN];
        out.copy_from_slice(bytes);
        Ok(Self(out))
    }

    /// Id:t som sträng.
    pub fn as_str(&self) -> &str {
        // Alla byte kommer ur ALPHABET (ASCII), så omvandlingen kan inte misslyckas.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// Shard-katalogen: de två första tecknen.
    pub fn shard(&self) -> &str {
        &self.as_str()[..2]
    }

    /// De `n` första tecknen (t.ex. 6 för kollisionssuffix). `n` begränsas till 26.
    pub fn prefix(&self, n: usize) -> &str {
        &self.as_str()[..n.min(Self::LEN)]
    }

    /// Sökvägen till asset-filen relativt `DST`: `_assets/<shard>/<id>.<ext>`.
    pub fn asset_path(&self, ext: &str) -> String {
        format!(
            "{}/{}/{}.{ext}",
            crate::paths::ASSETS_DIR,
            self.shard(),
            self
        )
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({})", self.as_str())
    }
}

impl FromStr for Id {
    type Err = IdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn fr12_generated_ids_have_correct_format() {
        for _ in 0..1000 {
            let id = Id::generate().unwrap();
            let s = id.as_str();
            assert_eq!(s.len(), 26);
            assert!(s.bytes().all(|b| ALPHABET.contains(&b)));
            assert!(!s.contains(['i', 'l', 'o', 'u']));
            assert!("048cgmrw".contains(&s[25..]));
            assert_eq!(Id::parse(s).unwrap(), id);
        }
    }

    #[test]
    fn fr12_100k_ids_are_unique_and_spread_over_shards() {
        let mut seen = HashSet::new();
        let mut first_chars = HashSet::new();
        for _ in 0..100_000 {
            let id = Id::generate().unwrap();
            first_chars.insert(id.as_str().as_bytes()[0]);
            assert!(seen.insert(id), "duplicate id {id}");
        }
        // Utfyllnaden ligger sist, så alla 32 tecken förekommer först.
        assert_eq!(first_chars.len(), 32);
    }

    #[test]
    fn encoding_is_msb_first() {
        assert_eq!(Id::from_bits(0).as_str(), "0".repeat(26));
        assert_eq!(
            Id::from_bits(u128::MAX).as_str(),
            format!("{}w", "z".repeat(25))
        );
        assert_eq!(
            Id::from_bits(1 << 127).as_str(),
            format!("g{}", "0".repeat(25))
        );
        assert_eq!(Id::from_bits(1).as_str(), format!("{}4", "0".repeat(25)));
    }

    #[test]
    fn parse_rejects_invalid() {
        assert!(matches!(Id::parse("abc"), Err(IdError::Length(_))));
        let upper = "3FQ7K2M9X4HD8NWR1C6VBT0YZA";
        assert!(matches!(Id::parse(upper), Err(IdError::Alphabet(_))));
        let with_i = "3fq7k2m9x4hd8nwr1c6vbt0yzi";
        assert!(matches!(Id::parse(with_i), Err(IdError::Alphabet(_))));
        assert!(Id::parse("3fq7k2m9x4hd8nwr1c6vbt0yza").is_ok());
    }

    #[test]
    fn fr12_shard_and_asset_path() {
        let id = Id::parse("3fq7k2m9x4hd8nwr1c6vbt0yza").unwrap();
        assert_eq!(id.shard(), "3f");
        assert_eq!(id.prefix(6), "3fq7k2");
        assert_eq!(
            id.asset_path("svg"),
            "_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg"
        );
    }

    #[test]
    fn serde_round_trip() {
        let id = Id::generate().unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{id}\""));
        assert_eq!(serde_json::from_str::<Id>(&json).unwrap(), id);
        assert!(serde_json::from_str::<Id>("\"nope\"").is_err());
    }
}
