//! Textnormalisering av innehåll (inte sökvägar) så att `rg` hittar det man förväntar
//! sig (FR-06). All text som `writer` skriver går genom funktionerna här; varje regel
//! styrs av en nyckel i `[normalize]` ([`NormalizeConfig`]). Normaliseringen påverkar
//! aldrig `source_path` eller `source_url`.
//!
//! Regler, i den ordning de tillämpas:
//!
//! 1. `remove_soft_hyphens`: mjuka bindestreck (U+00AD) tas bort.
//! 2. `remove_zero_width`: nollbreddstecken (U+200B–U+200D, U+2060, U+FEFF) tas bort.
//! 3. `expand_ligatures`: `ﬀ ﬁ ﬂ ﬃ ﬄ ﬅ ﬆ` → `ff fi fl ffi ffl st st`.
//! 4. `nfc`: Unicode NFC (efter ligaturerna, som NFC inte rör).
//! 5. `join_paragraph_lines` (stycken, rubriker, listpunkter): radbrytningar och följder
//!    av blanktecken blir ett mellanslag, så att varje stycke blir en rad. Hårda
//!    mellanslag (U+00A0, U+202F, U+2007) lämnas, eftersom de skiljer siffergrupper
//!    (`2 500`).
//! 6. `dehyphenate` (stycken): avstavning över radbrytning slås ihop när den kan avgöras
//!    säkert, se [`dehyphenate`].
//! 7. `join_table_cell_lines` (tabellceller): radbrytningar i en cell blir mellanslag.
//!    Avstängd skrivs radbrytningen som `<br>` (en Markdown-tabellrad får inte brytas).

use unicode_normalization::UnicodeNormalization;

pub use crate::config::NormalizeConfig;

/// Ord som följer ett svenskt (eller engelskt) "hängande" bindestreck: `för- och
/// nackdelar`, `in- respektive utlämning`. Före dem slås bindestrecket aldrig ihop.
pub const SUSPENDED_HYPHEN_WORDS: &[&str] = &[
    "och",
    "eller",
    "samt",
    "respektive",
    "resp",
    "till",
    "som",
    "men",
    "utan",
    "plus",
    "and",
    "or",
    "to",
];

fn is_zero_width(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
}

fn ligature(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{FB00}' => "ff",
        '\u{FB01}' => "fi",
        '\u{FB02}' => "fl",
        '\u{FB03}' => "ffi",
        '\u{FB04}' => "ffl",
        '\u{FB05}' | '\u{FB06}' => "st",
        _ => return None,
    })
}

/// Teckenreglerna 1–4 (ingen ändring av radbrytningar).
pub fn normalize(s: &str, cfg: &NormalizeConfig) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if cfg.remove_soft_hyphens && c == '\u{00AD}' {
            continue;
        }
        if cfg.remove_zero_width && is_zero_width(c) {
            continue;
        }
        match ligature(c).filter(|_| cfg.expand_ligatures) {
            Some(l) => out.push_str(l),
            None => out.push(c),
        }
    }
    if cfg.nfc { out.nfc().collect() } else { out }
}

/// Blanktecken som slås ihop (inte hårda mellanslag).
fn is_breaking_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{00A0}' | '\u{202F}' | '\u{2007}')
}

/// Alla följder av (brytande) blanktecken, även radbrytningar, blir ett mellanslag.
pub fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending = false;
    for c in s.chars() {
        if is_breaking_space(c) {
            pending = !out.is_empty();
        } else {
            if pending {
                out.push(' ');
                pending = false;
            }
            out.push(c);
        }
    }
    out
}

/// Rader trimmade, tomma rader borttagna.
fn trimmed_lines(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Ett stycke (även rubrik och listpunkt): regel 1–6.
pub fn paragraph(s: &str, cfg: &NormalizeConfig) -> String {
    let s = normalize(s, cfg);
    let s = if cfg.join_paragraph_lines {
        collapse_whitespace(&s)
    } else {
        trimmed_lines(&s)
    };
    if cfg.dehyphenate { dehyphenate(&s) } else { s }
}

/// En tabellcell: regel 1–4 och 7. Resultatet är alltid en rad.
pub fn table_cell(s: &str, cfg: &NormalizeConfig) -> String {
    let s = normalize(s, cfg);
    if cfg.join_table_cell_lines {
        collapse_whitespace(&s)
    } else {
        trimmed_lines(&s).replace('\n', "<br>")
    }
}

/// Säker avstavning: `<gemen><gemen>-` följt av **ett** blanktecken eller en
/// radbrytning och ett ord som börjar med gemen slås ihop (`doku- ment` → `dokument`,
/// `doku-\nment` → `dokument`). Det är så avstavning över radbrytning ser ut efter att
/// raderna slagits ihop (Docling skarvar PDF-rader med mellanslag).
///
/// Ingen ihopslagning när
/// - ordet efter är ett av [`SUSPENDED_HYPHEN_WORDS`] (svenskt hängande bindestreck:
///   `för- och nackdelar`, `in- respektive utlämning`, `höst- till vårtermin`),
/// - ordet före är kortare än två bokstäver (`e- post`) eller slutar på versal/siffra,
/// - ordet efter börjar med versal eller siffra (`Syd- Amerika`, `1- 2`),
/// - bindestrecket står direkt mot nästa ord (`e-post`, ett vanligt sammansatt ord).
pub fn dehyphenate(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '-' && joinable(&chars, i) {
            // Hoppa över bindestrecket och blanktecknen efter det.
            i += 1;
            while i < chars.len() && is_breaking_space(chars[i]) {
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn joinable(chars: &[char], hyphen: usize) -> bool {
    // Ordet före: minst två bokstäver, sista är gemen.
    let before = |k: usize| hyphen.checked_sub(k).and_then(|j| chars.get(j)).copied();
    let (Some(b1), Some(b2)) = (before(1), before(2)) else {
        return false;
    };
    if !(b1.is_lowercase() && b2.is_alphabetic()) {
        return false;
    }
    // Precis ett blanktecken (eller en radbrytning, ev. med \r) efter bindestrecket.
    let mut j = hyphen + 1;
    match chars.get(j) {
        Some('\n') => j += 1,
        Some('\r') if chars.get(j + 1) == Some(&'\n') => j += 2,
        Some(c) if is_breaking_space(*c) => j += 1,
        _ => return false,
    }
    // Ordet efter: börjar med gemen och är inget hängande-bindestrecksord.
    let word: String = chars[j..]
        .iter()
        .take_while(|c| c.is_alphabetic())
        .collect();
    let Some(first) = word.chars().next() else {
        return false;
    };
    first.is_lowercase() && !SUSPENDED_HYPHEN_WORDS.contains(&word.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> NormalizeConfig {
        NormalizeConfig::default()
    }

    fn none() -> NormalizeConfig {
        NormalizeConfig {
            nfc: false,
            expand_ligatures: false,
            remove_soft_hyphens: false,
            remove_zero_width: false,
            join_paragraph_lines: false,
            dehyphenate: false,
            join_table_cell_lines: false,
        }
    }

    #[test]
    fn fr06_nfc_is_applied_and_can_be_disabled() {
        let nfd = "Projekto\u{0308}versikt";
        assert_eq!(normalize(nfd, &all()), "Projektöversikt");
        let off = NormalizeConfig {
            nfc: false,
            ..all()
        };
        assert_eq!(normalize(nfd, &off), nfd);
    }

    #[test]
    fn fr06_ligatures_are_expanded() {
        let s = "e\u{FB00}ekt \u{FB01}nansiering \u{FB02}öde \u{FB03}x \u{FB04}y \u{FB05} \u{FB06}";
        assert_eq!(
            normalize(s, &all()),
            "effekt finansiering flöde ffix ffly st st"
        );
        let off = NormalizeConfig {
            expand_ligatures: false,
            ..all()
        };
        assert_eq!(normalize("\u{FB01}", &off), "\u{FB01}");
    }

    #[test]
    fn fr06_soft_hyphens_are_removed() {
        assert_eq!(normalize("doku\u{00AD}ment", &all()), "dokument");
        let off = NormalizeConfig {
            remove_soft_hyphens: false,
            ..all()
        };
        assert_eq!(normalize("doku\u{00AD}ment", &off), "doku\u{00AD}ment");
    }

    #[test]
    fn fr06_zero_width_characters_are_removed() {
        let s = "Rä\u{200B}k\u{200C}s\u{200D}m\u{2060}ör\u{FEFF}gås";
        assert_eq!(normalize(s, &all()), "Räksmörgås");
        let off = NormalizeConfig {
            remove_zero_width: false,
            ..all()
        };
        assert_eq!(normalize(s, &off), s);
    }

    #[test]
    fn fr06_paragraph_is_one_line() {
        assert_eq!(
            paragraph("  rad ett\nrad  två\r\n\n\trad tre ", &all()),
            "rad ett rad två rad tre"
        );
        // Hårda mellanslag i belopp lämnas.
        assert_eq!(
            paragraph("2\u{00A0}500 kronor", &all()),
            "2\u{00A0}500 kronor"
        );
        let off = NormalizeConfig {
            join_paragraph_lines: false,
            ..all()
        };
        assert_eq!(paragraph(" rad ett \n\n rad två", &off), "rad ett\nrad två");
    }

    #[test]
    fn fr06_safe_dehyphenation() {
        let cfg = all();
        assert_eq!(paragraph("doku-\nment", &cfg), "dokument");
        assert_eq!(paragraph("doku- ment", &cfg), "dokument");
        assert_eq!(
            paragraph("leverans- villkoren gäller", &cfg),
            "leveransvillkoren gäller"
        );
        // Hängande bindestreck i svenskan.
        for s in [
            "för- och nackdelar",
            "för- eller nackdelar",
            "in- samt utlämning",
            "in- respektive utlämning",
            "höst- till vårterminen",
            "sjuk- som friskvård",
        ] {
            assert_eq!(paragraph(s, &cfg), s, "{s}");
        }
        // Inte säkert: versal, siffra, kort ord före, inget blanktecken.
        for s in [
            "Syd- Amerika",
            "sidorna 1- 2",
            "e- post",
            "e-post",
            "ABC- def",
        ] {
            assert_eq!(paragraph(s, &cfg), collapse_whitespace(s), "{s}");
        }
        let off = NormalizeConfig {
            dehyphenate: false,
            ..all()
        };
        assert_eq!(paragraph("doku- ment", &off), "doku- ment");
    }

    #[test]
    fn fr06_table_cells_are_one_line() {
        assert_eq!(
            table_cell("Höj- och\nsänkbart\n bord", &all()),
            "Höj- och sänkbart bord"
        );
        let off = NormalizeConfig {
            join_table_cell_lines: false,
            ..all()
        };
        assert_eq!(table_cell("a\n b", &off), "a<br>b");
    }

    #[test]
    fn fr06_everything_off_leaves_text_unchanged_except_line_trim() {
        let s = "\u{FB01}\u{00AD}\u{200B}o\u{0308}";
        assert_eq!(normalize(s, &none()), s);
    }
}
