# syntax=docker/dockerfile:1
#
# svg-worker: Unlimited-SVG bakom vLLM:s OpenAI-kompatibla API.
#
# PLATSHÅLLARE (WP1). Avbilden är ännu den opatchade vLLM-avbilden i den version som
# Unlimited-SVG låser (vllm==0.33.0, se docs/steg0-modeller.md avsnitt 1).
#
# TODO(WP7):
#   - Ett steg som applicerar processor-patchen på
#     vllm/transformers_utils/processors/deepseek_ocr.py (BASE_SIZE=2048,
#     IMAGE_SIZE=2048, CROP_MODE=False) och FALLERAR om någon ersättning inte träffar
#     exakt en rad. Sökvägen tas fram med `python3 -c "import vllm, pathlib; ..."`.
#   - Verifiering efter patchen (grep -c '^BASE_SIZE = 2048$' m.fl.).
#   - nvidia-cudnn-cu13==9.24.0.43 och LD_LIBRARY_PATH enligt Unlimited-SVG:s README.
#   - Slutsteg med bara den patchade avbilden. Modellvikter bakas aldrig in; de ligger
#     i volymen `models`.
#
# Patchen är godkänd bara här, vid build, versionslåst och dokumenterad (AGENTS.md).

FROM vllm/vllm-openai:v0.33.0@sha256:d825baf9ce4b1b6bfc5ecc7b79880c7e6748c65a72d697ce3d47607aafa84c6e AS runtime

# Avbildens ENTRYPOINT är ["vllm", "serve"]; argumenten sätts i compose.yaml.
