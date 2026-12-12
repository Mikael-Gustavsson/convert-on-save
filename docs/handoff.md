# Handoff 2026-12-12 (uppdaterad efter release 0.1.1)

Läget när den agentdrivna sessionen avslutades och arbetet gick över till manuell utveckling. Läs [AGENTS.md](../AGENTS.md) först; den här filen säger *var* projektet står, inte *hur* det fungerar.

## Läge

`docmirror` är implementerat enligt [specifikation.md](../specifikation.md) och [PRD](PRD.md) WP0–WP10 samt halva WP11. Allt bygger, testas och körs i containrar. `scripts/release-check.sh --allow-dirty` är grönt på utvecklingsmaskinen (Windows, Docker Desktop, ingen NVIDIA-GPU), och de valfria stegen `--cpu-models` och `--watch` har också gått igenom.

| Område | Status |
|---|---|
| Konvertering (native via docling-rs-serve, Tesseract `swe`) | Klar. 25 av 25 testfrågor träffar med rätt källa och läge ([rapport](../reports/eval-2026-12-10-cpu.md)) |
| VLM-väg med Granite Docling V2 | Klar. Verifierad med riktig 500M på CPU ([rapport](../reports/eval-2026-12-11-cpu-vlm.md)); på GPU bara mot mock |
| SVG med Unlimited-SVG | Klar. GPU-avbilden byggs och patchen verifieras; en riktig SVG är genererad på CPU; på GPU bara mot mock |
| Index, journal, inkrementellt, `--force`, `--prune` | Klart, med 15 rättningar från en oberoende granskning |
| `evaluate`, `check`, release-kontroll, release-agent | Klart |
| CPU- och fjärrkörning av modellerna (WP10) | Klart. Profilerna `cpu-vlm`, `cpu-svg`, `cpu-vlm-vllm`, `remote` |
| `docmirror watch` (WP11, steg 11.1 och 11.3) | Klart: polling, inotify där mounten stöder det, settle-tid, spärr mot massradering |
| Väcka och söva modelltjänster (WP11, steg 11.2) | Klart mot mock, **inte verifierat på GPU** (`gpu_live_sleep`, [beslut 0120](beslut/0120-modellgrind-vllm-somn.md)); 11.4 struken ([beslut 0119](beslut/0119-ingen-svcctl.md)) |
| Release v0.1.0 | Släppt 2026-12-12 (tagg på `136bed5`), bara källkod |
| Leverans (v0.1.1) | Repot publikt, avbilder på ghcr.io, fristående `deploy/compose.yaml`, snabbstart och demokorpus som release-filer, röktest i `release.yml` och steg k i release-kontrollen ([beslut 0121](beslut/0121-leverans-ghcr-och-fristaende-compose.md)) |

## Öppna ärenden

- [#12 WP11](https://github.com/Mikael-Gustavsson/convert-on-save/issues/12) och [#10 WP9](https://github.com/Mikael-Gustavsson/convert-on-save/issues/10) är stängda. 11.4 (`svcctl`) är struken ([beslut 0119](beslut/0119-ingen-svcctl.md)); på CPU räcker `MODEL_IDLE_UNLOAD_SECS`.
- Inga öppna arbetspaket. Nästa release: höj versionen i `[workspace.package]`, `Cargo.lock` och `deploy/compose.yaml`, för in ändringarna under `[Ej släppt]` i `CHANGELOG.md` och kör release-agenten (`.claude/agents/release.md`). Det som återstår är verifieringen på GPU (nedan); fel därifrån rapporteras som nya ärenden.

## Det som bara kan verifieras på en GPU-maskin

Allt står i [oppna-fragor.md](oppna-fragor.md). Kortast väg: `docker compose --profile fetch-models run --rm fetch-models`, sedan `scripts/release-check.sh --gpu --with-svg-worker`. Det viktigaste att få svar på:

- att `granite-vlm` (vLLM 0.35.0) och `svg-worker` (vLLM 0.33.0, patchad) startar offline och ryms tillsammans med preliminära `--gpu-memory-utilization` 0,30/0,55
- svensk kvalitet i Granite Docling V2 och Unlimited-SVG:s SVG-storlekar och tider på riktiga dokument
- om vLLM-sömnläget beter sig som utredningen förutsätter (`gpu_live_sleep`, 11.2)

## Utredningar som inte ledde till kod

- [utredning-s3-dst.md](utredning-s3-dst.md): S3 som `DST`. Rekommendation: behåll filsystem; ett separat `rclone sync`-steg om S3 behövs.
- [utredning-bevakning.md](utredning-bevakning.md): underlaget till WP11.

## Kända fallgropar

- **Två compose-filer:** `compose.yaml` (utveckling, alla profiler, bygger lokalt) och `deploy/compose.yaml` (användare, avbilder från ghcr.io). En ändring av `docling` eller CPU-modelltjänsterna görs i båda. Båda har projektnamnet `docmirror`, så `down -v` i den ena raderar volymen `docmirror_models` även för den andra.
- **`convert` och `watch` samtidigt mot samma `DST`** ger tillfälligt brott mot invarianterna (inget lås). Stoppa bevakningen först.
- **`docker compose … down -v` raderar delade volymer** (`docmirror_state` med journal och loggar, cargo-cachen). Det hände en gång under WP11. Ta bort enskilda volymer i stället.
- **Git Bash skriver om sökvägar** som `/dst` till Windows-sökvägar. Sätt `MSYS_NO_PATHCONV=1` för `docker run`/`compose run` med containersökvägar.
- **Windows-bind-mounts ger inga inotify-händelser** och är långsamma att polla (cirka 1 minut per 20 000 filer). Lägg `SRC` på en namngiven volym eller Linux-disk om `watch` ska reagera snabbt.
- **Push sker över HTTPS** med gh som credential helper (lokal git-konfiguration i repot), eftersom GitHubs SSH-värdnyckel inte är betrodd på maskinen.
- **Pre-commit-hooken** kör lint och test i container när annat än dokumentation ändras. Första körningen efter en tömd cargo-cache tar flera minuter.
- **Lokala resurser som finns kvar:** volymen `cpu-models` (7,3 GB, Granite 500M och Unlimited-SVG) och avbilderna `vllm/vllm-openai-cpu:v0.35.0-x86_64`, `granite-cpu-tf:local`, `unlimited-svg-cpu:local`, `unlimited-svg-vllm-cpu:local` från CPU-undersökningen. De kan tas bort om de inte behövs; repots egna CPU-avbilder byggs från `docker/granite-cpu.Dockerfile` och `docker/svg-cpu.Dockerfile`.

## Arbetssätt som använts

Varje arbetspaket var ett GitHub-ärende som genomfördes av en underagent, verifierades med tester i container, checkades in med `Closes #n` och pushades innan nästa paket. Beslut som togs under arbetet ligger i [docs/beslut/](beslut/README.md) (117 filer) och mätresultat i [resultat.md](resultat.md). Fortsätt gärna så: nya beslut som nya filer, inte i `AGENTS.md`.
