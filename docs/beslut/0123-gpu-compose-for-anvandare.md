# 0123 GPU som vanligt körsätt: en fristående compose-fil för GPU

- **Datum:** 2026-12-12
- **Status:** Gällande. Ersätter den del av [0121](0121-leverans-ghcr-och-fristaende-compose.md) som säger att GPU-stacken kräver en klon.
- **Källa:** Användaren: GPU ska vara ett av de normala sätten att köra infrastrukturen, för vanliga användare som har en GPU, med valideringsinstruktioner så att användaren kan lita på sin uppsättning; levereras som en separat GPU-förberedd compose-fil (2026-12-12).

## Bakgrund

GPU-tjänsterna (`granite-vlm`, `svg-worker`) fanns bara i repots `compose.yaml`, blandade med utvecklings- och testprofiler, och `svg-worker`-avbilden publicerades inte (0121). En användare med GPU måste alltså klona repot och läsa utvecklardokumentationen. Ingen GPU har funnits att verifiera på (0012).

## Beslut

- **`deploy/compose.gpu.yaml` och `deploy/env.gpu.example`** är GPU-motsvarigheten till `deploy/compose.yaml` och `env.example`, fristående och utan klon. Användaren sparar dem som `compose.yaml` och `.env`. Samma profilnamn som CPU-filen: `vlm` (`granite-gpu`, alias `granite-vlm`), `svg` (`svg-gpu`, alias `svg-worker`) och `fetch-models`; standard i `env.gpu.example` är `vlm,svg`. En separat fil i stället för profiler i CPU-filen: CPU-användare får inga GPU-tjänster, aliasen krockar inte, och standardvärdena kan vara rätt för GPU.
- **`granite-gpu`** använder `vllm/vllm-openai:v0.35.0` (tagg + digest) med samma startskript som repots `granite-vlm`.
- **`svg-gpu` byggs hos användaren** från releasens tagg med en git-byggkontext (`https://github.com/Mikael-Gustavsson/convert-on-save.git#v<version>:docker`, `svg-worker.Dockerfile`, `target: runtime`). Patchen appliceras fortfarande bara i `svg-worker`-bygget och verifieras där. Avbilden publiceras inte: basen är cirka 10 GB och skulle behöva laddas upp till ghcr.io, och Actions-löparna har för lite disk för att bygga den säkert.
- **`fetch-models`** i GPU-filen kör i vLLM-avbilden (har `huggingface_hub`, och användaren hämtar den ändå), så ingen CPU-avbild behövs.
- **Validering hos användaren** ersätter, tills projektet har kört på GPU, en egen verifiering: `docs/drift/gpu.md` har fem kontroller på demokorpusen (tjänsterna friska och rätt modell, konvertering utan `failed`, skannat avtal via VLM med två sidmarkörer och väntad text, diagrammet som SVG med sökbar text, `check` och andra körningen 0). Resultat rapporteras med issue-mallen "GPU setup report" (etiketten `gpu`).
- **Release:** `compose.gpu.yaml` (egen avbild låst med digest), `env.gpu.example` och `GPU.md` (= `docs/drift/gpu.md`) laddas upp. Versionen förekommer på tre ställen i GPU-filen (avbildstaggen, git-referensen och taggen för `svg-gpu`); arbetsflödet och release-kontrollens steg k kontrollerar dem och kör `config -q` för alla lägen. GPU-stacken startas inte i Actions (ingen GPU).
- **Kraven i `gpu.md`** (cirka 24 GB GPU-minne för båda modellerna, drivrutin 580 eller senare för CUDA 13, Turing eller senare, cirka 35 GB disk) är uppskattningar ur avbilderna och den preliminära minnesfördelningen ([0011](0011-gpu-minne-preliminart.md)) och står som sådana.

## Konsekvenser

- En ändring av `docmirror`, `docling` eller modelltjänsterna görs i tre filer: repots `compose.yaml`, `deploy/compose.yaml` och `deploy/compose.gpu.yaml`.
- Versionshöjningen ändrar tre referenser i `deploy/compose.gpu.yaml`.
- `git`-byggkontexten kräver att taggen finns. Före releasen pekar filen på main på den senaste taggen, vars `docker/` måste kunna byggas.
- Punkterna under "Requires a GPU machine" i `docs/oppna-fragor.md` stängs av användarrapporter eller av en egen körning med `scripts/release-check.sh --gpu`.
