# syntax=docker/dockerfile:1
#
# svg-cpu: Unlimited-SVG på CPU med transformers 4.46.3 (custom_code), bakom ett
# OpenAI-kompatibelt API (WP10, profilen cpu-svg). Mätt recept: docs/steg0-cpu-runners.md
# §3 (torch 2.6.0+cpu, transformers 4.46.3, bf16, eager attention; organisationsschemat
# 652 token på 146 s, 7 tok/s, 11,1 GiB RAM på 8 vCPU). GPU-tjänsten svg-worker
# (vLLM 0.33.0) är oförändrad.
#
# Modellkoden hårdkodar .cuda(); svg_server.py gör .cuda() till identitet i processen.
# Inget paket patchas (docker/AGENTS.md: paket patchas bara i svg-worker-avbildens build).
#
# Steg: deps (låsta hjul i /opt/venv), test (pytest, --target test), runtime
# (python:3.12-slim + /opt/venv + serverkoden, USER 65532:65532).
#
# Bygg (byggkontext ./docker):
#   docker build -f docker/svg-cpu.Dockerfile --target test docker
#   docker build -f docker/svg-cpu.Dockerfile -t docmirror-svg-cpu:local docker
#   docker compose --profile cpu-svg build svg-cpu

ARG PYTHON_IMAGE=python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016

# ---------------------------------------------------------------------------
FROM ${PYTHON_IMAGE} AS deps
ENV PIP_NO_CACHE_DIR=1 PIP_DISABLE_PIP_VERSION_CHECK=1 PIP_ROOT_USER_ACTION=ignore \
    PYTHONDONTWRITEBYTECODE=1
RUN python -m venv /opt/venv
ENV PATH=/opt/venv/bin:$PATH
COPY cpu-server/requirements-svg.txt /tmp/requirements.txt
RUN pip install --index-url https://download.pytorch.org/whl/cpu \
      torch==2.6.0+cpu torchvision==0.21.0+cpu \
 && pip install -r /tmp/requirements.txt \
 && python -c "import torch, transformers; assert torch.__version__ == '2.6.0+cpu', torch.__version__; assert transformers.__version__ == '4.46.3', transformers.__version__"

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
COPY cpu-server/openai_compat.py cpu-server/svg_server.py /app/
WORKDIR /app
# custom_code kopieras till HF_MODULES_CACHE vid laddning: /tmp (tmpfs i compose), så att
# rotfilsystemet och modellvolymen kan vara skrivskyddade.
ENV PATH=/opt/venv/bin:$PATH \
    PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 \
    HF_HOME=/models HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 HF_HUB_DISABLE_TELEMETRY=1 \
    HF_MODULES_CACHE=/tmp/hf_modules MODEL_IDLE_UNLOAD_SECS=0 PORT=8000
USER 65532:65532
EXPOSE 8000
HEALTHCHECK --interval=15s --timeout=5s --start-period=300s --retries=5 \
  CMD ["python", "-c", "import urllib.request; urllib.request.urlopen('http://localhost:8000/health', timeout=4)"]
ENTRYPOINT ["python", "/app/svg_server.py"]
