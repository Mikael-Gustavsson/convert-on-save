//! Posttyper i `_index.jsonl` (FR-13): `meta`, `doc` och `asset`.
//!
//! Varje post har `type` och `key`. Posterna innehåller **bara metadata**, aldrig
//! extraherad text. Fält kan läggas till, men inte döpas om utan att `schema` höjs.
//! Okända fält i en fil med samma schema ignoreras vid läsning (och försvinner vid
//! nästa snapshot).

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::Id;

/// Indexformatets version. Höjs vid varje inkompatibel ändring av posterna eller av
/// formatet för källrad, markörer och bildtextblock.
pub const SCHEMA_VERSION: u32 = 1;
/// Nyckeln för `meta`-posten.
pub const META_KEY: &str = "_meta";
/// Verktygsnamnet i `meta`-posten.
pub const TOOL_NAME: &str = "docmirror";

/// En post i `_index.jsonl` (internt taggad med `type`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Record {
    /// Metadata om själva indexet.
    Meta(MetaRecord),
    /// Ett dokument (en källfil och dess `.md`).
    Doc(DocRecord),
    /// En bildfil under `_assets/`.
    Asset(AssetRecord),
}

impl Record {
    /// Postens nyckel som sträng.
    pub fn key(&self) -> String {
        match self {
            Record::Meta(m) => m.key.clone(),
            Record::Doc(d) => d.key.to_string(),
            Record::Asset(a) => a.key.to_string(),
        }
    }
}

/// Lånad variant av [`Record`] för serialisering utan kloning.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(crate) enum RecordRef<'a> {
    Meta(&'a MetaRecord),
    Doc(&'a DocRecord),
    Asset(&'a AssetRecord),
}

/// `meta`-posten: alltid först i filen, nyckel `_meta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaRecord {
    /// Alltid [`META_KEY`].
    pub key: String,
    /// Formatversion, se [`SCHEMA_VERSION`].
    pub schema: u32,
    /// Alltid [`TOOL_NAME`].
    pub tool: String,
    /// `docmirror`-versionen som skrev indexet.
    pub version: String,
    /// När indexet senast skrevs (RFC 3339, UTC).
    pub updated_at: String,
    /// Målträdets identitet (slumpat id, skapas vid första körningen och behålls).
    /// Journalen i `state_dir` bär samma id i sin första rad, så att en journal från ett
    /// annat `DST` aldrig spelas upp här (granskningsfix 4, 2026-12-11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dst_id: Option<String>,
}

impl Default for MetaRecord {
    fn default() -> Self {
        Self {
            key: META_KEY.to_owned(),
            schema: SCHEMA_VERSION,
            tool: TOOL_NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            updated_at: String::new(),
            dst_id: None,
        }
    }
}

/// Konverteringsväg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    /// Doclings inbyggda tolkning.
    Native,
    /// Granite Docling (VLM).
    Vlm,
}

/// Dokumentets status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocStatus {
    /// Fullständigt konverterad.
    Ok,
    /// Konverterad med brister (t.ex. en bild som inte kunde vektoriseras).
    Partial,
    /// Formatet stöds inte; `.md` innehåller bara frontmatter, källrad och förklaring.
    Unsupported,
    /// Konverteringen misslyckades; se `status_reason`.
    Failed,
}

/// `doc`-posten för en källfil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocRecord {
    /// Dokumentets id.
    pub key: Id,
    /// Sökväg relativt `SRC`, exakt som på disk.
    pub source_path: String,
    /// Länk till originalet, se [`crate::paths::source_url`]. Saknas om ingen bas är konfigurerad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// Sökväg till `.md` relativt `DST` (NFC, eventuellt med kollisionssuffix).
    pub md: String,
    /// SHA-256 av den skrivna `.md`-filen (används vid avstämning).
    pub md_sha256: String,
    /// Vid namnkollision: källsökvägen som behöll det oförändrade namnet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collides_with: Option<String>,
    /// Källfilens storlek i byte.
    pub source_size: u64,
    /// Källfilens mtime (RFC 3339, UTC, med nanosekunder när filsystemet har dem, se
    /// [`format_mtime`]). Äldre poster har sekundprecision.
    pub source_mtime: String,
    /// SHA-256 av källfilen.
    pub source_sha256: String,
    /// Filtyp, t.ex. `pdf`, `docx`, `png`.
    pub filetype: String,
    /// Konverteringsväg (saknas för `unsupported`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<Route>,
    /// Docling-backend (`rs`/`py`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// Status.
    pub status: DocStatus,
    /// Orsak vid `partial`, `unsupported` eller `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_reason: Option<String>,
    /// Antal sidor (PDF, TIFF).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    /// Antal bilder (PPTX).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slides: Option<u32>,
    /// Antal blad (XLSX).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheets: Option<u32>,
    /// Asset-id:n i dokumentordning (samma id kan förekomma flera gånger).
    #[serde(default)]
    pub assets: Vec<Id>,
    /// När `.md` skrevs (RFC 3339, UTC).
    pub converted_at: String,
    /// Verktygs- och modellversioner, t.ex. `docling`, `granite`, `docmirror`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    /// En bild eller VLM-vägen föll tillbaka på grund av ett transportfel (tjänsten nåddes
    /// inte, tidsgräns, 5xx efter omförsök). Dokumentet konverteras om vid nästa körning
    /// (som `failed`), men innehållet (native-resultat, raster) är skrivet under tiden
    /// (granskningsfix 5, 2026-12-11).
    #[serde(default, skip_serializing_if = "is_false")]
    pub needs_retry: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Bildens klass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    /// Diagram, ritning, schema, skärmbild med text.
    Diagram,
    /// Foto.
    Photo,
    /// Okänd (t.ex. klassificering avstängd eller osäker).
    Unknown,
}

/// Hur bilden är lagrad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetMode {
    /// Vektoriserad till SVG.
    Vector,
    /// Originalraster, byte för byte.
    Raster,
}

/// Assetens status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetStatus {
    /// Lyckad.
    Ok,
    /// Vektorisering misslyckades; originalrastret används (`mode = raster`).
    VectorFailed,
    /// Misslyckad.
    Failed,
}

/// `asset`-posten för en bildfil.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetRecord {
    /// Assetens id (också filnamnet).
    pub key: Id,
    /// Sökväg relativt `DST`: `_assets/<shard>/<id>.<ext>`, se [`Id::asset_path`].
    pub path: String,
    /// SHA-256 av källbildens byte (dedupliceringsnyckel).
    pub image_sha256: String,
    /// Hash av de inställningar som påverkar SVG-resultatet (bara för vektor).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svg_params: Option<String>,
    /// Klass.
    pub kind: AssetKind,
    /// Lagringsläge.
    pub mode: AssetMode,
    /// Filformat: `svg`, `png`, `jpeg`, `tiff`, `bmp`, `webp`, `gif`.
    pub format: String,
    /// Källbildens bredd i pixlar.
    pub width: u32,
    /// Källbildens höjd i pixlar.
    pub height: u32,
    /// Filens storlek i byte.
    pub bytes: u64,
    /// Status.
    pub status: AssetStatus,
    /// Modell (bara för vektor), t.ex. `baidu/Unlimited-SVG@<rev>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Temperatur vid SVG-generering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
}

/// Formaterar en tidpunkt som RFC 3339 i UTC med sekundprecision, t.ex.
/// `2026-12-10T14:03:22Z`. Tidpunkter före 1970 avrundas till epoken.
pub fn format_timestamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Formaterar en källfils mtime med full precision: RFC 3339 i UTC med nio decimaler
/// när tidpunkten har bråkdelar av sekunder (`2026-12-10T14:03:22.123456789Z`), annars
/// som [`format_timestamp`] (`2026-12-10T14:03:22Z`). Filsystem med sekundupplösning ger
/// därmed samma sträng som äldre poster; en äldre post med sekundprecision mot en mtime
/// med bråkdelar går den långsamma vägen (SHA-256) och skrivs inte om när innehållet är
/// detsamma (granskningsfix 11, 2026-12-11).
pub fn format_mtime(t: SystemTime) -> String {
    let nanos = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let base = format_timestamp(t);
    if nanos == 0 {
        return base;
    }
    let stem = base.strip_suffix('Z').unwrap_or(&base);
    format!("{stem}.{nanos:09}Z")
}

/// Dagar sedan 1970-01-01 till (år, månad, dag) i proleptisk gregoriansk kalender
/// (Howard Hinnants algoritm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps() {
        assert_eq!(format_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_796_133_802);
        assert_eq!(format_timestamp(t), "2026-12-01T14:03:22Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400); // 2000-02-29
        assert_eq!(format_timestamp(leap), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn review_11_mtime_keeps_nanoseconds() {
        let t = UNIX_EPOCH + Duration::new(1_796_133_802, 123_456_789);
        assert_eq!(format_mtime(t), "2026-12-01T14:03:22.123456789Z");
        let whole = UNIX_EPOCH + Duration::from_secs(1_796_133_802);
        assert_eq!(format_mtime(whole), "2026-12-01T14:03:22Z");
        let small = UNIX_EPOCH + Duration::new(1_796_133_802, 5);
        assert_eq!(format_mtime(small), "2026-12-01T14:03:22.000000005Z");
    }

    #[test]
    fn fr13_record_serialization_shape() {
        let meta = Record::Meta(MetaRecord::default());
        let json = serde_json::to_string(&meta).unwrap();
        assert!(json.starts_with(r#"{"type":"meta","key":"_meta","schema":1,"tool":"docmirror""#));
        let asset = AssetRecord {
            key: Id::parse("w2h9c4r7m1x0kq5ndz8vbt3sfa").unwrap(),
            path: "_assets/w2/w2h9c4r7m1x0kq5ndz8vbt3sfa.jpg".into(),
            image_sha256: "aa".into(),
            svg_params: None,
            kind: AssetKind::Photo,
            mode: AssetMode::Raster,
            format: "jpeg".into(),
            width: 4032,
            height: 3024,
            bytes: 2_811_034,
            status: AssetStatus::VectorFailed,
            model: None,
            temperature: None,
        };
        let json = serde_json::to_string(&Record::Asset(asset.clone())).unwrap();
        assert!(json.contains(r#""type":"asset""#));
        assert!(json.contains(r#""status":"vector_failed""#));
        assert!(!json.contains("svg_params"));
        assert_eq!(
            serde_json::from_str::<Record>(&json).unwrap(),
            Record::Asset(asset)
        );
    }
}
