# Utredning: kontinuerlig bevakning och tomgångsstopp av modelltjänster

Utredd 2026-12-11 på Windows 11 + Docker Desktop 29.7.2 (WSL2-backend, kärna
6.18.33.2-microsoft-standard-WSL2, 8 vCPU, 15,4 GiB RAM till Docker), ingen NVIDIA-GPU.
Underlag till ett arbetspaket **WP11**.

Märkning: **[mätt]** = kört i Docker på maskinen ovan. **[källa]** = läst i primärkälla
(man-sida, dokumentation eller källkoden i den låsta avbilden). **[overifierat]** =
slutsats eller uppskattning som inte har körts.

Underlag: [README](../README.md) (drift: nattlig körning),
[omvärldsanalysen](../omvarldsanalys-ai-first-dokumentlager.md) (raden "Triggers"),
[specifikation.md](../specifikation.md) ("Realtidstriggers (inotify) ligger utanför
PoC:n"), [compose.yaml](../compose.yaml), [arkitektur.md](arkitektur.md),
`crates/docmirror/src/pipeline.rs` och `crawler.rs`, samt
[steg0-cpu-runners.md](steg0-cpu-runners.md) (mätningar av modellerna på CPU).

---

## 1. Problem

Repot heter `convert-on-save`, men `docmirror` är i dag ett batchjobb som körs nattligt
(systemd-timer eller Schemaläggaren). En fil som sparas på förmiddagen blir sökbar först
nästa dag. Två frågor:

1. **Bevakning:** hur får vi en ändring i källträdet att ge en uppdaterad `.md` inom
   minuter, utan att tappa robustheten i det inkrementella passet (journal, avstämning,
   `--prune`, kontrollpunkter, SIGTERM)?
2. **Tomgång:** i ett långlivat läge står `granite-vlm` och `svg-worker` (GPU-minne, och
   på CPU 7–14 GiB RAM) och `docling` (cirka 0,7 GiB RAM) igång dygnet runt fast de
   bara behövs när något faktiskt ska konverteras. Kan de sövas eller stoppas efter en
   tomgångstid och väckas när det behövs?

## 2. Sammanfattning

- **inotify fungerar inte för Windows-sökvägar i Docker Desktop.** En bind-montering av
  `D:\…` eller `C:\Users\…` blir 9p (`drvfs`) i WSL2-VM:en. Ändringar från Windows ger
  **inga** händelser i containern. Ändringar från en annan container syns bara i
  monteringens **rotkatalog**, aldrig i underkataloger. [mätt]
- **inotify fungerar fullt ut på Linux-filsystem i VM:en/värden** (namngiven volym,
  ext4, tmpfs), även för skrivningar från Windows via `\\wsl.localhost\docker-desktop\…`.
  [mätt]
- **Nätverksdiskar (SMB/NFS) ger inga inotify-händelser för andra klienters ändringar**
  ([inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html)). Linux-klienten
  `cifs` har ioctl:en `CIFS_IOC_NOTIFY` (SMB2 CHANGE_NOTIFY), men den är blockerande,
  kräver `unsafe`/ioctl från Rust och en cifs-montering på en Linux-värd. Inte värt det i
  PoC-skala. [källa]
- **Polling med det befintliga inkrementella passet är billigt där händelser saknas
  mest:** 20 000 oförändrade filer tar **0,9–1,2 s** per pass på en namngiven volym, men
  **47–79 s** genom en Windows-bind-montering (9p). [mätt]
- **vLLM:s sömnläge finns i båda låsta versionerna** (v0.33.0 och v0.35.0):
  `--enable-sleep-mode` + `VLLM_SERVER_DEV_MODE=1` ger `POST /sleep?level=1`,
  `POST /wake_up` och `GET /is_sleeping`. Nivå 1 flyttar vikterna till CPU-RAM och
  släpper KV-cachen; väckning tar under en sekund enligt vLLM. **Bara CUDA/ROCm/XPU,
  inte CPU.** [källa]
- **`docling` behöver inte stoppas:** 0,8 GiB i vila, start till `/ready` på 2 s. [mätt]
- **Rekommendation:** `docmirror watch SRC DST`, en långlivad process som kör det
  befintliga inkrementella passet när en händelse eller ett polltidur säger till, med
  settle-tid, nattlig avstämning och spärr mot massborttagning. Modelltjänsterna styrs
  av docmirror själv (den känner sin kö): på GPU med vLLM:s sömnläge över HTTP, på CPU med
  start/stopp via en liten styrtjänst (`svcctl`) bakom en låst docker-socket-proxy.
  docmirror får aldrig Docker-socketen.

![Sekvens: från sparad fil till uppdaterad .md, med väckning och sövning](diagrams/bevakning.svg)

---

## 3. Ändringsdetektering

### 3.1 Test: inotify i Docker Desktop (WSL2) [mätt]

Uppställning: en alpine-container med `inotify-tools` körde
`inotifywait -m -r -e create,modify,close_write,moved_to,moved_from,delete,attrib`
mot fyra monteringar. Sedan skapades, ändrades, döptes om och togs bort filer i roten och i
en underkatalog, dels från Windows (PowerShell `Set-Content`, `Add-Content`,
`Rename-Item`, `Remove-Item`), dels från en annan container med samma montering.

| Montering i containern | Filsystem i containern | Ändring från Windows | Ändring från annan container, rotkatalog | Ändring från annan container, underkatalog |
|---|---|---|---|---|
| `D:/…:/w` (ReFS-disk) | `9p` (`aname=drvfs;path=D:\`, `cache=0x5`) | **inga händelser** | CREATE, MODIFY, CLOSE_WRITE, MOVED_FROM/TO, DELETE | **inga händelser** (inte heller från samma container) |
| `C:/Users/…:/w` (NTFS) | `9p` (`drvfs`) | **inga händelser** | som ovan | **inga händelser** |
| namngiven volym `wt-vol:/w` | `ext4` (`/dev/sdd`) | alla händelser, även i underkatalog (skrivet via `\\wsl.localhost\docker-desktop\mnt\docker-desktop-disk\data\docker\volumes\wt-vol\_data`) | alla | alla |
| VM-sökväg `/var/tmp/wt-vm:/w` | `tmpfs` | (ej provat) | alla | alla |

Slutsatser:

- På Windows-värden kan docmirror inte bevaka `SRC` med inotify. Underkatalogsfelet
  betyder att inte ens en "skrivar-container" hjälper. Det enda som fungerar är polling
  (`stat` fungerar som vanligt över 9p, se 3.3).
- Läggs `SRC` på en Linux-värd med lokalt filsystem (ext4, xfs, btrfs) fungerar
  inotify, men bara för ändringar som görs **på den maskinen**.
- Windows-skrivningar till en namngiven volym syns, men det är inte ett realistiskt
  driftfall (användarna sparar på filservern, inte i Docker-volymen).

### 3.2 Nätverksdiskar: SMB och NFS [källa]

- **inotify(7)**, "Limitations and caveats": *"Inotify reports only events that a
  user-space program triggers through the filesystem API. As a result, it does not catch
  remote events that occur on network filesystems. (Applications must fall back to
  polling the filesystem to catch such events.)"* Samma sak gäller fanotify, som dessutom
  kräver `CAP_SYS_ADMIN` och därmed inte passar vår icke-root-container.
- **Linux-klienten `cifs`** har sedan 2020 (Steve French, "Add SMB3 Change Notify")
  ioctl:en `CIFS_IOC_NOTIFY` (`_IOW(0xCF, 9, struct smb3_notify)`, filter + `watch_tree`).
  Den blockerar tills servern rapporterar en ändring i katalogen eller, med
  `watch_tree`, i hela trädet. Den senare varianten `CIFS_IOC_NOTIFY_INFO` returnerar
  också vilka filer som ändrats. Ett `smbinfo notify`-kommando föreslogs för cifs-utils i
  januari 2026. Detta kopplas **inte** till inotify: ett program måste själv anropa
  ioctl:en på en öppen katalog.
- **Användbart från vår container?** I princip ja på en Linux-värd med cifs-montering
  som bind-monteras in (ioctl:en går till filsystemet). I praktiken nej för PoC:n:
  - det kräver `ioctl` från Rust, alltså `unsafe` eller ett nytt beroende (`nix`,
    `rustix`), och arbetsytan har `unsafe_code = "forbid"`;
  - det fungerar inte genom Docker Desktop (9p), inte med NFS och inte med SMB-monteringar
    på Windows;
  - semantiken (en blockerande begäran per katalog, servern kan slå ihop och tappa
    händelser när bufferten fylls) kräver ändå en avstämning med polling.
- **Slutsats:** för en filserver är polling plus nattlig avstämning rätt. Det stämmer med
  omvärldsanalysens rad "Triggers" (inotify på maskinen som äger filsystemet, nattlig
  avstämning för resten).

### 3.3 Kostnad för polling [mätt + uppskattat]

Ett syntetiskt träd med 20 000 små filer (200 kataloger × 100 filer) skapades på en
namngiven volym och på `D:` (bind-montering). Två mätningar:

1. ren `stat`-crawl: `find /t -type f -printf "%s %T@ %p\n"`, tre körningar;
2. `docmirror:release convert` (oförändrat träd, snabba vägen storlek + mtime) mot ett
   färdigt `DST` på en namngiven volym, med `elapsed_secs` ur sammanfattningen. Filerna
   har en okänd ändelse (`unsupported`), så ingen Docling behövs.

| Källa | `find` (stat) | `docmirror convert`, inget ändrat | Per fil |
|---|---|---|---|
| Namngiven volym (ext4) | 51–114 ms | **0,89–0,93 s** (`--dry-run`), **1,13–1,16 s** (skarp) | ≈ 0,05 ms |
| `D:` via 9p (Docker Desktop) | 10,8–27,0 s | **47–79 s** (första passet med hashning av alla filer: 111 s) | ≈ 2,4–4 ms |

Det första fulla passet (20 000 `.md` med status `unsupported`) tog 235 s på volymen;
det mäter skrivning, inte polling. Variationen på 9p beror sannolikt på att en annan
agent körde CPU-tunga modeller samtidigt.

Uppskattning för **50 000 filer**:

- **Lokal disk på en Linux-värd:** cirka 3 s per pass. Polling var 1–5 minut är
  försumbart.
- **Docker Desktop med Windows-sökväg:** 2–3,5 min per pass. Pollintervallet bör vara
  minst 10–15 minuter, eller så körs `docmirror` på en Linux-värd.
- **SMB-montering (cifs) på en Linux-värd:** [overifierat]. Linux-klienten fyller i
  attributen (storlek, mtime) från katalogsvaren (SMB2 QUERY_DIRECTORY), så ett `stat`
  direkt efter `readdir` kostar normalt ingen egen rundresa inom `actimeo` (standard
  1 s). Kostnaden domineras då av ett fåtal rundresor per katalog. Med 2 500 kataloger och
  1 ms RTT blir det några sekunder till några tiotal sekunder. **Mät på den riktiga
  filservern innan intervallet sätts** (`docmirror convert --dry-run` och
  `elapsed_secs`).
- docmirror är 2–4 gånger långsammare än `find` på 9p. Troliga orsaker är
  `fs::metadata` utöver `DirEntry::metadata` och markörkontrollen
  (`.docmirror-ignore`) per katalog. Det är en möjlig optimering, men inte nödvändig.

Inotify behöver en watch per **katalog** (`/proc/sys/fs/inotify/max_user_watches`,
som sedan Linux 5.11 skalar med RAM, upp till 1 048 576). Det räcker gott för tiotusentals
kataloger.

### 3.4 Rust-alternativ i den statiska musl-binären [källa]

| Alternativ | Version (crates.io 2026-12-11) | Licens | Beroenden (Linux) | musl / `FROM scratch` | Kommentar |
|---|---|---|---|---|---|
| `notify` | 9.0.0 (2026-11-21), 224 M nedladdningar | **CC0-1.0** | `inotify` 0.11 (ISC), `mio`, `libc`, `walkdir`, `notify-types` (MIT/Apache), `xxhash-rust` (BSL-1.0); valfritt `tokio`/`crossbeam`/`flume` | ja (ren libc-syscall, inget C-bibliotek) | De facto-standard (används av cargo-watch, rust-analyzer, watchexec). `RecommendedWatcher` = inotify på Linux. `PollWatcher` finns, men vår egen crawl är redan pollern. **CC0-1.0 står inte i `about.toml`:s `accepted`** och kräver ett licensbeslut. |
| `notify-debouncer-full` | 0.8.0 | (samma familj) | `notify`, `file-id` | ja | Slår ihop händelser, sätter ihop rename-par (cookie), håller fil-id. Vi behöver inte det, eftersom händelserna bara används som signal (se 3.5). |
| `inotify` direkt | 0.11.5 | ISC (redan godkänd) | `libc`, `bitflags`; feature `stream` med tokio | ja | Tunt och utan nya licenser. Vi måste själva lägga till watches för nya kataloger och hantera `IN_Q_OVERFLOW`. Cirka 150 rader. |
| `CIFS_IOC_NOTIFY` | – | – | `nix`/`rustix` + `unsafe` | ja | Se 3.2: avråds. |
| Egen polling (befintlig crawl) | – | – | inga nya | ja | Det som redan finns: `crawler::crawl` + snabba vägen storlek/mtime. |

**Rekommendation:** steg 1 utan nya crates (polling). Steg 2 med `inotify` direkt
(ISC, ingen licensändring), alternativt `notify` 9 efter ett beslut om CC0-1.0 i
`about.toml` och AGENTS.md. Debouncern behövs inte.

### 3.5 Hur `watch` återanvänder pipelinen

Två alternativ:

| | **A. Utlöst helt inkrementellt pass** | **B. Riktat pass på en sökvägslista** |
|---|---|---|
| Vad | Händelse eller tidur → `pipeline::run_until` som i dag (crawl, beslut, borttagning, konvertering) | Händelserna ger en mängd smutsiga sökvägar/kataloger; bara de statas och konverteras |
| Kostnad per pass | Hela crawlen (1 s / 20 000 filer lokalt, ~1 min på 9p) | Proportionell mot ändringarna |
| Korrekthet | Hela logiken återanvänds: kollisioner (`plan_targets` kräver hela listan), `Moved`, `--prune`, undantag, oläsbara kataloger, avstämning | Kollisioner, flytt och undantag måste specialhanteras; en missad händelse ger fel tills nattpasset |
| Kod | Liten: en loop runt `run_until` plus "settle" | Stor: ny väg genom `pipeline` |

**Välj A.** Där händelser finns (lokal Linux-disk) är det fulla passet billigt, och där
det fulla passet är dyrt (nätverksdisk, 9p) finns inga händelser. B ger alltså nästan
ingen vinst. Händelserna används bara för att **starta passet tidigare** än
polltiduret.

Två ändringar behövs i pipelinen:

1. **`min_age` (settle):** en fil vars mtime är nyare än `now - settle_secs`
   konverteras inte i detta pass. Den räknas som `deferred` i sammanfattningen, och
   loopen schemalägger ett nytt pass vid `mtime + settle_secs`. Det fångar Words
   `~$`-fil och temp + rename, Excels temporära filer med 8 hex-tecken utan ändelse,
   och stora kopieringar över SMB som växer under en längre tid. Befintliga
   `UNSTABLE_WINDOW` (2 s, tvingar hashning) finns kvar.
2. **Tjänstkontroll vid behov:** i dag körs `preflight()` för Docling, VLM och SVG i
   början av varje pass som har något att konvertera. I `watch` ska VLM- och SVG-kontrollen
   gå genom `ModelGate` (avsnitt 5) och bara när ett dokument faktiskt behöver tjänsten.

---

## 4. Tomgångsstopp av modelltjänster

### 4.1 vLLM:s sömnläge i v0.33.0 och v0.35.0 [källa]

Läst i källkoden i avbilderna `vllm/vllm-openai@sha256:d825baf9…` (v0.33.0, `svg-worker`)
och `vllm/vllm-openai-cpu:v0.35.0-x86_64` (samma Python-paket som GPU-avbilden v0.35.0),
samt i [vLLM-dokumentationen om sömnläge](https://docs.vllm.ai/en/latest/features/sleep_mode/).

| | v0.33.0 | v0.35.0 |
|---|---|---|
| Flagga | `--enable-sleep-mode` (`ModelConfig.enable_sleep_mode`) | samma |
| Miljö | `VLLM_SERVER_DEV_MODE=1`, annars registreras inte routrarna (`entrypoints/launchers/api_server/routers.py`) | samma |
| Endpoints (`entrypoints/serve/dev/sleep/api_router.py`) | `POST /sleep?level=0..2&mode=abort\|wait\|keep`, `POST /wake_up[?tags=weights\|kv_cache]`, `GET /is_sleeping`, `POST /release_kv_cache_memory` | samma, plus `reset_connector` |
| Plattform | `is_sleep_mode_available()`: CUDA, ROCm, XPU. **Inte CPU** ("Sleep mode is not supported on current platform") | samma |
| Allokator | sömnläge slår på `cumem`-allokatorn automatiskt | samma |
| CUDA-grafer | `sleep_mode_offload_cudagraph` (standard `false`: grafminnet ligger kvar på GPU:n) | samma |

Nivåerna:

- **Nivå 1:** vikterna flyttas till CPU-RAM (pinned), KV-cachen släpps. Värden behöver
  RAM för vikterna (Granite 500M cirka 1 GB i bf16; Unlimited-SVG flera GB). GPU:n
  behåller CUDA-kontexten och, om inget annat sägs, CUDA-graferna. Rätt nivå för oss,
  eftersom samma modell ska väckas igen.
- **Nivå 2:** vikterna kastas. Efter väckning måste de laddas om
  (`/collective_rpc reload_weights`); nivån är gjord för RL-viktuppdateringar. Undvik.
- **Nivå 0:** pausar bara schemaläggaren och frigör inget minne.
- **`mode`:** standard är `abort`, som **avbryter pågående anrop**. Vi ska skicka
  `mode=wait`.
- **Under sömn** svarar `GET /health` fortfarande 200 (bara `EngineDeadError` ger 503),
  så compose-hälsokontrollen påverkas inte. Ett anrop till en sovande motor köas tills
  den väcks, och docling skulle då vänta tills `DOCLING_RS_VLM_TIMEOUT` (600 s) går ut.
  **docmirror måste väcka innan den skickar VLM-arbete.**
- **Väckningstid:** vLLM-bloggen ([Zero-Reload Model Switching](https://vllm.ai/blog/sleep-mode))
  anger 0,1–0,8 s för nivå 1 på A4000, 58–203 gånger snabbare än en kallstart.
  Kallstarten är tiotals sekunder till minuter (laddning, `torch.compile`, fångst av
  CUDA-grafer); compose ger därför `start_period: 900s`. [overifierat på vår modell]
- **Förbehåll:** `VLLM_SERVER_DEV_MODE=1` exponerar också utvecklar- och RL-endpoints
  (`/collective_rpc`, viktuppdateringar) för alla på nätverket `backend`. Det är bara
  docling och docmirror, men docling är tredjepartskod. `granite-vlm` kör
  `--api-server-count 2`, `--model-impl transformers` och `--speculative-config` (MTP).
  v0.35.0 hanterar draft-modellens parametrar vid sömn uttryckligen, men kombinationen är
  inte provkörd. Allt detta måste verifieras på GPU.

### 4.2 Start och stopp på containernivå

| Alternativ | Hur | Socket | Passar oss? |
|---|---|---|---|
| **Sablier** v1.22.1 (AGPL-3.0, 3,2k stjärnor, aktivt) | Server med provider (Docker, Podman, systemd, Kubernetes m.fl.) som startar containrar med etiketterna `sablier.enable=true`/`sablier.group` och stoppar dem när en session har varit inaktiv. Anropas av ett plugin i en reverse proxy (Traefik, Caddy, Nginx, Envoy, Istio, APISIX), **eller direkt**: `GET /api/strategies/blocking?group=vlm&session_duration=10m&timeout=15m` blockerar tills gruppen är klar. Containrarna måste finnas (`docker compose create`); Sablier skapar eller tar aldrig bort något | Ja. Via proxy krävs `CONTAINERS=1`, `EVENTS=1`, `POST=1` ([Docker-providern](https://sablierapp.dev/providers/docker/)) | Fungerar och är underhållet, men sessionen räknas på anrop **till Sablier**, så docmirror måste ändå skicka hjärtslag medan den arbetar. `POST=1` + `CONTAINERS=1` släpper fram `containers/create`, vilket i praktiken ger root på värden |
| **Lazytainer** (MIT, 0,8k stjärnor) | Lyssnar på portar och startar/stoppar en grupp på trafiknivå (pakethantering) | Ja, full | Gjord för TCP-trafik från klienter; passar inte ett internt nätverk där docmirror ändå vet när den behöver tjänsten |
| `docker compose --scale svc=0/1` | Kommando på värden | Värden | Kräver en process på värden med Docker-rättigheter; ett skript eller en timer kan inte veta när kön är tom |
| systemd-socketaktivering (Linux-värd) | `systemd-socket-proxyd` + `.socket`-enhet startar tjänsten vid första anslutning, `StopWhenUnneeded`/`ExitIdleTimeSec` | Nej (systemd) | Fungerar för en enda port, men containrarna ligger på ett internt Docker-nätverk. Ger inte "vänta tills modellen är laddad" och fungerar inte på Windows |
| **Egen styrtjänst `svcctl`** (förslag) | Liten Rust-binär (`FROM scratch`, som `mock-openai`) med HTTP-API på `backend`: `POST /v1/services/{namn}/start`, `…/stop`, `GET …/{namn}`; vitlista från miljön; pratar med Docker genom en socket-proxy | Nej för docmirror; `svcctl` når bara proxyn | **Rekommenderas för CPU-profilen**: minsta möjliga rättighet, inga nya tredjepartstjänster utöver proxyn |

**Socketen och proxyn** [källa]: `/var/run/docker.sock` är root-ekvivalent (Tecnativas
README: *"Giving access to your Docker socket could mean giving root access to your
host"*). [Tecnativa docker-socket-proxy](https://github.com/Tecnativa/docker-socket-proxy)
(Apache-2.0, v0.6.0) är HAProxy med regler per API-del. Regelordningen i
`haproxy.cfg.template`:

1. `http-request deny unless METH_GET || POST`, alltså krävs `POST=1` för start/stopp;
2. `allow` för `containers/{id}/start` om `ALLOW_START`, `…/stop` om `ALLOW_STOP`;
3. `allow` för hela `/containers` om `CONTAINERS`, och så vidare;
4. allt annat nekas.

Med `POST=1 ALLOW_START=1 ALLOW_STOP=1` och **utan** `CONTAINERS` når klienten bara
`POST /containers/{namn}/start|stop`, plus `_ping`/`version`/`events` (som är på som
standard; stäng av `EVENTS` om den inte behövs). Den kan inte skapa, köra `exec`,
inspektera eller lista. Compose-namnen är förutsägbara (`docmirror-svg-worker-1`), och
`svcctl` mäter beredskap med tjänstens egen `GET /health` i stället för `inspect`.
Kvarvarande risk: proxyn kan starta och stoppa **vilken** container som helst på värden.
Därför vitlistan i `svcctl` och ett eget internt nätverk (`ctl`) där bara `svcctl` och
proxyn finns.

### 4.3 docling i vila [mätt]

En ny `docling-rs-serve:2.100.1` (`--warmup`, Tesseract `swe`):

| Läge | Minne (`docker stats`) | CPU |
|---|---|---|
| Klar (`/ready` 200), **2 s** efter start | 837 MiB | 0 % |
| Efter `skannat-avtal.pdf` (7,5 s) och `Projektöversikt.pptx` (3,0 s) | 667 MiB (anon 673 MB), topp 1,29 GB | 0 % |
| Den långkörande `docmirror-docling-1` efter 1 h (itester) | 36 MiB RSS + 685 MB utswappat, topp 1,85 GB | 0 % |

**Slutsats:** docling ska inte stoppas i normalfallet. Den kostar under 1 GiB och
ingen CPU i vila, och den startar på 2 s, så den kan stoppas med `svcctl` om RAM är
knappt. Den sista raden visar att Linux ändå swappar ut den under minnestryck.

### 4.4 CPU-varianten [källa + steg0-cpu-runners]

Enligt [steg0-cpu-runners.md](steg0-cpu-runners.md) kostar `vllm-openai-cpu:v0.35.0` med
Granite 500M 6,7 GiB RAM i vila (start 81 s, första anropet cirka 100 s), och
Unlimited-SVG på CPU upp till 14,3 GiB (start 64 s). vLLM:s sömnläge finns inte på CPU
(4.1). Där är alltså **stopp av containern** det enda sättet att frigöra minnet, och
kallstarten (1–3 min) måste byggas in i väntetiden.

Andra servrar, om CPU-utredningen landar där:

- **Ollama:** `keep_alive` per anrop eller `OLLAMA_KEEP_ALIVE` (standard 5 min) laddar ur
  modellen efter tomgång, och nästa anrop laddar den igen. Ingen containerstyrning behövs.
- **llama.cpp `llama-server`:** `--sleep-idle-seconds N` (PR #18228) laddar ur modellen
  efter N sekunder utan uppgifter. HTTP-lyssnaren lever kvar, och `GET /health`,
  `/props` och `/models` återställer inte tidtagningen. I routerläget finns
  `POST /models/unload`. Kända problem: barnprocesser kan ligga kvar med cirka 600 MiB VRAM.
- **Tunn transformers-server** (bilaga A i steg0-cpu-runners, 0,8 GiB): enklast att ge
  en egen tomgångstimer (släpp modellen, `gc`, ladda om vid nästa anrop), eller att
  stoppa med `svcctl`.

---

## 5. Rekommenderad design

### 5.1 Komponenter

```
docmirror watch ── fs-händelser (inotify, om lokalt fs) ─┐
   │               polltidur (poll_interval_secs) ───────┼─► Scheduler ─► pipeline::run_until (som i dag)
   │               nattlig avstämning (full_reconcile_at)┘         │ min_age = settle_secs
   │                                                               ▼
   │                                               ModelGate per tjänst (vlm, svg, [docling])
   │                                                 ├─ backend "vllm-sleep": POST /wake_up, /sleep, GET /is_sleeping
   │                                                 ├─ backend "svcctl":     POST svcctl/v1/services/{svc}/start|stop
   │                                                 └─ backend "none":       som i dag
   └─ hjärtslag /state/watch.json (healthcheck), SIGTERM → kontrollpunkt (finns)
svcctl (ny, FROM scratch) ── nätverk ctl ──► docker-socket-proxy (POST=1, ALLOW_START=1, ALLOW_STOP=1) ──► docker.sock:ro
```

- **Scheduler** (ny modul `watch`): tillståndsmaskin `Idle → Pending(deadline) →
  Running → Idle`. En händelse eller ett tidur sätter `Pending` med en deadline enligt
  `debounce_secs`; nya händelser under `Pending` flyttar inte fram deadline mer än
  `max_batch_wait_secs`. Under `Running` noteras nya händelser och ger ett nytt pass
  efteråt. `deferred > 0` (filer under settle) ger ett nytt pass vid den tidigaste
  `mtime + settle_secs`.
- **Händelsekälla** (steg 2): `auto` väljer inotify om filsystemet under `SRC` är lokalt.
  Filsystemstypen läses ur `/proc/self/mountinfo`, ren std utan `unsafe`: `ext4`, `xfs`,
  `btrfs`, `tmpfs`, `overlay` ger inotify; `9p`, `cifs`, `smb3`, `nfs*` och `fuse*` ger
  polling. Händelser på temp-mönster, dolda filer och `exclude` filtreras redan i källan
  med `crawler::Filters`. `IN_Q_OVERFLOW` eller en ny katalog ger ett pass (katalogen får
  en watch). Polling körs **alltid** som reserv.
- **Spärr mot massborttagning:** i `watch` är `prune = true` standard, men om passet
  skulle ta bort mer än `max_prune_fraction` (t.ex. 0,2) av dokumenten, eller om `SRC`
  är tom, görs ingen borttagning. Passet loggar ett fel och väntar på nattpasset eller en
  människa. Det skyddar mot en avmonterad eller tillfälligt tom nätverksdisk.
- **ModelGate** (ny modul `clients::gate`): `ensure_ready(svc).await` (väcker eller
  startar, väntar på `GET /is_sleeping == false` respektive `GET /health` + modellkontroll,
  högst `wake_timeout_secs`), en räknare för pågående anrop och en tomgångstimer per tjänst
  (`idle_secs` efter sista anropet och tom kö → `/sleep?level=1&mode=wait` eller
  `svcctl stop`). Den anropas
  - i `process()` innan ett dokument skickas med `pipeline=vlm` (route `Vlm` eller
    efter `refine_route`), eftersom docling anropar `granite-vlm` direkt;
  - i `SvgProcessor` före första SVG-anropet;
  - i stället för dagens `preflight()` av VLM och SVG i början av passet.

  Går väckningen inte inom tidsgränsen blir dokumentet `needs_retry` (inte `failed` och
  inte `vector_failed`), så att nästa pass tar det.
- **Vem äger logiken:** docmirror. Den är den enda som vet om kön innehåller skannade
  sidor eller diagram. vLLM-sömnen kräver bara HTTP på `backend`; containerstopp går via
  `svcctl`. docmirror får aldrig Docker-socketen.
- **Batch-`convert` använder samma ModelGate.** Med `--sleep-after` söver den
  modellerna när körningen är klar, så den nattliga varianten också vinner på det.

### 5.2 Konfiguration (förslag, `config.toml`)

```toml
[watch]
mode = "auto"                 # auto | inotify | poll
poll_interval_secs = 300      # polltidur; på 9p/SMB: mät passtiden och sätt ≥ 10 × den
debounce_secs = 5             # samla händelser innan passet startar
max_batch_wait_secs = 120     # längsta väntan från första händelse till pass
settle_secs = 30              # fil yngre än så konverteras inte ännu (min_age)
full_reconcile_at = "02:30"   # daglig full avstämning (lokal tid i containern, TZ)
prune = true                  # borttagna källor tas bort i watch-läge
max_prune_fraction = 0.2      # spärr mot massborttagning (andel av doc-poster)
heartbeat_file = "/state/watch.json"

[vlm.gate]                    # samma block för [svg.gate] och [docling.gate]
backend = "none"              # none | vllm-sleep | svcctl
idle_secs = 600               # tomgång innan sömn/stopp
wake_timeout_secs = 900       # kallstart med svcctl; vllm-sleep räcker med 60
sleep_level = 1               # bara vllm-sleep; nivå 2 kräver omladdning av vikter
svcctl_url = "http://svcctl:8080"
service = "granite-vlm"       # namn i svcctl:s vitlista
```

### 5.3 CLI

```sh
docmirror watch /src /dst [--poll-interval 300] [--settle 30] [--mode auto|inotify|poll] [--no-prune]
docmirror convert /src /dst [--sleep-after]          # batch: söv modellerna efteråt
docmirror healthcheck --watch                        # kod 1 om hjärtslaget är äldre än 3 × poll_interval
```

Slutkoder för `watch`: 0 efter SIGTERM/SIGINT med kontrollpunkt (pågående pass avbryts som
i dag inom `shutdown_grace_secs`), 1 vid fatalt fel (`DST` eller journal oanvändbar).
Filer som misslyckas ger inte slutkod 2; de syns i `watch.json` och i körloggen.

### 5.4 Ändringar i compose (förslag)

```yaml
  # Långlivad bevakning (profilen gpu); motsvarande docmirror-watch-cpu för cpu.
  docmirror-watch:
    <<: *docmirror
    profiles: [gpu]
    command: ["watch", "/src", "/dst"]
    restart: unless-stopped
    environment:
      <<: *docmirror-env
      DOCMIRROR_VLM_MODEL: ${GRANITE_MODEL:-500m}
    healthcheck:
      test: ["CMD", "/docmirror", "healthcheck", "--watch"]
      interval: 60s
    depends_on:
      docling: { condition: service_healthy }
      # inte granite-vlm/svg-worker: de väcks av ModelGate

  granite-vlm:
    environment:
      VLLM_SERVER_DEV_MODE: "1"          # registrerar /sleep, /wake_up, /is_sleeping
    # i startskriptet: exec vllm serve … --enable-sleep-mode
  svg-worker:
    environment:
      VLLM_SERVER_DEV_MODE: "1"          # och --enable-sleep-mode i docker/svg-worker/serve.sh

  # Profilen idle-stop (CPU-modeller eller när GPU-minnet ska lämnas helt fritt):
  svcctl:
    build: { context: ., dockerfile: docker/docmirror.Dockerfile, target: svcctl }
    profiles: [idle-stop]
    read_only: true
    environment:
      SVCCTL_ALLOW: "granite-vlm=docmirror-granite-vlm-1,svg-worker=docmirror-svg-worker-1"
      SVCCTL_HEALTH: "granite-vlm=http://granite-vlm:8000/health,svg-worker=http://svg-worker:8000/health"
      DOCKER_HOST: tcp://socket-proxy:2375
    networks: [backend, ctl]
  socket-proxy:
    image: tecnativa/docker-socket-proxy:v0.6.0@sha256:<lås>
    profiles: [idle-stop]
    environment: { POST: "1", ALLOW_START: "1", ALLOW_STOP: "1", EVENTS: "0" }
    volumes: ["/var/run/docker.sock:/var/run/docker.sock:ro"]
    networks: [ctl]

networks:
  ctl: { internal: true }
```

Med `svcctl` måste de styrda containrarna finnas innan första start
(`docker compose --profile gpu create granite-vlm svg-worker`). Lägg inte
`restart: unless-stopped` på dem, eftersom Docker då startar om dem efter en omstart av
daemonen.

### 5.5 Från "fil sparad" till ".md uppdaterad"

Se [diagrams/bevakning.svg](diagrams/bevakning.svg).

1. Användaren sparar `rapport.pdf`. Word skriver en temp-fil och döper om den; `~$`- och
   `*.tmp`-filer filtreras bort.
2. Ändringen märks: med inotify (lokal disk) inom `debounce_secs`, annars vid nästa
   polltidur (≤ `poll_interval_secs`).
3. Passet startar. En fil med mtime yngre än `settle_secs` skjuts upp (`deferred`) och
   får ett nytt pass vid `mtime + settle_secs`. Oförändrade filer går den snabba vägen.
4. `rapport.pdf` har ändrats och skickas till docling (`native`). Texten är för tunn, så
   `refine_route` ger VLM-vägen.
5. `ModelGate(vlm).ensure_ready()`: granite-vlm sover → `POST /wake_up` →
   `GET /is_sleeping` = false (under en sekund enligt vLLM). Med `svcctl`: start, sedan
   `/health` och modellkontroll (1–15 min).
6. docling (`pipeline=vlm`) skickar varje sida till granite-vlm och svarar med
   DoclingDocument.
7. Bildflödet hittar ett diagram: `ModelGate(svg).ensure_ready()` och sedan
   `chat.completions`. SVG:n valideras, annars sparas originalrastret.
8. `.md` skrivs atomiskt, sedan journal och `_index.jsonl` vid kontrollpunkt (som i dag).
   `watch.json` uppdateras.
9. Efter `idle_secs` utan VLM-arbete söver docmirror granite-vlm
   (`POST /sleep?level=1&mode=wait`). Samma sak gäller svg-worker, eller `svcctl stop`
   på CPU.
10. Kl. 02:30 körs ett fullt pass med prune (spärren aktiv). Det fångar det som
    händelserna missat.

Latens från sparad fil till sökbar `.md` för ett vanligt dokument: `settle_secs` (30 s) +
väntan på passet (lokalt: `debounce_secs`; nätverk: upp till `poll_interval_secs`) +
konvertering (sekunder) + väckning (under 1 s med sömn, minuter med kallstart).

---

## 6. Alternativ i jämförelse

### 6.1 Ändringsdetektering

| Alternativ | Lokal Linux-disk | SMB/NFS-filserver | Docker Desktop + Windows-sökväg | Ny kod/nya beroenden | Missade händelser |
|---|---|---|---|---|---|
| Nattligt batchjobb (i dag) | ja, latens ≤ 24 h | ja | ja | – | – |
| **Polling med inkrementellt pass** | ja (1 s / 20k filer) | ja ([overifierat] sekunder–minuter) | ja (≈ 1 min / 20k filer) | liten, inga crates | inga (fullt pass) |
| inotify (`inotify`/`notify`) | ja, sekunder | **nej** (bara lokala skrivningar) | **nej** (9p) | 150 rader eller `notify` (CC0) | kööverflöd, omstart → kräver polling som reserv |
| `CIFS_IOC_NOTIFY` | – | delvis (bara cifs på Linux-värd) | nej | `unsafe`/`nix`, per katalog | ja, bufferten kan fyllas |
| Agent på filservern (Windows `ReadDirectoryChangesW`, t.ex. via `notify` på Windows) | – | ja, om man äger servern | – | ny komponent på servern, utanför PoC | ja |

### 6.2 Tomgångsstopp

| Alternativ | GPU-profil | CPU-profil | Väckningstid | Socket | Säkerhet | Komplexitet |
|---|---|---|---|---|---|---|
| Ingenting (i dag) | GPU-minnet låst 24/7 | 7–14 GiB RAM 24/7 | 0 | – | bäst | – |
| **vLLM-sömn nivå 1, styrd av docmirror** | vikter → CPU-RAM, KV fri | **finns inte** | < 1 s (källa) | nej | dev-endpoints på `backend` | liten |
| **`svcctl` + socket-proxy (start/stopp)** | allt frigörs | allt frigörs | kallstart: 1–15 min | via låst proxy | start/stopp av namngivna containrar | medel (ny liten crate) |
| Sablier (Docker-provider), anropad direkt | allt frigörs | allt frigörs | kallstart | proxy med `CONTAINERS`+`POST` ≈ root | sämre | medel (ny tjänst, AGPL, hjärtslag) |
| Lazytainer / proxy-plugin | allt frigörs | allt frigörs | kallstart | full | sämst | passar inte internt nätverk |
| systemd-socketaktivering | – | – | kallstart | nej | god | bara Linux-värd, en port per tjänst |
| Modellserverns egen tomgång (Ollama `keep_alive`, llama.cpp `--sleep-idle-seconds`) | – | om CPU-motorn byts | omladdning (sekunder–minut) | nej | god | ingen i docmirror |

**Rekommendation:** vLLM-sömn nivå 1 i profilen `gpu`, `svcctl` i profilen `idle-stop`
(CPU-modellerna, eller GPU när minnet ska vara helt fritt), och docling alltid igång.

---

## 7. Risker

| Risk | Konsekvens | Motåtgärd |
|---|---|---|
| Sömnläget overifierat med vår vLLM-konfiguration (`--api-server-count 2`, `--model-impl transformers`, MTP, patchad DeepSeek-OCR-processor i svg-worker) | wake/sleep fungerar inte eller läcker GPU-minne | GPU-test i release-check (`gpu_live_sleep`), reserv `backend = "none"` |
| `VLLM_SERVER_DEV_MODE=1` öppnar utvecklar-/RL-endpoints | en komprometterad docling kan ändra vikter | internt nät (finns), dokumenterat beslut; alternativt `svcctl` |
| `/sleep` med standardläget `abort` avbryter pågående | trasiga sidor | alltid `mode=wait`, och söv bara när ModelGates räknare är 0 |
| Ett anrop till en sovande motor hänger till docling-timeouten (600 s) | långsam fil, `failed` | ModelGate väcker alltid före VLM-arbete; docmirror är enda klienten |
| Tom/avmonterad SRC i watch-läge med prune | hela `DST` tas bort | `max_prune_fraction`, tom-SRC-spärr, oläsbara kataloger skyddas redan |
| Kallstart med `svcctl` (CPU: 1–3 min, GPU: upp till 15 min) | lång latens för första skannade sidan | `idle_secs` längre än typiska pauser; native-filer går före i kön |
| Socket-proxyn kan starta/stoppa alla containrar på värden | störning av andra tjänster | vitlista i `svcctl`, eget internt nät `ctl`, inga andra klienter |
| Polling på stora nätverksträd | pass längre än intervallet, last på filservern | mät `elapsed_secs`; passen körs aldrig parallellt; intervallet anpassas automatiskt till minst 3 × senaste passtid |
| Licens: `notify` är CC0-1.0 | `about.toml`-kontrollen fallerar | använd `inotify` (ISC) eller fatta beslut |
| Långlivad process: minnesläckor, loggfiler per pass | växande `/state/logs` | en körlogg per dygn i `watch`, rotation |

## 8. Arbetspaket WP11 (förslag)

| Steg | Innehåll | Klart när | Uppskattning |
|---|---|---|---|
| **11.1 Polling-watch** | `cli watch`, modul `watch` (Scheduler, polltidur, nattlig avstämning, hjärtslag, `healthcheck --watch`), `min_age`/`deferred` i `pipeline`, spärr mot massborttagning, compose-tjänsterna `docmirror-watch` och `-cpu`, dokumentation | Enhetstester för tillståndsmaskin, settle och spärr; e2e i `cpu`: `touch` ny fil → `.md` inom `poll + settle`; SIGTERM mellan och under pass ger 130/0 och kontrollpunkt | 3–4 dagar |
| **11.2 ModelGate + vLLM-sömn** | `clients::gate` (backend `none`, `vllm-sleep`), lat tjänstkontroll i stället för `preflight` av VLM/SVG, `needs_retry` vid väckningstimeout, `--sleep-after` för `convert`; `mock-openai` får `/sleep`, `/wake_up`, `/is_sleeping` (och fördröjd väckning); compose: `VLLM_SERVER_DEV_MODE=1`, `--enable-sleep-mode` | Mocktester: väck före VLM, söv efter `idle_secs`, aldrig sömn med pågående anrop; `gpu_live_sleep` (`#[ignore]`) finns | 3 dagar + GPU-verifiering |
| **11.3 inotify-källa** | `/proc/self/mountinfo` → `auto`, `inotify` (ISC) med tokio, watch per katalog, `IN_Q_OVERFLOW` → pass, filter, debounce | Test på namngiven volym: ändring → pass inom `debounce_secs`; på 9p väljs polling automatiskt | 2–3 dagar |
| **11.4 svcctl + socket-proxy** | ny crate `svcctl` (`FROM scratch`, steget `svcctl` i Dockerfile), vitlista, `/health`-väntan, profilen `idle-stop`, gate-backend `svcctl` | Integrationstest med proxyn: start/stopp av `mock-svg`, nekad start av icke-vitlistad container, nekad `containers/create` | 3–4 dagar |
| **11.5 Drift och dokumentation** | README (drift: bevakning i stället för/utöver timer), arkitektur.md, AGENTS.md (moduler, beslut: inotify-crate, dev-mode), release-check-steg för `watch` i `mock` | release-check grön | 1–2 dagar |

> **Uppdatering 2026-12-12:** 11.2 är implementerat ([beslut 0120](beslut/0120-modellgrind-vllm-somn.md); `preflight` är kvar och tillståndet cachas inte), 11.4 är struken ([beslut 0119](beslut/0119-ingen-svcctl.md)) och den nattliga timern är borttagen helt ([beslut 0118](beslut/0118-ingen-nattlig-timer.md)).

Totalt cirka **12–16 dagar**. 11.1 ger störst nytta ensamt (minuter i stället för ett
dygn) och kräver inga nya beroenden. 11.2 är billigt och viktigt i GPU-profilen. 11.3 och
11.4 behövs bara för lokal Linux-disk respektive CPU-modeller.

**Beslut som behövs före start:** (1) är målmiljön en Linux-värd med SMB-montering eller
Docker Desktop på Windows (styr pollintervallet och om 11.3 behövs); (2) `inotify`
(ISC) eller `notify` (CC0-1.0); (3) godtas `VLLM_SERVER_DEV_MODE=1` på det interna nätet;
(4) ska `watch` ersätta den nattliga timern eller köras vid sidan av den (rekommendation:
ersätta, med `full_reconcile_at` i stället för timern).

## 9. Källor

- inotify(7): <https://man7.org/linux/man-pages/man7/inotify.7.html> ("Limitations and caveats", `max_user_watches`); fanotify(7): <https://man7.org/linux/man-pages/man7/fanotify.7.html>
- cifs `CIFS_IOC_NOTIFY`: "[CIFS][PATCH] Add SMB3 Change Notify" <https://lore.kernel.org/all/5E413F22.3070101@tlinx.org/t/>, "smb3: improve SMB3 change notification support" (`CIFS_IOC_NOTIFY_INFO`) <https://chromium.googlesource.com/chromiumos/third_party/kernel-next/+/e3e9463414f610e91528f2b920b8cb655f4bae33>, `fs/smb/client/cifs_ioctl.h`; `smbinfo notify` <https://lists.samba.org/archive/samba-technical/2026-January/140467.html>
- crates.io-API för `notify` 9.0.0, `notify-debouncer-full` 0.8.0, `inotify` 0.11.5 (version, licens, beroenden), 2026-12-11
- vLLM-källkod i `vllm/vllm-openai@sha256:d825baf9…` (0.33.0) och `vllm/vllm-openai-cpu:v0.35.0-x86_64@sha256:5af55dea…` (0.35.0): `entrypoints/serve/dev/sleep/api_router.py`, `entrypoints/launchers/api_server/routers.py`, `config/model.py`, `platforms/interface.py`, `v1/worker/gpu_worker.py`, `v1/engine/core.py`, `entrypoints/serve/instrumentator/health.py`
- vLLM, sömnläge: <https://docs.vllm.ai/en/latest/features/sleep_mode/>; blogg: <https://vllm.ai/blog/sleep-mode>
- Sablier: <https://sablierapp.dev/>, <https://sablierapp.dev/concepts/how-sablier-works/>, <https://sablierapp.dev/providers/docker/>, <https://github.com/sablierapp/sablier> (AGPL-3.0, v1.22.1, `examples/docker/README.md`: `/api/strategies/blocking?group=…&session_duration=…`)
- Tecnativa docker-socket-proxy: <https://github.com/Tecnativa/docker-socket-proxy> (README, `system_files/usr/local/etc/haproxy/haproxy.cfg.template`)
- Lazytainer: <https://github.com/vmorganp/Lazytainer>
- llama.cpp `--sleep-idle-seconds`: <https://github.com/ggml-org/llama.cpp/pull/18228>, ärenden #19318, #19379; Ollama `keep_alive`: <https://github.com/ollama/ollama/blob/main/docs/faq.md>
- Egna mätningar: avsnitt 3.1, 3.3, 4.3 (testcontainrar, volymer och avbild borttagna efteråt)
