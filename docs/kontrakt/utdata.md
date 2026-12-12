# Utdatakontrakt för `DST`

Syfte: invarianterna som aldrig får brytas. Formatet är det publika gränssnittet mot sökskillen.

Formatet för källrad, lägesmarkörer, bildtextblock och index är ett **publikt gränssnitt** mot sökskillen. Det får bara ändras med versionshöjning av `schema` i `_meta`-posten i `_index.jsonl`.

1. **Källträdet skrivs aldrig.** `/src` monteras `:ro`.
2. **`DST` innehåller bara** `_index.jsonl` i roten, bildfiler under `_assets/<två första tecknen i id>/<id>.<ext>`, `.md`-filer i det speglade trädet och kataloger. Inga loggar, manifest, kvarlämnade temporärfiler eller bildfiler utanför `_assets/`.
3. **En `.md` per källfil**, namngiven `<originalnamn inkl. ändelse>.md`, i speglad katalogstruktur. Även filer som inte kan konverteras får en `.md` (frontmatter, källrad, förklaring). Undantagna filer (`exclude`, `.docmirror-ignore`) får ingen `.md` och ingen indexpost, och tidigare utdata för dem tas bort.
4. **Reserverade namn** i `DST`-roten: `_index.jsonl`, `_assets/`. Finns de i `SRC`-roten avbryts körningen innan något skrivs.
5. **Sökvägar normaliseras till NFC.** Kollision efter NFC eller (med `case_insensitive_target = true`) skiftlägesfri jämförelse: den andra i sorterad ordning får `~<6 första tecknen i dokumentets id>` före `.md`. Kollisionen loggas och syns i indexet.
6. **Frontmatter** (YAML) först i varje `.md`: dokument-id, `source_path` (exakt som på disk), `source_url`, filtyp, antal sidor/bilder/blad, storlek, mtime, SHA-256, `route` (`native`/`vlm`), Docling-backend, modell- och verktygsversioner, `converted_at`, `status` (`ok`/`partial`/`unsupported`/`failed`), asset-id:n i dokumentordning.
7. **Källrad** direkt efter frontmatter, URL-kodad länk:
   `> Källa: [avtal-2024.pdf](<source_url>) · PDF · 12 sidor · ändrad 2026-11-02 · konverterad 2026-12-10`
   `source_url` = `source_url_base` + `source_path`; saknas basen används `source_path` och en varning loggas.
8. **Lägesmarkörer** på egen rad: `<!-- docmirror:loc page=3 -->`, `<!-- docmirror:loc slide=7 -->`, `<!-- docmirror:loc sheet="Budget 2025" -->`, `<!-- docmirror:loc part="bilaga.pdf" -->`. PDF/skannat/flersidig TIFF: `page=`; PPTX: `slide=`; XLSX: `sheet=`; DOCX och HTML: inga sidmarkörer. **Regel för konsumenten: läget för en träff på rad *n* är den närmaste markören ovanför rad *n*.**
9. **Bildlänkar är relativa** (`../_assets/3f/3fq7….svg`) och följs av bildens text, om någon finns:
   ```
   <!-- docmirror:image-text <id> -->
   …text…
   <!-- /docmirror:image-text -->
   ```
10. **ID:n**: 128 slumpbitar (CSPRNG), 26 tecken gemen Crockford base32. Tilldelas en gång och återanvänds; härleds aldrig från sökväg eller innehåll.
11. **`_index.jsonl`**: en JSON-post per rad med `key` och `type` (`meta`, `doc`, `asset`), sorterad på `type` och sedan `key`. Bara metadata, aldrig extraherad text. Den enda sanningskällan för vad som är publicerat. Skrivs om atomiskt (temporärfil i samma katalog + rename) vid kontrollpunkter och vid körningens slut; ändringar däremellan går till en append-only-journal i `/state`.
12. **Varje asset-id** som någon `.md` refererar till finns både som fil och som `asset`-post; varje `doc`-post pekar på en befintlig `.md`.
13. **Temporärfiler** skrivs i målfilens katalog med prefixet `.docmirror-tmp-` och städas vid start.
14. **SVG** får `<metadata>` med asset-id och `docmirror`-version, men aldrig källa. Rasterbilder lämnas byte för byte orörda.
15. **Åtkomst:** `DST` ska ha samma eller snävare åtkomst än `SRC` (assets delas mellan dokument).

## Ändringar och kontroll

- En formatändring kräver höjt `schema` i `_meta`-posten och ett nytt beslut i [docs/beslut/](../beslut/README.md).
- I koden kontrolleras invarianterna av `invariants::check(dst)` (tester och release-kontroll). Mot ett befintligt `DST`: `docmirror check` ([docs/drift/kommandon.md](../drift/kommandon.md)).
- Detaljer som hör till kontraktet: källradens format [0035](../beslut/0035-kallradens-format.md), länkkodning [0025](../beslut/0025-lankkodning.md), kollisioner [0024](../beslut/0024-kollisioner-i-malsokvagar.md), id-kodning [0023](../beslut/0023-id-kodning.md), sorteringsordning [0022](../beslut/0022-index-sorteringsordning.md), lägen per format [0049](../beslut/0049-lagen-och-antal.md), bilder som inte lagras [0036](../beslut/0036-bilder-som-inte-lagras.md), SVG-metadata [0068](../beslut/0068-svg-metadata.md), markörlik text [0104](../beslut/0104-review-13-markorlik-text.md), extra fält i frontmatter [0037](../beslut/0037-frontmatter-extra-falt.md), bara metadata i index [0003](../beslut/0003-index-bara-metadata.md).
