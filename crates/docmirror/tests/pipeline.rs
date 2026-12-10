//! Pipelinetester för `docmirror convert` med mockad konverterare (WP4).
//!
//! Krav: FR-01–04, FR-07, FR-14–17, FR-19, FR-20. Filnamn som bara skiljer i skiftläge
//! eller NFC/NFD skapas här i testerna (de kan inte checkas ut på Windows).

// `allow-unwrap-in-tests` (clippy.toml) gäller inte hjälpfunktioner i integrationstester.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use docmirror::config::Config;
use docmirror::converters::{BoxFuture, ConverterRegistry, MockConverter};
use docmirror::fsio;
use docmirror::images::{
    ImageContext, ImageError, ImageProcessor, ProcessedImage, RasterProcessor,
};
use docmirror::index::{DocStatus, Index, Journal, JournalOp};
use docmirror::invariants;
use docmirror::model::ImageData;
use docmirror::pipeline::{self, RunOptions, Services, Summary};
use yaml_rust2::{Yaml, YamlLoader};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/corpus")
}

struct Env {
    _tmp: tempfile::TempDir,
    src: PathBuf,
    dst: PathBuf,
    config: Config,
}

impl Env {
    /// Tom källkatalog.
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir_all(&src).unwrap();
        Self::with_src(tmp, src)
    }

    /// Kopia av korpusen (så att testet kan ändra i den).
    fn corpus_copy() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        copy_dir(&corpus(), &src);
        Self::with_src(tmp, src)
    }

    /// Korpusen direkt (skrivskyddad användning).
    fn corpus() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        Self::with_src(tmp, corpus())
    }

    fn with_src(tmp: tempfile::TempDir, src: PathBuf) -> Self {
        let dst = tmp.path().join("dst");
        let config = Config {
            state_dir: tmp.path().join("state"),
            workers: 3,
            checkpoint_interval: 2,
            ..Config::default()
        };
        Self {
            _tmp: tmp,
            src,
            dst,
            config,
        }
    }

    fn write(&self, rel: &str, content: &[u8]) {
        let p = self.src.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn opts(&self) -> RunOptions {
        RunOptions {
            src: self.src.to_str().unwrap().to_owned(),
            dst: self.dst.clone(),
            ..RunOptions::default()
        }
    }

    fn run_with(&self, mock: &Arc<MockConverter>, opts: RunOptions) -> Summary {
        let s = pipeline::run_blocking(&opts, &self.config, &services(mock)).unwrap();
        if !opts.dry_run {
            assert_invariants(&self.dst);
        }
        s
    }

    fn run(&self, mock: &Arc<MockConverter>) -> Summary {
        self.run_with(mock, self.opts())
    }

    fn index(&self) -> Index {
        Index::load(&self.dst).unwrap()
    }

    fn md(&self, rel: &str) -> String {
        fs::read_to_string(self.dst.join(rel)).unwrap()
    }
}

fn services(mock: &Arc<MockConverter>) -> Services {
    Services {
        converters: ConverterRegistry::single(mock.clone()),
        images: Arc::new(RasterProcessor),
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

/// Alla filer under `root`, relativt, med `/`.
fn files(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if !root.exists() {
        return out;
    }
    fsio::walk(root, &mut |p, is_dir| {
        if !is_dir {
            let rel = p.strip_prefix(root).unwrap();
            out.insert(
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    })
    .unwrap();
    out
}

fn md_files(root: &Path) -> BTreeSet<String> {
    files(root)
        .into_iter()
        .filter(|f| f.ends_with(".md") && !f.starts_with("_assets/"))
        .collect()
}

fn assert_invariants(dst: &Path) {
    if let Err(errors) = invariants::check(dst) {
        panic!("DST invariants violated:\n{}", errors.join("\n"));
    }
}

/// Frontmatter som YAML och resten av filen.
fn split_md(md: &str) -> (Yaml, &str) {
    let rest = md.strip_prefix("---\n").expect("frontmatter start");
    let end = rest.find("\n---\n").expect("frontmatter end");
    let yaml = YamlLoader::load_from_str(&rest[..end]).expect("valid YAML");
    (yaml.into_iter().next().unwrap(), &rest[end + 5..])
}

const CORPUS_MD: &[&str] = &[
    "avtal/Avtal 2024 – leverantör.pdf.md",
    "avtal/skannat-avtal.pdf.md",
    "bilder/fjällbild.jpg.md",
    "bilder/ikon.png.md",
    "bilder/organisationsschema.png.md",
    "bilder/skannad-sida.tiff.md",
    "ekonomi/budget.xlsx.md",
    "mötesanteckningar/protokoll-styrgrupp.docx.md",
    "presentationer/Projektöversikt.pptx.md",
    "webb/om-projektet.html.md",
    "övrigt/anteckningar.md.md",
    "övrigt/arkiv.zip.md",
    "övrigt/data.csv.md",
    "övrigt/ritning.dwg.md",
];

#[test]
fn fr02_fr01_mirrors_corpus_tree() {
    let env = Env::corpus();
    let mock = Arc::new(MockConverter::new());
    let s = env.run(&mock);

    let expected: BTreeSet<String> = CORPUS_MD.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(md_files(&env.dst), expected);
    assert_eq!(env.index().doc_count(), CORPUS_MD.len());
    assert_eq!(s.files, CORPUS_MD.len());
    assert_eq!(s.converted, CORPUS_MD.len());
    assert_eq!(s.by_status.get("unsupported"), Some(&2));
    assert_eq!(s.by_status.get("ok"), Some(&12));
    assert_eq!(s.exit_code(), 0);

    // FR-20: räknare för överhoppat och undantaget.
    assert_eq!(s.skipped_hidden, 1);
    assert_eq!(s.skipped_temp, 1);
    assert_eq!(s.ignored_dirs, 1);
    let log = s.log_file.as_ref().unwrap();
    assert!(log.starts_with(env.config.state_dir.join("logs")) && log.is_file());

    // Inga kodord från dolda, temporära eller undantagna filer i DST.
    for f in files(&env.dst) {
        let text = String::from_utf8_lossy(&fs::read(env.dst.join(&f)).unwrap()).into_owned();
        for word in ["Blåbärssoppa", "Hjortronkräm", "Lingonsylt"] {
            assert!(!text.contains(word), "{word} found in {f}");
        }
    }

    // Bilder: fristående bilder lagras (ikon.png är under tröskeln).
    assert_eq!(s.images_skipped, 1);
    assert_eq!(s.new_assets, 3);
    let ikon = env.md("bilder/ikon.png.md");
    assert!(ikon.contains("<!-- docmirror:image-skipped "), "{ikon}");
    let schema = env.md("bilder/organisationsschema.png.md");
    assert!(schema.contains("](../_assets/"), "{schema}");
    assert!(schema.contains("<!-- docmirror:image-text "));
    assert!(schema.contains("Bildtext organisationsschema.png\n<!-- /docmirror:image-text -->"));
    let jpg = env
        .index()
        .assets()
        .find(|a| a.format == "jpeg")
        .unwrap()
        .clone();
    assert!(jpg.path.ends_with(".jpg"));
    assert_eq!(
        fs::read(env.dst.join(&jpg.path)).unwrap(),
        fs::read(corpus().join("bilder/fjällbild.jpg")).unwrap(),
        "raster assets are byte-identical copies"
    );

    // FR-07: lägesmarkörer från konverteraren; textfattig PDF routas om till VLM.
    let pdf = env.md("avtal/Avtal 2024 – leverantör.pdf.md");
    assert!(pdf.contains("\n<!-- docmirror:loc page=1 -->\n"));
    assert!(pdf.contains("route: \"native\""));
    let scanned = env.md("avtal/skannat-avtal.pdf.md");
    assert!(scanned.contains("route: \"vlm\""), "{scanned}");
    assert!(scanned.contains("Mockinnehåll i skannat-avtal.pdf."));
    let xlsx = env.md("ekonomi/budget.xlsx.md");
    assert!(xlsx.contains("\n<!-- docmirror:loc sheet=\"Blad1\" -->\n"));
    assert!(xlsx.contains("route: \"native\""));
}

#[test]
fn fr02_rapport_pdf_and_docx_get_separate_md() {
    let env = Env::new();
    env.write("rapport.pdf", b"%PDF-1.7 a");
    env.write("rapport.docx", b"PK\x03\x04 b");
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);
    assert_eq!(
        md_files(&env.dst),
        BTreeSet::from(["rapport.docx.md".to_owned(), "rapport.pdf.md".to_owned()])
    );
}

#[cfg(target_os = "linux")]
#[test]
fn fr19_collisions_case_and_nfc() {
    let env = Env::new();
    env.write("Rapport.pdf", b"%PDF-1 stor");
    env.write("rapport.pdf", b"%PDF-1 liten");
    env.write("Caf\u{e9}.txt", b"nfc");
    env.write("Cafe\u{301}.txt", b"nfd");
    let mock = Arc::new(MockConverter::new());
    let s = env.run(&mock);
    assert_eq!(s.collisions, 2);
    let index = env.index();

    let rapport = index.doc_by_source("rapport.pdf").unwrap();
    assert_eq!(
        rapport.md,
        format!("rapport.pdf~{}.md", rapport.key.prefix(6))
    );
    assert_eq!(rapport.collides_with.as_deref(), Some("Rapport.pdf"));
    assert_eq!(
        index.doc_by_source("Rapport.pdf").unwrap().md,
        "Rapport.pdf.md"
    );

    // NFD sorteras före NFC bytevis och behåller det (NFC-normaliserade) namnet.
    let nfd = index.doc_by_source("Cafe\u{301}.txt").unwrap();
    assert_eq!(nfd.md, "Caf\u{e9}.txt.md");
    let nfc = index.doc_by_source("Caf\u{e9}.txt").unwrap();
    assert_eq!(nfc.md, format!("Caf\u{e9}.txt~{}.md", nfc.key.prefix(6)));
    assert_eq!(md_files(&env.dst).len(), 4);

    let (fm, _) = split_md(&env.md(&rapport.md));
    assert_eq!(fm["collides_with"].as_str(), Some("Rapport.pdf"));
    assert_eq!(fm["source_path"].as_str(), Some("rapport.pdf"));

    // Stabilt vid omkörning.
    mock.reset();
    let s = env.run(&mock);
    assert_eq!((mock.calls(), s.unchanged), (0, 4));
}

#[test]
fn fr03_fr04_frontmatter_parses_and_source_line_follows() {
    let mut env = Env::corpus();
    env.config.source_url_base = Some("file://filserver.example/projekt/".into());
    let mock = Arc::new(MockConverter::new().fail_on("övrigt/data.csv"));
    env.run(&mock);
    let index = env.index();

    let mut statuses = BTreeSet::new();
    for md in md_files(&env.dst) {
        let text = env.md(&md);
        let (fm, body) = split_md(&text);
        let doc = index.doc_by_md(&md).unwrap();
        assert_eq!(fm["id"].as_str(), Some(doc.key.as_str()));
        assert_eq!(fm["source_path"].as_str(), Some(doc.source_path.as_str()));
        assert_eq!(fm["source_url"].as_str(), doc.source_url.as_deref());
        assert_eq!(fm["filetype"].as_str(), Some(doc.filetype.as_str()));
        assert_eq!(fm["source_size"].as_i64(), Some(doc.source_size as i64));
        assert_eq!(fm["source_mtime"].as_str(), Some(doc.source_mtime.as_str()));
        assert_eq!(fm["converted_at"].as_str(), Some(doc.converted_at.as_str()));
        let sha = fsio::sha256_file(&env.src.join(&doc.source_path)).unwrap();
        assert_eq!(fm["source_sha256"].as_str(), Some(sha.as_str()));
        assert_eq!(
            fm["versions"]["docmirror"].as_str(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        let assets: Vec<&str> = fm["assets"]
            .as_vec()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        let expected: Vec<&str> = doc.assets.iter().map(|a| a.as_str()).collect();
        assert_eq!(assets, expected);
        let status = fm["status"].as_str().unwrap().to_owned();
        match status.as_str() {
            "ok" => assert!(fm["status_reason"].is_null()),
            "unsupported" | "failed" => {
                assert!(fm["status_reason"].as_str().is_some());
                assert!(fm["route"].is_null() || status == "failed");
            }
            other => panic!("unexpected status {other}"),
        }
        statuses.insert(status);

        // Källraden direkt efter frontmatter.
        let mut lines = body.lines();
        assert_eq!(lines.next(), Some(""));
        let source_line = lines.next().unwrap();
        let url = doc.source_url.as_deref().unwrap();
        let name = doc.source_path.rsplit('/').next().unwrap();
        assert!(
            source_line.starts_with(&format!("> Källa: [{name}](<{url}>) · ")),
            "{source_line}"
        );
        assert!(source_line.contains(&format!(" · ändrad {}", &doc.source_mtime[..10])));
        assert!(source_line.ends_with(&format!("konverterad {}", &doc.converted_at[..10])));
    }
    assert_eq!(
        statuses,
        BTreeSet::from(["failed".into(), "ok".into(), "unsupported".into()])
    );

    // FR-04: URL-kodning av mellanslag, tankstreck och å/ä/ö.
    let pdf = env.md("avtal/Avtal 2024 – leverantör.pdf.md");
    assert!(pdf.contains(
        "> Källa: [Avtal 2024 – leverantör.pdf](<file://filserver.example/projekt/avtal/Avtal%202024%20%E2%80%93%20leverant%C3%B6r.pdf>) · PDF · 1 sida · ändrad "
    ));
}

#[test]
fn fr04_source_line_falls_back_to_source_path() {
    let env = Env::new();
    env.write("mapp med mellanslag/å ä.txt", b"hej");
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);
    let md = env.md("mapp med mellanslag/å ä.txt.md");
    let (fm, body) = split_md(&md);
    assert!(fm["source_url"].is_null());
    assert!(
        body.starts_with("\n> Källa: [å ä.txt](<mapp med mellanslag/å ä.txt>) · TXT · ändrad "),
        "{body}"
    );
}

#[test]
fn fr03_unsupported_file_gets_md_with_explanation() {
    let env = Env::corpus();
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);
    let zip = env.md("övrigt/arkiv.zip.md");
    let (fm, body) = split_md(&zip);
    assert_eq!(fm["status"].as_str(), Some("unsupported"));
    assert!(fm["route"].is_null());
    let lines: Vec<&str> = body.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2, "{body}");
    assert!(lines[0].starts_with("> Källa: [arkiv.zip]("));
    assert!(lines[1].starts_with("Innehållet har inte konverterats: arkivformatet ZIP"));
    assert!(
        env.md("övrigt/ritning.dwg.md")
            .contains("filformatet DWG stöds inte")
    );
}

#[test]
fn fr09_relative_image_links_from_nested_dirs() {
    let env = Env::new();
    env.write("a/b/c/doc.docx", b"PK\x03\x04 doc");
    env.write("top.docx", b"PK\x03\x04 top");
    let png = fs::read(corpus().join("bilder/organisationsschema.png")).unwrap();
    let mock = Arc::new(
        MockConverter::new()
            .with_image("a/b/c/doc.docx", png.clone())
            .with_image("top.docx", png),
    );
    let s = env.run(&mock);
    // Samma bild i två dokument: ett asset.
    assert_eq!((s.new_assets, s.reused_assets), (1, 1));
    let index = env.index();
    assert_eq!(index.asset_count(), 1);
    let asset = index.assets().next().unwrap().clone();
    assert_eq!(index.refcount(&asset.key), 2);

    let nested = env.md("a/b/c/doc.docx.md");
    assert!(nested.contains(&format!("![Figur i doc.docx](../../../{})", asset.path)));
    assert!(nested.contains(&format!(
        "<!-- docmirror:image-text {} -->\nText i bild från doc.docx\n<!-- /docmirror:image-text -->",
        asset.key
    )));
    assert!(
        env.md("top.docx.md")
            .contains(&format!("![Figur i top.docx]({})", asset.path))
    );
}

#[test]
fn fr15_incremental_runs() {
    let env = Env::corpus_copy();
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);
    let first_index = fs::read_to_string(env.dst.join("_index.jsonl")).unwrap();

    // Andra körningen konverterar ingenting.
    mock.reset();
    let s = env.run(&mock);
    assert_eq!(mock.calls(), 0);
    assert_eq!((s.converted, s.unchanged), (0, CORPUS_MD.len()));
    let second_index = fs::read_to_string(env.dst.join("_index.jsonl")).unwrap();
    let strip = |s: &str| s.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert_eq!(
        strip(&first_index),
        strip(&second_index),
        "only _meta may differ"
    );

    // Ändrat innehåll (ny storlek) konverteras.
    env.write("övrigt/data.csv", b"ny;rad\n1;2\n3;4\n");
    mock.reset();
    let s = env.run(&mock);
    assert_eq!(mock.converted(), ["övrigt/data.csv"]);
    assert_eq!(s.converted, 1);
    assert!(env.md("övrigt/data.csv.md").contains("3;4"));

    // Samma storlek, ny mtime men samma innehåll: SHA-256 avgör, ingen konvertering.
    let p = env.src.join("övrigt/anteckningar.md");
    let later = SystemTime::now() + Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(later)
        .unwrap();
    mock.reset();
    let s = env.run(&mock);
    assert_eq!((mock.calls(), s.unchanged), (0, CORPUS_MD.len()));
    // Mtime uppdaterades i indexet, så nästa körning tar den snabba vägen.
    let doc = env
        .index()
        .doc_by_source("övrigt/anteckningar.md")
        .unwrap()
        .clone();
    assert_eq!(doc.source_mtime, docmirror::index::format_timestamp(later));

    // Samma storlek, annat innehåll: konverteras.
    let old = fs::read(&p).unwrap();
    let mut changed = old.clone();
    changed[0] = if old[0] == b'X' { b'Y' } else { b'X' };
    fs::write(&p, &changed).unwrap();
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(later + Duration::from_secs(60))
        .unwrap();
    mock.reset();
    env.run(&mock);
    assert_eq!(mock.converted(), ["övrigt/anteckningar.md"]);

    // En .md som ändrats för hand skrivs om (avstämning).
    fs::write(env.dst.join("ekonomi/budget.xlsx.md"), "manipulerad").unwrap();
    mock.reset();
    env.run(&mock);
    assert_eq!(mock.converted(), ["ekonomi/budget.xlsx"]);
}

/// Bildflöde som registrerar `force_svg` och annars lagrar raster.
#[derive(Default)]
struct RecordingProcessor {
    force_svg: Mutex<Vec<bool>>,
}

impl ImageProcessor for RecordingProcessor {
    fn process<'a>(
        &'a self,
        img: &'a ImageData,
        ctx: &'a ImageContext<'a>,
    ) -> BoxFuture<'a, Result<ProcessedImage, ImageError>> {
        self.force_svg.lock().unwrap().push(ctx.force_svg);
        RasterProcessor.process(img, ctx)
    }
}

#[test]
fn fr16_force_rewrites_all_md_and_keeps_asset_ids() {
    let env = Env::corpus();
    let mock = Arc::new(MockConverter::new());
    let images = Arc::new(RecordingProcessor::default());
    let services = Services {
        converters: ConverterRegistry::single(mock.clone()),
        images: images.clone(),
    };
    pipeline::run_blocking(&env.opts(), &env.config, &services).unwrap();
    let before = env.index();
    let asset_ids: Vec<_> = before.assets().map(|a| a.key).collect();
    let doc_ids: Vec<_> = before.docs().map(|d| d.key).collect();
    assert!(!asset_ids.is_empty());
    mock.reset();
    let opts = RunOptions {
        force: true,
        force_svg: true,
        ..env.opts()
    };
    let s = pipeline::run_blocking(&opts, &env.config, &services).unwrap();
    assert_invariants(&env.dst);
    let unique: BTreeSet<String> = mock.converted().into_iter().collect();
    // Alla utom zip och dwg (som går till UnsupportedConverter) når mocken.
    assert_eq!(unique.len(), CORPUS_MD.len() - 2);
    assert_eq!(s.converted, CORPUS_MD.len());
    assert_eq!(s.new_assets, 0);
    let after = env.index();
    assert_eq!(after.assets().map(|a| a.key).collect::<Vec<_>>(), asset_ids);
    assert_eq!(after.docs().map(|d| d.key).collect::<Vec<_>>(), doc_ids);
    // --force-svg når bildflödet.
    let flags = images.force_svg.lock().unwrap().clone();
    assert!(flags.iter().any(|f| *f) && flags.iter().any(|f| !*f));
}

#[test]
fn fr17_prune_removes_vanished_sources_and_unused_assets() {
    let env = Env::new();
    env.write("kvar.docx", b"PK\x03\x04 kvar");
    env.write("borta/bort.docx", b"PK\x03\x04 bort");
    let jpg = fs::read(corpus().join("bilder/fjällbild.jpg")).unwrap();
    let png = fs::read(corpus().join("bilder/organisationsschema.png")).unwrap();
    let mock = Arc::new(
        MockConverter::new()
            .with_image("kvar.docx", png)
            .with_image("borta/bort.docx", jpg),
    );
    env.run(&mock);
    assert_eq!(env.index().asset_count(), 2);

    fs::remove_file(env.src.join("borta/bort.docx")).unwrap();
    let s = env.run(&mock);
    assert_eq!(s.vanished_kept, 1);
    assert!(env.dst.join("borta/bort.docx.md").is_file());
    assert_eq!(env.index().doc_count(), 2);

    let s = env.run_with(
        &mock,
        RunOptions {
            prune: true,
            ..env.opts()
        },
    );
    assert_eq!((s.removed_docs, s.removed_assets), (1, 1));
    assert!(
        !env.dst.join("borta").exists(),
        "empty mirrored dir removed"
    );
    let index = env.index();
    assert_eq!((index.doc_count(), index.asset_count()), (1, 1));
    assert_eq!(index.assets().next().unwrap().format, "png");
}

#[test]
fn fr17_excluded_paths_are_always_removed() {
    let mut env = Env::new();
    env.write("öppet/a.txt", b"a");
    env.write("hemligt/b.docx", b"PK\x03\x04 b");
    env.write("loggar/x.log", b"log");
    let jpg = fs::read(corpus().join("bilder/fjällbild.jpg")).unwrap();
    let mock = Arc::new(MockConverter::new().with_image("hemligt/b.docx", jpg));
    env.run(&mock);
    assert_eq!(env.index().doc_count(), 3);
    assert_eq!(env.index().asset_count(), 1);

    // Markörfil: katalogen undantas, utdata och assets tas bort utan --prune.
    env.write("hemligt/.docmirror-ignore", b"");
    // Glob-undantag.
    env.config.exclude = vec!["*.log".into()];
    let s = env.run(&mock);
    assert_eq!(s.removed_docs, 2);
    assert_eq!(s.removed_assets, 1);
    assert_eq!(
        files(&env.dst),
        BTreeSet::from(["_index.jsonl".to_owned(), "öppet/a.txt.md".to_owned()])
    );
    assert!(!env.dst.join("hemligt").exists());
}

#[test]
fn fr15_dry_run_writes_nothing() {
    let env = Env::corpus_copy();
    let mock = Arc::new(MockConverter::new());
    let dry = RunOptions {
        dry_run: true,
        ..env.opts()
    };
    let s = env.run_with(&mock, dry.clone());
    assert!(s.dry_run);
    assert_eq!(mock.calls(), 0);
    assert_eq!(s.plan.len(), CORPUS_MD.len());
    assert!(s.plan.iter().all(|l| l.starts_with("convert ")));
    assert!(!env.dst.exists());
    assert!(!env.config.state_dir.exists());

    env.run(&mock);
    let snapshot = |root: &Path| {
        files(root)
            .into_iter()
            .map(|f| (fs::read(root.join(&f)).unwrap(), f))
            .collect::<Vec<_>>()
    };
    let dst_before = snapshot(&env.dst);
    let state_before = snapshot(&env.config.state_dir);
    env.write("ny.txt", b"ny");
    fs::remove_file(env.src.join("övrigt/data.csv")).unwrap();
    mock.reset();
    let s = env.run_with(&mock, RunOptions { prune: true, ..dry });
    assert_eq!(mock.calls(), 0);
    assert_eq!(
        s.plan,
        [
            "convert ny.txt -> ny.txt.md (new)",
            "remove övrigt/data.csv.md (pruned: övrigt/data.csv)"
        ]
    );
    assert_eq!(snapshot(&env.dst), dst_before);
    assert_eq!(snapshot(&env.config.state_dir), state_before);
}

#[test]
fn failure_in_one_file_does_not_stop_the_run() {
    let env = Env::corpus();
    let mock = Arc::new(MockConverter::new().fail_on("ekonomi/budget.xlsx"));
    let s = env.run(&mock);
    assert_eq!(s.exit_code(), 2);
    assert_eq!(s.failed.len(), 1);
    assert_eq!(s.failed[0].source_path, "ekonomi/budget.xlsx");
    assert_eq!(s.converted, CORPUS_MD.len());
    let md = env.md("ekonomi/budget.xlsx.md");
    let (fm, body) = split_md(&md);
    assert_eq!(fm["status"].as_str(), Some("failed"));
    assert!(body.contains("\nKonverteringen misslyckades: mock-fel för ekonomi/budget.xlsx.\n"));
    assert_eq!(
        env.index()
            .doc_by_source("ekonomi/budget.xlsx")
            .unwrap()
            .status,
        DocStatus::Failed
    );

    // Misslyckade filer försöks igen vid nästa körning.
    let ok = Arc::new(MockConverter::new());
    let s = env.run(&ok);
    assert_eq!(ok.converted(), ["ekonomi/budget.xlsx"]);
    assert_eq!(s.exit_code(), 0);
}

#[test]
fn fr14_interrupted_run_is_recovered() {
    let env = Env::corpus_copy();
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);

    // Simulerat avbrott: en journalförd men inte checkpointad ändring, en kvarlämnad
    // temporärfil, en asset-fil utan post och en .md utan post (skriven men inte
    // journalförd) för en ny källfil.
    let mut doc = env
        .index()
        .doc_by_source("webb/om-projektet.html")
        .unwrap()
        .clone();
    doc.status_reason = Some("från journalen".into());
    let mut journal = Journal::open(&env.config.state_dir).unwrap();
    journal.append(&JournalOp::upsert(doc.clone())).unwrap();
    drop(journal);
    fs::write(
        env.dst.join("avtal/.docmirror-tmp-0123456789abcdef"),
        b"half",
    )
    .unwrap();
    let orphan = env.dst.join(format!("_assets/zz/zz{}.png", "0".repeat(24)));
    fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    fs::write(&orphan, b"orphan").unwrap();
    env.write("ny.txt", b"ny fil");
    fs::write(env.dst.join("ny.txt.md"), b"halvskriven").unwrap();
    assert!(invariants::check(&env.dst).is_err());

    mock.reset();
    env.run(&mock); // kontrollerar invarianterna
    assert_eq!(mock.converted(), ["ny.txt"]);
    assert!(fsio::find_temp_files(&env.dst).unwrap().is_empty());
    assert!(!orphan.exists());
    assert!(!env.dst.join("_assets/zz").exists());
    let index = env.index();
    assert_eq!(
        index
            .doc_by_source("webb/om-projektet.html")
            .unwrap()
            .status_reason
            .as_deref(),
        Some("från journalen"),
        "journal replayed into the snapshot"
    );
    assert!(env.md("ny.txt.md").contains("ny fil"));
    let journal = Journal::read(&Journal::file_path(&env.config.state_dir)).unwrap();
    assert!(journal.ops.is_empty(), "journal truncated at checkpoint");
}

#[test]
fn fr18_reserved_name_in_src_root_aborts_before_writing() {
    let env = Env::new();
    env.write("_assets/x.png", b"x");
    let mock = Arc::new(MockConverter::new());
    let err = pipeline::run_blocking(&env.opts(), &env.config, &services(&mock)).unwrap_err();
    assert!(err.to_string().contains("reserved"), "{err}");
    assert!(!env.dst.exists());
    assert!(!env.config.state_dir.exists());
}

#[test]
fn fr01_src_as_file_url() {
    let env = Env::new();
    env.write("a.txt", b"a");
    let mock = Arc::new(MockConverter::new());
    let url = format!(
        "file://{}",
        env.src
            .to_str()
            .unwrap()
            .replace('\\', "/")
            .replace(' ', "%20")
    );
    if !url.starts_with("file:///") {
        return; // Windows-sökväg; file://-URL:er avser containern.
    }
    env.run_with(
        &mock,
        RunOptions {
            src: url,
            ..env.opts()
        },
    );
    assert_eq!(md_files(&env.dst), BTreeSet::from(["a.txt.md".to_owned()]));
}

#[test]
fn invariants_checker_detects_violations() {
    let env = Env::new();
    env.write("a.txt", b"a");
    let mock = Arc::new(MockConverter::new());
    env.run(&mock);
    fs::write(env.dst.join("manifest.json"), b"{}").unwrap();
    fs::write(env.dst.join("bild.png"), b"x").unwrap();
    fs::remove_file(env.dst.join("a.txt.md")).unwrap();
    let errors = invariants::check(&env.dst).unwrap_err();
    let all = errors.join("\n");
    assert!(all.contains("manifest.json"), "{all}");
    assert!(all.contains("bild.png"), "{all}");
    assert!(all.contains("points to missing a.txt.md"), "{all}");
}

/// Konverterare som bara misslyckas i kontrollen före körningen.
struct DownConverter;

impl docmirror::converters::Converter for DownConverter {
    fn name(&self) -> &str {
        "down"
    }

    fn preflight(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Err("Docling is not reachable".to_owned()) })
    }

    fn convert<'a>(
        &'a self,
        _file: &'a docmirror::converters::SourceFile,
        _opts: &'a docmirror::converters::ConvertOptions,
    ) -> BoxFuture<
        'a,
        Result<docmirror::model::ConvertedDocument, docmirror::converters::ConvertError>,
    > {
        Box::pin(async { panic!("must not be called") })
    }
}

#[test]
fn fr08_unsupported_placeholder_docs_are_reconverted_when_a_converter_exists() {
    use docmirror::converters::UnsupportedConverter;
    let env = Env::corpus();
    // Första körningen utan riktig konverterare (som i WP4): allt blir unsupported.
    let placeholder = Services {
        converters: ConverterRegistry::single(Arc::new(UnsupportedConverter::with_reason(
            "ingen konverterare",
        ))),
        images: Arc::new(RasterProcessor),
    };
    pipeline::run_blocking(&env.opts(), &env.config, &placeholder).unwrap();
    assert!(
        env.index()
            .docs()
            .all(|d| d.status == DocStatus::Unsupported && d.backend.is_none())
    );

    // Med en tillgänglig konverterare konverteras allt som routas till den om, men
    // inte arkivet och DWG-filen (routas fortfarande till unsupported).
    let mock = Arc::new(MockConverter::new());
    let s = env.run(&mock);
    let mut converted = mock.converted();
    converted.sort();
    converted.dedup(); // den skannade PDF:en går native + VLM
    assert_eq!(converted.len(), CORPUS_MD.len() - 2, "{converted:?}");
    assert!(
        !converted
            .iter()
            .any(|p| p.ends_with(".zip") || p.ends_with(".dwg"))
    );
    assert_eq!(s.unchanged, 2);

    // Därefter är allt oförändrat.
    mock.reset();
    let s = env.run(&mock);
    assert_eq!((mock.calls(), s.converted), (0, 0));
}

#[test]
fn fr08_preflight_failure_aborts_before_converting() {
    let env = Env::corpus();
    let services = Services {
        converters: ConverterRegistry::single(Arc::new(DownConverter)),
        images: Arc::new(RasterProcessor),
    };
    let err = pipeline::run_blocking(&env.opts(), &env.config, &services).unwrap_err();
    assert!(err.to_string().contains("not reachable"), "{err}");
    assert!(md_files(&env.dst).is_empty());
}
