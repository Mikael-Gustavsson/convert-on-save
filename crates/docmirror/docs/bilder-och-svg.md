# Bildflödet och SVG

Syfte: hur en bild blir raster eller SVG i `_assets/` (moduler `images`, `clients::svg`, `svg_validate`).

1. **Källa:** bilder från Docling kommer som PNG-data-URI:er ([0009](../../../docs/beslut/0009-bilder-som-png-data-uri.md)). Fristående bilder behåller källfilens byte; flersidig TIFF delas upp i en PNG per sida ([0050](../../../docs/beslut/0050-fristaende-bilder-och-flersidig-tiff.md)).
2. **Storlekströskel** (`images.min_side_px`) och dedup på bildens SHA-256, även under samtidig körning ([0030](../../../docs/beslut/0030-dedup-under-samtidig-korning.md)).
3. **Klassificering** diagram/foto: Doclings klass, annars heuristik på unika färger och plan andel ([0064](../../../docs/beslut/0064-bildklassificering.md)). Foton vektoriseras aldrig ([0004](../../../docs/beslut/0004-foton-vektoriseras-inte.md)).
4. **Förbehandling** som `infer_vllm.py`: EXIF, alfa mot vitt, pad till 2048×2048, PNG-data-URL ([0065](../../../docs/beslut/0065-svg-forbehandling.md)).
5. **Anrop** till `svg-worker` (`chat/completions`, `stream: false`, `svg.max_concurrency`) ([0066](../../../docs/beslut/0066-svg-anropet.md)).
6. **Validering** (extraktion, storlek, välformad XML, `<svg>`-rot). Underkänt svar → ett omförsök med `retry_temperature` 0,3 → originalrastret med `vector_failed` ([0067](../../../docs/beslut/0067-svg-validering-och-reserv.md), [0017](../../../docs/beslut/0017-svg-retry-temperature.md)).
7. **`<metadata>`** med asset-id och version, aldrig källan ([0068](../../../docs/beslut/0068-svg-metadata.md)).
8. **`svg_params`** avgör när en SVG genereras om; dedup på `(image_sha256, svg_params)` ([0069](../../../docs/beslut/0069-svg-params.md), [0070](../../../docs/beslut/0070-svg-dedup-och-force-svg.md)).

Fel: transportfel ger `needs_retry` ([0096](../../../docs/beslut/0096-review-05-needs-retry.md)); misslyckad vektorisering av ett befintligt raster uppdaterar posten ([0101](../../../docs/beslut/0101-review-10-misslyckad-vektorisering.md)). Alt-text och bildtextblock: [0071](../../../docs/beslut/0071-writer-alt-text-och-bildtextblock.md).
