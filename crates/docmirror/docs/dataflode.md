# Dataflöde

Syfte: vägen från crawl av `/src` till publicerat `DST`.

```
crawl /src ─► router ─► docling (native | VLM via granite-vlm)
                │              └─► DoclingDocument-JSON + bilder (PNG som data-URI)
                ├─► fristående bild ─► docling (OCR/VLM-text) + bildflöde
                └─► okänt format ─► unsupported
bildflöde: storlekströskel ─► klassificering ─► dedup (bild-SHA-256 mot index)
          ─► svg-worker (diagram) ─► validering ─► _assets/*.svg
                                  └─ foto eller misslyckad SVG ─► originalraster ─► _assets/*.<ext>
skrivning: .md (atomiskt) ─► journal (/state) ─► _index.jsonl (atomisk snapshot)
```

- Routern väljer native, VLM eller unsupported; en PDF med för lite text i textlagret går om till VLM ([0057](../../../docs/beslut/0057-routing-textlager.md)). Fristående bilder går alltid native med OCR ([0058](../../../docs/beslut/0058-fristaende-bilder-native-ocr.md)).
- `docmirror` pratar bara HTTP med `docling`, `granite-vlm` och `svg-worker` ([0001](../../../docs/beslut/0001-docmirror-bara-http-from-scratch.md)).
- Före första skrivningen kontrolleras tjänsterna och modellerna, men bara om någon fil ska konverteras ([0045](../../../docs/beslut/0045-halsokontroll-preflight.md), [0056](../../../docs/beslut/0056-modellkontroll-fail-fast.md)).
- Detaljer: [crates/docmirror/docs/pipeline.md](pipeline.md), [crates/docmirror/docs/bilder-och-svg.md](bilder-och-svg.md), [crates/docmirror/docs/index-och-journal.md](index-och-journal.md).
