# Drift: bevakning och engångskörning

Syfte: hur `docmirror watch` speglar ändringar löpande, när `convert` används, och vad som gäller för state, signaler och fel. Kommandona nedan gäller repots `compose.yaml`. I den fristående [`deploy/compose.yaml`](../../deploy/compose.yaml) heter tjänsten bara `docmirror` (se [deploy/README.md](../../deploy/README.md)). Konfigurationsnycklarna: [konfiguration.md](konfiguration.md), avsnittet `[watch]`. Beslut: [0117](../beslut/0117-watch-drift.md), [0118](../beslut/0118-ingen-nattlig-timer.md), [0120](../beslut/0120-modellgrind-vllm-somn.md).

## Bevakning (`docmirror watch`)

Standard är en långlivad tjänst som speglar ändringar löpande (WP11). Den kör samma inkrementella pass som `convert`: ett vid start, sedan efter varje filhändelse eller polltidur, och en full avstämning (SHA-256 av alla filer) varje natt.

```sh
docker compose --profile cpu up -d docmirror-watch-cpu        # gpu: docmirror-watch,
                                                              # cpu-vlm: docmirror-watch-cpu-vlm,
                                                              # mock: docmirror-watch-mock
docker compose --profile cpu logs -f docmirror-watch-cpu      # en rad "watch pass finished" per pass
docker compose --profile cpu exec docmirror-watch-cpu /docmirror healthcheck --watch
docker compose --profile cpu stop docmirror-watch-cpu         # SIGTERM: kontrollpunkt, kod 0
```

Tjänsterna har `restart: unless-stopped`, `init: true` och `stop_grace_period: 90s`, och startar alltså om efter en omstart av Docker. Med `docker compose run` går samma sak: `docker compose --profile cpu run --rm docmirror-cpu watch /src /dst [--poll-interval 60] [--settle 10] [--events auto|on|off] [--no-prune]`.

- **Hur ändringar märks.** Polling fungerar överallt. Ett pass över 20 000 oförändrade filer tar cirka 1 s på en lokal Linux-disk eller en namngiven volym, men cirka 1 minut genom en Windows-bind-montering i Docker Desktop. Där bör `watch.poll_interval_secs` vara minst 10 gånger passtiden. Filhändelser (inotify) används automatiskt (`watch.events = "auto"`) när `SRC` ligger på ett lokalt Linux-filsystem (ext4, xfs, btrfs, tmpfs, en namngiven volym). Då startar ett pass cirka 2 s efter ändringen. **Windows-sökvägar i Docker Desktop (9p), macOS (virtiofs), SMB/CIFS och NFS ger inga tillförlitliga händelser**, så där gäller bara polling (se [utredning-bevakning.md](../utredning-bevakning.md)).
- **Settle-tid.** En fil som ändrats de senaste `watch.settle_secs` (10 s) konverteras inte ännu. Den gamla `.md` ligger kvar, och ett nytt pass körs när filen har legat still. Det fångar Office-filer som sparas i flera steg och stora kopior som fortfarande växer.
- **Nattlig avstämning.** Varje natt kl. `watch.full_reconcile_at` (03:00) jämförs alla källfiler med SHA-256 i stället för storlek och mtime. Tiden är lokal enligt `TZ`. Avbilden saknar tidszonsdatabas, så compose sätter en POSIX-sträng (`WATCH_TZ`, standard `CET-1CEST,M3.5.0,M10.5.0/3`, svensk tid med sommartid). På en Linux-värd kan man i stället montera `/etc/localtime:ro`, eller `/usr/share/zoneinfo:ro` och sätta `TZ=Europe/Stockholm`. Med `full_reconcile_interval_secs` blir det ett fast intervall i stället.
- **Borttagning och spärr.** Försvunna källor tas bort (`watch.prune = true`). Om ett pass skulle ta bort mer än `max_delete_ratio` (20 %) av dokumenten (och fler än `max_delete_floor`, 10), eller om `SRC` är tomt medan indexet har dokument (avmonterad disk), tas inget bort. Passet loggar ett fel och utdata ligger kvar. Är borttagningen avsedd körs `docmirror convert /src /dst --prune` en gång för hand.
- **Status och hälsa.** `/state/watch-status.json` innehåller senaste passet (antal filer, konverterade, uppskjutna, borttagna, fel), nästa nattliga avstämning och ett hjärtslag var 30:e sekund. `docmirror healthcheck --watch` (compose-hälsokontrollen) ger kod 1 om filen saknas eller hjärtslaget är äldre än `stale_after_secs` (3 × pollintervallet, minst 300 s). Körloggen är en fil per dygn, `/state/logs/watch-<datum>.jsonl`.
- **Fel.** Saknas `SRC` eller svarar inte docling loggas passet som fel och görs om vid nästa utlösare. Fel i `DST`, index eller journal avslutar tjänsten (kod 1), och Docker startar om den.
- **Söva modelltjänsterna (GPU).** Med `MODEL_GATE=vllm-sleep` i `.env` startar `granite-vlm` och `svg-worker` med vLLM:s sömnläge. `watch` väcker dem innan ett skannat dokument eller diagram skickas och söver dem efter `idle_secs` (600 s) utan arbete; `convert --sleep-after` söver dem när körningen är klar. Standard är `none` (alltid vakna); sömnläget är ännu inte verifierat på GPU ([beslut 0120](../beslut/0120-modellgrind-vllm-somn.md)).

## Engångskörning med `convert`

Nattlig körning med en timer på värden (systemd, Schemaläggaren) stöds inte längre; `watch` gör det jobbet ([beslut 0118](../beslut/0118-ingen-nattlig-timer.md)). `docmirror convert` finns kvar för engångskörningar: första fyllningen av ett stort `DST`, en avsiktlig borttagning efter att spärren slagit till (`--prune`), `--force` efter ett verktygsbyte, och i release-kontrollen.

**Stoppa bevakningen först.** `convert` och `watch` mot samma `DST` och `state` får inte köras samtidigt; det finns inget lås ännu ([oppna-fragor.md](../oppna-fragor.md)).

```sh
docker compose --profile cpu stop docmirror-watch-cpu
docker compose --profile cpu run --rm docmirror-cpu convert /src /dst --prune
```

Flaggor: `--force` (skriv om alla `.md`), `--prune` (ta bort utdata för källor som försvunnit), `--dry-run`, `--workers N`. Slutkod 0 = allt gick, 2 = någon fil fick `failed` (försöks igen nästa körning), 1 = körningen avbröts.

Körloggar (`run-<tid>.jsonl`) och journal ligger i `state` (`/state`), aldrig i `DST`.

**En state-katalog per `DST`.** Journalen i `state` hör till ett bestämt `DST` (`dst_id` i `_index.jsonl`). Pekar samma state på ett annat `DST` avbryts körningen med ett fel; använd en egen volym eller katalog per `DST`, eller `convert --discard-journal` om den gamla journalen ska kastas. `state_dir` får inte ligga i `SRC` eller `DST` (kontrolleras på kanoniska sökvägar).

**Signaler.** `docker compose stop` och Ctrl-C skickar SIGTERM/SIGINT (via `init: true`). docmirror startar då inga nya filer, låter pågående bli klara inom `shutdown_grace_secs` (60 s; compose väntar `stop_grace_period: 90s`), skriver kontrollpunkt och avslutar med slutkod 130. Efter SIGKILL eller strömavbrott återställer nästa körning läget från journalen och avstämningen.

Kataloger och filer i `SRC` som inte kan läsas listas som varning, och deras utdata behålls även med `--prune`. Kan en `.md` inte skrivas (t.ex. för långt namn) listas filen som misslyckad (slutkod 2) och försöks igen nästa körning.

## Kontroll

```sh
docker compose --profile cpu run --rm --no-deps docmirror-cpu check /dst   # invarianterna, kod 0 eller 1
```
