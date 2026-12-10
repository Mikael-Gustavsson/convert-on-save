#!/bin/sh
# Startar Unlimited-SVG i vLLM med flaggorna från Unlimited-SVG:s README
# (docs/steg0-modeller.md 1.4), anpassade för compose: låst revision ur volymen
# models (HF_HUB_OFFLINE=1), --host 0.0.0.0 på det interna nätet, port 8000 och
# --gpu-memory-utilization från SVG_GPU_MEMORY_UTILIZATION (standard 0.55).
# Extra argument till containern läggs sist.
set -eu
: "${SVG_MODEL_REPO:=baidu/Unlimited-SVG}"
: "${SVG_MODEL_REVISION:=b639846504cd82058351bd2db65da17c4a848b6c}"
: "${SVG_SERVED_MODEL_NAME:=Unlimited-SVG}"
: "${SVG_GPU_MEMORY_UTILIZATION:=0.55}"
: "${SVG_PORT:=8000}"
echo "svg-worker: ${SVG_MODEL_REPO}@${SVG_MODEL_REVISION} as ${SVG_SERVED_MODEL_NAME}, gpu-memory-utilization ${SVG_GPU_MEMORY_UTILIZATION}" >&2
exec vllm serve "${SVG_MODEL_REPO}" \
  --revision "${SVG_MODEL_REVISION}" \
  --served-model-name "${SVG_SERVED_MODEL_NAME}" \
  --trust-remote-code \
  --no-enable-prefix-caching \
  --mm-processor-cache-gb 0 \
  --limit-mm-per-prompt '{"image":1}' \
  --max-model-len 32768 \
  --max-num-seqs 1 \
  --gpu-memory-utilization "${SVG_GPU_MEMORY_UTILIZATION}" \
  --compilation-config '{"cudagraph_mode":"FULL_DECODE_ONLY","cudagraph_capture_sizes":[1,2,4,8]}' \
  --host 0.0.0.0 \
  --port "${SVG_PORT}" \
  "$@"
