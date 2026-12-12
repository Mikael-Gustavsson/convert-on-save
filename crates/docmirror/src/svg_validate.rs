//! Extraktion och validering av SVG från `svg-worker` (FR-09), samt `<metadata>`.
//!
//! - [`extract`] motsvarar Unlimited-SVG:s `re.search(r"<svg\b.*?</svg>", text,
//!   re.DOTALL)`: första `<svg` som följs av en ordgräns, fram till första `</svg>`
//!   därefter (lat matchning). Text före och efter (t.ex. förklaringar från modellen)
//!   ignoreras. Ingen regex-crate behövs: om den första förekomsten saknar ett
//!   avslutande `</svg>` saknar alla senare det också.
//! - [`validate`]: storleksgräns (`svg.max_svg_bytes`), välformad XML (`quick-xml`,
//!   kontroll av sluttaggar, attribut och entiteter; bara XML:s fördefinierade
//!   entiteter och teckenreferenser godtas, som i `xml.etree.ElementTree`), exakt ett
//!   rotelement och att det heter `svg` (lokalt namn).
//! - [`insert_metadata`] lägger `<metadata>` med asset-id och `docmirror`-version
//!   direkt efter rotens starttagg (invariant 14 i docs/kontrakt/utdata.md). Källan skrivs aldrig in.

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use thiserror::Error;

/// Varför en SVG underkändes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SvgError {
    /// Svaret innehåller ingen komplett `<svg …>…</svg>`.
    #[error("no complete <svg>…</svg> in the response")]
    Missing,
    /// SVG:n är större än gränsen.
    #[error("SVG is {bytes} bytes, limit is {max}")]
    TooLarge {
        /// Storlek.
        bytes: usize,
        /// Gräns.
        max: u64,
    },
    /// Inte välformad XML.
    #[error("SVG is not well-formed XML: {0}")]
    Xml(String),
    /// Roten är inte `<svg>`.
    #[error("root element is <{0}>, not <svg>")]
    NotSvgRoot(String),
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// Första `<svg\b…</svg>` i svaret (se modulbeskrivningen).
pub fn extract(raw: &str) -> Option<&str> {
    let bytes = raw.as_bytes();
    let mut from = 0;
    while let Some(pos) = raw[from..].find("<svg") {
        let start = from + pos;
        let after = start + 4;
        // `\b` efter `svg`: nästa tecken får inte vara ett ordtecken.
        if bytes.get(after).is_none_or(|b| !is_word(*b)) {
            let end = raw[after..].find("</svg>")?;
            return Some(&raw[start..after + end + "</svg>".len()]);
        }
        from = after;
    }
    None
}

const PREDEFINED: [&str; 5] = ["lt", "gt", "amp", "apos", "quot"];

fn xml_err(e: impl std::fmt::Display) -> SvgError {
    SvgError::Xml(e.to_string())
}

/// Validerar en SVG och returnerar byteoffset direkt efter rotens starttagg.
fn check(svg: &str) -> Result<usize, SvgError> {
    let mut reader = Reader::from_str(svg);
    let mut depth = 0usize;
    let mut root_end: Option<usize> = None;
    let mut root_done = false;
    loop {
        let before = reader.buffer_position();
        let event = reader
            .read_event()
            .map_err(|e| SvgError::Xml(format!("{e} at byte {before}")))?;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                for a in e.attributes() {
                    a.map_err(xml_err)?
                        .normalized_value(XmlVersion::Implicit1_0)
                        .map_err(xml_err)?;
                }
                let empty = matches!(event, Event::Empty(_));
                if depth == 0 {
                    if root_done {
                        return Err(xml_err("more than one root element"));
                    }
                    let local = e.local_name();
                    let name = AsRef::<str>::as_ref(&local).to_owned();
                    if name != "svg" {
                        return Err(SvgError::NotSvgRoot(name));
                    }
                    if empty {
                        return Err(xml_err("empty <svg/> root"));
                    }
                    root_end =
                        Some(usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX));
                }
                if !empty {
                    depth += 1;
                }
            }
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| xml_err("unexpected end tag"))?;
                if depth == 0 {
                    root_done = true;
                }
            }
            Event::Text(t) if depth == 0 => {
                if !AsRef::<str>::as_ref(&t).trim().is_empty() {
                    return Err(xml_err("text outside the root element"));
                }
            }
            Event::GeneralRef(r) => {
                if depth == 0 {
                    return Err(xml_err("reference outside the root element"));
                }
                if r.is_char_ref() {
                    match r.resolve_char_ref() {
                        Ok(Some(_)) => {}
                        _ => return Err(xml_err("invalid character reference")),
                    }
                } else if !PREDEFINED.contains(&AsRef::<str>::as_ref(&r)) {
                    return Err(xml_err(format!(
                        "undefined entity &{};",
                        AsRef::<str>::as_ref(&r)
                    )));
                }
            }
            Event::CData(_) if depth == 0 => {
                return Err(xml_err("CDATA outside the root element"));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 {
        return Err(xml_err("unclosed elements at end of document"));
    }
    root_end.ok_or_else(|| xml_err("no root element"))
}

/// Validerar en extraherad SVG: storlek, välformad XML och `<svg>`-rot.
pub fn validate(svg: &str, max_bytes: u64) -> Result<(), SvgError> {
    if svg.len() as u64 > max_bytes {
        return Err(SvgError::TooLarge {
            bytes: svg.len(),
            max: max_bytes,
        });
    }
    check(svg).map(|_| ())
}

/// Extraherar och validerar SVG:n ur modellens svar.
pub fn extract_and_validate(raw: &str, max_bytes: u64) -> Result<String, SvgError> {
    let svg = extract(raw).ok_or(SvgError::Missing)?;
    validate(svg, max_bytes)?;
    Ok(svg.to_owned())
}

/// Lägger in `<metadata>` med asset-id och `docmirror`-version direkt efter rotens
/// starttagg. Innehållet är en JSON-rad (sökbar med `rg <id>`), XML-escapad.
pub fn insert_metadata(svg: &str, asset_id: &str, version: &str) -> Result<String, SvgError> {
    let at = check(svg)?;
    let json = serde_json::json!({"tool": "docmirror", "version": version, "asset": asset_id})
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut out = String::with_capacity(svg.len() + json.len() + 24);
    out.push_str(&svg[..at]);
    out.push_str("<metadata>");
    out.push_str(&json);
    out.push_str("</metadata>");
    out.push_str(&svg[at..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect x="1" y="1" width="8" height="8"/><text>A &amp; B &#229;</text></svg>"#;

    #[test]
    fn fr09_extract_like_unlimited_svg() {
        assert_eq!(extract(OK), Some(OK));
        // Text före och efter ignoreras.
        let chatty = format!("Här är SVG:n:\n```svg\n{OK}\n```\nKlart. </svg>");
        assert_eq!(extract(&chatty), Some(OK));
        // `<svgfoo` är inte en träff (ordgräns), nästa `<svg` är det.
        assert_eq!(extract(&format!("<svgfoo>{OK}")), Some(OK));
        // Saknat avslut.
        assert_eq!(extract(r#"<svg viewBox="0 0 1 1"><rect/>"#), None);
        assert_eq!(extract("ingen svg"), None);
        // Lat matchning: första </svg>.
        assert_eq!(extract("<svg>a</svg>b</svg>"), Some("<svg>a</svg>"));
        assert_eq!(extract("<svg\n>a</svg>"), Some("<svg\n>a</svg>"));
    }

    #[test]
    fn fr09_validate_ok_and_failures() {
        assert_eq!(validate(OK, 1_000_000), Ok(()));
        assert_eq!(
            extract_and_validate(&format!("svar: {OK} slut"), 1_000_000).unwrap(),
            OK
        );
        // Saknat avslutande </svg>.
        assert_eq!(
            extract_and_validate(r#"<svg><g><rect/></g>"#, 1_000_000),
            Err(SvgError::Missing)
        );
        // Oavslutade element inuti (mockens trasiga SVG).
        let broken = r#"<svg xmlns="http://www.w3.org/2000/svg"><g><rect x="1"></svg>"#;
        assert!(matches!(
            extract_and_validate(broken, 1_000_000),
            Err(SvgError::Xml(_))
        ));
        // Annan rot (svg i ett annat element: extraktionen tar bara svg-delen, men en
        // direkt validering underkänner roten).
        assert_eq!(
            validate(r#"<html><svg></svg></html>"#, 1_000_000),
            Err(SvgError::NotSvgRoot("html".into()))
        );
        // För stor.
        assert_eq!(
            validate(OK, 10),
            Err(SvgError::TooLarge {
                bytes: OK.len(),
                max: 10
            })
        );
        // Okänd entitet, trasigt attribut, två rötter.
        assert!(validate("<svg><text>&nbsp;</text></svg>", 1000).is_err());
        assert!(validate(r#"<svg a="1" a="2"></svg>"#, 1000).is_err());
        assert!(validate("<svg></svg><svg></svg>", 1000).is_err());
        assert!(validate("<svg/>", 1000).is_err());
        // Namnrymdsprefix godtas.
        assert_eq!(
            validate(
                r#"<s:svg xmlns:s="http://www.w3.org/2000/svg"><s:g/></s:svg>"#,
                1000
            ),
            Ok(())
        );
    }

    #[test]
    fn fr09_metadata_inserted_after_root_start_tag() {
        let out = insert_metadata(OK, "3fq7k2m9x4hd8nwr1c6vbt0yza", "0.1.0").unwrap();
        assert!(out.starts_with(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><metadata>{"asset":"3fq7k2m9x4hd8nwr1c6vbt0yza","tool":"docmirror","version":"0.1.0"}</metadata><rect"#
        ), "{out}");
        assert_eq!(validate(&out, 1_000_000), Ok(()));
        assert!(out.ends_with("</svg>"));
        // Med XML-deklaration och kommentar före roten.
        let with_decl = format!("<?xml version=\"1.0\"?>\n<!-- c -->\n{OK}");
        let out = insert_metadata(&with_decl, "id", "v").unwrap();
        assert!(out.contains("viewBox=\"0 0 10 10\"><metadata>"), "{out}");
    }
}
