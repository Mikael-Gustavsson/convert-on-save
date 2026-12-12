# 0121 Leverans: avbilder på ghcr.io och en fristående compose-fil

- **Datum:** 2026-12-12
- **Status:** Gällande, delvis ersatt av [0123](0123-gpu-compose-for-anvandare.md) (GPU-stacken)
- **Källa:** Genomlysning av vägen från README via releasen till en körande stack (2026-12-12). Användaren beslutade att repot blir publikt och att avbilderna publiceras på ghcr.io under `ghcr.io/mikael-gustavsson/`.

## Bakgrund

Release 0.1.0 gick bara att köra med en klon av repot. Repot var privat, inga avbilder var publicerade, releasen hade inga filer, och `compose.yaml` bygger egna avbilder (`build:`), monterar `./config.toml` och blandar drift med utveckling och test. En ny användare kom alltså inte förbi första steget.

## Beslut

- **Repot är publikt.** Historiken genomsöktes innan efter hemligheter och `.env`; inga fanns.
- **Avbilder:** `ghcr.io/mikael-gustavsson/docmirror`, `…/docmirror-granite-cpu` och `…/docmirror-svg-cpu`, med taggarna `<version>`, `<major>.<minor>` och `latest`, bara `linux/amd64`. De publiceras av `.github/workflows/release.yml` när en GitHub-release publiceras. `svg-worker` (GPU, vLLM med patch, cirka 35 GB, inte verifierad på GPU) publiceras inte. GPU-stacken kräver fortfarande en klon.
- **Ingen arm64.** `docling-rs-serve:2.100.1` finns bara för amd64 (och s390x), och torch-hjulen i CPU-avbilderna är låsta till `+cpu`-varianterna för x86_64. Apple Silicon kör amd64 via Rosetta.
- **`deploy/compose.yaml` är användarens fil**, skild från repots `compose.yaml`. Den har inga `build:`, inga utvecklings- och testtjänster och ingen bind-montering av `config.toml` (standardkonfigurationen är inbakad i avbilden). Den har en tjänst `docmirror` (`watch`) och `docling`, och modellerna som tilläggsprofilerna `vlm` och `svg`, valda med `COMPOSE_PROFILES` och `DOCMIRROR_NO_VLM`/`DOCMIRROR_NO_SVG` i `.env`. `fetch-models` använder `granite-cpu`-avbilden (som har `huggingface_hub`) och hämtar bara modellerna i `FETCH_MODELS`. `/state` är en bind-montering (`STATE_PATH`) och användaren sätts med `DOCMIRROR_UID`/`DOCMIRROR_GID`, så att Linux-användare slipper `chown` till 65532.
- **Egna avbilder i `deploy/compose.yaml` refereras med tagg** (`${DOCMIRROR_IMAGE:-…:<version>}`), eftersom digesten inte finns förrän efter bygget. Arbetsflödet lägger till `@sha256:` i releasens kopia av `compose.yaml` och listar digesterna i release-anteckningarna. Tredjepartsavbilder låses som förut med tagg och digest i filen.
- **Releasens filer:** `compose.yaml` (med digest), `env.example`, `QUICKSTART.md` (= `deploy/README.md`) och `docmirror-demo.tar.gz` (testkorpusen som `demo/`, pax-format så att svenska filnamn packas upp rätt med `tar.exe` på Windows). Namnen saknar version, så att `releases/latest/download/<namn>` alltid fungerar.
- **Röktest före uppladdning:** arbetsflödet kör den fristående stacken med de publicerade avbilderna, så som snabbstarten beskriver, och laddar upp filerna bara om den fungerar. Till sist kontrolleras att avbilderna går att hämta anonymt. GitHub-paket kan bli privata vid första publiceringen; då ges en varning, och synligheten ändras för hand i paketinställningarna (det finns inget API för det).
- **Release-kontrollen får steg k** (`deploy`), som kör samma flöde lokalt med avbilden från steg c, i en tom katalog utan repot.
- **README är landningssidan** för användare: vad, kom igång från releasen, utdata och länkar. Detaljer om profiler, bevakning, utvärdering, utveckling och release ligger i `docs/`.

## Konsekvenser

- Versionen i `deploy/compose.yaml` måste höjas med `[workspace.package]`. Både release-kontrollen (steg k) och arbetsflödet stoppar annars.
- Två compose-filer att hålla i takt: en ändring av `docling` eller modelltjänsterna i `compose.yaml` ska också göras i `deploy/compose.yaml`.
- Projektnamnet i `deploy/compose.yaml` är `docmirror`, samma som i repots `compose.yaml`. Den som kör båda i samma Docker delar volymen `docmirror_models`; `down -v` i den ena raderar den.
- `convert` och `watch` mot samma `DST` och `state` får inte köras samtidigt (inget lås ännu, se [docs/oppna-fragor.md](../oppna-fragor.md)). Snabbstarten säger att bevakningen ska stoppas först.
