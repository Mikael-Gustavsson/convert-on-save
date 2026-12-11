# Utvärdering av docmirror 2026-12-11

> **Obs:** Profilen cpu-vlm (scripts/release-check.sh --cpu-models): riktig Granite Docling V2 500M på CPU (granite-cpu, transformers 5.23.0, bf16), sida för sida via docling-rs-serve; native-vägen med Tesseract swe; ingen SVG. Tiderna gäller CPU på maskinen som körde release-kontrollen (Docker).

- Genererad: 2026-12-11T08:41:39Z
- docmirror: 0.1.0
- `SRC`: `/src`
- `DST`: `/dst`
- Körning: `convert` i processen
- Frågor: `/config/questions.jsonl`
- Kombinationer (backend-modell): `rs-500m`

## Sammanfattning

| Kombination | VLM | SVG | Dokument | ok | partial | unsupported | failed | Frågor (rätt källa och läge) | Invarianter |
|---|---|---|---|---|---|---|---|---|---|
| `rs-500m` | på | av | 14 | 12 | 0 | 2 | 0 | 25/25 (100 %) | håller |

## Kombination `rs-500m`

Docling-backend `rs`, VLM-modell `500m` (VLM på), SVG av, `DST` `/dst`.

### Tid och genomströmning

Konverterade 14 av 14 filer (0 oförändrade) på 42,53 s väggtid: 0,33 filer/s, 0,31 sidor/s, 0,14 bilder/s. Nya assets 6, återanvända 0, överhoppade bilder 1, misslyckade 0, ej vektoriserade 0.

Per filtyp (tid per dokument mätt i uppgiften, från konvertering till skriven `.md`; samtidiga dokument räknas var för sig, så per-filtypsvärdena är genomströmning per arbetare):

| Filtyp | Filer | Sidor | Bilder | Summa tid (s) | Medel per fil (s) | Filer/s | Sidor/s | Bilder/s |
|---|---|---|---|---|---|---|---|---|
| csv | 1 | 0 | 0 | 0,02 | 0,02 | 58,66 | 0,00 | 0,00 |
| docx | 1 | 0 | 1 | 14,83 | 14,83 | 0,07 | 0,00 | 0,07 |
| dwg | 1 | 0 | 0 | 0,01 | 0,01 | 68,39 | 0,00 | 0,00 |
| html | 1 | 0 | 0 | 3,36 | 3,36 | 0,30 | 0,00 | 0,00 |
| jpeg | 1 | 0 | 1 | 2,73 | 2,73 | 0,37 | 0,00 | 0,37 |
| md | 1 | 0 | 0 | 2,18 | 2,18 | 0,46 | 0,00 | 0,00 |
| pdf | 2 | 6 | 0 | 48,10 | 24,05 | 0,04 | 0,12 | 0,00 |
| png | 2 | 0 | 1 | 11,53 | 5,77 | 0,17 | 0,00 | 0,09 |
| pptx | 1 | 5 | 1 | 15,94 | 15,94 | 0,06 | 0,31 | 0,06 |
| tiff | 1 | 2 | 2 | 25,57 | 25,57 | 0,04 | 0,08 | 0,08 |
| xlsx | 1 | 0 | 0 | 4,98 | 4,98 | 0,20 | 0,00 | 0,00 |
| zip | 1 | 0 | 0 | 0,01 | 0,01 | 142,51 | 0,00 | 0,00 |

<details><summary>Per dokument</summary>

| Källa | Filtyp | Väg | Status | Sidor | Bilder | Tid (s) |
|---|---|---|---|---|---|---|
| avtal/Avtal 2024 – leverantör.pdf | pdf | native | ok | 4 | 0 | 5,66 |
| avtal/skannat-avtal.pdf | pdf | vlm | ok | 2 | 0 | 42,44 |
| bilder/fjällbild.jpg | jpeg | native | ok | 0 | 1 | 2,73 |
| bilder/ikon.png | png | native | ok | 0 | 0 | 3,54 |
| bilder/organisationsschema.png | png | native | ok | 0 | 1 | 7,99 |
| bilder/skannad-sida.tiff | tiff | native | ok | 2 | 2 | 25,57 |
| ekonomi/budget.xlsx | xlsx | native | ok | 0 | 0 | 4,98 |
| mötesanteckningar/protokoll-styrgrupp.docx | docx | native | ok | 0 | 1 | 14,83 |
| presentationer/Projektöversikt.pptx | pptx | native | ok | 5 | 1 | 15,94 |
| webb/om-projektet.html | html | native | ok | 0 | 0 | 3,36 |
| övrigt/anteckningar.md | md | native | ok | 0 | 0 | 2,18 |
| övrigt/arkiv.zip | zip | – | unsupported | 0 | 0 | 0,01 |
| övrigt/data.csv | csv | native | ok | 0 | 0 | 0,02 |
| övrigt/ritning.dwg | dwg | – | unsupported | 0 | 0 | 0,01 |

</details>

### Status

| Status | Filer | Andel |
|---|---|---|
| ok | 12 | 86 % |
| partial | 0 | 0 % |
| unsupported | 2 | 14 % |
| failed | 0 | 0 % |
| **totalt** | 14 | |

| Källa | Status | Orsak |
|---|---|---|
| övrigt/arkiv.zip | unsupported | arkivformatet ZIP stöds inte; packa upp arkivet i källträdet för att göra innehållet sökbart |
| övrigt/ritning.dwg | unsupported | filformatet DWG stöds inte av docmirror |

### SVG

Vektorisering var avstängd (`--no-svg`) i den här kombinationen; inga SVG-försök.

| Bildklass | Assets | SVG (ok) | Misslyckad SVG (`vector_failed`) | Raster utan försök | Misslyckade | Andel lyckade SVG |
|---|---|---|---|---|---|---|
| diagram | 5 | 0 | 0 | 5 | 0 | – |
| photo | 1 | 0 | 0 | 1 | 0 | – |

SVG-storlek: inga SVG:er.

Återanvändning i `DST`: 6 bildreferenser i dokumenten till 6 unika assets, andel återanvända referenser 0 %. I den här körningen: 6 nya och 0 återanvända assets (0 %).

#### Bildtext som `<text>` i SVG:n

Inga vektorassets att jämföra.

### Bilder sida vid sida

Inga vektorassets; inget att jämföra.

### Sök- och spårbarhetstest

Sökorden söks bokstavligt och skiftlägesokänsligt i alla `.md` i `DST` (alla sökord på samma rad). Träffen löses upp till källa via frontmatter (`source_path`) och till läge via närmaste `docmirror:loc`-markör ovanför raden. **Rätt källa och rätt läge: 25 av 25 (100 %).**

| Via | Träffar | Andel |
|---|---|---|
| image-text | 4/4 | 100 % |
| ocr | 4/4 | 100 % |
| table | 5/5 | 100 % |
| text | 12/12 | 100 % |

| Fråga | Via | Resultat | Citering (träff) | Förväntat |
|---|---|---|---|---|
| q01 | text | träff | avtal/Avtal 2024 – leverantör.pdf (sida 1) | avtal/Avtal 2024 – leverantör.pdf (sida 1) |
| q02 | text | träff | avtal/Avtal 2024 – leverantör.pdf (sida 2) | avtal/Avtal 2024 – leverantör.pdf (sida 2) |
| q03 | text | träff | avtal/Avtal 2024 – leverantör.pdf (sida 2) | avtal/Avtal 2024 – leverantör.pdf (sida 2) |
| q04 | table | träff | avtal/Avtal 2024 – leverantör.pdf (sida 3) | avtal/Avtal 2024 – leverantör.pdf (sida 3) |
| q05 | text | träff | avtal/Avtal 2024 – leverantör.pdf (sida 4) | avtal/Avtal 2024 – leverantör.pdf (sida 4) |
| q06 | ocr | träff | avtal/skannat-avtal.pdf (sida 1) | avtal/skannat-avtal.pdf (sida 1) |
| q07 | ocr | träff | avtal/skannat-avtal.pdf (sida 2) | avtal/skannat-avtal.pdf (sida 2) |
| q08 | text | träff | mötesanteckningar/protokoll-styrgrupp.docx | mötesanteckningar/protokoll-styrgrupp.docx |
| q09 | table | träff | mötesanteckningar/protokoll-styrgrupp.docx | mötesanteckningar/protokoll-styrgrupp.docx |
| q10 | image-text | träff | mötesanteckningar/protokoll-styrgrupp.docx | mötesanteckningar/protokoll-styrgrupp.docx |
| q11 | text | träff | mötesanteckningar/protokoll-styrgrupp.docx | mötesanteckningar/protokoll-styrgrupp.docx |
| q12 | text | träff | presentationer/Projektöversikt.pptx (bild 2) | presentationer/Projektöversikt.pptx (bild 2) |
| q13 | text | träff | presentationer/Projektöversikt.pptx (bild 4) | presentationer/Projektöversikt.pptx (bild 4) |
| q14 | text | träff | presentationer/Projektöversikt.pptx (bild 5) | presentationer/Projektöversikt.pptx (bild 5) |
| q15 | image-text | träff | presentationer/Projektöversikt.pptx (bild 3) | presentationer/Projektöversikt.pptx (bild 3) |
| q16 | table | träff | ekonomi/budget.xlsx (blad "Budget 2025") | ekonomi/budget.xlsx (blad "Budget 2025") |
| q17 | table | träff | ekonomi/budget.xlsx (blad "Utfall Q3") | ekonomi/budget.xlsx (blad "Utfall Q3") |
| q18 | text | träff | webb/om-projektet.html | webb/om-projektet.html |
| q19 | text | träff | webb/om-projektet.html | webb/om-projektet.html |
| q20 | image-text | träff | bilder/organisationsschema.png | bilder/organisationsschema.png |
| q21 | image-text | träff | bilder/organisationsschema.png | bilder/organisationsschema.png |
| q22 | ocr | träff | bilder/skannad-sida.tiff (sida 1) | bilder/skannad-sida.tiff (sida 1) |
| q23 | ocr | träff | bilder/skannad-sida.tiff (sida 2) | bilder/skannad-sida.tiff (sida 2) |
| q24 | text | träff | övrigt/anteckningar.md | övrigt/anteckningar.md |
| q25 | table | träff | övrigt/data.csv | övrigt/data.csv |

Inga missar.

### Invarianter

`invariants::check` på `DST`: alla invarianter håller.

### Iakttagelser (automatiska)

Tabeller = Markdown-tabeller, Markörer = `docmirror:loc`, Bildtext = bildtextblock, å/ä/ö = antal tecken i innehållet (utan frontmatter och källrad), Misstänkta = tecken som tyder på trasig kodning (`Ã¥`-mönster, U+FFFD, kombinerande ring/trema).

| Källa | Filtyp | Status | Tabeller | Markörer | Bildtext | å/ä/ö | Misstänkta |
|---|---|---|---|---|---|---|---|
| avtal/Avtal 2024 – leverantör.pdf | pdf | ok | 1 | 4 | 0 | 31 | 0 |
| avtal/skannat-avtal.pdf | pdf | ok | 0 | 2 | 0 | 13 | 0 |
| bilder/fjällbild.jpg | jpeg | ok | 0 | 0 | 0 | 0 | 0 |
| bilder/ikon.png | png | ok | 0 | 0 | 0 | 2 | 0 |
| bilder/organisationsschema.png | png | ok | 0 | 0 | 1 | 9 | 0 |
| bilder/skannad-sida.tiff | tiff | ok | 0 | 2 | 2 | 8 | 0 |
| ekonomi/budget.xlsx | xlsx | ok | 2 | 2 | 0 | 4 | 0 |
| mötesanteckningar/protokoll-styrgrupp.docx | docx | ok | 1 | 0 | 1 | 26 | 0 |
| presentationer/Projektöversikt.pptx | pptx | ok | 0 | 5 | 1 | 13 | 0 |
| webb/om-projektet.html | html | ok | 0 | 0 | 0 | 13 | 0 |
| övrigt/anteckningar.md | md | ok | 0 | 0 | 0 | 11 | 0 |
| övrigt/arkiv.zip | zip | unsupported | 0 | 0 | 0 | 8 | 0 |
| övrigt/data.csv | csv | ok | 1 | 0 | 0 | 4 | 0 |
| övrigt/ritning.dwg | dwg | unsupported | 0 | 0 | 0 | 2 | 0 |
| **totalt** | | | 5 | 15 | 5 | 144 | 0 |

Sökord med å/ä/ö som står ordagrant (skiftlägeskänsligt) i förväntad källas `.md`: **18 av 18**.

## Iakttagelser (manuella)

Fylls i vid granskning av `.md`-filerna och bilderna ovan.

### Tabeller

_Ej ifyllt._

### Formler

_Ej ifyllt._

### Svensk text

_Ej ifyllt._

### Flerkolumnslayout

_Ej ifyllt._

