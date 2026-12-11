# Utredning: kan `/dst` vara en S3-endpoint?

*December 2026. Utredning, inget beslut. **Ingenting av detta är implementerat**, och dokumentet
föreslår ingen kodändring i nuläget.*

## Sammanfattning

Ja, det går tekniskt. S3 ger det docmirror behöver för att skriva enskilda objekt säkert:
atomisk PUT per objekt, stark läs-efter-skriv-konsistens och villkorade skrivningar. Men det
flyttar målbilden. I dag söker en LLM eller en människa direkt i `DST` med `rg`, `grep`, `find`
och `cat` ([specifikation.md, Syfte](../specifikation.md#syfte)). Ett S3-`DST` går inte att söka i
med de verktygen. Före varje sökning måste någon först **föra över innehållet till ett
filsystem**, med `rclone sync` till en lokal kopia eller med en FUSE-montering. Målbilden blir då
"synka eller montera med rclone, sök sedan med `rg`".

**Rekommendation:** behåll `DST` som filsystem och lägg till ett separat, valfritt publiceringssteg
(`rclone sync DST → S3`) om ett S3-lager behövs (alternativ A nedan). Det kräver ingen ändring i
docmirror, kostar cirka 1–2 dagar och behåller målbilden. Fullt S3-stöd i docmirror
(alternativ C) uppskattas till 13–21 dagar och ger fler drift- och behörighetsfrågor än det löser.

## 1. Vad docmirror kräver av `DST` och vad S3 ger

Koden förutsätter i dag POSIX-filsystem:

- `fsio::write_atomic`: temporärfil `.docmirror-tmp-*`, `fsync`, `rename` och `fsync` av katalogen.
  Används av `writer.rs` för `.md`, `images.rs` för assets och `index.rs` för snapshot av `_index.jsonl`.
- `fsio::walk` och `index/reconcile.rs` går igenom katalogträdet. Det gör även `invariants.rs`.
- `pipeline::remove_md` tar bort tomma kataloger.
- `pipeline::same_file` jämför inoder vid skiftlägeskollisioner.
- `pipeline::resolve_path` kanoniserar sökvägar för kontrollen att `SRC`, `DST` och `state` inte
  ligger i varandra.

Journalen ligger i `/state` och berörs inte.

| Behov i docmirror | S3 | Följd |
|---|---|---|
| En läsare ser gammal eller ny fil, aldrig halvskriven | En PUT är atomisk per nyckel. Det finns inga atomiska uppdateringar över flera nycklar ([AWS konsistensmodell](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html#ConsistencyModel)) | Gäller trivialt med direkt PUT. Temporärfiler och `rename` behövs inte. |
| `rename`, kataloger | Saknas. "Rename" är CopyObject plus DeleteObject, och kataloger är bara prefix ([upload-objects](https://docs.aws.amazon.com/AmazonS3/latest/userguide/upload-objects.html)) | `write_atomic` byts mot PUT. Städning av tomma kataloger och temporärfiler försvinner. |
| Läs-efter-skriv, lista-efter-skriv | Starkt konsistent på AWS sedan december 2020, även LIST ([AWS 2020](https://aws.amazon.com/about-aws/whats-new/2020/12/amazon-s3-now-delivers-strong-read-after-write-consistency-automatically-for-all-applications/)). MinIO: "strict read-after-write and list-after-write" på lokal disk ([MinIO](https://github.com/minio/minio/blob/master/docs/distributed/README.md)). Ceph RGW: multisite är eventuellt konsistent ([Ceph](https://docs.ceph.com/en/latest/radosgw/multisite/)); för en enskild zon har vi inte hittat en uttrycklig formulering. RustFS: inget dokumenterat, måste testas. | Avstämningen vid start bygger på att listningen stämmer. Det måste verifieras per produkt och version. |
| Samtidiga skrivare | Ingen låsning, sista skrivaren vinner. Villkorad skrivning: `If-None-Match: *` sedan 2024-08, `If-Match: <ETag>` sedan 2024-11, ger 412 eller 409 ([conditional writes](https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes.html)) | `_index.jsonl` kan skrivas med `If-Match` mot föregående ETag, och ett lås-objekt kan skapas med `If-None-Match`. I dag finns inget körlås i koden, inte heller för filsystem. |
| Listning av hela trädet | ListObjectsV2 ger högst 1 000 nycklar per anrop, med fortsättningstoken ([API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html)). LIST kostar som PUT på AWS ([pris](https://aws.amazon.com/s3/pricing/)). | Avstämningen blir N/1000 anrop per körning. Det är billigt men inte gratis, och långsammare än `readdir`. |
| Stora filer | En PUT klarar upp till 5 GB, multipart 5 MiB–5 GiB per del | Det räcker: `.md` och assets är små, `max_file_size` gäller källan. |
| Frontmatter-liknande fält | `x-amz-meta-*` högst 2 KB, ändras bara genom kopiering ([metadata](https://docs.aws.amazon.com/AmazonS3/latest/userguide/UsingMetadata.html)) | Ersätter inte frontmatter. Bara `source_sha256` och `dst_id` passar som metadata. Frontmatter ligger kvar i `.md`. |
| Historik | Versionering och Object Lock ([versioning](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Versioning.html)). Livscykelregler ([lifecycle](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lifecycle-mgmt.html)). | Kan ge historik över `DST` utan att docmirror gör något, men lagringen växer vid `--force`. |

**Invarianterna** ([specifikation.md, Invarianter för DST](../specifikation.md#invarianter-för-dst)):

- **Ingen halvskriven fil, inga kvarlämnade temporärfiler.** Gäller trivialt. Regeln om
  `.docmirror-tmp-` utgår. Avbrutna multipart-uppladdningar städas med livscykelregeln
  `AbortIncompleteMultipartUpload`, men docmirror behöver inte multipart.
- **Varje refererat asset finns som objekt och post, och varje `doc` pekar på en befintlig `.md`.**
  Ordningen behålls: först asset, sedan `.md`, sedan journalen, sedan snapshot. Föräldralösa assets
  hittas med LIST under `_assets/` i stället för en katalogvandring. Logiken i `reconcile::plan`
  består, men går mot en nyckellista.
- **`_index.jsonl` skrivs atomiskt.** Gäller per PUT. En samtidig körning mot samma `DST` upptäcks
  bara med `If-Match`. Det är en förbättring jämfört med i dag.
- **Skiftlägeskollisioner.** S3-nycklar skiljer på stora och små bokstäver, så `same_file` med inod
  går inte att använda. `case_insensitive_target` bör ändå vara på, eftersom kopian som söks
  ofta hamnar på Windows eller macOS.
- **`state` och `DST` i varandra.** Kontrollen blir en jämförelse av endpoint, bucket och prefix i
  stället för kanoniska sökvägar.

## 2. Påverkan på koden (uppskattning, inget implementerat)

Förslaget är att införa en lagringsabstraktion för `DST`, med operationerna put, get, head,
delete, list och conditional put, med en filsystemsvariant (dagens `fsio`) och en S3-variant via
[`object_store`](https://docs.rs/object_store) (Apache Arrow, ren Rust). `object_store` har
`PutMode::Create` och `PutMode::Update` (villkorad skrivning via ETag), endpoint, `allow_http` och
path-style som standard, och läser `AWS_*` från miljön.

Funktionen `aws` drar som standard in `reqwest/rustls` och `aws-lc-rs`. Projektet använder i dag
rustls med `ring` och ingen aws-lc ([Cargo.toml](../Cargo.toml)). Det finns separata funktioner för
`ring` och `*-base`, men att det bygger statiskt för `x86_64-unknown-linux-musl` med `ring` och
`FROM scratch` är **inte verifierat**. Dessutom saknar avbilden certifikatlager, så rotcertifikat
(`webpki-roots`, som redan finns i arbetsytan) eller ett monterat CA för universitetets interna
S3 måste anges uttryckligen.

| Steg | Moduler | Uppskattning |
|---|---|---|
| 1. Lagringsabstraktion med filsystemsvariant, utan beteendeändring | `fsio`, `writer`, `images`, `index` (snapshot), `index/reconcile`, `invariants`, `pipeline` (`remove_md`, `same_file`, `resolve_path`) | 3–5 dagar |
| 2. S3-variant: konfiguration (endpoint, bucket, prefix, path-style, hemligheter), build med musl, `ring` och rotcertifikat | ny modul, `config`, `Cargo.toml`, Dockerfile | 2–3 dagar |
| 3. Avstämning och invarianter mot nyckellista, `If-Match` på `_index.jsonl`, lås-objekt, regler för skiftläge och placering | `index`, `reconcile`, `pipeline` | 3–4 dagar |
| 4. Test: S3-container i compose-profilen `dev`, integrationstester, kill-test (SIGKILL mitt i en körning), samtidiga körningar | `tests/`, `compose.yaml` | 3–5 dagar |
| 5. Drift: nätverk mot S3, hemligheter, README, AGENTS.md och spec | docs, compose | 1–2 dagar |
| 6. Söksidan: rclone-container eller -profil och instruktioner för skillen | ny profil | 1–2 dagar |
| **Summa** | | **13–21 dagar** |

## 3. Sökning: standardverktyg når inte S3

S3 har ingen sökning på serversidan. S3 Select är stängt för nya kunder sedan juli 2024
([AWS](https://docs.aws.amazon.com/AmazonS3/latest/userguide/selecting-content-from-objects.html))
och söker ändå bara inom enskilda objekt.

| Alternativ | Fördelar | Nackdelar |
|---|---|---|
| `rclone sync` till en lokal skrivskyddad kopia, sedan `rg` | Sökningen blir lika snabb som i dag. Inkrementellt på storlek och mtime, eller `--checksum`. Fungerar på Windows, Linux och macOS. | Kopian behöver diskutrymme och blir inaktuell mellan synkningarna. Kopian får de behörigheter den lokala disken har (se 5). |
| `rclone mount` (FUSE), sedan `rg` | Ingen fullständig kopia. Med `--vfs-cache-mode full` blir sökning nummer två snabb ([rclone mount](https://rclone.org/commands/rclone_mount/)). | Kräver FUSE: `/dev/fuse` och `SYS_ADMIN` i containern, WinFsp på Windows. Första sökningen hämtar allt. Katalogcachen ger inaktualitet (`--dir-cache-time`). |
| [mountpoint-s3](https://github.com/awslabs/mountpoint-s3) | Snabb läsning av stora objekt | Optimerad för stora filer, inte tusentals små. S3-kompatibla tjänster stöds inte officiellt. |
| s3fs-fuse, geesefs (goofys är vilande sedan 2020) | Mogna alternativ | Samma FUSE-krav. Långsamma metadataoperationer i s3fs. |
| `rclone cat` eller `rclone lsf` i rör | Behöver ingen FUSE och ingen kopia | Varje sökning läser allt. `rg` ser inte filnamn, så en träff kan inte härledas till en fil utan extra steg. |
| MCP-server för S3 åt LLM:en | Ingen lokal kopia | Det finns ingen officiell för vanliga objekt (awslabs har S3 Tables). Community-servrar som [rclone-mcp](https://github.com/rclone-ui/rclone-mcp) listar och läser, men söker inte. Det bryter mot "standardverktyg". |

### Experiment (2026-12-11)

**Uppställning:** Docker Desktop (WSL2), ett eget nätverk, RustFS `1.0.7`
(`sha256:69bd3c4d…`) som S3-server och rclone `v1.76.1` med ripgrep 16 i en egen container.
Testdatat var 3 000 syntetiska `.md`-filer om cirka 7 kB vardera (25 MB) i 210 kataloger, plus
`_index.jsonl`. Sökningen var `rg -l` efter ett ord som förekommer i 6 filer. Allt kördes på samma
maskin utan nätverkslatens, så siffrorna är bästa fallet. Vi gjorde två körningar och anger
spannet. Containrar och nätverk är borttagna.

| Moment | Tid |
|---|---|
| `rg` i lokal katalog (baslinje) | 0,015–0,04 s |
| Ladda upp till S3 (`rclone copy`, 16 parallella) | 7,4–7,9 s |
| `rclone sync` till tom lokal kopia | 1,2–1,5 s |
| `rclone sync` utan ändringar | 0,6–1,7 s |
| `rclone sync` med en ändrad fil | 0,9–1,3 s |
| `rclone mount`, `--vfs-cache-mode off`: första och andra `rg` | 1,7–2,7 s och 0,8–1,2 s |
| `rclone mount`, `--vfs-cache-mode full`: första och andra `rg` | 2,1–4,6 s och 0,3–0,7 s |
| `rclone cat` av allt via rör till `rg` | 4,3–4,7 s |
| `rclone lsf -R` (bara listning) | 0,2 s |

**Slutsats:** `sync` följt av `rg` är 50–100 gånger snabbare per sökning än en montering, och
synken kostar ungefär en sekund per 3 000 filer när inget ändrats. Kostnaden växer med antalet
objekt (LIST plus jämförelse) och med verklig nätverkslatens.

**Bifynd:**

- Villkorad PUT (`If-None-Match: *` och `If-Match`) fungerade i RustFS, både i en avbild från
  2026-03 och i `1.0.7`, och gav `PreconditionFailed` när villkoret inte var uppfyllt.
- RustFS-avbilden från 2026-03 (`rustfs/rustfs:latest`, `sha256:0725587f…`) **tappade objekt**.
  När rclone uppdaterade mtime genom att kopiera ett objekt till sig självt syntes objektet
  fortfarande i listningen, men GET gav "object not found". I `1.0.7` gick det inte att
  återskapa. Versionen på S3-servern spelar alltså roll, och testsviten bör ha med just det fallet.
- MinIO:s community-repo är arkiverat sedan 2026-04 och distribueras bara som källkod
  ([minio/minio](https://github.com/minio/minio)). Den låsta MinIO-taggen gick inte att hämta.

## 4. Spårbarhet och länkar

- Relativa länkar, till exempel `../_assets/3f/….svg`, löses fortfarande upp som nycklar och
  fungerar i en synkad kopia eller en montering.
- `source_url` pekar på originalet och påverkas inte.
- S3-konsoler och objektvyer följer inte relativa länkar och renderar inte Markdown. En människa
  som ska öppna ett asset direkt från S3 behöver en presignerad URL (högst 7 dagar med SigV4,
  [AWS](https://docs.aws.amazon.com/AmazonS3/latest/userguide/using-presigned-url.html)) eller
  läser i kopian.
- Regeln "läget för en träff är närmaste markör ovanför" fungerar bara när `rg` kör mot filer, det
  vill säga i kopian.

## 5. Behörigheter

I dag ärver `DST` filsystemets åtkomst, och beslutet säger att `DST` ska ha samma eller snävare
åtkomst än `SRC` ([Beslut, Behörigheter](../specifikation.md#beslut); omvärldsanalysens risk 2).
Med S3 styrs åtkomsten per bucket eller prefix med IAM- eller bucket-policyer. Vi har inte
utrett något sätt att spegla ACL:er från filservern.

- "Ett `DST` per behörighetsgräns" blir **en bucket, eller ett prefix med egen policy, per gräns**,
  och nyckeln måste hanteras per användare eller grupp.
- Risken flyttar till söksidan. En `rclone sync` till en lokal disk får diskens rättigheter, och
  skillen ska köras som användaren. Kopian får därför bara ligga där samma krets har åtkomst,
  helst per användare.
- En S3-nyckel med läsrätt till hela bucketen är i praktiken en samlad kopia på en ny yta. Det är
  just det omvärldsanalysen varnar för.

## 6. Drift och kostnad

- **Hemligheter:** avbilden är `FROM scratch`, utan skal. Använd `AWS_*` i miljön eller en
  compose-`secret` som fil, aldrig nycklar i `config.toml`. Rotcertifikat eller internt CA måste
  följa med (se avsnitt 2).
- **Nätverk:** `backend` är `internal: true`. docmirror behöver ett nätverk mot S3, antingen ett
  internt nätverk mot en lokal S3-tjänst eller egress. Det öppnar en utgående väg från en container
  som i dag saknar en.
- **Konfiguration:** endpoint, region, bucket, prefix och path-style. Path-style krävs ofta av
  S3-kompatibla tjänster.
- **On-prem eller moln:**
  - On-prem med RustFS, MinIO eller Ceph RGW håller data inom universitetet. MinIO:s
    community-version underhålls inte längre, RustFS är ungt (se bifyndet ovan), och Ceph kräver
    drift.
  - Moln kräver bedömning av dataresidens och avtal, och krockar med kravet "lagring lokalt med
    FOSS" i omvärldsanalysen.
- **Historik:** versionering kan bli historik för `DST`. En `--force`-körning skriver om alla
  `.md` och ger en ny version av varje, så livscykelregler behövs.
- **Händelser:** S3 Event Notifications (AWS) och bucket-notifieringar (MinIO) kan trigga
  synken till söksidan. Om `SRC` vore S3 kunde de också trigga convert-on-save, men det ligger
  utanför den här utredningen.

## 7. Alternativ

| | A. `DST` på filsystem plus publicering till S3 | B. S3 som `SRC` | C. Fullt S3-`DST` |
|---|---|---|---|
| Vad | En egen container eller compose-profil (`publish`) som kör `rclone sync /dst s3:…` efter `convert`, med `:ro`-montering av `DST` och egna hemligheter | docmirror läser källan från S3, till exempel när projekt lagrar i S3 | docmirror skriver direkt till S3 |
| Ändring i docmirror | Ingen | Crawler, hashning och `source_url` behöver anpassas (utreds inte här) | Avsnitt 2 |
| Målbild | Oförändrad: `rg` i `DST`. S3 är en distributionskanal. | Oförändrad för `DST` | "Synka eller montera, sök sedan" |
| Insats | 1–2 dagar | — | 13–21 dagar |
| Risk | Publiceringen är inte atomisk över filer: läsare kan se en blandning medan synken pågår. Det går att minska med `_index.jsonl` sist (`--order-by`) eller ett prefix per körning. | — | Avsnitt 3, 5 och 6 |

## 8. Rekommendation och omfattning

| Fråga | Nuläge | Med S3-`DST` (C) | Med publicering (A) |
|---|---|---|---|
| Vem söker och hur | LLM eller människa kör `rg` i `DST` | Först `rclone sync` eller `mount`, sedan `rg` i kopian | Som i dag. S3-konsumenter synkar själva. |
| Behörighet | Filsystemets | IAM per bucket eller prefix, plus den lokala kopians rättigheter | Som i dag, plus S3-policy för publiceringen |
| Insats | — | 13–21 dagar | 1–2 dagar |
| Huvudrisker | — | Ny sökväg i två steg, inaktuella kopior, samlad kopia, mognad hos S3-servern, TLS och musl | Icke-atomisk publicering |

**Rekommendation:** genomför inte C nu. Om ett S3-lager behövs, gör A när det finns en konkret
konsument. Inget i den här utredningen är implementerat.

**Öppna frågor till beställaren:**

1. Vem eller vad ska läsa från S3, och varför räcker inte filsystemet? Är det till exempel
   distribution till andra system, backup eller molnbaserade LLM-verktyg?
2. On-prem (vilken produkt och version?) eller moln? Vad gäller för dataresidens?
3. Hur många behörighetsgränser, alltså buckets eller prefix, och vem förvaltar nycklarna?
4. Är det acceptabelt att söksidan kräver rclone (och FUSE vid montering) i stället för bara
   `rg`?
5. Behövs historik (versionering), och i så fall hur länge?
