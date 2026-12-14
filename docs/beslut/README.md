# Beslut (ADR-light)

Varje beslut i en egen fil `NNNN-kort-namn.md` med Datum, Status, Beslut, Motivering, Konsekvenser och Källa. Läs bara de beslut som rör uppgiften.

**Nya beslut** läggs som ny fil här (nästa lediga nummer) och en rad i tabellen nedan, aldrig i `AGENTS.md`. Ett beslut som ändras skrivs inte om: skriv ett nytt och sätt `Status: Ersatt av NNNN` i det gamla.

Regressionstester för granskningsfixarna heter `review_NN_*` (NN = fyndets nummer).

| Nr | Beslut | Område | Datum | Status |
|---|---|---|---|---|
| 0001 | [docmirror pratar bara HTTP och är FROM scratch](0001-docmirror-bara-http-from-scratch.md) | Arkitektur (WP1) | 2026-12-10 | Gällande |
| 0002 | [Behörigheter: en källkatalog, speglat DST, central _assets/](0002-behorigheter-en-kallkatalog.md) | Specifikationen | 2026-12-10 | Gällande |
| 0003 | [_index.jsonl innehåller bara metadata](0003-index-bara-metadata.md) | Specifikationen | 2026-12-10 | Gällande |
| 0004 | [Foton vektoriseras inte](0004-foton-vektoriseras-inte.md) | Specifikationen | 2026-12-10 | Gällande |
| 0005 | [--force och converted_at](0005-force-och-converted-at.md) | Specifikationen | 2026-12-10 | Gällande |
| 0006 | [Ingen lokal byggmiljö](0006-ingen-lokal-byggmiljo.md) | Specifikationen | 2026-12-10 | Gällande |
| 0007 | [Separata vLLM-versioner för granite-vlm och svg-worker](0007-separata-vllm-versioner.md) | Steg 0 | 2026-12-10 | Gällande |
| 0008 | [Täthetsroutern (500M): fine_route för alla sidor](0008-fine-route-for-alla-sidor.md) | Steg 0 | 2026-12-10 | Gällande |
| 0009 | [Bilder från docling-rs kommer som PNG-data-URI:er](0009-bilder-som-png-data-uri.md) | Steg 0 | 2026-12-10 | Gällande |
| 0010 | [OCR med Tesseract och swe](0010-ocr-tesseract-swe.md) | Steg 0 | 2026-12-10 | Gällande |
| 0011 | [GPU-minne: preliminära värden](0011-gpu-minne-preliminart.md) | Steg 0 | 2026-12-10 | Öppen (verifieras på GPU-maskin) |
| 0012 | [Ingen NVIDIA-GPU på utvecklingsmaskinen](0012-ingen-nvidia-gpu-lokalt.md) | Steg 0 | 2026-12-10 | Gällande |
| 0013 | [DOCX ger ingen sidproveniens](0013-docx-utan-sidproveniens.md) | Steg 0 | 2026-12-10 | Gällande |
| 0014 | [En docmirror-tjänst per compose-profil](0014-en-docmirror-tjanst-per-profil.md) | WP1 | 2026-12-10 | Gällande |
| 0015 | [docling-py under nätverksaliaset docling](0015-docling-py-alias-docling.md) | WP1 | 2026-12-10 | Gällande |
| 0016 | [SRC_PATH/DST_PATH med ogiltigt standardvärde](0016-src-dst-ogiltigt-standardvarde.md) | WP1 | 2026-12-10 | Gällande |
| 0017 | [Omförsök av SVG med temperatur 0,3](0017-svg-retry-temperature.md) | WP1 | 2026-12-10 | Gällande |
| 0018 | [--force-svg med avstängd SVG ger fel vid körning](0018-force-svg-med-avstangd-svg.md) | WP1 | 2026-12-10 | Gällande |
| 0019 | [Licenser i runtime-avbilden](0019-licenser-i-runtime-avbilden.md) | WP1 | 2026-12-10 | Gällande, kompletterad av [0089](0089-licenstexter-cargo-about.md) |
| 0020 | [Nya crates i WP3](0020-wp3-crates.md) | WP3 | 2026-12-10 | Gällande |
| 0021 | [Modulen fsio för atomisk skrivning](0021-fsio-modul.md) | WP3 | 2026-12-10 | Gällande |
| 0022 | [Sorteringsordning i _index.jsonl](0022-index-sorteringsordning.md) | WP3 | 2026-12-10 | Gällande |
| 0023 | [Kodning av id:n](0023-id-kodning.md) | WP3 | 2026-12-10 | Gällande |
| 0024 | [Kollisioner i målsökvägar](0024-kollisioner-i-malsokvagar.md) | WP3 | 2026-12-10 | Gällande |
| 0025 | [Kodning av länkar och source_url](0025-lankkodning.md) | WP3 | 2026-12-10 | Gällande |
| 0026 | [Journalen](0026-journal.md) | WP3 | 2026-12-10 | Gällande |
| 0027 | [Avstämning i plan och apply](0027-avstamning-plan-apply.md) | WP3 | 2026-12-10 | Gällande |
| 0028 | [Nya crates i WP4 och BoxFuture i stället för async-trait](0028-wp4-crates-och-boxfuture.md) | WP4 | 2026-12-10 | Gällande |
| 0029 | [Mellanmodellen (model)](0029-mellanmodell.md) | WP4 | 2026-12-10 | Gällande |
| 0030 | [Dedup av bilder under samtidig körning](0030-dedup-under-samtidig-korning.md) | WP4 | 2026-12-10 | Gällande |
| 0031 | [Inkrementell körning](0031-inkrementell-korning.md) | WP4 | 2026-12-10 | Gällande |
| 0032 | [Platshållare för native och VLM i cli::default_services](0032-platshallare-default-services.md) | WP4 | 2026-12-10 | Ersatt av [0046](0046-omkonverteringsregel.md) |
| 0033 | [Omroutning av skannade PDF:er (WP4-regeln)](0033-omroutning-wp4.md) | WP4 | 2026-12-10 | Ersatt av [0057](0057-routing-textlager.md) |
| 0034 | [Borttagning av utdata](0034-borttagning.md) | WP4 | 2026-12-10 | Gällande |
| 0035 | [Källradens format](0035-kallradens-format.md) | WP4 | 2026-12-10 | Gällande |
| 0036 | [Bilder som inte lagras](0036-bilder-som-inte-lagras.md) | WP4 | 2026-12-10 | Gällande |
| 0037 | [Extra fält i frontmatter](0037-frontmatter-extra-falt.md) | WP4 | 2026-12-10 | Gällande |
| 0038 | [Slutkoder för convert](0038-slutkoder-convert.md) | WP4 | 2026-12-10 | Gällande |
| 0039 | [Torrkörning (--dry-run)](0039-torrkorning.md) | WP4 | 2026-12-10 | Gällande |
| 0040 | [.dockerignore släpper igenom fixtures-.md](0040-dockerignore-fixtures-md.md) | WP4 | 2026-12-10 | Gällande |
| 0041 | [Nya crates i WP5: reqwest, rustls (ring), tiff, png](0041-wp5-crates-http-tls.md) | WP5 | 2026-12-10 | Gällande |
| 0042 | [TLS i FROM scratch: tom rotlista](0042-tls-tom-rotlista.md) | WP5 | 2026-12-10 | Ersatt av [0109](0109-fjarrmotorer-och-tls.md) (inbyggda Mozilla-rötter) |
| 0043 | [Omförsök och backoff i HTTP-lagret](0043-omforsok.md) | WP5 | 2026-12-10 | Gällande |
| 0044 | [Felkartläggning från Docling](0044-felkartlaggning-docling.md) | WP5 | 2026-12-10 | Gällande |
| 0045 | [Hälsokontroll före första skrivningen (preflight)](0045-halsokontroll-preflight.md) | WP5 | 2026-12-10 | Gällande |
| 0046 | [Omkonverteringsregel för unsupported utan backend](0046-omkonverteringsregel.md) | WP5 | 2026-12-10 | Gällande |
| 0047 | [Filnamn till Docling: input.<ändelse>](0047-filnamn-till-docling.md) | WP5 | 2026-12-10 | Gällande |
| 0048 | [Mappning DoclingDocument → mellanmodellen](0048-mappning-doclingdocument.md) | WP5 | 2026-12-10 | Gällande |
| 0049 | [Lägesmarkörer och antal per format](0049-lagen-och-antal.md) | WP5 | 2026-12-10 | Gällande |
| 0050 | [Fristående bilder och flersidig TIFF](0050-fristaende-bilder-och-flersidig-tiff.md) | WP5 | 2026-12-10 | Gällande |
| 0051 | [VLM-vägen via Docling](0051-vlm-via-docling.md) | WP5 | 2026-12-10 | Gällande |
| 0052 | [Textnormalisering och avstavning](0052-textnormalisering.md) | WP5 | 2026-12-10 | Gällande |
| 0053 | [docling i profilen dev för itest](0053-compose-docling-i-dev.md) | WP5 | 2026-12-10 | Gällande |
| 0054 | [Modellval: --model och GRANITE_MODEL](0054-modellval-granite-model.md) | WP6 | 2026-12-10 | Gällande |
| 0055 | [vlm_model skickas per anrop](0055-vlm-model-per-anrop.md) | WP6 | 2026-12-10 | Gällande |
| 0056 | [Modellkontroll före första skrivningen](0056-modellkontroll-fail-fast.md) | WP6 | 2026-12-10 | Gällande |
| 0057 | [Routing av skannade PDF:er på textlagret](0057-routing-textlager.md) | WP6 | 2026-12-10 | Gällande (ersätter [0033](0033-omroutning-wp4.md)) |
| 0058 | [Fristående bilder går alltid native med OCR](0058-fristaende-bilder-native-ocr.md) | WP6 | 2026-12-10 | Gällande |
| 0059 | [VLM-fel ger native-resultatet som partial](0059-vlm-fel-reserv.md) | WP6 | 2026-12-10 | Gällande |
| 0060 | [mock-openai utan nya externa crates](0060-mock-openai.md) | WP6 | 2026-12-10 | Gällande |
| 0061 | [Profilen mock](0061-profilen-mock.md) | WP6 | 2026-12-10 | Gällande |
| 0062 | [Frågekontrollen som testhjälp](0062-testhjalp-fragekontroll.md) | WP6 | 2026-12-10 | Ersatt av [0079](0079-sok-och-sparbarhetstest.md) |
| 0063 | [Nya crates i WP7: image och quick-xml](0063-wp7-crates-image-quick-xml.md) | WP7 | 2026-12-10 | Gällande |
| 0064 | [Klassificering av bilder (diagram/foto)](0064-bildklassificering.md) | WP7 | 2026-12-10 | Gällande |
| 0065 | [Förbehandling av bilder före SVG](0065-svg-forbehandling.md) | WP7 | 2026-12-10 | Gällande |
| 0066 | [Anropet till svg-worker](0066-svg-anropet.md) | WP7 | 2026-12-10 | Gällande |
| 0067 | [Validering av SVG och reserv](0067-svg-validering-och-reserv.md) | WP7 | 2026-12-10 | Gällande |
| 0068 | [metadata i SVG](0068-svg-metadata.md) | WP7 | 2026-12-10 | Gällande |
| 0069 | [svg_params](0069-svg-params.md) | WP7 | 2026-12-10 | Gällande |
| 0070 | [Dedup av SVG och --force-svg](0070-svg-dedup-och-force-svg.md) | WP7 | 2026-12-10 | Gällande |
| 0071 | [Alt-text och bildtextblock i writer](0071-writer-alt-text-och-bildtextblock.md) | WP7 | 2026-12-10 | Gällande |
| 0072 | [svg-worker-avbilden: patch vid build](0072-svg-worker-avbilden.md) | WP7 | 2026-12-10 | Gällande |
| 0073 | [mock-openai i WP7: loggning och inspelning](0073-mock-openai-wp7.md) | WP7 | 2026-12-10 | Gällande |
| 0074 | [Ny crate resvg](0074-resvg.md) | WP8 | 2026-12-10 | Gällande |
| 0075 | [evaluate: kommandoradsgränssnitt](0075-evaluate-cli.md) | WP8 | 2026-12-10 | Gällande |
| 0076 | [evaluate: kombinationer backend × modell](0076-evaluate-kombinationer.md) | WP8 | 2026-12-10 | Gällande |
| 0077 | [evaluate: tider per dokument](0077-evaluate-tider.md) | WP8 | 2026-12-10 | Gällande |
| 0078 | [evaluate: originalraster sida vid sida](0078-evaluate-originalraster.md) | WP8 | 2026-12-10 | Gällande |
| 0079 | [Sök- och spårbarhetstestet](0079-sok-och-sparbarhetstest.md) | WP8 | 2026-12-10 | Gällande (ersätter [0062](0062-testhjalp-fragekontroll.md)) |
| 0080 | [Bildtext som text i SVG](0080-bildtext-som-svg-text.md) | WP8 | 2026-12-10 | Gällande |
| 0081 | [evaluate: statistik ur DST](0081-evaluate-statistik.md) | WP8 | 2026-12-10 | Gällande |
| 0082 | [evaluate: slutkoder](0082-evaluate-slutkod.md) | WP8 | 2026-12-10 | Gällande |
| 0083 | [Exempelrapporter i reports/](0083-reports-i-repot.md) | WP8 | 2026-12-10 | Gällande |
| 0084 | [scripts/release-check.sh](0084-release-check-skript.md) | WP9 | 2026-12-10/11 | Gällande |
| 0085 | [Kontroll av runtime-avbilden utan skal](0085-runtime-utan-skal.md) | WP9 | 2026-12-10/11 | Gällande |
| 0086 | [GPU-detektering i release-kontrollen](0086-gpu-detektering.md) | WP9 | 2026-12-10/11 | Gällande |
| 0087 | [Underkommandot docmirror check](0087-check-underkommando.md) | WP9 | 2026-12-10/11 | Gällande |
| 0088 | [evaluate --report-label](0088-evaluate-report-label.md) | WP9 | 2026-12-10/11 | Gällande |
| 0089 | [Fullständiga licenstexter med cargo-about](0089-licenstexter-cargo-about.md) | WP9 | 2026-12-10/11 | Gällande |
| 0090 | [Release-agenten](0090-release-agenten.md) | WP9 | 2026-12-10/11 | Gällande |
| 0091 | [README.md och CHANGELOG.md](0091-readme-och-changelog.md) | WP9 | 2026-12-10/11 | Gällande |
| 0092 | [Skrivfel för en .md är ett fel för den filen](0092-review-01-skrivfel-md.md) | Granskning | 2026-12-11 | Gällande |
| 0093 | [Backslash och styrtecken i källnamn](0093-review-02-backslash-och-styrtecken.md) | Granskning | 2026-12-11 | Gällande |
| 0094 | [check_layout jämför kanoniska sökvägar](0094-review-03-check-layout.md) | Granskning | 2026-12-11 | Gällande |
| 0095 | [Journalen hör till ett DST](0095-review-04-journal-per-dst.md) | Granskning | 2026-12-11 | Gällande |
| 0096 | [needs_retry vid transportfel](0096-review-05-needs-retry.md) | Granskning | 2026-12-11 | Gällande |
| 0097 | [Borttagning skonar samma fil i annan form](0097-review-06-borttagning-skiftlage.md) | Granskning | 2026-12-11 | Gällande |
| 0098 | [exclude, temp-mönster och markörfil i NFC](0098-review-07-exclude-nfc.md) | Granskning | 2026-12-11 | Gällande |
| 0099 | [Oläsbara kataloger skyddar sin utdata](0099-review-08-olasbara-kataloger.md) | Granskning | 2026-12-11 | Gällande |
| 0100 | [SIGTERM/SIGINT och kontrollpunkt](0100-review-09-sigterm.md) | Granskning | 2026-12-11 | Gällande |
| 0101 | [Misslyckad vektorisering av befintligt raster](0101-review-10-misslyckad-vektorisering.md) | Granskning | 2026-12-11 | Gällande |
| 0102 | [source_mtime med nanosekunder](0102-review-11-mtime-nanosekunder.md) | Granskning | 2026-12-11 | Gällande |
| 0103 | [Text i HTML-kommentarer](0103-review-12-html-kommentarer.md) | Granskning | 2026-12-11 | Gällande |
| 0104 | [Markörlik text i innehållet neutraliseras](0104-review-13-markorlik-text.md) | Granskning | 2026-12-11 | Gällande |
| 0105 | [Storleksgränser](0105-review-14-storleksgranser.md) | Granskning | 2026-12-11 | Gällande |
| 0106 | [Reserverade namn kontrolleras efter exclude](0106-review-15-reserverade-namn.md) | Granskning | 2026-12-11 | Gällande |
| 0107 | [Modellservrar på CPU som egna avbilder](0107-cpu-modellservrar.md) | WP10 | 2026-12-11 | Gällande |
| 0108 | [Compose-profiler för CPU-modeller och remote](0108-compose-profiler-cpu-och-remote.md) | WP10 | 2026-12-11 | Gällande |
| 0109 | [Fjärrmotorer, API-nycklar och TLS](0109-fjarrmotorer-och-tls.md) | WP10 | 2026-12-11 | Gällande (ersätter [0042](0042-tls-tom-rotlista.md)) |
| 0110 | [Sidmarkörer på VLM-vägen](0110-vlm-sidmarkorer.md) | WP10 | 2026-12-11 | Gällande |
| 0111 | [Release-kontrollens steg i (--cpu-models)](0111-release-check-cpu-models.md) | WP10 | 2026-12-11 | Gällande |
| 0112 | [watch: polling överallt, inotify där monteringen stöder det](0112-watch-inotify-per-montering.md) | WP11 | 2026-12-11 | Gällande |
| 0113 | [Crate inotify i stället för notify](0113-inotify-crate.md) | WP11 | 2026-12-11 | Gällande |
| 0114 | [watch ersätter den nattliga timern](0114-watch-ersatter-nattlig-timer.md) | WP11 | 2026-12-11 | Gällande |
| 0115 | [watch: schemaläggaren](0115-watch-schemalaggare.md) | WP11 | 2026-12-11 | Gällande |
| 0116 | [Spärr mot massborttagning i watch](0116-massborttagningsparr.md) | WP11 | 2026-12-11 | Gällande |
| 0117 | [watch: drift, loggar, status och slutkoder](0117-watch-drift.md) | WP11 | 2026-12-11 | Gällande |
| 0118 | [Ingen nattlig timer som driftform](0118-ingen-nattlig-timer.md) | WP11 | 2026-12-12 | Gällande |
| 0119 | [Ingen svcctl: CPU-tjänsterna stoppas inte vid tomgång](0119-ingen-svcctl.md) | WP11 | 2026-12-12 | Gällande |
| 0120 | [Modellgrind med vLLM:s sömnläge](0120-modellgrind-vllm-somn.md) | WP11 | 2026-12-12 | Gällande |
| 0121 | [Leverans: avbilder på ghcr.io och en fristående compose-fil](0121-leverans-ghcr-och-fristaende-compose.md) | Release | 2026-12-12 | Gällande, delvis ersatt av [0123](0123-gpu-compose-for-anvandare.md) |
| 0122 | [Användardokumentation på engelska](0122-dokumentation-pa-engelska.md) | Dokumentation | 2026-12-12 | Gällande |
| 0123 | [GPU som vanligt körsätt: fristående compose-fil för GPU](0123-gpu-compose-for-anvandare.md) | Release | 2026-12-12 | Gällande |
| 0124 | [Release-kontrollen körs på GitHub](0124-release-kontroll-pa-github.md) | Release | 2026-12-12 | Gällande |
| 0125 | [Release-kontrollen på GitHub bygger med cache](0125-release-kontroll-med-byggcache.md) | Release | 2026-12-14 | Gällande |
