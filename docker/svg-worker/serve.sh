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
# WP11.2: sömnläget (POST /sleep, /wake_up, GET /is_sleeping) bara med
# MODEL_GATE=vllm-sleep. VLLM_SERVER_DEV_MODE=1 registrerar de vägarna (och
# utvecklar-API:t) på det interna nätet backend (docs/beslut/0120-modellgrind-vllm-somn.md).
if [ "${MODEL_GATE:-none}" = vllm-sleep ]; then
  export VLLM_SERVER_DEV_MODE=1
  set -- "$@" --enable-sleep-mode
  echo "svg-worker: sleep mode enabled (MODEL_GATE=vllm-sleep)" >&2
fi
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
