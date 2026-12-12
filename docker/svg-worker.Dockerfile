# syntax=docker/dockerfile:1
#
# svg-worker: Unlimited-SVG bakom vLLM:s OpenAI-kompatibla API (WP7).
#
# Bas: vllm/vllm-openai:v0.33.0 (den version Unlimited-SVG låser: vllm==0.33.0,
# torch==2.14.0, nvidia-cudnn-cu13==9.24.0.43; se docs/steg0-modeller.md avsnitt 1),
# låst med digest. Avbilden innehåller redan exakt nvidia-cudnn-cu13 9.24.0.43 (verifieras
# nedan), så inget installeras.
#
# Steg:
#   patch    applicerar Unlimited-SVG:s processor-patch på
#            vllm/transformers_utils/processors/deepseek_ocr.py (BASE_SIZE = 2048,
#            IMAGE_SIZE = 2048, CROP_MODE = False). Bygget fallerar om någon ersättning
#            inte träffar exakt en rad, och verify_patch.py kontrollerar resultatet
#            (källtext, AST och import av modulen; ingen GPU behövs).
#   runtime  basavbilden + den patchade filen (ett lager på några kB). Kontrollerar igen,
#            kompilerar om bytekoden, verifierar cuDNN-katalogen och sätter miljön.
#
# Patchen är godkänd bara här, vid build, versionslåst och dokumenterad (docker/docs/svg-worker.md, docs/beslut/0072-svg-worker-avbilden.md).
# Modellvikter bakas aldrig in: de ligger i volymen `models` (HF_HOME=/models,
# HF_HUB_OFFLINE=1) och laddas ner av tjänsten fetch-models.
#
# Bygg (byggkontext ./docker):
#   docker build -f docker/svg-worker.Dockerfile -t docmirror-svg-worker:local docker
#   docker compose --profile gpu build svg-worker

ARG VLLM_IMAGE=vllm/vllm-openai:v0.33.0@sha256:d825baf9ce4b1b6bfc5ecc7b79880c7e6748c65a72d697ce3d47607aafa84c6e
# Sökvägarna i basavbilden (Ubuntu 24.04, Python 3.12, uv pip install --system).
ARG VLLM_DIR=/usr/local/lib/python3.12/dist-packages/vllm
ARG CUDNN_LIB=/usr/local/lib/python3.12/dist-packages/nvidia/cudnn/lib
ARG CUDNN_VERSION=9.24.0.43

# ---------------------------------------------------------------------------
FROM ${VLLM_IMAGE} AS patch
ARG VLLM_DIR
COPY svg-worker/patch_deepseek_ocr.py svg-worker/verify_patch.py /opt/svg-worker/
RUN set -eu; \
    target="${VLLM_DIR}/transformers_utils/processors/deepseek_ocr.py"; \
    test -f "$target" || { echo "deepseek_ocr.py not found at $target" >&2; exit 1; }; \
    echo "before:"; grep -nE '^(BASE_SIZE|IMAGE_SIZE|CROP_MODE|MIN_CROPS|MAX_CROPS) = ' "$target"; \
    python3 /opt/svg-worker/patch_deepseek_ocr.py; \
    echo "after:"; grep -nE '^(BASE_SIZE|IMAGE_SIZE|CROP_MODE|MIN_CROPS|MAX_CROPS) = ' "$target"; \
    test "$(grep -c '^BASE_SIZE = 2048$' "$target")" = 1; \
    test "$(grep -c '^IMAGE_SIZE = 2048$' "$target")" = 1; \
    test "$(grep -c '^CROP_MODE = False$' "$target")" = 1; \
    python3 /opt/svg-worker/verify_patch.py

# ---------------------------------------------------------------------------
FROM ${VLLM_IMAGE} AS runtime
ARG VLLM_DIR
ARG CUDNN_LIB
ARG CUDNN_VERSION
COPY --from=patch ${VLLM_DIR}/transformers_utils/processors/deepseek_ocr.py ${VLLM_DIR}/transformers_utils/processors/deepseek_ocr.py
COPY --chmod=0755 svg-worker/serve.sh /usr/local/bin/svg-worker-serve
COPY svg-worker/verify_patch.py /opt/svg-worker/
# Bytekoden i basavbilden (UV_COMPILE_BYTECODE=1) gäller originalfilen: kompileras om.
# cuDNN: katalogen som Unlimited-SVG:s README lägger först i LD_LIBRARY_PATH ska finnas,
# innehålla libcudnn.so.9 och komma från exakt nvidia-cudnn-cu13 ${CUDNN_VERSION}.
RUN set -eu; \
    target="${VLLM_DIR}/transformers_utils/processors/deepseek_ocr.py"; \
    rm -f "${VLLM_DIR}"/transformers_utils/processors/__pycache__/deepseek_ocr.*.pyc; \
    python3 -m py_compile "$target"; \
    python3 /opt/svg-worker/verify_patch.py; \
    found="$(python3 -c 'import importlib.util, pathlib; s = importlib.util.find_spec("nvidia.cudnn"); print(pathlib.Path(list(s.submodule_search_locations)[0]) / "lib")' 2>/dev/null || true)"; \
    if [ "$found" != "${CUDNN_LIB}" ] || [ ! -f "${CUDNN_LIB}/libcudnn.so.9" ]; then \
      echo "cuDNN library directory missing: expected ${CUDNN_LIB} with libcudnn.so.9, found '${found}'" >&2; exit 1; \
    fi; \
    version="$(python3 -c 'import importlib.metadata as m; print(m.version("nvidia-cudnn-cu13"))')"; \
    if [ "$version" != "${CUDNN_VERSION}" ]; then \
      echo "nvidia-cudnn-cu13 is ${version}, Unlimited-SVG requires ${CUDNN_VERSION}" >&2; exit 1; \
    fi; \
    echo "cuDNN ${version} in ${CUDNN_LIB}"; \
    sh -n /usr/local/bin/svg-worker-serve

# Miljö enligt Unlimited-SVG:s README (docs/steg0-modeller.md 1.3). LD_LIBRARY_PATH:
# cuDNN-katalogen först, sedan basavbildens värde (oförändrat).
ENV LD_LIBRARY_PATH=${CUDNN_LIB}:/usr/local/nvidia/lib64:/usr/local/cuda/lib64:/usr/local/cuda/lib64:/usr/local/nvidia/lib:/usr/local/nvidia/lib64:/usr/local/cuda/lib64 \
    VLLM_USE_V2_MODEL_RUNNER=0 \
    TRITON_ALLOW_NON_CONSTEXPR_GLOBALS=1 \
    HF_HOME=/models \
    HF_HUB_OFFLINE=1 \
    SVG_MODEL_REPO=baidu/Unlimited-SVG \
    SVG_MODEL_REVISION=b639846504cd82058351bd2db65da17c4a848b6c \
    SVG_SERVED_MODEL_NAME=Unlimited-SVG \
    SVG_GPU_MEMORY_UTILIZATION=0.55 \
    SVG_PORT=8000

EXPOSE 8000
HEALTHCHECK --interval=15s --timeout=5s --retries=5 --start-period=900s \
  CMD ["python3", "-c", "import urllib.request; urllib.request.urlopen('http://localhost:8000/health', timeout=4)"]
# Ersätter basavbildens ENTRYPOINT ["vllm", "serve"]: flaggorna står i serve.sh.
ENTRYPOINT ["/usr/local/bin/svg-worker-serve"]
CMD []
