# docmirror: kom igång

`docmirror` speglar en katalog med dokument (PDF, Word, PowerPoint, Excel, HTML, bilder,
skannade sidor) till en katalog med **en Markdown-fil per källfil**. Sedan kan du och din
LLM söka i allt med `rg`, `grep` och `cat`, och varje träff pekar tillbaka till
originalfilen och sidan, bilden eller bladet.

Du behöver bara **Docker** med compose v2 (Docker Desktop på Windows och macOS, Docker
Engine på Linux), cirka 4 GB disk och internet första gången. Du behöver inte klona
repot.

## 1. Hämta compose-filen, inställningarna och demodokumenten

Linux och macOS:

```sh
mkdir docmirror && cd docmirror
base=https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download
curl -fLO $base/compose.yaml
curl -fL  $base/env.example -o .env
curl -fL  $base/docmirror-demo.tar.gz | tar xz        # skapar ./demo
mkdir -p dst state
# Bara Linux: kör som din egen användare
printf 'DOCMIRROR_UID=%s\nDOCMIRROR_GID=%s\n' "$(id -u)" "$(id -g)" >> .env
```

Windows (PowerShell):

```powershell
mkdir docmirror; cd docmirror
$base = "https://github.com/Mikael-Gustavsson/convert-on-save/releases/latest/download"
curl.exe -fLO "$base/compose.yaml"
curl.exe -fL "$base/env.example" -o .env
curl.exe -fLO "$base/docmirror-demo.tar.gz"; tar xzf docmirror-demo.tar.gz
mkdir dst, state
```

## 2. Starta

```sh
docker compose up -d
```

Första gången hämtas avbilderna (cirka 3 GB, mest Docling). Sedan speglar `docmirror`
`./demo` till `./dst` och fortsätter bevaka katalogen: ändrar du, lägger till eller tar
bort en fil syns det i `./dst` inom en minut.

```sh
docker compose ps                    # båda tjänsterna "healthy"
docker compose logs -f docmirror     # "watch pass finished" när ett pass är klart
```

## 3. Sök

```sh
rg -n -i 'styrgrupp' dst --glob '*.md'      # utan ripgrep: grep -rni styrgrupp dst
```

Träffen i `dst/presentationer/Projektöversikt.pptx.md` kommer från texten i en **bild**
av ett organisationsschema. Raden `<!-- docmirror:loc slide=3 -->` närmast ovanför
träffen anger bilden i presentationen, och `source_url` i filens huvud pekar på
originalet. Mer om formatet:
[utdatakontraktet](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/kontrakt/utdata.md).

## 4. Använd dina egna dokument

Ändra i `.env` och starta om:

```sh
SRC_PATH=/srv/projekt          # Windows: D:/projekt (snedstreck)
DST_PATH=/srv/projekt-md       # en ny tom katalog
STATE_PATH=/srv/projekt-state  # en ny tom katalog per DST
SOURCE_URL_BASE=file://filserver.example/projekt/
```

```sh
docker compose up -d
```

`SRC_PATH` monteras skrivskyddat och skrivs aldrig. `DST_PATH` innehåller all text ur
`SRC_PATH`, så den ska inte vara mer åtkomlig än källan. Undanta kataloger med en tom
fil `.docmirror-ignore`.

## 5. Skannade sidor och diagram (valfritt)

Utan modeller läser Docling text, tabeller och (med OCR) text i bilder. Två modeller kan
läggas till, båda på CPU:

| Läge | Vad det ger | Krav |
|---|---|---|
| Standard | Text, tabeller, OCR (Tesseract, svenska) | Ingen modell |
| `vlm` | Granite Docling V2 läser skannade sidor med layout | cirka 1 GiB RAM, 15–130 s per sida, 1,1 GB vikter (cirka 6 min att hämta) |
| `svg` | Unlimited-SVG ritar om diagram som SVG med sökbar text | minst 16 GiB RAM, minuter per diagram, cirka 6 GB vikter |

Välj läge i `.env` (färdiga block finns i filen), hämta vikterna en gång och starta om:

```sh
docker compose --profile fetch-models run --rm fetch-models
docker compose up -d
```

## Vardagskommandon

```sh
docker compose stop docmirror                            # stoppa bevakningen först
docker compose run --rm docmirror convert /src /dst      # engångskörning
docker compose run --rm docmirror convert /src /dst --force   # skriv om allt
docker compose run --rm --no-deps docmirror check /dst   # kontrollera DST
docker compose up -d                                     # starta bevakningen igen
docker compose down                                      # stoppa allt; dst och state ligger kvar
```

Kör aldrig `convert` medan bevakningen är igång mot samma `DST`.

## Felsökning

- **`bind source path does not exist`**: `SRC_PATH` finns inte. Kontrollera sökvägen i
  `.env`.
- **`Permission denied` i loggen (Linux)**: sätt `DOCMIRROR_UID`/`DOCMIRROR_GID` (steg 1)
  eller gör `dst` och `state` skrivbara för användaren.
- **Git Bash på Windows**: sätt `MSYS_NO_PATHCONV=1`, annars skrivs `/src` och `/dst` om
  till Windows-sökvägar.
- **Långsam bevakning på Windows-diskar**: Docker Desktop ger inga filhändelser från
  Windows-kataloger, så bevakningen pollar (en gång i minuten, cirka 1 minut per 20 000
  filer).
- **Mac med Apple-processor**: avbilderna är bara byggda för amd64 och körs via Rosetta.
  Det fungerar, men långsammare.

Mer: [README](https://github.com/Mikael-Gustavsson/convert-on-save#readme),
[drift och bevakning](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/drift/bevakning.md),
[kända begränsningar](https://github.com/Mikael-Gustavsson/convert-on-save/blob/main/docs/oppna-fragor.md).
