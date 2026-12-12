# Omstrukturering av AGENTS.md (2026-12-12)

Mappning från den gamla `AGENTS.md` (477 rader, commit `a132410`) till de nya filerna. Radnumren avser `git show a132410:AGENTS.md`. Texten är flyttad ordagrant om inget annat sägs; avsnitt 1, 5 och 6 är dessutom sammanfattade i den nya `AGENTS.md`.

| Gamla rader | Avsnitt | Innehåll (början) | Ny plats |
|---|---|---|---|
| 1–7 | (början) | # AGENTS.md – docmirror | [AGENTS.md](../AGENTS.md) |
| 9–31 | 2. Arkitektur | ## 2. Arkitektur | [docs/drift/profiler.md](drift/profiler.md) |
| 33–33 | Containrar (`compose.yaml`) | Varför `docmirror` bara pratar HTTP och är `FROM scratch`: | [docs/beslut/0001-docmirror-bara-http-from-scratch.md](beslut/0001-docmirror-bara-http-from-scratch.md) |
| 35–60 | Moduler (`crates/docmirror/src/`) | ### Moduler (`crates/docmirror/src/`) | [crates/docmirror/docs/moduler.md](../crates/docmirror/docs/moduler.md) |
| 62–73 | Dataflöde | ### Dataflöde | [crates/docmirror/docs/dataflode.md](../crates/docmirror/docs/dataflode.md) |
| 75–100 | 3. Utdatakontrakt (invarianter som aldrig får brytas) | ## 3. Utdatakontrakt (invarianter som aldrig får brytas) | [docs/kontrakt/utdata.md](kontrakt/utdata.md) |
| 102–136 | 4. Kommandon (allt i containrar) | ## 4. Kommandon (allt i containrar) | [docs/utveckling/bygg-och-test.md](utveckling/bygg-och-test.md) |
| 138–169 | 4. Kommandon (allt i containrar) | Körning per profil: | [docs/drift/kommandon.md](drift/kommandon.md) |
| 171–176 | 4. Kommandon (allt i containrar) | Integrationstester mot riktig `docling-rs-serve` (CPU) är `# | [docs/utveckling/bygg-och-test.md](utveckling/bygg-och-test.md) |
| 178–178 | 4. Kommandon (allt i containrar) | Invarianterna för ett befintligt `DST` kontrolleras med runt | [docs/drift/kommandon.md](drift/kommandon.md) |
| 180–185 | 4. Kommandon (allt i containrar) | Frågekontrollen (`questions.jsonl`, samma implementation som | [docs/utveckling/bygg-och-test.md](utveckling/bygg-och-test.md) |
| 187–216 | 4. Kommandon (allt i containrar) | Profilen `mock` (VLM- och SVG-vägen utan GPU; `docling` mot  | [docs/utveckling/integrationstester.md](utveckling/integrationstester.md) |
| 218–218 | 4. Kommandon (allt i containrar) | `mock-openai` styrs med `MOCK_MODE=granite\|svg`, `MOCK_SERVE | [crates/mock-openai/AGENTS.md](../crates/mock-openai/AGENTS.md), [docs/utveckling/integrationstester.md](utveckling/integrationstester.md) |
| 220–227 | 4. Kommandon (allt i containrar) | GPU-beroende integrationstester är `#[ignore]` och körs uttr | [docs/utveckling/integrationstester.md](utveckling/integrationstester.md) |
| 229–234 | 4. Kommandon (allt i containrar) | Release-kontroll (PRD avsnitt 10; release-agenten `.claude/a | [docs/utveckling/release.md](utveckling/release.md) |
| 236–244 | Konfiguration | ### Konfiguration | [docs/drift/konfiguration.md](drift/konfiguration.md) |
| 246–255 | 5. Kodkonventioner | ## 5. Kodkonventioner | [docs/utveckling/kodkonventioner.md](utveckling/kodkonventioner.md) |
| 257–266 | 6. Får aldrig göras | ## 6. Får aldrig göras | [AGENTS.md](../AGENTS.md) |
| 268–270 | 7. Öppna frågor / beslut | ## 7. Öppna frågor / beslut | [docs/beslut/README.md](beslut/README.md) |
| 272–272 | 7. Öppna frågor / beslut | Behörigheter: | [docs/beslut/0002-behorigheter-en-kallkatalog.md](beslut/0002-behorigheter-en-kallkatalog.md) |
| 273–273 | 7. Öppna frågor / beslut | Indexets innehåll: | [docs/beslut/0003-index-bara-metadata.md](beslut/0003-index-bara-metadata.md) |
| 274–274 | 7. Öppna frågor / beslut | Foton: | [docs/beslut/0004-foton-vektoriseras-inte.md](beslut/0004-foton-vektoriseras-inte.md) |
| 275–275 | 7. Öppna frågor / beslut | `--force` och tidsstämpel: | [docs/beslut/0005-force-och-converted-at.md](beslut/0005-force-och-converted-at.md) |
| 276–276 | 7. Öppna frågor / beslut | Ingen lokal byggmiljö: | [docs/beslut/0006-ingen-lokal-byggmiljo.md](beslut/0006-ingen-lokal-byggmiljo.md) |
| 278–278 | 7. Öppna frågor / beslut | Beslut 2026-12-10 (efter Steg 0, se `docs/steg0-*.md`): | [docs/beslut/README.md](beslut/README.md) |
| 280–280 | 7. Öppna frågor / beslut | Separata vLLM-versioner: | [docs/beslut/0007-separata-vllm-versioner.md](beslut/0007-separata-vllm-versioner.md) |
| 281–281 | 7. Öppna frågor / beslut | Täthetsroutern (500M): | [docs/beslut/0008-fine-route-for-alla-sidor.md](beslut/0008-fine-route-for-alla-sidor.md) |
| 282–282 | 7. Öppna frågor / beslut | Bilder från docling-rs: | [docs/beslut/0009-bilder-som-png-data-uri.md](beslut/0009-bilder-som-png-data-uri.md) |
| 283–283 | 7. Öppna frågor / beslut | OCR: | [docs/beslut/0010-ocr-tesseract-swe.md](beslut/0010-ocr-tesseract-swe.md) |
| 284–284 | 7. Öppna frågor / beslut | GPU-minne: | [docs/beslut/0011-gpu-minne-preliminart.md](beslut/0011-gpu-minne-preliminart.md) |
| 285–285 | 7. Öppna frågor / beslut | Ingen NVIDIA-GPU på utvecklingsmaskinen | [docs/beslut/0012-ingen-nvidia-gpu-lokalt.md](beslut/0012-ingen-nvidia-gpu-lokalt.md) |
| 286–286 | 7. Öppna frågor / beslut | DOCX ger ingen sidproveniens | [docs/beslut/0013-docx-utan-sidproveniens.md](beslut/0013-docx-utan-sidproveniens.md) |
| 288–288 | 7. Öppna frågor / beslut | Implementationsval i WP1: | [docs/beslut/README.md](beslut/README.md) |
| 290–290 | 7. Öppna frågor / beslut | En `docmirror`-tjänst per profil | [docs/beslut/0014-en-docmirror-tjanst-per-profil.md](beslut/0014-en-docmirror-tjanst-per-profil.md) |
| 291–291 | 7. Öppna frågor / beslut | `docling-py` | [docs/beslut/0015-docling-py-alias-docling.md](beslut/0015-docling-py-alias-docling.md) |
| 292–292 | 7. Öppna frågor / beslut | `SRC_PATH`/`DST_PATH` | [docs/beslut/0016-src-dst-ogiltigt-standardvarde.md](beslut/0016-src-dst-ogiltigt-standardvarde.md) |
| 293–293 | 7. Öppna frågor / beslut | `svg.retry_temperature = 0.3` | [docs/beslut/0017-svg-retry-temperature.md](beslut/0017-svg-retry-temperature.md) |
| 294–294 | 7. Öppna frågor / beslut | `--force-svg` tillsammans med avstängd SVG | [docs/beslut/0018-force-svg-med-avstangd-svg.md](beslut/0018-force-svg-med-avstangd-svg.md) |
| 295–295 | 7. Öppna frågor / beslut | Licenser i runtime-avbilden: | [docs/beslut/0019-licenser-i-runtime-avbilden.md](beslut/0019-licenser-i-runtime-avbilden.md) |
| 298–298 | 7. Öppna frågor / beslut | Implementationsval i WP3 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 300–300 | 7. Öppna frågor / beslut | Nya crates: | [docs/beslut/0020-wp3-crates.md](beslut/0020-wp3-crates.md) |
| 301–301 | 7. Öppna frågor / beslut | Ny modul `fsio`: | [docs/beslut/0021-fsio-modul.md](beslut/0021-fsio-modul.md) |
| 302–302 | 7. Öppna frågor / beslut | Sorteringsordning i `_index.jsonl`: | [docs/beslut/0022-index-sorteringsordning.md](beslut/0022-index-sorteringsordning.md) |
| 303–303 | 7. Öppna frågor / beslut | Id-kodning: | [docs/beslut/0023-id-kodning.md](beslut/0023-id-kodning.md) |
| 304–304 | 7. Öppna frågor / beslut | Kollisioner: | [docs/beslut/0024-kollisioner-i-malsokvagar.md](beslut/0024-kollisioner-i-malsokvagar.md) |
| 305–305 | 7. Öppna frågor / beslut | Länkkodning: | [docs/beslut/0025-lankkodning.md](beslut/0025-lankkodning.md) |
| 306–306 | 7. Öppna frågor / beslut | Journal: | [docs/beslut/0026-journal.md](beslut/0026-journal.md) |
| 307–307 | 7. Öppna frågor / beslut | Avstämning | [docs/beslut/0027-avstamning-plan-apply.md](beslut/0027-avstamning-plan-apply.md) |
| 309–309 | 7. Öppna frågor / beslut | Implementationsval i WP4 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 311–311 | 7. Öppna frågor / beslut | Nya crates: | [docs/beslut/0028-wp4-crates-och-boxfuture.md](beslut/0028-wp4-crates-och-boxfuture.md) |
| 312–312 | 7. Öppna frågor / beslut | Mellanmodell (`model`) | [docs/beslut/0029-mellanmodell.md](beslut/0029-mellanmodell.md) |
| 313–313 | 7. Öppna frågor / beslut | Dedup under samtidig körning: | [docs/beslut/0030-dedup-under-samtidig-korning.md](beslut/0030-dedup-under-samtidig-korning.md) |
| 314–314 | 7. Öppna frågor / beslut | Inkrementellt: | [docs/beslut/0031-inkrementell-korning.md](beslut/0031-inkrementell-korning.md) |
| 315–315 | 7. Öppna frågor / beslut | Platshållaren i `cli::default_services`: | [docs/beslut/0032-platshallare-default-services.md](beslut/0032-platshallare-default-services.md) |
| 316–316 | 7. Öppna frågor / beslut | Omroutning (ändrad i WP6: bara textlagret räknas): | [docs/beslut/0033-omroutning-wp4.md](beslut/0033-omroutning-wp4.md) |
| 317–317 | 7. Öppna frågor / beslut | Borttagning: | [docs/beslut/0034-borttagning.md](beslut/0034-borttagning.md) |
| 318–318 | 7. Öppna frågor / beslut | Källraden | [docs/beslut/0035-kallradens-format.md](beslut/0035-kallradens-format.md) |
| 319–319 | 7. Öppna frågor / beslut | Bilder som inte lagras | [docs/beslut/0036-bilder-som-inte-lagras.md](beslut/0036-bilder-som-inte-lagras.md) |
| 320–320 | 7. Öppna frågor / beslut | Frontmatter | [docs/beslut/0037-frontmatter-extra-falt.md](beslut/0037-frontmatter-extra-falt.md) |
| 321–321 | 7. Öppna frågor / beslut | Slutkod: | [docs/beslut/0038-slutkoder-convert.md](beslut/0038-slutkoder-convert.md) |
| 322–322 | 7. Öppna frågor / beslut | Torrkörning | [docs/beslut/0039-torrkorning.md](beslut/0039-torrkorning.md) |
| 323–323 | 7. Öppna frågor / beslut | `.dockerignore` | [docs/beslut/0040-dockerignore-fixtures-md.md](beslut/0040-dockerignore-fixtures-md.md) |
| 325–325 | 7. Öppna frågor / beslut | Implementationsval i WP5 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 327–327 | 7. Öppna frågor / beslut | Nya crates: | [docs/beslut/0041-wp5-crates-http-tls.md](beslut/0041-wp5-crates-http-tls.md) |
| 328–328 | 7. Öppna frågor / beslut | TLS i `FROM scratch`: | [docs/beslut/0042-tls-tom-rotlista.md](beslut/0042-tls-tom-rotlista.md) |
| 329–329 | 7. Öppna frågor / beslut | Omförsök: | [docs/beslut/0043-omforsok.md](beslut/0043-omforsok.md) |
| 330–330 | 7. Öppna frågor / beslut | Felkartläggning: | [docs/beslut/0044-felkartlaggning-docling.md](beslut/0044-felkartlaggning-docling.md) |
| 331–331 | 7. Öppna frågor / beslut | Hälsokontroll: | [docs/beslut/0045-halsokontroll-preflight.md](beslut/0045-halsokontroll-preflight.md) |
| 332–332 | 7. Öppna frågor / beslut | Omkonverteringsregel (ersätter WP4:s platshållare): | [docs/beslut/0046-omkonverteringsregel.md](beslut/0046-omkonverteringsregel.md) |
| 333–333 | 7. Öppna frågor / beslut | Filnamn till Docling: | [docs/beslut/0047-filnamn-till-docling.md](beslut/0047-filnamn-till-docling.md) |
| 334–334 | 7. Öppna frågor / beslut | Mappningen (`clients::docling::mapper`): | [docs/beslut/0048-mappning-doclingdocument.md](beslut/0048-mappning-doclingdocument.md) |
| 335–335 | 7. Öppna frågor / beslut | Lägen: | [docs/beslut/0049-lagen-och-antal.md](beslut/0049-lagen-och-antal.md) |
| 336–336 | 7. Öppna frågor / beslut | Fristående bilder: | [docs/beslut/0050-fristaende-bilder-och-flersidig-tiff.md](beslut/0050-fristaende-bilder-och-flersidig-tiff.md) |
| 337–337 | 7. Öppna frågor / beslut | VLM: | [docs/beslut/0051-vlm-via-docling.md](beslut/0051-vlm-via-docling.md) |
| 338–338 | 7. Öppna frågor / beslut | Normalisering (`text`): | [docs/beslut/0052-textnormalisering.md](beslut/0052-textnormalisering.md) |
| 339–339 | 7. Öppna frågor / beslut | Compose: | [docs/beslut/0053-compose-docling-i-dev.md](beslut/0053-compose-docling-i-dev.md) |
| 340–340 | 7. Öppna frågor / beslut | Resultat mot korpusen (CPU, native, Tesseract `swe`, ingen VLM/SVG): | [docs/resultat.md](resultat.md) |
| 342–342 | 7. Öppna frågor / beslut | Implementationsval i WP6 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 344–344 | 7. Öppna frågor / beslut | Modellval: | [docs/beslut/0054-modellval-granite-model.md](beslut/0054-modellval-granite-model.md) |
| 345–345 | 7. Öppna frågor / beslut | `vlm_model` per anrop: | [docs/beslut/0055-vlm-model-per-anrop.md](beslut/0055-vlm-model-per-anrop.md) |
| 346–346 | 7. Öppna frågor / beslut | Modellkontroll (fail fast): | [docs/beslut/0056-modellkontroll-fail-fast.md](beslut/0056-modellkontroll-fail-fast.md) |
| 347–347 | 7. Öppna frågor / beslut | Routing (ersätter WP4-regeln): | [docs/beslut/0057-routing-textlager.md](beslut/0057-routing-textlager.md) |
| 348–348 | 7. Öppna frågor / beslut | Fristående bilder går alltid native med OCR | [docs/beslut/0058-fristaende-bilder-native-ocr.md](beslut/0058-fristaende-bilder-native-ocr.md) |
| 349–349 | 7. Öppna frågor / beslut | VLM-fel: | [docs/beslut/0059-vlm-fel-reserv.md](beslut/0059-vlm-fel-reserv.md) |
| 350–350 | 7. Öppna frågor / beslut | `mock-openai` | [docs/beslut/0060-mock-openai.md](beslut/0060-mock-openai.md) |
| 351–351 | 7. Öppna frågor / beslut | Profilen `mock`: | [docs/beslut/0061-profilen-mock.md](beslut/0061-profilen-mock.md) |
| 352–352 | 7. Öppna frågor / beslut | Testhjälp: | [docs/beslut/0062-testhjalp-fragekontroll.md](beslut/0062-testhjalp-fragekontroll.md) |
| 353–353 | 7. Öppna frågor / beslut | Resultat: | [docs/resultat.md](resultat.md) |
| 355–355 | 7. Öppna frågor / beslut | Implementationsval i WP7 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 357–357 | 7. Öppna frågor / beslut | Nya crates: | [docs/beslut/0063-wp7-crates-image-quick-xml.md](beslut/0063-wp7-crates-image-quick-xml.md) |
| 358–358 | 7. Öppna frågor / beslut | Klassificering (`images::classify`): | [docs/beslut/0064-bildklassificering.md](beslut/0064-bildklassificering.md) |
| 359–359 | 7. Öppna frågor / beslut | Förbehandling (`images::preprocess`) | [docs/beslut/0065-svg-forbehandling.md](beslut/0065-svg-forbehandling.md) |
| 360–360 | 7. Öppna frågor / beslut | Anropet (`clients::svg`): | [docs/beslut/0066-svg-anropet.md](beslut/0066-svg-anropet.md) |
| 361–361 | 7. Öppna frågor / beslut | Validering (`svg_validate`): | [docs/beslut/0067-svg-validering-och-reserv.md](beslut/0067-svg-validering-och-reserv.md) |
| 362–362 | 7. Öppna frågor / beslut | `<metadata>`: | [docs/beslut/0068-svg-metadata.md](beslut/0068-svg-metadata.md) |
| 363–363 | 7. Öppna frågor / beslut | `svg_params` | [docs/beslut/0069-svg-params.md](beslut/0069-svg-params.md) |
| 364–364 | 7. Öppna frågor / beslut | Dedup och `--force-svg`: | [docs/beslut/0070-svg-dedup-och-force-svg.md](beslut/0070-svg-dedup-och-force-svg.md) |
| 365–365 | 7. Öppna frågor / beslut | Writer: | [docs/beslut/0071-writer-alt-text-och-bildtextblock.md](beslut/0071-writer-alt-text-och-bildtextblock.md) |
| 366–366 | 7. Öppna frågor / beslut | `svg-worker`-avbilden: | [docs/beslut/0072-svg-worker-avbilden.md](beslut/0072-svg-worker-avbilden.md) |
| 367–367 | 7. Öppna frågor / beslut | `mock-openai`: | [docs/beslut/0073-mock-openai-wp7.md](beslut/0073-mock-openai-wp7.md) |
| 368–368 | 7. Öppna frågor / beslut | Resultat (korpusen, runtime-avbilden): | [docs/resultat.md](resultat.md) |
| 370–370 | 7. Öppna frågor / beslut | Implementationsval i WP8 (2026-12-10): | [docs/beslut/README.md](beslut/README.md) |
| 372–372 | 7. Öppna frågor / beslut | Ny crate: | [docs/beslut/0074-resvg.md](beslut/0074-resvg.md) |
| 373–373 | 7. Öppna frågor / beslut | CLI: | [docs/beslut/0075-evaluate-cli.md](beslut/0075-evaluate-cli.md) |
| 374–374 | 7. Öppna frågor / beslut | Kombinationer: | [docs/beslut/0076-evaluate-kombinationer.md](beslut/0076-evaluate-kombinationer.md) |
| 375–375 | 7. Öppna frågor / beslut | Tider: | [docs/beslut/0077-evaluate-tider.md](beslut/0077-evaluate-tider.md) |
| 376–376 | 7. Öppna frågor / beslut | Originalraster för sida vid sida: | [docs/beslut/0078-evaluate-originalraster.md](beslut/0078-evaluate-originalraster.md) |
| 377–377 | 7. Öppna frågor / beslut | Sök- och spårbarhetstestet | [docs/beslut/0079-sok-och-sparbarhetstest.md](beslut/0079-sok-och-sparbarhetstest.md) |
| 378–378 | 7. Öppna frågor / beslut | Bildtext som `<text>`: | [docs/beslut/0080-bildtext-som-svg-text.md](beslut/0080-bildtext-som-svg-text.md) |
| 379–379 | 7. Öppna frågor / beslut | Statistik | [docs/beslut/0081-evaluate-statistik.md](beslut/0081-evaluate-statistik.md) |
| 380–380 | 7. Öppna frågor / beslut | Slutkod: | [docs/beslut/0082-evaluate-slutkod.md](beslut/0082-evaluate-slutkod.md) |
| 381–381 | 7. Öppna frågor / beslut | `reports/` | [docs/beslut/0083-reports-i-repot.md](beslut/0083-reports-i-repot.md) |
| 382–382 | 7. Öppna frågor / beslut | Resultat: | [docs/resultat.md](resultat.md) |
| 384–384 | 7. Öppna frågor / beslut | Implementationsval i WP9 (2026-12-10/11): | [docs/beslut/README.md](beslut/README.md) |
| 386–386 | 7. Öppna frågor / beslut | `scripts/release-check.sh` | [docs/beslut/0084-release-check-skript.md](beslut/0084-release-check-skript.md) |
| 387–387 | 7. Öppna frågor / beslut | Runtime-avbilden utan skal | [docs/beslut/0085-runtime-utan-skal.md](beslut/0085-runtime-utan-skal.md) |
| 388–388 | 7. Öppna frågor / beslut | GPU-detektering (`--gpu`): | [docs/beslut/0086-gpu-detektering.md](beslut/0086-gpu-detektering.md) |
| 389–389 | 7. Öppna frågor / beslut | `docmirror check DST` | [docs/beslut/0087-check-underkommando.md](beslut/0087-check-underkommando.md) |
| 390–390 | 7. Öppna frågor / beslut | `evaluate --report-label LABEL`: | [docs/beslut/0088-evaluate-report-label.md](beslut/0088-evaluate-report-label.md) |
| 391–391 | 7. Öppna frågor / beslut | Licenstexter: | [docs/beslut/0089-licenstexter-cargo-about.md](beslut/0089-licenstexter-cargo-about.md) |
| 392–392 | 7. Öppna frågor / beslut | Release-agenten | [docs/beslut/0090-release-agenten.md](beslut/0090-release-agenten.md) |
| 393–393 | 7. Öppna frågor / beslut | `README.md` och `CHANGELOG.md` | [docs/beslut/0091-readme-och-changelog.md](beslut/0091-readme-och-changelog.md) |
| 394–394 | 7. Öppna frågor / beslut | Resultat: | [docs/resultat.md](resultat.md) |
| 396–405 | 7. Öppna frågor / beslut | Öppna frågor: | [docs/oppna-fragor.md](oppna-fragor.md) |
| 407–409 | Granskningsfixar (2026-12-11) | ## Granskningsfixar (2026-12-11) | [docs/beslut/README.md](beslut/README.md) |
| 411–411 | Granskningsfixar (2026-12-11) | Skrivfel för en `.md` | [docs/beslut/0092-review-01-skrivfel-md.md](beslut/0092-review-01-skrivfel-md.md) |
| 412–412 | Granskningsfixar (2026-12-11) | `\` och styrtecken i källnamn | [docs/beslut/0093-review-02-backslash-och-styrtecken.md](beslut/0093-review-02-backslash-och-styrtecken.md) |
| 413–413 | Granskningsfixar (2026-12-11) | `check_layout` | [docs/beslut/0094-review-03-check-layout.md](beslut/0094-review-03-check-layout.md) |
| 414–414 | Granskningsfixar (2026-12-11) | Journalen hör till ett `DST`. | [docs/beslut/0095-review-04-journal-per-dst.md](beslut/0095-review-04-journal-per-dst.md) |
| 415–415 | Granskningsfixar (2026-12-11) | `needs_retry` | [docs/beslut/0096-review-05-needs-retry.md](beslut/0096-review-05-needs-retry.md) |
| 416–416 | Granskningsfixar (2026-12-11) | Borttagning av gamla `.md` och `.md` utan post | [docs/beslut/0097-review-06-borttagning-skiftlage.md](beslut/0097-review-06-borttagning-skiftlage.md) |
| 417–417 | Granskningsfixar (2026-12-11) | `exclude`, temp-mönster och markörfilen | [docs/beslut/0098-review-07-exclude-nfc.md](beslut/0098-review-07-exclude-nfc.md) |
| 418–418 | Granskningsfixar (2026-12-11) | Oläsbara kataloger och poster | [docs/beslut/0099-review-08-olasbara-kataloger.md](beslut/0099-review-08-olasbara-kataloger.md) |
| 419–419 | Granskningsfixar (2026-12-11) | SIGTERM/SIGINT | [docs/beslut/0100-review-09-sigterm.md](beslut/0100-review-09-sigterm.md) |
| 420–420 | Granskningsfixar (2026-12-11) | Misslyckad vektorisering | [docs/beslut/0101-review-10-misslyckad-vektorisering.md](beslut/0101-review-10-misslyckad-vektorisering.md) |
| 421–421 | Granskningsfixar (2026-12-11) | `source_mtime` lagras med nanosekunder | [docs/beslut/0102-review-11-mtime-nanosekunder.md](beslut/0102-review-11-mtime-nanosekunder.md) |
| 422–422 | Granskningsfixar (2026-12-11) | Text i HTML-kommentarer | [docs/beslut/0103-review-12-html-kommentarer.md](beslut/0103-review-12-html-kommentarer.md) |
| 423–423 | Granskningsfixar (2026-12-11) | Markörlik text i innehållet | [docs/beslut/0104-review-13-markorlik-text.md](beslut/0104-review-13-markorlik-text.md) |
| 424–429 | Granskningsfixar (2026-12-11) | Storleksgränser: | [docs/beslut/0105-review-14-storleksgranser.md](beslut/0105-review-14-storleksgranser.md) |
| 430–430 | Granskningsfixar (2026-12-11) | Reserverade namn i `SRC`-roten | [docs/beslut/0106-review-15-reserverade-namn.md](beslut/0106-review-15-reserverade-namn.md) |
| 432–434 | Beslut WP10 (2026-12-11) | ## Beslut WP10 (2026-12-11) | [docs/beslut/README.md](beslut/README.md) |
| 436–440 | Beslut WP10 (2026-12-11) | Modellservrar på CPU är egna avbilder | [docs/beslut/0107-cpu-modellservrar.md](beslut/0107-cpu-modellservrar.md) |
| 441–441 | Beslut WP10 (2026-12-11) | Compose-profiler: | [docs/beslut/0108-compose-profiler-cpu-och-remote.md](beslut/0108-compose-profiler-cpu-och-remote.md) |
| 442–442 | Beslut WP10 (2026-12-11) | Fjärrmotorer: | [docs/beslut/0109-fjarrmotorer-och-tls.md](beslut/0109-fjarrmotorer-och-tls.md) |
| 443–443 | Beslut WP10 (2026-12-11) | Sidmarkörer på VLM-vägen (fel 6.1 i `docs/steg0-cpu-runners.md`): | [docs/beslut/0110-vlm-sidmarkorer.md](beslut/0110-vlm-sidmarkorer.md) |
| 444–444 | Beslut WP10 (2026-12-11) | Uppmätt på utvecklingsmaskinen | [docs/resultat.md](resultat.md) |
| 445–445 | Beslut WP10 (2026-12-11) | Release-kontrollen: | [docs/beslut/0111-release-check-cpu-models.md](beslut/0111-release-check-cpu-models.md) |
| 447–456 | Beslut WP10 (2026-12-11) | Kommandon: | [docs/drift/kommandon.md](drift/kommandon.md) |
| 457–459 | Beslut WP10 (2026-12-11) | docker compose --profile cpu-vlm up -d --wait docling granit | [docs/drift/kommandon.md](drift/kommandon.md), [docs/utveckling/integrationstester.md](utveckling/integrationstester.md) |
| 460–461 | Beslut WP10 (2026-12-11) | scripts/release-check.sh --allow-dirty --cpu-models | [docs/drift/kommandon.md](drift/kommandon.md) |
| 463–463 | Beslut WP10 (2026-12-11) | Öppna frågor WP10: Granite 2B på CPU är inte körd genom docl | [docs/oppna-fragor.md](oppna-fragor.md) |
| 465–467 | Beslut WP11 (2026-12-11) | ## Beslut WP11 (2026-12-11) | [docs/beslut/README.md](beslut/README.md) |
| 469–469 | Beslut WP11 (2026-12-11) | Mål: | [docs/beslut/0112-watch-inotify-per-montering.md](beslut/0112-watch-inotify-per-montering.md) |
| 470–470 | Beslut WP11 (2026-12-11) | Crate `inotify` 0.11 (ISC, `default-features = false`, bara Linux) | [docs/beslut/0113-inotify-crate.md](beslut/0113-inotify-crate.md) |
| 471–471 | Beslut WP11 (2026-12-11) | `watch` ersätter den nattliga timern | [docs/beslut/0114-watch-ersatter-nattlig-timer.md](beslut/0114-watch-ersatter-nattlig-timer.md) |
| 472–472 | Beslut WP11 (2026-12-11) | Schemaläggaren | [docs/beslut/0115-watch-schemalaggare.md](beslut/0115-watch-schemalaggare.md) |
| 473–473 | Beslut WP11 (2026-12-11) | Spärr mot massborttagning | [docs/beslut/0116-massborttagningsparr.md](beslut/0116-massborttagningsparr.md) |
| 474–474 | Beslut WP11 (2026-12-11) | Drift: | [docs/beslut/0117-watch-drift.md](beslut/0117-watch-drift.md) |
| 475–475 | Beslut WP11 (2026-12-11) | Uppmätt | [docs/resultat.md](resultat.md) |
| 477–477 | Beslut WP11 (2026-12-11) | Öppna frågor WP11: 11.2 (modellgrind, `docmirror-watch` i `g | [docs/oppna-fragor.md](oppna-fragor.md) |
