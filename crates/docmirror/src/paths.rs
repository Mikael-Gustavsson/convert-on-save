//! Sökvägar: Unicode NFC, målsökvägar (`<källnamn>.md`), kollisioner (NFC och skiftläge)
//! med suffix `~<6 tecken>`, reserverade namn i `DST`-roten (`_index.jsonl`, `_assets/`),
//! relativa länkar från en `.md` till en asset och `source_url` från `source_url_base`.
//!
//! Alla relativa sökvägar i API:t är `&str`/`String` med `/` som avgränsare, relativa
//! till `SRC` respektive `DST` (utan inledande `/`). `source_path` är källfilens namn
//! **exakt som på disk** (ingen NFC); målsökvägar (`md`) är alltid NFC.
//!
//! **Kodning av länkar (beslut):** i Markdown-länkar till assets och i `source_url`
//! procentkodas mellanslag, parenteser, `<`/`>`, `%`, `#`, `?`, `[`/`]`, `\`, citattecken
//! och styrtecken. I relativa länkar ([`relative_link`]) lämnas icke-ASCII-tecken (å, ä, ö)
//! som UTF-8, eftersom Markdown-renderare hanterar dem och de förblir läsbara och
//! sökbara. I `source_url` ([`source_url`]) kodas däremot all icke-ASCII som UTF-8-byte
//! (`%C3%A5`), eftersom adressen ska fungera i alla klienter (även `file://`-hanterare).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

use crate::index::Id;

/// Namnet på indexfilen i `DST`-roten.
pub const INDEX_FILE: &str = "_index.jsonl";
/// Namnet på asset-katalogen i `DST`-roten.
pub const ASSETS_DIR: &str = "_assets";
/// Namn som är reserverade i `DST`-roten och därför inte får finnas i `SRC`-roten.
pub const RESERVED_ROOT_NAMES: [&str; 2] = [INDEX_FILE, ASSETS_DIR];
/// Ändelse som läggs till källfilens fullständiga namn.
pub const MD_EXTENSION: &str = ".md";
/// Antal tecken av dokument-id:t som används i kollisionssuffixet.
pub const COLLISION_ID_CHARS: usize = 6;

/// Fel i sökvägshanteringen.
#[derive(Debug, Error)]
pub enum PathError {
    /// `SRC`-roten innehåller ett namn som är reserverat i `DST`-roten.
    #[error(
        "source root contains `{name}`, which is reserved in the target root (reserved: _index.jsonl, _assets); rename it, or add `{name}` to `exclude` in the configuration"
    )]
    ReservedName {
        /// Namnet så som det heter i `SRC`.
        name: String,
    },
    /// `source_url_base` har ett schema som inte stöds.
    #[error(
        "unsupported source_url_base `{0}` (expected file://, http(s):// or \\\\server\\share)"
    )]
    UnsupportedBase(String),
    /// `SRC` angiven som URL som inte är en lokal `file://`-URL.
    #[error("invalid source root `{0}` (expected a path or a local file:// URL)")]
    InvalidSourceRoot(String),
    /// I/O-fel vid läsning av `SRC`-roten.
    #[error("cannot read source root {path}: {source}")]
    Io {
        /// Katalogen som lästes.
        path: String,
        /// Underliggande fel.
        source: io::Error,
    },
}

/// Normaliserar en sträng till Unicode NFC.
pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Jämförelsenyckel för kollisioner: NFC och, om `case_insensitive`, gemener
/// (Unicode `to_lowercase`, som räcker för skiftlägesokänsliga filsystem i praktiken).
pub fn fold_key(path: &str, case_insensitive: bool) -> String {
    let n = nfc(path);
    if case_insensitive {
        nfc(&n.to_lowercase())
    } else {
        n
    }
}

/// Ersättning för `\` i målsökvägar (U+FF3C FULLWIDTH REVERSE SOLIDUS).
pub const BACKSLASH_REPLACEMENT: char = '\u{ff3c}';
/// Ersättning för styrtecken i målsökvägar (U+FFFD REPLACEMENT CHARACTER).
pub const CONTROL_REPLACEMENT: char = '\u{fffd}';

/// Källsökvägen som målsökväg utan ändelse: NFC, och tecken som är giltiga i ett
/// Linux-filnamn men inte i en säker relativ målsökväg ([`is_safe_relative`]) eller som
/// ställer till det för verktyg, ersätts deterministiskt (granskningsfix 2, 2026-12-11):
/// `\` → U+FF3C (`＼`), styrtecken (U+0000–U+001F, U+007F–U+009F) → U+FFFD. `source_path`
/// och `source_url` behåller originalnamnet exakt; bara `.md`-sökvägen påverkas.
pub fn target_base(source_path: &str) -> String {
    nfc(source_path)
        .chars()
        .map(|c| match c {
            '\\' => BACKSLASH_REPLACEMENT,
            c if c.is_control() => CONTROL_REPLACEMENT,
            c => c,
        })
        .collect()
}

/// Målsökvägen i `DST` för en källfil: [`target_base`]`(source_path) + ".md"`, utan
/// kollisionshantering.
pub fn md_path_for(source_path: &str) -> String {
    let mut s = target_base(source_path);
    s.push_str(MD_EXTENSION);
    s
}

/// En planerad målsökväg för en källfil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetPath {
    /// Källsökvägen exakt som på disk.
    pub source_path: String,
    /// Målsökvägen (NFC), eventuellt med kollisionssuffix.
    pub md: String,
    /// Om målet kolliderade: källsökvägen som behöll det oförändrade namnet
    /// (eller som äger katalogen med samma namn).
    pub collides_with: Option<String>,
}

/// Planerar målsökvägar för **hela** listan av källsökvägar (FR-19).
///
/// Källsökvägarna sorteras bytevis. Två mål kolliderar om de är lika efter NFC och, när
/// `case_insensitive` är sant, efter skiftlägesfri jämförelse. Den första i sorterad
/// ordning behåller `<namn>.md`; de följande får `~<6 första tecknen i dokumentets id>`
/// före `.md`, t.ex. `rapport.pdf~3fq7k2.md`. Ett mål som sammanfaller med en katalog i
/// målträdet (källfilen `a` och katalogen `a.md/`) räknas också som kollision.
///
/// `doc_id` anropas bara för källsökvägar som behöver suffix och ska returnera
/// dokumentets befintliga id (från indexet) eller tilldela ett nytt. Om även suffixet
/// skulle krocka (praktiskt taget omöjligt) förlängs det med fler tecken ur id:t.
/// Dubbletter i indata tas bort. Resultatet är i sorterad ordning.
pub fn plan_targets<S, F>(sources: &[S], case_insensitive: bool, mut doc_id: F) -> Vec<TargetPath>
where
    S: AsRef<str>,
    F: FnMut(&str) -> Id,
{
    let mut sorted: Vec<&str> = sources.iter().map(AsRef::as_ref).collect();
    sorted.sort_unstable();
    sorted.dedup();

    // Kataloger i målträdet (vikta), så att en fil inte kan få samma namn som en katalog.
    let mut dir_owner: HashMap<String, &str> = HashMap::new();
    for src in &sorted {
        let folded = fold_key(&target_base(src), case_insensitive);
        let mut end = 0;
        while let Some(pos) = folded[end..].find('/') {
            end += pos;
            dir_owner.entry(folded[..end].to_owned()).or_insert(src);
            end += 1;
        }
    }

    // Pass 1: den första i sorterad ordning för varje vikt mål behåller det oförändrade
    // namnet. Det görs innan suffix delas ut, så att ett suffixnamn aldrig kan ta en
    // senare källfils oförändrade namn.
    let mut taken: HashMap<String, &str> = HashMap::new();
    let mut conflicts: Vec<Option<&str>> = Vec::with_capacity(sorted.len());
    for src in &sorted {
        let key = fold_key(&md_path_for(src), case_insensitive);
        let conflict = taken
            .get(&key)
            .copied()
            .or_else(|| dir_owner.get(&key).copied());
        if conflict.is_none() {
            taken.insert(key, src);
        }
        conflicts.push(conflict);
    }

    // Pass 2: suffix till de som kolliderade.
    let mut out = Vec::with_capacity(sorted.len());
    for (src, conflict) in sorted.into_iter().zip(conflicts) {
        match conflict {
            None => out.push(TargetPath {
                source_path: src.to_owned(),
                md: md_path_for(src),
                collides_with: None,
            }),
            Some(winner) => {
                let id = doc_id(src);
                let base = target_base(src);
                let mut chosen = None;
                for len in COLLISION_ID_CHARS..=Id::LEN {
                    let candidate = format!("{base}~{}{MD_EXTENSION}", &id.as_str()[..len]);
                    let ckey = fold_key(&candidate, case_insensitive);
                    if !taken.contains_key(&ckey) && !dir_owner.contains_key(&ckey) {
                        taken.insert(ckey, src);
                        chosen = Some(candidate);
                        break;
                    }
                }
                // Hela id:t är unikt per dokument; reserven nås bara om indata är trasig.
                let md = chosen.unwrap_or_else(|| format!("{base}~{id}{MD_EXTENSION}"));
                tracing::warn!(
                    source_path = src,
                    collides_with = winner,
                    md = md.as_str(),
                    "target path collision; using suffixed name"
                );
                out.push(TargetPath {
                    source_path: src.to_owned(),
                    md,
                    collides_with: Some(winner.to_owned()),
                });
            }
        }
    }
    out
}

/// Kontrollerar att inget av namnen (poster i `SRC`-roten) är reserverat (FR-18).
/// Jämförelsen görs efter NFC och, om `case_insensitive`, skiftlägesfritt.
pub fn check_reserved_names<I, S>(root_entries: I, case_insensitive: bool) -> Result<(), PathError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for entry in root_entries {
        let name = entry.as_ref();
        let key = fold_key(name, case_insensitive);
        if RESERVED_ROOT_NAMES
            .iter()
            .any(|r| fold_key(r, case_insensitive) == key)
        {
            return Err(PathError::ReservedName {
                name: name.to_owned(),
            });
        }
    }
    Ok(())
}

/// Läser `SRC`-roten och kontrollerar reserverade namn (FR-18). Anropas innan något
/// skrivs till `DST`. Namn som inte är giltig UTF-8 kan inte vara reserverade och hoppas över.
///
/// `excluded(name)` avgör om en post i roten är undantagen (`exclude`, markörfil i roten);
/// undantagna poster speglas inte och kan därför inte krocka (granskningsfix 15,
/// 2026-12-11).
pub fn check_reserved_in_src(
    src: &Path,
    case_insensitive: bool,
    excluded: impl Fn(&str) -> bool,
) -> Result<(), PathError> {
    let io_err = |source| PathError::Io {
        path: src.display().to_string(),
        source,
    };
    let mut names = Vec::new();
    for entry in fs::read_dir(src).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        if let Some(name) = entry.file_name().to_str()
            && !excluded(name)
        {
            names.push(name.to_owned());
        }
    }
    check_reserved_names(names, case_insensitive)
}

/// Sant om `path` är en säker relativ sökväg inom ett träd: inte tom, ingen inledande
/// `/`, inga `\`, inga tomma, `.`- eller `..`-komponenter. Används för att validera
/// sökvägar som läses från indexet innan de används mot `DST`.
pub fn is_safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && !path.contains('\0')
        && path
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Relativ Markdown-länk från en `.md` till en annan fil, båda relativa `DST`.
///
/// Exempel: från `avtal/avtal-2024.pdf.md` till `_assets/3f/3fq7….svg` ger
/// `../_assets/3f/3fq7….svg`. Komponenterna kodas med [`encode_link_segment`].
pub fn relative_link(from_md: &str, to: &str) -> String {
    let from_dirs: Vec<&str> = match from_md.rsplit_once('/') {
        Some((dir, _)) => dir.split('/').collect(),
        None => Vec::new(),
    };
    let to_parts: Vec<&str> = to.split('/').collect();
    let (to_dirs, to_file) = to_parts.split_at(to_parts.len().saturating_sub(1));

    let common = from_dirs
        .iter()
        .zip(to_dirs)
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_dirs.len() {
        parts.push("..".to_owned());
    }
    for seg in to_dirs[common..].iter().chain(to_file) {
        parts.push(encode_link_segment(seg));
    }
    parts.join("/")
}

/// Kodar en sökvägskomponent för en Markdown-länk: mellanslag, parenteser, `<>`, `[]`,
/// `%`, `#`, `?`, `\`, `"`, `'`, `` ` `` och styrtecken procentkodas; övrigt (även å, ä,
/// ö) lämnas som det är.
pub fn encode_link_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for ch in segment.chars() {
        let needs = ch.is_control()
            || matches!(
                ch,
                ' ' | '(' | ')' | '<' | '>' | '[' | ']' | '%' | '#' | '?' | '\\' | '"' | '\'' | '`'
            );
        if needs {
            let mut buf = [0u8; 4];
            for b in ch.encode_utf8(&mut buf).bytes() {
                push_pct(&mut out, b);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Bygger `source_url` = `source_url_base` + `source_path` (FR-04).
///
/// - `file://…` och `http(s)://…`: varje komponent i `source_path` procentkodas som
///   UTF-8 (allt utom `A–Z a–z 0–9 - . _ ~ ! $ & * + , ; = : @`), så att mellanslag,
///   å/ä/ö, tankstreck och parenteser blir giltiga i en URL.
/// - UNC-bas `\\server\share\dir\` görs om till `file://server/share/dir/`.
/// - I basen kodas otillåtna tecken (t.ex. mellanslag, å) men redan kodade `%XX` lämnas.
/// - Saknas basen (eller är den tom) returneras `Ok(None)`; anroparen använder då
///   `source_path` och loggar en varning.
///
/// `source_path` används exakt som på disk (ingen NFC), eftersom länken ska nå originalet.
pub fn source_url(base: Option<&str>, source_path: &str) -> Result<Option<String>, PathError> {
    let Some(base) = base.map(str::trim).filter(|b| !b.is_empty()) else {
        return Ok(None);
    };
    let base = if let Some(unc) = base.strip_prefix("\\\\") {
        format!("file://{}", unc.replace('\\', "/"))
    } else if base.starts_with("file://")
        || base.starts_with("http://")
        || base.starts_with("https://")
    {
        base.to_owned()
    } else {
        return Err(PathError::UnsupportedBase(base.to_owned()));
    };

    let mut url = encode_url_base(&base);
    if !url.ends_with('/') {
        url.push('/');
    }
    let encoded: Vec<String> = source_path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(encode_url_segment)
        .collect();
    url.push_str(&encoded.join("/"));
    Ok(Some(url))
}

/// Tecken som får stå okodade i en URL-sökvägskomponent (RFC 3986 `pchar` utan `'`, `(`, `)`).
fn is_url_segment_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'-' | b'.'
                | b'_'
                | b'~'
                | b'!'
                | b'$'
                | b'&'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
                | b':'
                | b'@'
        )
}

/// Procentkodar en URL-sökvägskomponent (UTF-8-byte).
pub fn encode_url_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        if is_url_segment_safe(b) {
            out.push(b as char);
        } else {
            push_pct(&mut out, b);
        }
    }
    out
}

/// Kodar otillåtna tecken i en bas-URL men behåller struktur (`/`, `?`, `#`) och redan
/// kodade `%XX`.
fn encode_url_base(base: &str) -> String {
    let bytes = base.as_bytes();
    let mut out = String::with_capacity(base.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let is_pct_escape = b == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit();
        if is_url_segment_safe(b) || matches!(b, b'/' | b'?' | b'#') || is_pct_escape {
            out.push(b as char);
        } else {
            push_pct(&mut out, b);
        }
        i += 1;
    }
    out
}

/// Tolkar `SRC` från kommandoraden: en vanlig sökväg, eller en lokal `file://`-URL
/// (`file:///src`, `file://localhost/src`) där `%XX` avkodas. Andra värdar och scheman
/// ger fel, eftersom källträdet måste vara monterat i containern.
pub fn parse_source_root(arg: &str) -> Result<std::path::PathBuf, PathError> {
    let invalid = || PathError::InvalidSourceRoot(arg.to_owned());
    let Some(rest) = arg.strip_prefix("file://") else {
        if arg.contains("://") || arg.is_empty() {
            return Err(invalid());
        }
        return Ok(std::path::PathBuf::from(arg));
    };
    let path = if rest.starts_with('/') {
        rest
    } else if let Some(p) = rest.strip_prefix("localhost") {
        p
    } else {
        return Err(invalid());
    };
    if !path.starts_with('/') {
        return Err(invalid());
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes
                .get(i + 1..i + 3)
                .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
                .ok_or_else(invalid)?;
            let hex = std::str::from_utf8(hex).map_err(|_| invalid())?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| invalid())?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map(std::path::PathBuf::from)
        .map_err(|_| invalid())
}

fn push_pct(out: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    out.push('%');
    out.push(HEX[(b >> 4) as usize] as char);
    out.push(HEX[(b & 0x0f) as usize] as char);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const NFC_A: &str = "\u{e5}"; // å
    const NFD_A: &str = "a\u{30a}"; // a + kombinerande ring

    /// Tilldelar deterministiska id:n per källsökväg för testerna.
    fn fixed_ids(map: &[(&str, &str)]) -> impl FnMut(&str) -> Id + use<> {
        let map: BTreeMap<String, Id> = map
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Id::parse(v).unwrap()))
            .collect();
        move |src: &str| map[src]
    }

    #[test]
    fn nfc_and_md_path() {
        let nfd = format!("r{NFD_A}d/fil.pdf");
        assert_eq!(md_path_for(&nfd), format!("r{NFC_A}d/fil.pdf.md"));
        assert_eq!(md_path_for("a/rapport.pdf"), "a/rapport.pdf.md");
    }

    #[test]
    fn fr19_no_collision_keeps_plain_names() {
        let plan = plan_targets(&["b.docx", "a.pdf", "a.docx"], true, |_| {
            panic!("no id needed")
        });
        let mds: Vec<_> = plan.iter().map(|t| t.md.as_str()).collect();
        assert_eq!(mds, ["a.docx.md", "a.pdf.md", "b.docx.md"]);
        assert!(plan.iter().all(|t| t.collides_with.is_none()));
    }

    #[test]
    fn fr19_nfc_collision_gets_suffix() {
        let nfc_name = format!("{NFC_A}r.pdf");
        let nfd_name = format!("{NFD_A}r.pdf");
        let ids = [(nfc_name.as_str(), "3fq7k2m9x4hd8nwr1c6vbt0yz0")];
        // NFD ("a\u{30a}") < NFC ("\u{e5}") bytevis: NFD-varianten vinner.
        let plan = plan_targets(
            &[nfc_name.clone(), nfd_name.clone()],
            false,
            fixed_ids(&ids),
        );
        assert_eq!(plan[0].source_path, nfd_name);
        assert_eq!(plan[0].md, format!("{NFC_A}r.pdf.md"));
        assert_eq!(plan[0].collides_with, None);
        assert_eq!(plan[1].source_path, nfc_name);
        assert_eq!(plan[1].md, format!("{NFC_A}r.pdf~3fq7k2.md"));
        assert_eq!(plan[1].collides_with.as_deref(), Some(nfd_name.as_str()));
    }

    #[test]
    fn fr19_case_collision_depends_on_setting() {
        let srcs = ["Rapport.pdf", "rapport.pdf"];
        let ids = [("rapport.pdf", "k8d2p0s7wn3xe5hg9r1fqv4cm0")];
        let plan = plan_targets(&srcs, true, fixed_ids(&ids));
        assert_eq!(plan[0].md, "Rapport.pdf.md");
        assert_eq!(plan[1].md, "rapport.pdf~k8d2p0.md");
        assert_eq!(plan[1].collides_with.as_deref(), Some("Rapport.pdf"));

        let plan = plan_targets(&srcs, false, |_| panic!("no collision"));
        assert_eq!(plan[1].md, "rapport.pdf.md");
    }

    #[test]
    fn fr19_case_collision_in_directory_part() {
        let srcs = ["Avtal/x.pdf", "avtal/x.pdf", "avtal/y.pdf"];
        let ids = [("avtal/x.pdf", "w2h9c4r7m1x0kq5ndz8vbt3sf0")];
        let plan = plan_targets(&srcs, true, fixed_ids(&ids));
        assert_eq!(plan[0].md, "Avtal/x.pdf.md");
        assert_eq!(plan[1].md, "avtal/x.pdf~w2h9c4.md");
        assert_eq!(plan[2].md, "avtal/y.pdf.md");
    }

    #[test]
    fn fr19_file_vs_directory_collision() {
        // Källfilen "a" ger "a.md", som krockar med katalogen "a.md/" från "a.md/b".
        let srcs = ["a", "a.md/b"];
        let ids = [("a", "0000000000000000000000000g")];
        let plan = plan_targets(&srcs, false, fixed_ids(&ids));
        assert_eq!(plan[0].md, "a~000000.md");
        assert_eq!(plan[0].collides_with.as_deref(), Some("a.md/b"));
        assert_eq!(plan[1].md, "a.md/b.md");
    }

    #[test]
    fn fr19_suffix_extended_if_suffix_taken() {
        let srcs = ["A", "a", "a~abcdef"];
        let ids = [("a", "abcdefghjk000000000000000g")];
        let plan = plan_targets(&srcs, true, fixed_ids(&ids));
        let by_src: BTreeMap<_, _> = plan.iter().map(|t| (t.source_path.as_str(), t)).collect();
        assert_eq!(by_src["A"].md, "A.md");
        assert_eq!(by_src["a~abcdef"].md, "a~abcdef.md");
        assert_eq!(by_src["a"].md, "a~abcdefg.md");
    }

    /// Kollisioner med riktiga filer på disk. Filnamn som bara skiljer i NFC/NFD eller
    /// skiftläge skapas här i testet (kan inte checkas in, se docs/utveckling/kodkonventioner.md).
    #[test]
    fn fr19_collisions_from_real_files() {
        let dir = tempfile::tempdir().unwrap();
        let names = [
            format!("{NFC_A}tg{NFC_A}rd.pdf"),
            format!("{NFD_A}tg{NFD_A}rd.pdf"),
            "Budget.xlsx".to_owned(),
            "budget.xlsx".to_owned(),
        ];
        let mut created = Vec::new();
        for n in &names {
            if fs::write(dir.path().join(n), b"x").is_ok() {
                created.push(n.clone());
            }
        }
        // Läs tillbaka det som faktiskt finns (filsystem som normaliserar eller viker
        // skiftläge slår ihop namnen; då blir det färre filer och färre kollisioner).
        let mut on_disk: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        on_disk.sort();
        let mut next = 0u8;
        let plan = plan_targets(&on_disk, true, |_| {
            next += 1;
            Id::parse(&format!("{}{}", next, "0".repeat(25))).unwrap()
        });
        let mds: std::collections::BTreeSet<String> =
            plan.iter().map(|t| fold_key(&t.md, true)).collect();
        assert_eq!(mds.len(), on_disk.len(), "all targets distinct: {plan:?}");
        assert!(plan.iter().all(|t| t.md == nfc(&t.md)));
        if on_disk.len() == 4 {
            assert_eq!(plan.iter().filter(|t| t.collides_with.is_some()).count(), 2);
        }
    }

    #[test]
    fn fr18_reserved_names_rejected() {
        assert!(check_reserved_names(["avtal", "data.xlsx"], true).is_ok());
        assert!(matches!(
            check_reserved_names(["a", "_index.jsonl"], false),
            Err(PathError::ReservedName { name }) if name == "_index.jsonl"
        ));
        assert!(check_reserved_names(["_assets"], false).is_err());
        assert!(check_reserved_names(["_Assets"], true).is_err());
        assert!(check_reserved_names(["_Assets"], false).is_ok());
        assert!(check_reserved_names(["_assets.txt", "_index.json"], true).is_ok());
    }

    #[test]
    fn fr18_reserved_names_in_src_dir() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub/_assets")).unwrap();
        fs::write(dir.path().join("sub/_index.jsonl"), b"").unwrap();
        // Längre ner i trädet är namnen inte reserverade.
        assert!(check_reserved_in_src(dir.path(), true, |_| false).is_ok());
        fs::create_dir(dir.path().join("_assets")).unwrap();
        let err = check_reserved_in_src(dir.path(), true, |_| false).unwrap_err();
        assert!(err.to_string().contains("_assets"));
    }

    /// Granskningsfix 15: en undantagen post i roten krockar inte, och meddelandet
    /// säger hur man undantar den.
    #[test]
    fn review_15_excluded_reserved_root_entry_is_allowed() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("_assets")).unwrap();
        fs::write(dir.path().join("_index.jsonl"), b"").unwrap();
        let err = check_reserved_in_src(dir.path(), true, |n| n == "_assets").unwrap_err();
        assert!(err.to_string().contains("_index.jsonl"), "{err}");
        assert!(err.to_string().contains("to `exclude`"), "{err}");
        assert!(
            check_reserved_in_src(dir.path(), true, |n| n == "_assets" || n == "_index.jsonl")
                .is_ok()
        );
    }

    /// Granskningsfix 2: `\` och styrtecken (giltiga i Linux-filnamn) ersätts
    /// deterministiskt i målsökvägen, så att den alltid är en säker relativ sökväg.
    #[test]
    fn review_02_backslash_and_control_chars_are_mapped_in_target() {
        assert_eq!(md_path_for("a\\b.pdf"), "a\u{ff3c}b.pdf.md");
        assert_eq!(
            md_path_for("dir/x\ty\u{7}.txt"),
            "dir/x\u{fffd}y\u{fffd}.txt.md"
        );
        for src in ["a\\b.pdf", "x\ny", "\\\\", "d/e\u{1b}f"] {
            assert!(is_safe_relative(&md_path_for(src)), "{src:?}");
        }
        // Ersättningen kan krocka med ett namn som redan har tecknet: suffix som vanligt.
        let srcs = ["a\\b", "a\u{ff3c}b"];
        let ids = [("a\u{ff3c}b", "3fq7k2m9x4hd8nwr1c6vbt0yz0")];
        let plan = plan_targets(&srcs, false, fixed_ids(&ids));
        assert_eq!(plan[0].md, "a\u{ff3c}b.md");
        assert_eq!(plan[1].md, "a\u{ff3c}b~3fq7k2.md");
        assert!(plan.iter().all(|t| is_safe_relative(&t.md)));
    }

    #[test]
    fn safe_relative_paths() {
        assert!(is_safe_relative("a/b.md"));
        assert!(is_safe_relative("_assets/3f/x.svg"));
        for bad in ["", "/a", "a//b", "../a", "a/./b", "a/..", "a\\b", "a/"] {
            assert!(!is_safe_relative(bad), "{bad}");
        }
    }

    #[test]
    fn relative_links_from_various_depths() {
        let asset = "_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg";
        assert_eq!(relative_link("karta.png.md", asset), asset);
        assert_eq!(
            relative_link("avtal/avtal-2024.pdf.md", asset),
            "../_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg"
        );
        assert_eq!(
            relative_link("a/b/c/d.pdf.md", asset),
            "../../../_assets/3f/3fq7k2m9x4hd8nwr1c6vbt0yza.svg"
        );
        assert_eq!(relative_link("a/b/x.md", "a/c/y.md"), "../c/y.md");
        assert_eq!(relative_link("a/x.md", "a/y.md"), "y.md");
        assert_eq!(
            relative_link("x.md", "Mapp (gammal)/Avtal 2024 – leverantör.pdf.md"),
            "Mapp%20%28gammal%29/Avtal%202024%20–%20leverantör.pdf.md"
        );
    }

    #[test]
    fn link_segment_encoding() {
        assert_eq!(encode_link_segment("a b(c)<d>"), "a%20b%28c%29%3Cd%3E");
        assert_eq!(encode_link_segment("100%#?"), "100%25%23%3F");
        assert_eq!(encode_link_segment("åäö"), "åäö");
    }

    #[test]
    fn fr04_source_url_file_base() {
        let url = source_url(
            Some("file://filserver.example/projekt/"),
            "avtal/Avtal 2024 – leverantör.pdf",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            url,
            "file://filserver.example/projekt/avtal/Avtal%202024%20%E2%80%93%20leverant%C3%B6r.pdf"
        );
        // Bas utan avslutande snedstreck.
        assert_eq!(
            source_url(Some("file:///mnt/p"), "a.pdf").unwrap().unwrap(),
            "file:///mnt/p/a.pdf"
        );
    }

    #[test]
    fn fr04_source_url_https_base() {
        let url = source_url(
            Some("https://gitea.example/org/repo/raw/branch/main/"),
            "Mötes (protokoll)/å ä ö.docx",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            url,
            "https://gitea.example/org/repo/raw/branch/main/M%C3%B6tes%20%28protokoll%29/%C3%A5%20%C3%A4%20%C3%B6.docx"
        );
        // Redan kodad bas lämnas, okodade tecken i basen kodas.
        assert_eq!(
            source_url(Some("http://h/Mapp%20A/Ö dir/"), "x")
                .unwrap()
                .unwrap(),
            "http://h/Mapp%20A/%C3%96%20dir/x"
        );
    }

    #[test]
    fn fr04_source_url_unc_base() {
        let url = source_url(
            Some(r"\\filserver\projekt\dir\"),
            "Avtal 2024 – leverantör.pdf",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            url,
            "file://filserver/projekt/dir/Avtal%202024%20%E2%80%93%20leverant%C3%B6r.pdf"
        );
        assert_eq!(
            source_url(Some(r"\\srv\share"), "a/b c").unwrap().unwrap(),
            "file://srv/share/a/b%20c"
        );
    }

    #[test]
    fn fr04_source_url_keeps_original_normalization() {
        // NFD i källnamnet ska ge NFD-byte i URL:en (originalets namn exakt).
        let url = source_url(Some("file://s/"), &format!("{NFD_A}.pdf"))
            .unwrap()
            .unwrap();
        assert_eq!(url, "file://s/a%CC%8A.pdf");
    }

    #[test]
    fn fr04_source_url_missing_or_bad_base() {
        assert_eq!(source_url(None, "a.pdf").unwrap(), None);
        assert_eq!(source_url(Some("  "), "a.pdf").unwrap(), None);
        assert!(matches!(
            source_url(Some("ftp://x/"), "a"),
            Err(PathError::UnsupportedBase(_))
        ));
    }

    #[test]
    fn source_root_as_path_or_file_url() {
        use std::path::PathBuf;
        assert_eq!(parse_source_root("/src").unwrap(), PathBuf::from("/src"));
        assert_eq!(
            parse_source_root("file:///src").unwrap(),
            PathBuf::from("/src")
        );
        assert_eq!(
            parse_source_root("file://localhost/mnt/Mapp%20%C3%96").unwrap(),
            PathBuf::from("/mnt/Mapp Ö")
        );
        for bad in [
            "",
            "file://server/share",
            "https://x/",
            "file:///a%2",
            "file:///a%+1",
        ] {
            assert!(parse_source_root(bad).is_err(), "{bad}");
        }
    }
}
