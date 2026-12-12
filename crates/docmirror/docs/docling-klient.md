# Docling-klienten och VLM-vägen

Syfte: hur `clients::docling` anropar Docling (`rs` eller `py`) och mappar svaret till mellanmodellen.

- **Anrop:** filnamnet skickas som `input.<ändelse>` ([0047](../../../docs/beslut/0047-filnamn-till-docling.md)); OCR med Tesseract `swe` ([0010](../../../docs/beslut/0010-ocr-tesseract-swe.md)).
- **Hälsokontroll** före första skrivningen: `rs` `GET /ready`, `py` `GET /health` ([0045](../../../docs/beslut/0045-halsokontroll-preflight.md)).
- **Omförsök** i `clients::http` (inte vid HTTP 500 eller tidsgräns) ([0043](../../../docs/beslut/0043-omforsok.md)). Svar läses med gräns ([0105](../../../docs/beslut/0105-review-14-storleksgranser.md)).
- **Felkartläggning** till `unsupported`/`failed`/`partial` per backend ([0044](../../../docs/beslut/0044-felkartlaggning-docling.md)).
- **Mappning** (`mapper`): rubriker, listor, tabeller, bildtexter, `furniture` hoppas över ([0048](../../../docs/beslut/0048-mappning-doclingdocument.md)). Lägen och antal per format ([0049](../../../docs/beslut/0049-lagen-och-antal.md)); DOCX saknar sidproveniens ([0013](../../../docs/beslut/0013-docx-utan-sidproveniens.md)).
- **VLM-vägen:** samma klient med `pipeline=vlm` ([0051](../../../docs/beslut/0051-vlm-via-docling.md)), `vlm_model=<repo-id>` per anrop ([0055](../../../docs/beslut/0055-vlm-model-per-anrop.md)), `fine_route` för 500M ([0008](../../../docs/beslut/0008-fine-route-for-alla-sidor.md)), modellkontroll mot `{vlm.url}/models` ([0056](../../../docs/beslut/0056-modellkontroll-fail-fast.md)).
- **Sidmarkörer på VLM-vägen:** en PDF med flera sidor konverteras sida för sida (`pages=N-N`) ([0110](../../../docs/beslut/0110-vlm-sidmarkorer.md)).
- **VLM-fel** ger native-resultatet med status `partial` ([0059](../../../docs/beslut/0059-vlm-fel-reserv.md)).
- Routing och skannade PDF:er: [0057](../../../docs/beslut/0057-routing-textlager.md).
