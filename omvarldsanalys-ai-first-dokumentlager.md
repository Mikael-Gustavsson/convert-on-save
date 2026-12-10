# Omvärldsanalys: att hitta allt ett projekt producerat

*December 2026. Diskussionsunderlag, inget beslut.*

## Behov och krav

- **Behov:** ett projekt ska kunna hitta allt det producerat, alltså dokument, mejl, kod och data.
- **Krav:** konvertering, indexering och lagring sker lokalt med FOSS. Frågorna får besvaras av valfri LLM, även en extern som Claude.

## Slutsats

Det finns ingen färdig FOSS-produkt som täcker behovet. Däremot går det att bygga det med få och mogna komponenter:
- en lagringsyta
- konvertering till Markdown när filer sparas ("convert-on-save")
- en LLM med en skill som söker i Markdown-filerna och hänvisar till originalen.

Det behövs ingen vektordatabas och ingen RAG-plattform.

## Varför inte en färdig produkt

| Produkt | Varför den inte räcker |
|---|---|
| [Onyx](https://github.com/onyx-dot-app/onyx) | Saknar connectors för filserver (SMB) och Gitea. Speglade behörigheter finns bara i betalversionen ([editions](https://docs.onyx.app/admins/getting_started/enterprise_edition.md)). Tung drift: cirka 14 CPU och 41 GB RAM per 10 GB källdata ([resourcing](https://docs.onyx.app/deployment/getting_started/resourcing)). |
| [Eneo](https://github.com/eneo-ai/eneo) | Svensk, AGPL, aktiv. Integrerar bara med SharePoint, OneDrive och Confluence, inte med filserver, mejl eller Gitea. Litet projekt med 17 bidragsgivare. |
| [Open WebUI](https://github.com/open-webui/open-webui) | Kan läsa en lokal mapp, men styr åtkomst per kunskapsbas och inte per dokument ([jämförelse](https://docs.openwebui.com/alternatives/onyx.md)). |
| M365 Copilot, Glean m.fl. | Molntjänster, uppfyller inte kravet. |

Värt att följa: Eneo, och om Onyx flyttar behörighetsspegling till gratisversionen.

## Lösningen: convert-on-save

| Del | Verktyg | Kommentar |
|---|---|---|
| Konvertering | [Docling](https://docling-project.github.io/docling/usage/supported_formats/) (MIT) | Hanterar Office (även äldre format via LibreOffice), PDF (även skannad, med lokal OCR), mejl (`.eml`, `.msg`), bilder, ODF och HTML. Kan köras helt offline ([offline](https://docling-project.github.io/docling/usage/advanced_options/)). |
| Komplexa bilder | [Unlimited-SVG](https://github.com/baidu/Unlimited-SVG) (MIT, valfritt) | Ritar om bilder som SVG och bevarar text och geometri. Om bildtexten blir sökbara `<text>`-element måste testas. Kräver NVIDIA-GPU. |
| Lagring | Markdown bredvid originalet, i en dold `.md/`-katalog | Frontmatter med källsökväg, länk, hash och tidpunkt. Filen får katalogens behörigheter. |
| Triggers | inotify på maskinen som äger filsystemet, plus en nattlig avstämning via hash | inotify ser inte ändringar som görs över nätverket ([inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html)). Den nattliga avstämningen fångar det som missas. Ignorera Words `~$`- och temp-filer. |
| Sök | En skill som söker med ripgrep och citerar originalet | Kompletteras vid behov med [SQLite FTS5](https://sqlite.org/fts5.html) för rankning, eller [Recoll](https://www.recoll.org/) som webbsök för dem som inte använder en LLM. |
| Kod | `git clone` av Gitea-reposen | Redan text. Ärenden hämtas via API eller [gitea-mcp](https://gitea.com/gitea/gitea-mcp). |
| Mejl | Spara viktiga mejl som `.msg` i projektkatalogen | Automatisk synk mot Exchange kräver OAuth och en appregistrering i UmU:s Entra ID ([Microsoft](https://learn.microsoft.com/exchange/clients-and-mobile-in-exchange-online/deprecation-of-basic-authentication-exchange-online)). |

### Format som Docling inte klarar

Små verktyg som installeras med `apt` (Ubuntu 24.04) och inte behöver någon server:

| Format | Verktyg |
|---|---|
| Visio (`.vsd`, `.vsdx`) | `vsd2text` / `vsd2xhtml` (`libvisio-tools`) |
| Outlook-arkiv (`.pst`) | `readpst` (`pst-utils`), som ger `.eml`-filer till Docling |
| XPS | `xpstopdf` (`libgxps-utils`), som ger PDF till Docling |
| HEIC | `heif-convert` (`libheif-examples`), som ger PNG till Docling |
| ZIP, 7z, tar | `bsdtar` / `7z`, och sedan konverteras varje fil i arkivet |
| SAS, SPSS, Stata | `pyreadstat`. Bara metadata (variabler och etiketter), aldrig själva datan |
| draw.io, SVG, källkod, JSON | Inget behövs, det är redan text |

Det finns ingen bra lösning för OneNote och MS Project. Exportera dem till PDF.

## Risker

1. **Data skickas till den externa LLM:en.** Det skillen läser går till leverantören. Använd ett organisationskonto: med kommersiella villkor tränar Anthropic inte på datan och sparar den i 30 dagar ([data usage](https://code.claude.com/docs/en/data-usage)). Klass 4 ska varken konverteras eller ligga i skillens sökväg.
2. **Behörigheter.** Markdown-filen får katalogens rättigheter, men inte explicita rättigheter på originalfilen. Lägg därför aldrig en samlad kopia på en mer öppen yta. Skillen ska köras som användaren själv.
3. **Var disken finns.** Ligger den på UmU:s centrala filserver går det inte att använda inotify, bara polling.

## Förslag: pilot på 2–4 veckor

1. En icke-känslig projektkatalog.
2. Docling körs nattligt med hash-avstämning. Inga realtidstriggers i första steget.
3. En skill med ripgrep testas mot 20–30 verkliga frågor.
4. Därefter beslut om triggers, mejl och Gitea ska läggas till, eller om arbetet ska avbrytas.

## Öppna frågor

1. Var ligger den delade disken: på en egen server eller på UmU:s filserver?
2. Vilka kataloger är klass 4?
3. Får utdrag ur icke-känsliga dokument skickas till Claude enligt UmU:s riktlinjer? Vilket konto ska användas?
4. Vilka diagramformat används faktiskt?
5. Vem äger tjänsten?
