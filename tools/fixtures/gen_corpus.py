"""Genererar den syntetiska testkorpusen och söktestfrågorna (WP2).

Körs i container (ingen lokal Python krävs):

    docker compose --profile dev run --rm fixtures

Utdata:
    tests/fixtures/corpus/        källträd (SRC) med svenska namn och innehåll
    tests/fixtures/questions.jsonl  25 frågor med sökord, förväntad källa och läge

Fakta och frågor definieras i samma datastrukturer (Fact/Q nedan), så att de inte
kan glida isär. All data är påhittad; personnamn och företag är fiktiva.

Determinism: fasta frön, fasta tidsstämplar i dokumentmetadata och i zip-poster
(DOCX/PPTX/XLSX/ZIP skrivs om med fasta datum), reportlab i invariant-läge
(fast skapandedatum och dokument-ID). Två körningar med samma avbild ger samma bytes.
"""

from __future__ import annotations

import argparse
import datetime as dt
import io
import json
import math
import random
import re
import shutil
import sys
import zipfile
from dataclasses import dataclass
from pathlib import Path

import reportlab
from reportlab import rl_config

rl_config.invariant = 1  # fast CreationDate/ModDate och /ID i alla PDF:er

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont  # noqa: E402
from docx import Document  # noqa: E402
from docx.shared import Cm  # noqa: E402
from openpyxl import Workbook  # noqa: E402
from openpyxl.styles import Font  # noqa: E402
from pptx import Presentation  # noqa: E402
from pptx.util import Cm as PCm  # noqa: E402
from reportlab.lib import colors  # noqa: E402
from reportlab.lib.pagesizes import A4  # noqa: E402
from reportlab.lib.styles import ParagraphStyle  # noqa: E402
from reportlab.lib.units import cm  # noqa: E402
from reportlab.lib.utils import ImageReader  # noqa: E402
from reportlab.pdfbase import pdfmetrics  # noqa: E402
from reportlab.pdfbase.ttfonts import TTFont  # noqa: E402
from reportlab.pdfgen import canvas as rl_canvas  # noqa: E402
from reportlab.platypus import (  # noqa: E402
    PageBreak,
    Paragraph,
    SimpleDocTemplate,
    Spacer,
    Table,
    TableStyle,
)

# ---------------------------------------------------------------------------
# Konstanter

SEED = 20241210
FIXED_DT = dt.datetime(2024, 1, 1, 12, 0, 0)  # metadata i DOCX/PPTX/XLSX
FIXED_ISO = "2024-01-01T12:00:00Z"
ZIP_DT = (2024, 1, 1, 12, 0, 0)  # tidsstämpel i alla zip-poster
AUTHOR = "docmirror testkorpus (syntetisk)"

FONT_DIR = Path(reportlab.__file__).parent / "fonts"
FONT = str(FONT_DIR / "Vera.ttf")
FONT_BOLD = str(FONT_DIR / "VeraBd.ttf")

pdfmetrics.registerFont(TTFont("Vera", FONT))
pdfmetrics.registerFont(TTFont("VeraBd", FONT_BOLD))

SCAN_DPI = 200
A4_PX = (round(210 / 25.4 * SCAN_DPI), round(297 / 25.4 * SCAN_DPI))  # 1654 x 2339


def font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(FONT_BOLD if bold else FONT, size)


# ---------------------------------------------------------------------------
# Fakta och frågor. Varje fråga hör till ett faktum i en bestämd fil och ett
# bestämt läge. `keywords[0]` måste vara unikt i hela korpusen (kontrolleras).


@dataclass
class Q:
    question: str
    keywords: list[str]
    via: str  # text | table | image-text | ocr | vlm


@dataclass
class Fact:
    text: str  # exakt text som skrivs in i dokumentet
    loc: dict | None
    q: Q | None = None


def F(text: str, loc: dict | None = None, q: Q | None = None) -> Fact:
    return Fact(text, loc, q)


# --- avtal/Avtal 2024 – leverantör.pdf (textlager, 4 sidor, tabell på sidan 3)
PDF_TEXT = "avtal/Avtal 2024 – leverantör.pdf"
PDF_PAGES = [
    {
        "heading": "Avtal 2024 – leverantör av kontorsmöbler",
        "paras": [
            F("Avtalet gäller mellan Älvdalens Kontorsservice AB (leverantör) och Projektkontoret Norrsken (beställare)."),
            F(
                "Avtalsperioden löper från 1 mars 2024 till 28 februari 2026.",
                {"page": 1},
                Q("Hur länge gäller avtalet med möbelleverantören?", ["28 februari 2026"], "text"),
            ),
        ],
    },
    {
        "heading": "Leverans och vite",
        "paras": [
            F(
                "Leveranstiden är 14 veckor från skriftlig beställning.",
                {"page": 2},
                Q("Vilken leveranstid gäller enligt leverantörsavtalet?", ["Leveranstiden är 14 veckor"], "text"),
            ),
            F(
                "Vid försenad leverans utgår vite om 2 500 kronor per påbörjad vecka.",
                {"page": 2},
                Q("Hur stort är vitet vid försenad leverans?", ["vite om 2 500 kronor"], "text"),
            ),
        ],
    },
    {
        "heading": "Prislista",
        "paras": [F("Priserna nedan gäller per styck exklusive moms.")],
        "table": [
            ["Artikel", "Artikelnummer", "Pris"],
            ["Skrivbordsstol Ergo", "MÖ-1001", "4 350 kr"],
            ["Höj- och sänkbart skrivbord Fjällbacka", "MÖ-1002", "7 990 kr"],
            ["Bokhylla Ödmjuk", "MÖ-1003", "1 275 kr"],
        ],
        "table_fact": F(
            "Höj- och sänkbart skrivbord Fjällbacka 7 990 kr",
            {"page": 3},
            Q("Vad kostar det höj- och sänkbara skrivbordet?", ["Fjällbacka", "7 990"], "table"),
        ),
    },
    {
        "heading": "Uppsägning och tvist",
        "paras": [
            F("Uppsägning ska ske skriftligen senast sex månader före avtalstidens utgång."),
            F(
                "Tvist med anledning av avtalet avgörs av Göteborgs tingsrätt.",
                {"page": 4},
                Q("Vilken domstol avgör tvister enligt leverantörsavtalet?", ["Göteborgs tingsrätt"], "text"),
            ),
        ],
    },
]

# --- avtal/skannat-avtal.pdf (bara bild, 2 sidor)
PDF_SCAN = "avtal/skannat-avtal.pdf"
SCAN_PAGES = [
    [
        F("TILLÄGGSAVTAL NR 7"),
        F("Gäller lokalen på Storgatan 12 i Skellefteå."),
        F(
            "Hyran höjs till 18 400 kronor per månad.",
            {"page": 1},
            Q("Vad blir den nya månadshyran enligt tilläggsavtalet?", ["18 400 kronor"], "ocr"),
        ),
        F("Övriga villkor i huvudavtalet gäller oförändrade."),
    ],
    [
        F("NYCKELKVITTENS"),
        F(
            "Totalt 24 nycklar har lämnats ut till Björn Säterberg.",
            {"page": 2},
            Q("Hur många nycklar lämnades ut enligt nyckelkvittensen?", ["24 nycklar"], "ocr"),
        ),
        F("Undertecknat i Sundsvall den 3 juni 2024."),
    ],
]

# --- mötesanteckningar/protokoll-styrgrupp.docx
DOCX = "mötesanteckningar/protokoll-styrgrupp.docx"
DOCX_BESLUT = F(
    "Styrgruppen beslutade att pilotprojektet förlängs till och med december 2025.",
    None,
    Q("Till när förlängdes pilotprojektet?", ["förlängs till och med december 2025"], "text"),
)
DOCX_RISK_TABLE = [
    ["Risk", "Sannolikhet", "Åtgärd"],
    ["Försenad upphandling", "Hög", "Eskalera till förvaltningschef Åsa Lindqvist"],
    ["Bristande testdata", "Medel", "Skapa syntetiska testfall"],
]
DOCX_RISK = F(
    "Eskalera till förvaltningschef Åsa Lindqvist",
    None,
    Q("Vad är åtgärden om upphandlingen försenas?", ["Åsa Lindqvist"], "table"),
)
DOCX_DIAGRAM_BOXES = ["Förstudie", "Upphandling", "Införande", "Driftstart vecka 14"]
DOCX_DIAGRAM = F(
    "Driftstart vecka 14",
    None,
    Q("Vilken vecka är driftstarten planerad enligt tidplanen?", ["Driftstart", "vecka 14"], "image-text"),
)
DOCX_NEXT = F(
    "Nästa möte hålls den 14 november 2024 i Örnsköldsvik.",
    None,
    Q("Var hålls nästa styrgruppsmöte?", ["Örnsköldsvik"], "text"),
)

# --- presentationer/Projektöversikt.pptx
PPTX = "presentationer/Projektöversikt.pptx"
PPTX_SLIDES = [
    {"title": "Projektöversikt Norrsken", "subtitle": "Statusrapport hösten 2024"},
    {
        "title": "Mål",
        "bullets": [
            F(
                "Minska handläggningstiden med 30 procent",
                {"slide": 2},
                Q("Med hur mycket ska handläggningstiden minska?", ["handläggningstiden med 30 procent"], "text"),
            ),
            F("Digitalisera alla ansökningsblanketter"),
        ],
    },
    {"title": "Organisation", "image": "orgchart"},
    {
        "title": "Budget och risker",
        "bullets": [
            F(
                "Total projektbudget: 4,2 miljoner kronor",
                {"slide": 4},
                Q("Hur stor är den totala projektbudgeten?", ["4,2 miljoner kronor"], "text"),
            ),
            F("Största risk: brist på testmiljö"),
        ],
    },
    {
        "title": "Nästa steg",
        "bullets": [
            F(
                "Pilotdrift i Härnösand startar i januari 2025",
                {"slide": 5},
                Q("Var startar pilotdriften?", ["Härnösand"], "text"),
            ),
        ],
    },
]
PPTX_ORG = F(
    "Projektledare Ylva Ängström",
    {"slide": 3},
    Q("Vem är projektledare enligt organisationsbilden i presentationen?", ["Ylva Ängström"], "image-text"),
)

# --- ekonomi/budget.xlsx
XLSX = "ekonomi/budget.xlsx"
XLSX_SHEETS = {
    "Budget 2025": [
        ["Post", "Belopp (kr)"],
        ["Personal", 2450000],
        ["Lokaler", 610000],
        ["Licenser ärendesystemet Ärendo", 185000],
        ["Resor och utbildning", 92500],
        ["Summa", 3337500],
    ],
    "Utfall Q3": [
        ["Post", "Utfall (kr)", "Kommentar"],
        ["Personal", 598000, "Enligt plan"],
        ["Konsulttjänster Öresundsgruppen", 342000, "Ej budgeterat"],
        ["Kontorsmaterial", 12340, "Under budget"],
    ],
}
XLSX_FACTS = [
    F(
        "Licenser ärendesystemet Ärendo",
        {"sheet": "Budget 2025"},
        Q("Vad är budgeten för licenser till ärendesystemet 2025?", ["Ärendo", "185000"], "table"),
    ),
    F(
        "Konsulttjänster Öresundsgruppen",
        {"sheet": "Utfall Q3"},
        Q("Vilken konsultkostnad som inte var budgeterad uppstod i Q3?", ["Öresundsgruppen", "342000"], "table"),
    ),
]

# --- webb/om-projektet.html
HTML = "webb/om-projektet.html"
HTML_CONTACT = F(
    "Kontaktperson för webbplatsen är Åke Fjällström.",
    None,
    Q("Vem är kontaktperson för projektets webbplats?", ["Åke Fjällström"], "text"),
)
HTML_DELPROJ = F(
    "Delprojekt Älven – digitalt arkiv",
    None,
    Q("Vilket delprojekt handlar om det digitala arkivet?", ["Delprojekt Älven"], "text"),
)

# --- bilder/organisationsschema.png (diagram, text bara i bilden)
PNG_ORG = "bilder/organisationsschema.png"
PNG_FACTS = [
    F(
        "Arbetsgrupp Juridik leds av Kerstin Ålund",
        None,
        Q("Vem leder arbetsgruppen för juridik i förvaltningsorganisationen?", ["Kerstin Ålund"], "image-text"),
    ),
    F(
        "Systemägare Lennart Hägg",
        None,
        Q("Vem är systemägare enligt organisationsschemat?", ["Lennart Hägg"], "image-text"),
    ),
]

# --- bilder/skannad-sida.tiff (2 sidor)
TIFF = "bilder/skannad-sida.tiff"
TIFF_PAGES = [
    [
        F("INVENTERING"),
        F(
            "Inventeringen av förrådet i Kiruna genomfördes den 8 oktober 2024.",
            {"page": 1},
            Q("När inventerades förrådet i Kiruna?", ["Kiruna", "8 oktober 2024"], "ocr"),
        ),
    ],
    [
        F("BRANDSKYDD"),
        F(
            "Brandsläckaren i korridor B kontrollerades av Sölve Ekström.",
            {"page": 2},
            Q("Vem kontrollerade brandsläckaren i korridor B?", ["Sölve Ekström"], "ocr"),
        ),
    ],
]

# --- övrigt/
MD = "övrigt/anteckningar.md"
MD_FACT = F(
    "Kom ihåg att beställa 40 exemplar av broschyren Höstljus.",
    None,
    Q("Hur många exemplar av broschyren ska beställas?", ["Höstljus", "40 exemplar"], "text"),
)
CSV = "övrigt/data.csv"
CSV_ROWS = [["kommun", "antal_ärenden"], ["Östersund", "412"], ["Gällivare", "388"], ["Luleå", "301"]]
CSV_FACT = F(
    "Gällivare;388",
    None,
    Q("Hur många ärenden hade Gällivare?", ["Gällivare", "388"], "table"),
)

# Kodord som aldrig får hittas i DST (undantagna, dolda och temporära filer).
NEGATIVE_CODEWORDS = {
    ".dold.txt": "Blåbärssoppa",
    "~$protokoll-styrgrupp.docx": "Hjortronkräm",
    "känsligt/löner.txt": "Lingonsylt",
}


def all_sources() -> list[tuple[str, list[Fact]]]:
    """Alla fakta med källfil, i frågeordning."""
    pdf_facts = []
    for p in PDF_PAGES:
        pdf_facts += p["paras"]
        if "table_fact" in p:
            pdf_facts.append(p["table_fact"])
    return [
        (PDF_TEXT, pdf_facts),
        (PDF_SCAN, [f for page in SCAN_PAGES for f in page]),
        (DOCX, [DOCX_BESLUT, DOCX_RISK, DOCX_DIAGRAM, DOCX_NEXT]),
        (PPTX, [f for s in PPTX_SLIDES for f in s.get("bullets", [])] + [PPTX_ORG]),
        (XLSX, XLSX_FACTS),
        (HTML, [HTML_CONTACT, HTML_DELPROJ]),
        (PNG_ORG, PNG_FACTS),
        (TIFF, [f for page in TIFF_PAGES for f in page]),
        (MD, [MD_FACT]),
        (CSV, [CSV_FACT]),
    ]


def build_questions() -> list[dict]:
    rows = []
    for path, facts in all_sources():
        for f in facts:
            if f.q is None:
                continue
            rows.append(
                {
                    "id": f"q{len(rows) + 1:02d}",
                    "question": f.q.question,
                    "keywords": f.q.keywords,
                    "expected_source": path,
                    "expected_loc": f.loc,
                    "via": f.q.via,
                }
            )
    return rows


# ---------------------------------------------------------------------------
# Hjälpfunktioner för determinism


def normalize_zip(path: Path) -> None:
    """Skriver om en zip (DOCX/PPTX/XLSX/ZIP) med fasta tidsstämplar.

    Postordningen behålls ([Content_Types].xml först). Datum i docProps/core.xml
    ersätts med FIXED_ISO, eftersom vissa bibliotek sätter "modified" vid sparning.
    """
    with zipfile.ZipFile(path) as zin:
        entries = [(i.filename, zin.read(i.filename)) for i in zin.infolist()]
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zout:
        for name, data in entries:
            if name == "docProps/core.xml":
                text = data.decode("utf-8")
                text = re.sub(
                    r"(<dcterms:(created|modified)[^>]*>)[^<]*(</dcterms:\2>)",
                    lambda m: m.group(1) + FIXED_ISO + m.group(3),
                    text,
                )
                data = text.encode("utf-8")
            zi = zipfile.ZipInfo(name, date_time=ZIP_DT)
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.create_system = 3
            zi.external_attr = 0o644 << 16
            zout.writestr(zi, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)
    path.write_bytes(buf.getvalue())


def write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=True)
    return buf.getvalue()


# ---------------------------------------------------------------------------
# Bilder


def draw_box(d: ImageDraw.ImageDraw, box, lines, fill, size=26, outline=(30, 30, 30)):
    x0, y0, x1, y1 = box
    d.rectangle(box, fill=fill, outline=outline, width=3)
    f = font(size, bold=False)
    heights = [d.textbbox((0, 0), ln, font=f)[3] for ln in lines]
    total = sum(heights) + 8 * (len(lines) - 1)
    y = (y0 + y1 - total) // 2
    for ln, h in zip(lines, heights):
        w = d.textlength(ln, font=f)
        d.text(((x0 + x1 - w) / 2, y), ln, font=f, fill=(0, 0, 0))
        y += h + 8


def flat(img: Image.Image, colours: int = 16) -> Image.Image:
    """Få färger, ingen dithering: typisk diagrambild."""
    return img.quantize(colors=colours, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)


def org_chart_standalone() -> Image.Image:
    img = Image.new("RGB", (1200, 760), (255, 255, 255))
    d = ImageDraw.Draw(img)
    d.text((40, 30), "Förvaltningsorganisation", font=font(40, bold=True), fill=(0, 0, 0))
    blue, green, yellow = (190, 215, 245), (200, 235, 200), (250, 235, 170)
    top = (420, 120, 780, 220)
    mid = (370, 300, 830, 400)
    bottom = [(40, 500, 400, 640), (440, 500, 800, 640), (840, 500, 1160, 640)]
    for a, b in [(top, mid)] + [(mid, bb) for bb in bottom]:
        d.line(((a[0] + a[2]) // 2, a[3], (b[0] + b[2]) // 2, b[1]), fill=(60, 60, 60), width=4)
    draw_box(d, top, ["Förvaltningsråd"], blue)
    draw_box(d, mid, ["Systemägare Lennart Hägg"], blue)
    draw_box(d, bottom[0], ["Arbetsgrupp Juridik", "leds av Kerstin Ålund"], green)
    draw_box(d, bottom[1], ["Arbetsgrupp IT", "Teknisk förvaltning"], green)
    draw_box(d, bottom[2], ["Supportgrupp", "Användarstöd"], yellow)
    return flat(img)


def org_chart_pptx() -> Image.Image:
    img = Image.new("RGB", (1400, 700), (255, 255, 255))
    d = ImageDraw.Draw(img)
    navy, sky, sand = (215, 225, 245), (205, 230, 250), (245, 225, 190)
    top = (500, 30, 900, 130)
    mid = (430, 220, 970, 320)
    bottom = [(40, 450, 440, 560), (500, 450, 900, 560), (960, 450, 1360, 560)]
    for a, b in [(top, mid)] + [(mid, bb) for bb in bottom]:
        d.line(((a[0] + a[2]) // 2, a[3], (b[0] + b[2]) // 2, b[1]), fill=(50, 50, 50), width=4)
    draw_box(d, top, ["Styrgrupp"], navy, size=30)
    draw_box(d, mid, ["Projektledare Ylva Ängström"], navy, size=28)
    draw_box(d, bottom[0], ["Arbetsgrupp IT"], sky, size=28)
    draw_box(d, bottom[1], ["Arbetsgrupp Juridik"], sky, size=28)
    draw_box(d, bottom[2], ["Referensgrupp Brukare"], sand, size=28)
    return flat(img)


def timeline_diagram() -> Image.Image:
    img = Image.new("RGB", (1300, 360), (255, 255, 255))
    d = ImageDraw.Draw(img)
    d.text((30, 20), "Tidplan", font=font(34, bold=True), fill=(0, 0, 0))
    fills = [(210, 230, 210), (230, 220, 250), (250, 230, 200), (250, 200, 200)]
    x = 30
    w, gap = 270, 50
    for i, (label, fill) in enumerate(zip(DOCX_DIAGRAM_BOXES, fills)):
        box = (x, 130, x + w, 250)
        draw_box(d, box, [label], fill, size=26)
        if i < len(DOCX_DIAGRAM_BOXES) - 1:
            ax = x + w
            d.line((ax + 4, 190, ax + gap - 6, 190), fill=(40, 40, 40), width=5)
            d.polygon([(ax + gap - 4, 190), (ax + gap - 18, 180), (ax + gap - 18, 200)], fill=(40, 40, 40))
        x += w + gap
    return flat(img)


def mountain_photo(rng: random.Random) -> Image.Image:
    """Procedurellt "foto": gradienter, berg, sjö och brus. Ingen text."""
    W, H = 1200, 800
    img = Image.new("RGB", (W, H))
    d = ImageDraw.Draw(img)
    for y in range(H):  # himmel
        t = y / H
        d.line(
            ((0, y), (W, y)),
            fill=(int(70 + 120 * t), int(120 + 90 * t), int(200 + 40 * t)),
        )
    d.ellipse((860, 90, 960, 190), fill=(255, 240, 200))  # sol
    horizon = 520
    layers = [
        ((95, 105, 130), 260, 0.012),
        ((70, 85, 95), 330, 0.02),
        ((45, 70, 55), 420, 0.035),
    ]
    for colour, base, freq in layers:
        phase = rng.random() * 10
        pts = [(0, H)]
        for x in range(0, W + 10, 10):
            y = base + 60 * math.sin(x * freq + phase) + 35 * math.sin(x * freq * 2.7 + phase * 2) + rng.uniform(-8, 8)
            pts.append((x, min(y, horizon)))
        pts.append((W, H))
        d.polygon(pts, fill=colour)
        if colour == layers[0][0]:  # snötoppar på bakersta kedjan
            for x, y in pts[1:-1]:
                if y < base - 30:
                    d.line(((x, y), (x, y + 25)), fill=(235, 240, 245), width=10)
    for y in range(horizon, H):  # sjö med spegling
        t = (y - horizon) / (H - horizon)
        d.line(((0, y), (W, y)), fill=(int(40 + 40 * t), int(80 + 30 * t), int(120 + 20 * t)))
    for _ in range(400):  # vågor
        x = rng.randrange(W)
        y = rng.randrange(horizon + 5, H)
        d.line(((x, y), (x + rng.randrange(10, 50), y)), fill=(150, 175, 200), width=1)
    img = img.filter(ImageFilter.GaussianBlur(1.2))
    # Brus: lågfrekvent (uppskalat) + högfrekvent, för många färger som i ett foto.
    low = Image.frombytes("RGB", (W // 8, H // 8), rng.randbytes(W // 8 * H // 8 * 3)).resize((W, H), Image.Resampling.BICUBIC)
    img = Image.blend(img, low, 0.08)
    high = Image.frombytes("RGB", (W, H), rng.randbytes(W * H * 3))
    img = Image.blend(img, high, 0.04)
    return img


def scanned_page(lines: list[str], rng: random.Random, angle: float) -> Image.Image:
    """Text på en A4-sida vid 200 dpi, lätt roterad, med brus och fläckar (gråskala)."""
    W, H = A4_PX
    img = Image.new("L", (W, H), 250)
    d = ImageDraw.Draw(img)
    y = 220
    for i, ln in enumerate(lines):
        f = font(54 if i == 0 else 40, bold=(i == 0))
        d.text((170, y), ln, font=f, fill=25)
        y += 130 if i == 0 else 90
    d.line((170, y + 200, 900, y + 200), fill=40, width=3)  # signaturrad
    d.text((170, y + 215), "Underskrift", font=font(28), fill=40)
    img = img.rotate(angle, resample=Image.Resampling.BICUBIC, fillcolor=250)
    # Lågfrekvent gråton (papper) och fläckar.
    low = Image.frombytes("L", (W // 16, H // 16), rng.randbytes((W // 16) * (H // 16))).resize((W, H), Image.Resampling.BICUBIC)
    img = Image.blend(img, low, 0.06)
    speck = Image.frombytes("L", (W, H), rng.randbytes(W * H)).point(lambda v: 60 if v < 2 else 255)
    img = ImageChops.darker(img, speck)
    return img.filter(ImageFilter.GaussianBlur(0.6))


def tiff_page(lines: list[str], rng: random.Random, angle: float) -> Image.Image:
    """Svartvit skannad sida (CCITT G4) med samma upplägg som scanned_page."""
    g = scanned_page(lines, rng, angle)
    return g.point(lambda v: 255 if v > 150 else 0).convert("1", dither=Image.Dither.NONE)


# ---------------------------------------------------------------------------
# Dokument


def make_text_pdf(path: Path) -> None:
    title = ParagraphStyle("t", fontName="VeraBd", fontSize=18, leading=24, spaceAfter=14)
    body = ParagraphStyle("b", fontName="Vera", fontSize=11.5, leading=16, spaceAfter=10)
    story = []
    for i, page in enumerate(PDF_PAGES):
        story.append(Paragraph(page["heading"], title))
        for f in page["paras"]:
            story.append(Paragraph(f.text, body))
        if "table" in page:
            story.append(Spacer(1, 8))
            t = Table(page["table"], colWidths=[8.5 * cm, 3.5 * cm, 3 * cm])
            t.setStyle(
                TableStyle(
                    [
                        ("FONT", (0, 0), (-1, -1), "Vera", 11),
                        ("FONT", (0, 0), (-1, 0), "VeraBd", 11),
                        ("GRID", (0, 0), (-1, -1), 0.8, colors.black),
                        ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#DDE6F0")),
                        ("ALIGN", (2, 1), (2, -1), "RIGHT"),
                        ("TOPPADDING", (0, 0), (-1, -1), 5),
                        ("BOTTOMPADDING", (0, 0), (-1, -1), 5),
                    ]
                )
            )
            story.append(t)
        story.append(Spacer(1, 18))
        story.append(Paragraph(f"Sida {i + 1} av {len(PDF_PAGES)}", body))
        if i < len(PDF_PAGES) - 1:
            story.append(PageBreak())
    doc = SimpleDocTemplate(
        str(path),
        pagesize=A4,
        title="Avtal 2024 – leverantör",
        author=AUTHOR,
        subject="Syntetiskt testdokument",
        creator="docmirror gen_corpus.py",
        invariant=1,
    )
    doc.build(story)


def make_scanned_pdf(path: Path, rng: random.Random) -> None:
    c = rl_canvas.Canvas(str(path), pagesize=A4, invariant=1)
    c.setAuthor(AUTHOR)
    c.setTitle("Skannat avtal")
    c.setCreator("docmirror gen_corpus.py")
    for n, page in enumerate(SCAN_PAGES):
        img = scanned_page([f.text for f in page], rng, angle=0.6 if n == 0 else -0.4)
        buf = io.BytesIO()
        img.save(buf, "JPEG", quality=60, optimize=True, dpi=(SCAN_DPI, SCAN_DPI))
        buf.seek(0)
        c.drawImage(ImageReader(buf), 0, 0, width=A4[0], height=A4[1])
        c.showPage()
    c.save()


def make_docx(path: Path) -> None:
    doc = Document()
    cp = doc.core_properties
    cp.author = AUTHOR
    cp.last_modified_by = AUTHOR
    cp.title = "Protokoll styrgruppsmöte"
    cp.created = FIXED_DT
    cp.modified = FIXED_DT
    cp.last_printed = FIXED_DT
    cp.revision = 1

    doc.add_heading("Protokoll styrgruppsmöte 2024-09-12", 0)
    doc.add_heading("Närvarande", level=1)
    for name in ["Göran Västberg (ordförande)", "Märta Öberg (sekreterare)", "Ingrid Åkesson"]:
        doc.add_paragraph(name, style="List Bullet")
    doc.add_heading("Beslut", level=1)
    doc.add_paragraph(DOCX_BESLUT.text)
    doc.add_heading("Risker", level=1)
    t = doc.add_table(rows=len(DOCX_RISK_TABLE), cols=len(DOCX_RISK_TABLE[0]))
    t.style = "Table Grid"
    for r, row in enumerate(DOCX_RISK_TABLE):
        for c, val in enumerate(row):
            t.cell(r, c).text = val
    doc.add_heading("Tidplan", level=1)
    doc.add_paragraph("Den övergripande tidplanen visas i figuren nedan.")
    doc.add_picture(io.BytesIO(png_bytes(timeline_diagram())), width=Cm(16))
    doc.add_paragraph("Figur 1: Projektets faser.")
    doc.add_heading("Nästa möte", level=1)
    doc.add_paragraph(DOCX_NEXT.text)
    doc.save(str(path))
    normalize_zip(path)


def make_pptx(path: Path) -> None:
    prs = Presentation()
    cp = prs.core_properties
    cp.author = AUTHOR
    cp.last_modified_by = AUTHOR
    cp.title = "Projektöversikt"
    cp.created = FIXED_DT
    cp.modified = FIXED_DT
    cp.last_printed = FIXED_DT
    cp.revision = 1
    for s in PPTX_SLIDES:
        if "subtitle" in s:
            slide = prs.slides.add_slide(prs.slide_layouts[0])
            slide.shapes.title.text = s["title"]
            slide.placeholders[1].text = s["subtitle"]
        elif "image" in s:
            slide = prs.slides.add_slide(prs.slide_layouts[5])  # bara rubrik
            slide.shapes.title.text = s["title"]
            slide.shapes.add_picture(io.BytesIO(png_bytes(org_chart_pptx())), PCm(1.5), PCm(5), width=PCm(22))
        else:
            slide = prs.slides.add_slide(prs.slide_layouts[1])
            slide.shapes.title.text = s["title"]
            tf = slide.placeholders[1].text_frame
            for i, f in enumerate(s["bullets"]):
                p = tf.paragraphs[0] if i == 0 else tf.add_paragraph()
                p.text = f.text
    prs.save(str(path))
    normalize_zip(path)


def make_xlsx(path: Path) -> None:
    wb = Workbook()
    wb.remove(wb.active)
    for name, rows in XLSX_SHEETS.items():
        ws = wb.create_sheet(name)
        for row in rows:
            ws.append(row)
        for cell in ws[1]:
            cell.font = Font(bold=True)
        ws.column_dimensions["A"].width = 36
        ws.column_dimensions["B"].width = 16
        ws.column_dimensions["C"].width = 18
    p = wb.properties
    p.creator = AUTHOR
    p.lastModifiedBy = AUTHOR
    p.title = "Budget"
    p.created = FIXED_DT
    p.modified = FIXED_DT
    wb.save(str(path))
    normalize_zip(path)


def make_html(path: Path) -> None:
    html = f"""<!DOCTYPE html>
<html lang="sv">
<head>
<meta charset="utf-8">
<title>Om projektet Norrsken</title>
</head>
<body>
<h1>Om projektet Norrsken</h1>
<p>Projektet drivs av Projektkontoret Norrsken med säte i Östersund.</p>
<h2>Delprojekt</h2>
<ul>
<li>Delprojekt Fjärran – nya e-tjänster</li>
<li>{HTML_DELPROJ.text}</li>
<li>Delprojekt Bäcken – intern utbildning</li>
</ul>
<h2>Kontakt</h2>
<p>{HTML_CONTACT.text}</p>
<p><a href="https://example.org/norrsken">Läs mer på projektets webbplats</a></p>
</body>
</html>
"""
    write_text(path, html)


def make_md(path: Path) -> None:
    write_text(
        path,
        "# Anteckningar från planeringsdagen\n\n"
        "Planeringsdagen hölls på Gammelgården i Älvsbyn.\n\n"
        "## Att göra\n\n"
        f"- {MD_FACT.text}\n"
        "- Boka lokal för höstens workshop.\n",
    )


def make_csv(path: Path) -> None:
    write_text(path, "".join(";".join(r) + "\n" for r in CSV_ROWS))


def make_zip(path: Path) -> None:
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("läsmig.txt", "Arkiverade filer från förstudien.\n")
        z.writestr("förstudie/sammanfattning.txt", "Förstudien avslutades i maj 2024.\n")
    normalize_zip(path)


def make_dwg(path: Path, rng: random.Random) -> None:
    """Låtsas-DWG: AutoCAD-signatur följd av slumpbytes. Inget Docling-format.

    (ZIP räcker inte som "format som inte stöds": docling-rs packar upp zip-filer
    och konverterar innehållet.)
    """
    path.write_bytes(b"AC1032" + bytes(6) + rng.randbytes(1012))


def make_tiff(path: Path, rng: random.Random) -> None:
    pages = [tiff_page([f.text for f in page], rng, angle=0.3 if i == 0 else -0.5) for i, page in enumerate(TIFF_PAGES)]
    pages[0].save(
        path,
        format="TIFF",
        save_all=True,
        append_images=pages[1:],
        compression="group4",
        dpi=(SCAN_DPI, SCAN_DPI),
    )


def make_icon(path: Path) -> None:
    img = Image.new("RGB", (16, 16), (255, 255, 255))
    d = ImageDraw.Draw(img)
    d.ellipse((2, 2, 13, 13), fill=(30, 110, 200))
    d.rectangle((7, 4, 8, 11), fill=(255, 255, 255))
    img.save(path, "PNG", optimize=True)


# ---------------------------------------------------------------------------


def check_unique_keywords(questions: list[dict], out: Path) -> None:
    """keywords[0] får bara förekomma i den förväntade källans fakta.

    Kontrollen görs mot all fakta- och etikettext i generatorns datastrukturer
    (det som kan bli text i DST), inte mot de binära filerna.
    """
    corpus_text: dict[str, str] = {}
    for path, facts in all_sources():
        corpus_text[path] = "\n".join(f.text for f in facts)
    corpus_text[PDF_TEXT] += "\n" + "\n".join(
        p["heading"] + "\n" + "\n".join(" ".join(r) for r in p.get("table", [])) for p in PDF_PAGES
    )
    corpus_text[DOCX] += "\n" + "\n".join(" ".join(r) for r in DOCX_RISK_TABLE)
    corpus_text[XLSX] += "\n" + "\n".join(" ".join(str(c) for c in r) for rows in XLSX_SHEETS.values() for r in rows)
    corpus_text[CSV] = (out / CSV).read_text(encoding="utf-8")
    corpus_text[MD] = (out / MD).read_text(encoding="utf-8")
    corpus_text[HTML] = (out / HTML).read_text(encoding="utf-8")
    for q in questions:
        k = q["keywords"][0]
        hits = [p for p, t in corpus_text.items() if k in t]
        if hits != [q["expected_source"]]:
            sys.exit(f"keyword {k!r} for {q['id']} found in {hits}, expected only {q['expected_source']}")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default="tests/fixtures/corpus")
    ap.add_argument("--questions", default="tests/fixtures/questions.jsonl")
    args = ap.parse_args()

    out = Path(args.out)
    if out.name != "corpus":
        sys.exit("--out must point to a directory named 'corpus'")
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(parents=True)

    # Ett frö per fil, så att ändringar i en fil inte påverkar andra filer.
    def rng(name: str) -> random.Random:
        return random.Random(f"{SEED}:{name}")

    for sub in ["avtal", "mötesanteckningar", "presentationer", "ekonomi", "webb", "bilder", "övrigt", "känsligt"]:
        (out / sub).mkdir()

    make_text_pdf(out / PDF_TEXT)
    make_scanned_pdf(out / PDF_SCAN, rng(PDF_SCAN))
    make_docx(out / DOCX)
    make_pptx(out / PPTX)
    make_xlsx(out / XLSX)
    make_html(out / HTML)
    png_org = org_chart_standalone()
    png_org.save(out / PNG_ORG, "PNG", optimize=True)
    mountain_photo(rng("fjällbild")).save(out / "bilder/fjällbild.jpg", "JPEG", quality=82, optimize=True)
    make_tiff(out / TIFF, rng(TIFF))
    make_icon(out / "bilder/ikon.png")
    make_zip(out / "övrigt/arkiv.zip")
    make_dwg(out / "övrigt/ritning.dwg", rng("ritning.dwg"))
    make_md(out / MD)
    make_csv(out / CSV)

    # Undantagsfall: dold fil, Office-låsfil, katalog med .docmirror-ignore.
    write_text(out / ".dold.txt", f"Dold fil som aldrig ska speglas. Kodord: {NEGATIVE_CODEWORDS['.dold.txt']}.\n")
    owner = "Testanvändare".encode("utf-16-le")
    lock = bytes([len("Testanvändare")]) + owner + NEGATIVE_CODEWORDS["~$protokoll-styrgrupp.docx"].encode("utf-8")
    (out / "mötesanteckningar/~$protokoll-styrgrupp.docx").write_bytes(lock.ljust(162, b"\x00"))
    write_text(out / "känsligt/.docmirror-ignore", "")
    write_text(
        out / "känsligt/löner.txt",
        f"Katalogen är undantagen med .docmirror-ignore. Kodord: {NEGATIVE_CODEWORDS['känsligt/löner.txt']}.\n",
    )

    questions = build_questions()
    check_unique_keywords(questions, out)
    qpath = Path(args.questions)
    write_text(qpath, "".join(json.dumps(q, ensure_ascii=False) + "\n" for q in questions))

    total = 0
    for p in sorted(out.rglob("*")):
        if p.is_file():
            total += p.stat().st_size
            print(f"{p.stat().st_size:>9}  {p.relative_to(out).as_posix()}")
    print(f"{total:>9}  totalt, {len(questions)} frågor -> {qpath}")


if __name__ == "__main__":
    main()
