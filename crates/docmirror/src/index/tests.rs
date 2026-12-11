//! Tester för indexet, journalen och avstämningen (FR-12, FR-13, FR-14).

use std::fs;
use std::path::Path;

use super::reconcile::{self, ReconvertReason};
use super::*;

fn id(s: &str) -> Id {
    // Fyll ut korta testnamn till 26 tecken.
    Id::parse(&format!("{s:0<26}")).unwrap()
}

fn doc(key: &str, src: &str, assets: &[&str]) -> DocRecord {
    DocRecord {
        key: id(key),
        source_path: src.to_owned(),
        source_url: Some(format!("file://srv/p/{src}")),
        md: paths::md_path_for(src),
        md_sha256: fsio::sha256_hex(format!("md of {src}").as_bytes()),
        collides_with: None,
        source_size: 10,
        source_mtime: "2026-11-02T08:12:00Z".into(),
        source_sha256: "00".into(),
        filetype: "pdf".into(),
        route: Some(Route::Native),
        backend: Some("rs".into()),
        status: DocStatus::Ok,
        status_reason: None,
        pages: Some(2),
        slides: None,
        sheets: None,
        assets: assets.iter().map(|a| id(a)).collect(),
        converted_at: "2026-12-10T10:00:00Z".into(),
        versions: [("docmirror".to_owned(), "0.1.0".to_owned())].into(),
        needs_retry: false,
    }
}

fn vector_asset(key: &str, sha: &str, params: &str) -> AssetRecord {
    let key = id(key);
    AssetRecord {
        key,
        path: key.asset_path("svg"),
        image_sha256: sha.into(),
        svg_params: Some(params.into()),
        kind: AssetKind::Diagram,
        mode: AssetMode::Vector,
        format: "svg".into(),
        width: 100,
        height: 50,
        bytes: 123,
        status: AssetStatus::Ok,
        model: Some("baidu/Unlimited-SVG@rev".into()),
        temperature: Some(0.0),
    }
}

fn raster_asset(key: &str, sha: &str, status: AssetStatus) -> AssetRecord {
    let key = id(key);
    AssetRecord {
        key,
        path: key.asset_path("png"),
        image_sha256: sha.into(),
        svg_params: None,
        kind: AssetKind::Photo,
        mode: AssetMode::Raster,
        format: "png".into(),
        width: 100,
        height: 50,
        bytes: 456,
        status,
        model: None,
        temperature: None,
    }
}

fn sample_index() -> Index {
    let mut ix = Index::new();
    ix.upsert(vector_asset("k8", "sha-a", "p1").into()).unwrap();
    ix.upsert(raster_asset("3f", "sha-b", AssetStatus::Ok).into())
        .unwrap();
    ix.upsert(doc("w2", "avtal/avtal-2024.pdf", &["k8", "3f", "k8"]).into())
        .unwrap();
    ix.upsert(doc("9m", "data/budget.xlsx", &["3f"]).into())
        .unwrap();
    ix
}

/// Skriver `.md`- och asset-filer som stämmer med indexet.
fn materialize(dst: &Path, ix: &Index) {
    for d in ix.docs() {
        let p = dst.join(&d.md);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, format!("md of {}", d.source_path)).unwrap();
    }
    for a in ix.assets() {
        let p = dst.join(&a.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"img").unwrap();
    }
}

#[test]
fn fr13_round_trip_and_deterministic_sorted_output() {
    let ix = sample_index();
    let text = ix.to_jsonl();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5);
    let types_keys: Vec<(String, String)> = lines
        .iter()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            (
                v["type"].as_str().unwrap().to_owned(),
                v["key"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let expected = [
        ("meta", "_meta".to_owned()),
        ("doc", id("9m").to_string()),
        ("doc", id("w2").to_string()),
        ("asset", id("3f").to_string()),
        ("asset", id("k8").to_string()),
    ];
    for ((t, k), (et, ek)) in types_keys.iter().zip(expected.iter()) {
        assert_eq!((t.as_str(), k), (*et, ek));
    }

    // Insättningsordningen påverkar inte utdata.
    let mut other = Index::new();
    other
        .upsert(doc("9m", "data/budget.xlsx", &["3f"]).into())
        .unwrap();
    other
        .upsert(doc("w2", "avtal/avtal-2024.pdf", &["k8", "3f", "k8"]).into())
        .unwrap();
    other
        .upsert(raster_asset("3f", "sha-b", AssetStatus::Ok).into())
        .unwrap();
    other
        .upsert(vector_asset("k8", "sha-a", "p1").into())
        .unwrap();
    assert_eq!(other.to_jsonl(), text);

    let parsed = Index::from_jsonl(&text, Path::new("x")).unwrap();
    assert_eq!(parsed.to_jsonl(), text);
    assert_eq!(parsed.doc(&id("w2")), ix.doc(&id("w2")));
    assert_eq!(parsed.asset(&id("k8")), ix.asset(&id("k8")));
}

#[test]
fn fr13_index_contains_only_metadata_fields() {
    let text = sample_index().to_jsonl();
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        for forbidden in ["text", "content", "markdown", "body"] {
            assert!(v.get(forbidden).is_none(), "{forbidden} in {line}");
        }
    }
}

#[test]
fn fr13_snapshot_is_atomic_and_loadable() {
    let dir = tempfile::tempdir().unwrap();
    let mut ix = sample_index();
    ix.write_snapshot(dir.path(), "2026-12-10T14:03:22Z")
        .unwrap();
    assert!(fsio::find_temp_files(dir.path()).unwrap().is_empty());
    let loaded = Index::load(dir.path()).unwrap();
    assert_eq!(loaded.meta().updated_at, "2026-12-10T14:03:22Z");
    assert_eq!(loaded.meta().schema, SCHEMA_VERSION);
    assert_eq!(loaded.to_jsonl(), ix.to_jsonl());
}

#[test]
fn fr13_missing_or_empty_index_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Index::load(dir.path()).unwrap().doc_count(), 0);
    fs::write(dir.path().join(INDEX_FILE), "\n").unwrap();
    assert_eq!(Index::load(dir.path()).unwrap().doc_count(), 0);
}

#[test]
fn fr13_unknown_future_schema_is_rejected() {
    let text = r#"{"type":"meta","key":"_meta","schema":2,"tool":"docmirror","version":"9.0.0","updated_at":"x"}
{"type":"widget","key":"anything","new_field":true}
"#;
    let err = Index::from_jsonl(text, Path::new("i")).unwrap_err();
    assert!(
        matches!(err, IndexError::UnsupportedSchema { found: 2 }),
        "{err}"
    );
    let no_meta = serde_json::to_string(&Record::Doc(doc("w2", "a", &[]))).unwrap();
    assert!(matches!(
        Index::from_jsonl(&no_meta, Path::new("i")),
        Err(IndexError::MissingMeta)
    ));
}

#[test]
fn fr13_load_rejects_corrupt_or_unsafe_records() {
    let meta = serde_json::to_string(&Record::Meta(MetaRecord::default())).unwrap();
    let d = serde_json::to_string(&Record::Doc(doc("w2", "a", &[]))).unwrap();
    let dup = format!("{meta}\n{d}\n{d}\n");
    assert!(matches!(
        Index::from_jsonl(&dup, Path::new("i")),
        Err(IndexError::DuplicateKey(_))
    ));
    let mut bad = doc("w2", "a", &[]);
    bad.md = "../escape.md".into();
    let bad = serde_json::to_string(&Record::Doc(bad)).unwrap();
    assert!(matches!(
        Index::from_jsonl(&format!("{meta}\n{bad}\n"), Path::new("i")),
        Err(IndexError::UnsafePath { .. })
    ));
    assert!(matches!(
        Index::from_jsonl(&format!("{meta}\nnot json\n"), Path::new("i")),
        Err(IndexError::Parse { line: 2, .. })
    ));
    // Okända fält tolereras (fält får läggas till inom samma schema).
    let extended = d.replacen('{', r#"{"future_field":1,"#, 1);
    assert!(Index::from_jsonl(&format!("{meta}\n{extended}\n"), Path::new("i")).is_ok());
}

#[test]
fn lookups_by_source_and_md() {
    let ix = sample_index();
    assert_eq!(
        ix.doc_by_source("avtal/avtal-2024.pdf").unwrap().key,
        id("w2")
    );
    assert_eq!(ix.doc_by_md("data/budget.xlsx.md").unwrap().key, id("9m"));
    assert!(ix.doc_by_source("nope").is_none());
}

#[test]
fn dedup_lookups() {
    let mut ix = sample_index();
    assert_eq!(ix.find_vector_asset("sha-a", "p1").unwrap().key, id("k8"));
    assert!(ix.find_vector_asset("sha-a", "p2").is_none());
    assert!(ix.find_raster_asset("sha-a").is_none());
    assert_eq!(ix.find_raster_asset("sha-b").unwrap().key, id("3f"));

    // vector_failed (raster-reserv) används för rasterdedup men inte för vektordedup.
    ix.upsert(raster_asset("m1", "sha-c", AssetStatus::VectorFailed).into())
        .unwrap();
    assert_eq!(ix.find_raster_asset("sha-c").unwrap().key, id("m1"));
    ix.upsert(raster_asset("m2", "sha-d", AssetStatus::Failed).into())
        .unwrap();
    assert!(ix.find_raster_asset("sha-d").is_none());

    // Två kandidater: minst id väljs; tas den bort hittas nästa.
    ix.upsert(vector_asset("a0", "sha-a", "p1").into()).unwrap();
    assert_eq!(ix.find_vector_asset("sha-a", "p1").unwrap().key, id("a0"));
    ix.remove(&id("a0").to_string()).unwrap();
    assert_eq!(ix.find_vector_asset("sha-a", "p1").unwrap().key, id("k8"));

    // Ändrade svg_params i en upsert flyttar dedupnyckeln.
    ix.upsert(vector_asset("k8", "sha-a", "p9").into()).unwrap();
    assert!(ix.find_vector_asset("sha-a", "p1").is_none());
    assert_eq!(ix.find_vector_asset("sha-a", "p9").unwrap().key, id("k8"));
}

#[test]
fn refcounts_track_documents() {
    let mut ix = sample_index();
    // w2 refererar k8 två gånger men räknas en gång.
    assert_eq!(ix.refcount(&id("k8")), 1);
    assert_eq!(ix.refcount(&id("3f")), 2);
    assert!(ix.unreferenced_assets().is_empty());

    // Assets som refereras kan inte tas bort strikt.
    assert!(matches!(
        ix.remove(&id("3f").to_string()),
        Err(IndexError::AssetInUse { refs: 2, .. })
    ));

    // Uppdatera w2 så att den bara använder 3f.
    ix.upsert(doc("w2", "avtal/avtal-2024.pdf", &["3f"]).into())
        .unwrap();
    assert_eq!(ix.refcount(&id("k8")), 0);
    assert_eq!(ix.unreferenced_assets(), vec![id("k8")]);

    ix.remove(&id("9m").to_string()).unwrap();
    assert_eq!(ix.refcount(&id("3f")), 1);
    ix.remove(&id("k8").to_string()).unwrap();
    assert!(ix.asset(&id("k8")).is_none());
}

#[test]
fn strict_upsert_rejects_conflicts_without_changes() {
    let mut ix = sample_index();
    let before = ix.to_jsonl();
    assert!(matches!(
        ix.upsert(doc("zz", "avtal/avtal-2024.pdf", &[]).into()),
        Err(IndexError::DuplicateSourcePath { .. })
    ));
    let mut other = doc("zz", "other.pdf", &[]);
    other.md = "data/budget.xlsx.md".into();
    assert!(matches!(
        ix.upsert(other.into()),
        Err(IndexError::DuplicateMd { .. })
    ));
    assert!(matches!(
        ix.upsert(raster_asset("w2", "x", AssetStatus::Ok).into()),
        Err(IndexError::DuplicateKey(_))
    ));
    let mut outside = raster_asset("zz", "x", AssetStatus::Ok);
    outside.path = "bilder/x.png".into();
    assert!(matches!(
        ix.upsert(outside.into()),
        Err(IndexError::UnsafePath { .. })
    ));
    assert!(matches!(
        ix.remove(&id("zz").to_string()),
        Err(IndexError::InvalidKey(_))
    ));
    assert!(matches!(ix.remove("_meta"), Err(IndexError::InvalidKey(_))));
    assert_eq!(ix.to_jsonl(), before);
}

#[test]
fn fr14_journal_round_trip_and_truncate() {
    let state = tempfile::tempdir().unwrap();
    let mut j = Journal::open(state.path(), "t").unwrap();
    let ops = vec![
        JournalOp::upsert(vector_asset("k8", "sha-a", "p1")),
        JournalOp::upsert(doc("w2", "a.pdf", &["k8"])),
    ];
    j.append_batch(&ops).unwrap();
    j.append(&JournalOp::remove(id("w2"))).unwrap();
    let read = Journal::read(j.path()).unwrap();
    assert_eq!(read.ops.len(), 3);
    assert_eq!(read.ops[..2], ops[..]);
    assert!(!read.torn_tail);

    let mut ix = Index::new();
    let stats = journal::replay(j.path(), &mut ix).unwrap();
    assert_eq!(stats.applied, 3);
    assert!(ix.doc(&id("w2")).is_none());
    assert!(ix.asset(&id("k8")).is_some());

    j.truncate().unwrap();
    assert!(Journal::read(j.path()).unwrap().ops.is_empty());
    j.append(&JournalOp::remove(id("k8"))).unwrap();
    assert_eq!(Journal::read(j.path()).unwrap().ops.len(), 1);
}

#[test]
fn fr14_torn_last_line_is_ignored_and_repaired() {
    let state = tempfile::tempdir().unwrap();
    let mut j = Journal::open(state.path(), "t").unwrap();
    j.append(&JournalOp::upsert(doc("w2", "a.pdf", &[])))
        .unwrap();
    let path = j.path().to_path_buf();
    drop(j);
    // Avbrott mitt i nästa rad.
    let full = serde_json::to_string(&JournalOp::upsert(doc("9m", "b.pdf", &[]))).unwrap();
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(&full.as_bytes()[..full.len() / 2]);
    fs::write(&path, &bytes).unwrap();

    let read = Journal::read(&path).unwrap();
    assert_eq!(read.ops.len(), 1);
    assert!(read.torn_tail);

    // Nollfyllnad efter krasch räknas också som avbruten sista rad.
    let valid_len = usize::try_from(read.valid_len).unwrap();
    let mut zeros = bytes[..valid_len].to_vec();
    zeros.extend_from_slice(&[0, 0, 0, 0]);
    fs::write(&path, &zeros).unwrap();
    assert!(Journal::read(&path).unwrap().torn_tail);

    // Öppna: svansen tas bort och nya rader blir hela.
    let mut j = Journal::open(state.path(), "t").unwrap();
    j.append(&JournalOp::upsert(doc("9m", "b.pdf", &[])))
        .unwrap();
    let read = Journal::read(&path).unwrap();
    assert_eq!(read.ops.len(), 2);
    assert!(!read.torn_tail);

    // En trasig rad mitt i filen är ett fel.
    let mut mid = b"garbage\n".to_vec();
    mid.extend_from_slice(&fs::read(&path).unwrap());
    fs::write(&path, &mid).unwrap();
    assert!(matches!(
        Journal::read(&path),
        Err(IndexError::Parse { line: 1, .. })
    ));
}

#[test]
fn fr14_complete_last_line_without_newline_is_kept() {
    let state = tempfile::tempdir().unwrap();
    let path = Journal::file_path(state.path());
    let line = serde_json::to_string(&JournalOp::upsert(doc("w2", "a.pdf", &[]))).unwrap();
    fs::write(
        &path,
        format!("{{\"op\":\"header\",\"dst_id\":\"t\"}}\n{line}"),
    )
    .unwrap();
    let read = Journal::read(&path).unwrap();
    assert_eq!(read.ops.len(), 1);
    assert_eq!(read.dst_id.as_deref(), Some("t"));
    assert!(read.missing_newline);
    let mut j = Journal::open(state.path(), "t").unwrap();
    j.append(&JournalOp::remove(id("w2"))).unwrap();
    assert_eq!(Journal::read(&path).unwrap().ops.len(), 2);
}

/// Granskningsfix 4: `DST` får ett `dst_id` som behålls, och journalen bär det i sitt
/// huvud.
#[test]
fn review_04_dst_id_is_created_once_and_written_to_journal_header() {
    let dst = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let (mut store, _) = IndexStore::open(dst.path(), state.path()).unwrap();
    let first = store
        .index()
        .meta()
        .dst_id
        .clone()
        .expect("dst_id assigned");
    assert!(Id::parse(&first).is_ok());
    // Skrivet till _index.jsonl direkt, innan journalen fick sitt huvud.
    assert_eq!(
        Index::load(dst.path()).unwrap().meta().dst_id.as_deref(),
        Some(first.as_str())
    );
    store
        .apply(JournalOp::upsert(doc("w2", "a.pdf", &[])))
        .unwrap();
    let read = Journal::read(&Journal::file_path(state.path())).unwrap();
    assert_eq!(read.dst_id.as_deref(), Some(first.as_str()));
    store.checkpoint("2026-12-11T10:00:00Z").unwrap();
    drop(store);
    let (store, _) = IndexStore::open(dst.path(), state.path()).unwrap();
    assert_eq!(store.index().meta().dst_id.as_deref(), Some(first.as_str()));
    assert!(
        Index::load(dst.path())
            .unwrap()
            .to_jsonl()
            .contains(&format!("\"dst_id\":\"{first}\""))
    );
}

/// Granskningsfix 4: en journal från ett annat `DST` (delad state-volym) spelas aldrig
/// upp; körningen avbryts, eller journalen kastas med `discard_foreign_journal`.
#[test]
fn review_04_foreign_journal_is_refused_or_discarded() {
    let dst_a = tempfile::tempdir().unwrap();
    let dst_b = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    {
        let (mut a, _) = IndexStore::open(dst_a.path(), state.path()).unwrap();
        a.apply(JournalOp::upsert(doc("w2", "a.pdf", &[]))).unwrap();
        // Ingen kontrollpunkt: journalen innehåller A:s ändring.
    }
    // B har ännu inget dst_id: journalen hör ändå inte hit.
    let err = IndexStore::open(dst_b.path(), state.path()).unwrap_err();
    assert!(matches!(err, IndexError::ForeignJournal { .. }), "{err}");
    assert!(err.to_string().contains("--discard-journal"), "{err}");
    assert!(
        !Index::file_path(dst_b.path()).exists(),
        "nothing written to B"
    );

    let (b, report) = IndexStore::open_with(
        dst_b.path(),
        state.path(),
        OpenOptions {
            discard_foreign_journal: true,
        },
    )
    .unwrap();
    assert_eq!((report.replayed, report.discarded), (0, 1));
    assert_eq!(b.index().doc_count(), 0);
    let b_id = b.index().meta().dst_id.clone().unwrap();
    drop(b);
    let read = Journal::read(&Journal::file_path(state.path())).unwrap();
    assert_eq!(read.dst_id.as_deref(), Some(b_id.as_str()));
    assert!(read.ops.is_empty());

    // A har nu ett annat id än journalen (B:s huvud) men journalen är tom: inget fel.
    IndexStore::open(dst_a.path(), state.path()).unwrap();
}

/// Granskningsfix 4: journal utan huvud (äldre version) godtas bara mot ett `DST` utan
/// `dst_id` (samma äldre version); mot ett `DST` med `dst_id` är den främmande.
#[test]
fn review_04_legacy_journal_without_header() {
    let dst = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let path = Journal::file_path(state.path());
    let line = serde_json::to_string(&JournalOp::upsert(doc("w2", "a.pdf", &[]))).unwrap();
    fs::write(&path, format!("{line}\n")).unwrap();
    let (store, report) = IndexStore::open(dst.path(), state.path()).unwrap();
    assert_eq!(report.replayed, 1);
    assert!(store.index().meta().dst_id.is_some());
    // Uppspelningen sparades innan journalen tömdes.
    assert_eq!(Index::load(dst.path()).unwrap().doc_count(), 1);
    drop(store);

    fs::write(&path, format!("{line}\n")).unwrap();
    let err = IndexStore::open(dst.path(), state.path()).unwrap_err();
    assert!(matches!(err, IndexError::ForeignJournal { .. }), "{err}");
}

/// Simulerat avbrott: ändringar finns i journalen men inte i snapshot.
#[test]
fn fr14_crash_simulation_journal_newer_than_snapshot() {
    let dst = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();

    // Körning 1: två dokument, kontrollpunkt, sedan fler ändringar och "krasch".
    {
        let (mut store, report) = IndexStore::open(dst.path(), state.path()).unwrap();
        assert_eq!(report, OpenReport::default());
        store
            .apply_batch(vec![
                JournalOp::upsert(vector_asset("k8", "sha-a", "p1")),
                JournalOp::upsert(doc("w2", "a.pdf", &["k8"])),
            ])
            .unwrap();
        store
            .apply(JournalOp::upsert(doc("9m", "b.pdf", &[])))
            .unwrap();
        store.checkpoint("2026-12-10T10:00:00Z").unwrap();
        assert!(
            Journal::read(&Journal::file_path(state.path()))
                .unwrap()
                .ops
                .is_empty()
        );

        store
            .apply_batch(vec![
                JournalOp::upsert(raster_asset("3f", "sha-b", AssetStatus::Ok)),
                JournalOp::upsert(doc("9m", "b.pdf", &["3f"])),
            ])
            .unwrap();
        store.apply(JournalOp::remove(id("w2"))).unwrap();
        // Ingen checkpoint: processen dör här.
    }
    let snapshot = Index::load(dst.path()).unwrap();
    assert!(snapshot.doc(&id("w2")).is_some());
    assert!(snapshot.asset(&id("3f")).is_none());

    // Körning 2: snapshot + journal ger det senaste tillståndet.
    let (store, report) = IndexStore::open(dst.path(), state.path()).unwrap();
    assert_eq!(report.replayed, 3);
    let ix = store.index();
    assert!(ix.doc(&id("w2")).is_none());
    assert_eq!(ix.doc(&id("9m")).unwrap().assets, vec![id("3f")]);
    assert_eq!(ix.refcount(&id("3f")), 1);
    assert_eq!(ix.unreferenced_assets(), vec![id("k8")]);
}

/// Avbrott mellan snapshot och trunkering: journalen spelas upp ovanpå en snapshot som
/// redan innehåller ändringarna och ska ge samma tillstånd.
#[test]
fn fr14_replay_onto_snapshot_that_already_contains_ops_is_idempotent() {
    let ops = vec![
        JournalOp::upsert(doc("aa", "x.pdf", &[])),
        JournalOp::remove(id("aa")),
        JournalOp::upsert(doc("bb", "x.pdf", &["k8"])),
        JournalOp::upsert(vector_asset("k8", "sha", "p")),
        JournalOp::upsert(doc("cc", "y.pdf", &["k8"])),
        JournalOp::remove(id("bb")),
    ];
    let mut original = Index::new();
    for op in &ops {
        original.apply(op).unwrap();
    }
    let mut replayed = original.clone();
    for op in &ops {
        replayed.apply_replay(op).unwrap();
    }
    assert_eq!(replayed.to_jsonl(), original.to_jsonl());
    assert_eq!(replayed.refcount(&id("k8")), 1);
}

#[test]
fn store_rejects_invalid_op_but_journals_applied_prefix() {
    let dst = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let (mut store, _) = IndexStore::open(dst.path(), state.path()).unwrap();
    let err = store
        .apply_batch(vec![
            JournalOp::upsert(doc("w2", "a.pdf", &[])),
            JournalOp::upsert(doc("9m", "a.pdf", &[])),
        ])
        .unwrap_err();
    assert!(matches!(err, IndexError::DuplicateSourcePath { .. }));
    let read = Journal::read(&Journal::file_path(state.path())).unwrap();
    assert_eq!(read.ops.len(), 1);
    assert_eq!(store.index().doc_count(), 1);
}

#[test]
fn fr14_reconcile_clean_tree() {
    let dst = tempfile::tempdir().unwrap();
    let mut ix = sample_index();
    materialize(dst.path(), &ix);
    ix.write_snapshot(dst.path(), "t").unwrap();
    let plan = reconcile::plan(dst.path(), &ix).unwrap();
    assert!(plan.is_clean(), "{plan:?}");
}

#[test]
fn fr14_reconcile_removes_orphans_and_temp_files_and_flags_md() {
    let dst = tempfile::tempdir().unwrap();
    let root = dst.path();
    let mut ix = sample_index();
    // Ett asset utan referenser (rapporteras, tas inte bort).
    ix.upsert(raster_asset("zz", "sha-z", AssetStatus::Ok).into())
        .unwrap();
    materialize(root, &ix);
    ix.write_snapshot(root, "t").unwrap();

    // Föräldralösa assets från en avbruten körning, inklusive en egen shard-katalog.
    let orphan = id("q1").asset_path("svg");
    fs::create_dir_all(root.join(&orphan).parent().unwrap()).unwrap();
    fs::write(root.join(&orphan), b"<svg/>").unwrap();
    let orphan2 = format!("{}/{}.png", id("3f").shard(), id("3g"));
    fs::write(root.join(ASSETS_DIR).join(&orphan2), b"x").unwrap();
    // Temporärfiler i olika kataloger.
    fs::write(root.join(".docmirror-tmp-aaaa"), b"x").unwrap();
    fs::write(root.join("avtal/.docmirror-tmp-bbbb"), b"x").unwrap();
    fs::write(root.join("_assets/3f/.docmirror-tmp-cccc"), b"x").unwrap();
    // Ändrad .md, saknad .md, okänd .md och främmande fil.
    fs::write(root.join("avtal/avtal-2024.pdf.md"), b"edited").unwrap();
    fs::remove_file(root.join("data/budget.xlsx.md")).unwrap();
    fs::write(root.join("avtal/gammal.pdf.md"), b"stray").unwrap();
    fs::write(root.join("avtal/notes.txt"), b"?").unwrap();

    let plan = reconcile::plan(root, &ix).unwrap();
    assert_eq!(plan.temp_files.len(), 3);
    let mut orphans: Vec<String> = plan
        .orphan_asset_files
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    orphans.sort();
    let mut expected = vec![orphan.clone(), format!("{ASSETS_DIR}/{orphan2}")];
    expected.sort();
    assert_eq!(orphans, expected);
    assert_eq!(
        plan.reconvert,
        vec![
            (id("9m"), ReconvertReason::MdMissing),
            (id("w2"), ReconvertReason::MdMismatch),
        ]
    );
    assert_eq!(
        plan.stray_md,
        vec![std::path::PathBuf::from("avtal").join("gammal.pdf.md")]
    );
    assert_eq!(
        plan.foreign_files,
        vec![std::path::PathBuf::from("avtal").join("notes.txt")]
    );
    assert_eq!(plan.unreferenced_assets, vec![id("zz")]);
    assert!(plan.missing_asset_files.is_empty());

    let report = reconcile::apply(root, &plan).unwrap();
    assert_eq!(report.removed_temp_files, 3);
    assert_eq!(report.removed_asset_files, 2);
    assert_eq!(report.removed_dirs, 1); // _assets/q1 blev tom
    assert!(!root.join(&orphan).exists());
    assert!(root.join(id("zz").asset_path("png")).exists());
    assert!(root.join(id("3f").asset_path("png")).exists());
    assert!(root.join("avtal/gammal.pdf.md").exists());
    assert!(fsio::find_temp_files(root).unwrap().is_empty());

    // Efter apply återstår bara det som anroparen ska hantera.
    let again = reconcile::plan(root, &ix).unwrap();
    assert!(again.temp_files.is_empty() && again.orphan_asset_files.is_empty());
    assert_eq!(again.reconvert.len(), 2);
}

#[test]
fn fr14_reconcile_flags_docs_with_missing_assets() {
    let dst = tempfile::tempdir().unwrap();
    let mut ix = sample_index();
    materialize(dst.path(), &ix);
    fs::remove_file(dst.path().join(id("k8").asset_path("svg"))).unwrap();
    // 9m refererar ett asset som saknas helt i indexet.
    ix.upsert(doc("9m", "data/budget.xlsx", &["3f", "nn"]).into())
        .unwrap();
    let plan = reconcile::plan(dst.path(), &ix).unwrap();
    assert_eq!(plan.missing_asset_files, vec![id("k8")]);
    assert_eq!(
        plan.reconvert,
        vec![
            (id("9m"), ReconvertReason::AssetMissing(id("nn"))),
            (id("w2"), ReconvertReason::AssetMissing(id("k8"))),
        ]
    );
}

#[test]
fn fr14_reconcile_on_missing_dst() {
    let dir = tempfile::tempdir().unwrap();
    let ix = sample_index();
    let plan = reconcile::plan(&dir.path().join("nope"), &ix).unwrap();
    assert_eq!(plan.reconvert.len(), 2);
    assert!(plan.temp_files.is_empty());
}
