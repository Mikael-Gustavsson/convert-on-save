# syntax=docker/dockerfile:1
#
# Generator för testkorpusen (WP2). Används av compose-tjänsten `fixtures` (profil dev):
#
#   docker compose --profile dev run --rm fixtures
#
# Avbilden innehåller bara Python och de låsta biblioteken. Skriptet
# (tools/fixtures/gen_corpus.py) bind-monteras från repot, så avbilden behöver
# inte byggas om när skriptet ändras. Typsnittet (Bitstream Vera) följer med
# reportlab, så inga systempaket installeras och utdata beror bara på låsta versioner.

FROM python:3.12-slim@sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    PIP_DISABLE_PIP_VERSION_CHECK=1 \
    PIP_NO_CACHE_DIR=1 \
    PYTHONHASHSEED=0 \
    TZ=UTC \
    SOURCE_DATE_EPOCH=1704067200

# Direkta beroenden och alla transitiva beroenden, låsta (från `pip freeze`).
RUN pip install --root-user-action=ignore \
      reportlab==5.1.3 \
      python-docx==1.2.0 \
      python-pptx==1.0.2 \
      openpyxl==3.1.5 \
      pillow==13.0.0 \
      charset-normalizer==3.5.3 \
      et_xmlfile==2.0.0 \
      lxml==6.2.1 \
      typing_extensions==4.16.0 \
      xlsxwriter==3.3.5

WORKDIR /work
CMD ["python", "-I", "tools/fixtures/gen_corpus.py"]
