# PRD: docmirror – sökbart Markdown-bibliotek från en katalogstruktur

| | |
|---|---|
| Status | Fastställd för PoC, 2026-12-10 |
| Ägare | Mikael Gustavsson |
| Underlag | [`specifikation.md`](../specifikation.md) (teknisk specifikation), [`omvarldsanalys-ai-first-dokumentlager.md`](../omvarldsanalys-ai-first-dokumentlager.md) (behov) |

Specifikationen är den detaljerade sanningskällan för format och beteende. Den här PRD:n beskriver *varför*, *för vem*, *vad som ska levereras* och *hur vi vet att det är klart*, och delar upp arbetet i arbetspaket. Vid konflikt gäller specifikationen; konflikten noteras i `AGENTS.md` under "Öppna frågor / beslut".

## 1. Problem

Ett projekt producerar dokument i många format (Office, PDF, skannat, bilder) på en filyta. Det går inte att fråga en LLM om innehållet utan att bygga en RAG-plattform med vektordatabas, och färdiga FOSS-produkter täcker inte behovet (se omvärldsanalysen). Samtidigt klarar en LLM med vanliga verktyg (`rg`, `find`, `cat`) att söka effektivt i text – om texten finns och om varje träff går att spåra till originalet.

## 2. Mål och icke-mål

### Mål (PoC)

- **M1 Sökbarhet:** allt innehåll som kan uttryckas som text, även text i bilder och tabeller, finns som ren text i `.md`-filer som `rg` hittar.
- **M2 Spårbarhet:** varje sökträff kan härledas till originalfilen och, där formatet har det, till sida/bild/blad, utan specialverktyg.
- **M3 Fullständighet:** varje fil i källträdet ger exakt en `.md`, även filer som inte kan konverteras.
- **M4 Drift utan installation:** allt körs, byggs och testas i containrar; värden behöver bara Docker eller Podman.
- **M5 Inkrementellt och robust:** omkörning konverterar bara ändrat; ett fel i en fil stoppar aldrig körningen; en avbruten körning lämnar inget halvt.
- **M6 Mätbart:** en utvärdering visar kvalitet, genomströmning och andel frågor där rätt källa och läge hittas.

### Icke-mål (PoC)

- Sökskillen själv, webbgränssnitt, sökindex (FTS5/Recoll).
- Mejl, Gitea, realtidstriggers (inotify), sidecar-läge, flera källkataloger med olika behörigheter.
- Format som Docling inte klarar (Visio, PST, XPS, HEIC, arkiv): blir `unsupported`.
- Vektorisering av foton.

## 3. Användare

| Användare | Behov |
|---|---|
| **Projektmedlem** som ställer frågor via en LLM | Få svar med källhänvisning som går att klicka på och verifiera. |
| **LLM med sökskill** (framtida konsument) | Stabilt, dokumenterat format: källrad, lägesmarkörer, bildtextblock, index. |
| **Driftansvarig** | Starta, schemalägga och felsöka med `docker compose`; begripliga loggar och sammanfattning. |
| **Utvecklare/agent** | Bygga, testa och släppa utan lokal verktygskedja. |

## 4. Användarberättelser

1. Som projektmedlem vill jag att en fråga om "budget för arbetsgrupp IT" ger en träff i `budget.xlsx.md` med `sheet="Budget 2025"` och en länk till originalfilen, så att jag kan kontrollera siffran.
2. Som projektmedlem vill jag att text i ett organisationsschema (en bild i en PPTX) går att hitta, så att jag inte missar information som bara finns i bilder.
3. Som driftansvarig vill jag köra `docker compose up -d docmirror-watch-cpu` (eller motsvarande profil) som långlivad tjänst och få en sammanfattning per pass med antal per status och lista över misslyckade filer. (Tidigare: `convert` nattligt med timer; ersatt enligt [beslut 0118](beslut/0118-ingen-nattlig-timer.md).)
4. Som driftansvarig vill jag kunna undanta en känslig katalog med en `.docmirror-ignore`-fil.
5. Som utvecklare vill jag köra `docker compose --profile dev run --rm test` och få samma resultat som release-kontrollen.
6. Som utvecklare vill jag att `--force` skriver om alla `.md`-filer när verktyget har ändrats, utan att SVG:er genereras om i onödan.

## 5. Funktionella krav

Varje krav har acceptanskriterier som ska täckas av automatiska tester (T) eller utvärderingen (E). "Spec §" pekar på avsnittet i `specifikation.md`.

| ID | Krav | Acceptans | Spec § |
|---|---|---|---|
| FR-01 | Rekursiv crawl av `SRC` (sökväg eller `file://`), följer inte symlänkar, hoppar över dolda filer och temp-filer, respekterar `exclude` och `.docmirror-ignore` | T: träd med symlänk, dold fil, `~$x.docx`, ignorerad katalog ger förväntad fillista | Körning och robusthet |
| FR-02 | En `.md` per källfil, speglad sökväg, namn `<original>.md` | T: speglingstest; `rapport.pdf` + `rapport.docx` ger två filer | Regler |
| FR-03 | Frontmatter med alla fält enligt spec, källrad direkt efter | T: parsning av frontmatter och källrad för varje status | Regler, Spårbarhet |
| FR-04 | `source_url` byggs från `source_url_base`, korrekt URL-kodad | T: å/ä/ö/mellanslag; saknad bas ger `source_path` + varning | Spårbarhet |
| FR-05 | Lägesmarkörer `page=`/`slide=`/`sheet=` från Doclings provenance | T: med Docling-svar som fixtures; E: rätt sida i söktestet | Lägesmarkörer |
| FR-06 | Textnormalisering (NFC, ligaturer, mjuka bindestreck, ett stycke per rad, avstavning) | T: enhetstester per regel | Text som går att söka i |
| FR-07 | Routing native/VLM/unsupported per filtyp och textlager | T: routertabell; skannad PDF → VLM | Teknikval |
| FR-08 | Docling-adapter för `rs` och `py`, valbar i konfiguration | T: mot mock; integrationstest mot riktig `docling-rs-serve` (CPU) | Containrar |
| FR-09 | Bilder: tröskel, klassificering diagram/foto, dedup, formatdetektering | T: små bilder hoppas över; dedup ger samma id; ändelse från innehåll | Bilder |
| FR-10 | SVG via `svg-worker`, validering, ett omförsök, reserv till originalraster, storleksgräns | T: mockad worker som ger trasig/för stor/ok SVG | Bilder |
| FR-11 | Bildtext som sökbart block under bildlänken, även för foton | T: blockformat; E: fråga som bara besvaras via bildtext | Bilder och bildtext |
| FR-12 | `_assets/<xx>/<id>.<ext>` med 128-bitars slumpade id:n i base32 | T: format, unikhet, återanvändning vid omkörning | Index |
| FR-13 | `_index.jsonl`: meta/doc/asset-poster, sorterad, bara metadata | T: schema, sortering, atomisk skrivning | Index |
| FR-14 | Journal i `/state`, avstämning vid start, städning av temp-filer och föräldralösa assets | T: simulerad avbruten körning | Index, Invarianter |
| FR-15 | Inkrementell körning (storlek+mtime, sedan SHA-256) | T: andra körningen konverterar 0 filer; ändrad fil konverteras | Körning |
| FR-16 | `--force` skriver om alla `.md`; `--force-svg` genererar om SVG | T: innehåll skrivs om, asset-id behålls, ingen SVG-begäran utan `--force-svg` | Körning, Beslut |
| FR-17 | `--prune` tar bort `.md`, poster och oanvända assets för borttagna källor; undantagna sökvägar tas alltid bort | T: borttagen källfil, nyundantagen katalog | Körning |
| FR-18 | Reserverade namn i `SRC`-roten avbryter körningen innan skrivning | T | Regler |
| FR-19 | Kollisioner (NFC, skiftläge) får suffix `~<6 tecken>` | T: par genereras i testet (kan inte checkas in på Windows) | Regler |
| FR-20 | Sammanfattning och strukturerade loggar i `/state/logs` + stdout | T: sammanfattningens räknare | Körning |
| FR-21 | `docmirror evaluate` skriver rapport med genomströmning, statusandelar, SVG-statistik, sida-vid-sida-bilder och sök-/spårbarhetstest | T: rapport genereras mot mockade tjänster; E: körs mot korpusen | Utvärdering |
| FR-22 | `docmirror healthcheck` för `FROM scratch`-containern | T | Containrar |

## 6. Icke-funktionella krav

| ID | Krav |
|---|---|
| NFR-01 | Värden behöver bara en container-runtime. Inget bygge, test eller lint kräver lokal Rust/Python. |
| NFR-02 | `docmirror`-avbilden är `FROM scratch`, statiskt länkad, icke-root, utan ML-runtime. |
| NFR-03 | `DST`-invarianterna (spec "Invarianter för `DST`") gäller efter varje avslutad eller avbruten körning. |
| NFR-04 | Källträdet monteras `:ro` och skrivs aldrig. |
| NFR-05 | `backend`-nätverket är internt; ingen utgående trafik från `docmirror`. |
| NFR-06 | Alla HTTP-anrop har tidsgräns, omförsök med backoff och samtidighetsgräns per tjänst. |
| NFR-07 | `cargo fmt --check`, `clippy -D warnings` och `cargo test` är gröna före varje commit. |
| NFR-08 | Tredjepartsavbilder och Rust-avbild låses med tagg och digest; `Cargo.lock` checkas in. |
| NFR-09 | Ingen testdata med personuppgifter; korpusen är syntetisk. |

## 7. Förutsättningar och begränsningar

- **Utvecklingsmaskinen saknar NVIDIA-GPU** (Intel Arc). `granite-vlm` och `svg-worker` definieras fullt ut i `compose.yaml` och Dockerfiles men verifieras lokalt bara mot mockar. GPU-tester markeras `#[ignore]` och körs på en GPU-maskin. Steg 0 punkt 1, 2, 5 och 6 (GPU-delarna) skjuts till första körningen på GPU-maskin och dokumenteras som öppna.
- `docling-rs-serve` körs på CPU lokalt; native-vägen kan därför verifieras på riktigt.
- Windows-utcheckning: filnamn som bara skiljer i skiftläge kan inte checkas in. Sådana testfall skapas i tester inne i Linux-containern.

## 8. Arbetspaket

Varje arbetspaket blir ett GitHub-ärende, genomförs av en underagent, verifieras av orkestreraren (tester körs i container), committas med `Closes #n` och pushas innan nästa paket påbörjas.

| WP | Innehåll | Krav | Klart när |
|---|---|---|---|
| WP0 | PRD, Steg 0-rapporter (`docs/steg0-*.md`) | – | Dokument incheckade |
| WP1 | Projektskelett: Cargo-workspace, `docmirror.Dockerfile` (alla steg), `compose.yaml` (alla tjänster, profiler, stubbar), `dev`-profil, `config.toml`, `AGENTS.md`, pre-commit-hook, CI-arbetsflöde | NFR-01, -02, -07, -08, FR-22 | `lint`, `test`, `runtime` byggs grönt; `docmirror --help` körs i scratch-avbilden |
| WP2 | Testkorpus: generator i container, syntetiska filer med svenska tecken, `questions.jsonl` | NFR-09 | Korpus incheckad, generator reproducerbar |
| WP3 | `paths` och `index`: NFC, kollisioner, reserverade namn, id:n, JSONL, journal, avstämning | FR-12–14, -18, -19 | Enhetstester gröna |
| WP4 | `crawler`, `router`, `writer`, frontmatter, källrad, CLI `convert` med mockade konverterare, inkrementellt, `--force`, `--prune`, undantag, sammanfattning, loggar | FR-01–04, -07, -15–17, -20 | Speglings- och inkrementtester gröna |
| WP5 | Docling-adapter (`rs`, `py`), native-konvertering, lägesmarkörer, normalisering, bildextraktion, bildtextblock | FR-05, -06, -08, -11 | Integrationstest mot riktig `docling-rs-serve` grönt |
| WP6 | VLM-väg: `granite-vlm`-tjänst i compose, routing av skannat, modellval `--model 500m\|2b` | FR-07 | Mocktester gröna; GPU-test finns och är `#[ignore]` |
| WP7 | Bilder och SVG: klassificering, dedup, formatdetektering, SVG-klient, validering, reserv, `svg-worker.Dockerfile` | FR-09, -10 | Mocktester gröna; Dockerfile linter/bygger patchsteget så långt det går utan GPU |
| WP8 | `evaluate`: rapport, `resvg`-rendering, sök- och spårbarhetstest | FR-21 | Rapport genereras från CPU-körning av korpusen |
| WP9 | Release: release-agent, `scripts/release-check.sh`, README, end-to-end-körning i `cpu`-profil, tagg `v0.1.0` | Alla | Release-agenten godkänner och taggar |

## 9. Definition of done (per arbetspaket)

1. Koden följer `AGENTS.md`.
2. `docker build --target lint .` och `docker build --target test .` (eller motsvarande `dev`-tjänster) är gröna.
3. Nya beteenden har tester; krav-ID står i testnamnet eller en kommentar.
4. Commit med beskrivande meddelande och `Closes #n`, pushad till `main`.

## 10. Release

En release-agent (`.claude/agents/release.md`) kör `scripts/release-check.sh` – lint, test, bygge av `runtime`, end-to-end-körning i `cpu`-profilen mot korpusen och kontroll av `DST`-invarianterna – och skapar därefter tagg och GitHub-release med sammanfattning av ändringar och kända begränsningar. Den släpper aldrig om något steg är rött.

## 11. Risker

| Risk | Hantering |
|---|---|
| `docling-rs-serve` saknar funktion eller har annat API än väntat | Adaptermönster; `py`-backend som alternativ; Steg 0-rapport styr |
| GPU-delar kan inte verifieras lokalt | Mockar som följer dokumenterat API; `#[ignore]`-tester; öppen punkt i release |
| Unlimited-SVG:s patch matchar inte vLLM-versionen | Bygget fallerar tydligt; versioner låsta |
| Svenska stöds dåligt av Granite Docling V2 | Native-vägen och OCR används där det går; rapporteras i utvärderingen |
| Behörigheter i separat `DST` | Beslut: PoC på en icke-känslig katalog; `DST` får samma åtkomst som `SRC` |
