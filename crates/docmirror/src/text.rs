//! Textnormalisering av innehåll (inte sökvägar) så att `rg` hittar det man förväntar sig.
//!
//! All text som `writer` skriver går genom [`normalize`]. I WP4 görs bara Unicode NFC
//! (styrs av `normalize.nfc`); övriga regler i [`NormalizeConfig`] (ligaturer, mjuka
//! bindestreck, nollbreddstecken, ett stycke per rad, avstavning) implementeras i WP5.
//! Normaliseringen påverkar aldrig `source_path` eller `source_url`.

use unicode_normalization::UnicodeNormalization;

pub use crate::config::NormalizeConfig;

/// Normaliserar en text enligt reglerna i `cfg`.
pub fn normalize(s: &str, cfg: &NormalizeConfig) -> String {
    if cfg.nfc {
        s.nfc().collect()
    } else {
        s.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr06_nfc_is_applied_and_can_be_disabled() {
        let nfd = "Projekto\u{0308}versikt";
        let cfg = NormalizeConfig::default();
        assert_eq!(normalize(nfd, &cfg), "Projektöversikt");
        let off = NormalizeConfig {
            nfc: false,
            ..NormalizeConfig::default()
        };
        assert_eq!(normalize(nfd, &off), nfd);
    }
}
