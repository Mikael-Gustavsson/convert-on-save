# syntax=docker/dockerfile:1
#
# granite-cpu: Granite Docling V2 (500M eller 2B) på CPU med transformers, bakom ett
# OpenAI-kompatibelt API (WP10, profilen cpu-vlm). Mätt recept: docs/steg0-cpu-runners.md
# bilaga A (torch 2.14.0+cpu, transformers 5.23.0, bf16; 14–16 s per lätt sida och
# 0,8 GiB RAM för 500M på 8 vCPU).
#
# Steg:
#   deps     virtuell miljö i /opt/venv med låsta hjul (torch från PyTorch:s CPU-index)
#   test     pytest på serverkoden (ingen modell laddas): --target test
#   runtime  python:3.12-slim + /opt/venv + serverkoden, USER 65532:65532
#
# Modellvikter bakas aldrig in: volymen `models` (HF_HOME=/models, HF_HUB_OFFLINE=1),
# nedladdad av tjänsten fetch-models.
#
# Bygg (byggkontext ./docker):
#   docker build -f docker/granite-cpu.Dockerfile --target test docker
#   docker build -f docker/granite-cpu.Dockerfile -t docmirror-granite-cpu:local docker
#   docker compose --profile cpu-vlm build granite-cpu

ARG PYTHON_IMAGE=python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016

# ---------------------------------------------------------------------------
FROM ${PYTHON_IMAGE} AS deps
ENV PIP_NO_CACHE_DIR=1 PIP_DISABLE_PIP_VERSION_CHECK=1 PIP_ROOT_USER_ACTION=ignore \
    PYTHONDONTWRITEBYTECODE=1
RUN python -m venv /opt/venv
ENV PATH=/opt/venv/bin:$PATH
COPY cpu-server/requirements-granite.txt /tmp/requirements.txt
RUN pip install --index-url https://download.pytorch.org/whl/cpu \
      torch==2.14.0+cpu torchvision==0.29.2+cpu \
 && pip install -r /tmp/requirements.txt \
 && python -c "import torch, transformers; assert torch.__version__ == '2.14.0+cpu', torch.__version__; assert transformers.__version__ == '5.23.0', transformers.__version__"

# ---------------------------------------------------------------------------
FROM deps AS test
COPY cpu-server/requirements-test.txt /tmp/requirements-test.txt
RUN pip install -r /tmp/requirements-test.txt
COPY cpu-server/ /app/
WORKDIR /app
RUN python -m pytest

# ---------------------------------------------------------------------------
FROM ${PYTHON_IMAGE} AS runtime
COPY --from=deps /opt/venv /opt/venv
COPY cpu-server/openai_compat.py cpu-server/granite_server.py /app/
WORKDIR /app
ENV PATH=/opt/venv/bin:$PATH \
    PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 \
    HF_HOME=/models HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 HF_HUB_DISABLE_TELEMETRY=1 \
    GRANITE_MODEL=500m MODEL_IDLE_UNLOAD_SECS=0 PORT=8000
USER 65532:65532
EXPOSE 8000
HEALTHCHECK --interval=15s --timeout=5s --start-period=300s --retries=5 \
  CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://localhost:8000/health', timeout=4)"]
ENTRYPOINT ["python", "/app/granite_server.py"]
