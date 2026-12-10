from PIL import Image, ImageDraw, ImageFont
from docx import Document
from docx.shared import Inches
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
import io, os
W = "/w"
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
big = ImageFont.truetype(FONT, 40)
# PNG with text (also a "diagram-like" picture)
img = Image.new("RGB", (900, 400), "white")
d = ImageDraw.Draw(img)
d.text((40, 40), "Räksmörgås på Åland", font=big, fill="black")
d.text((40, 120), "Fakturanummer 12345", font=big, fill="black")
d.text((40, 200), "Över ån går tåget", font=big, fill="black")
d.rectangle((600, 280, 860, 380), outline="blue", width=6)
img.save(f"{W}/png-text.png")
# small diagram image for docx
dia = Image.new("RGB", (400, 250), "white")
dd = ImageDraw.Draw(dia)
dd.rectangle((20, 20, 180, 100), outline="black", width=4)
dd.rectangle((220, 140, 380, 220), outline="black", width=4)
dd.line((180, 60, 300, 140), fill="red", width=4)
dd.text((35, 45), "Källa", font=ImageFont.truetype(FONT, 28), fill="black")
dd.text((235, 165), "Mål", font=ImageFont.truetype(FONT, 28), fill="black")
dia.save(f"{W}/diagram.png")
doc = Document()
doc.add_heading("Årsrapport för Västerås kommun", 0)
doc.add_paragraph("Detta är en svensk text med å, ä och ö: Ölänningar äter ärtsoppa på torsdagar.")
doc.add_heading("Flödesschema", level=1)
doc.add_picture(f"{W}/diagram.png", width=Inches(3))
doc.add_paragraph("Figur 1: Flöde från källa till mål.")
t = doc.add_table(rows=2, cols=2)
t.cell(0,0).text = "Område"; t.cell(0,1).text = "Kostnad"
t.cell(1,0).text = "Skötsel av grönytor"; t.cell(1,1).text = "1 234 kr"
doc.add_paragraph("Slutord: tack för läsningen.")
doc.save(f"{W}/docx-with-image.docx")
# 2-page PDF with text layer
pdfmetrics.registerFont(TTFont("DejaVu", FONT))
c = canvas.Canvas(f"{W}/pdf-2-pages.pdf", pagesize=A4)
for p, lines in enumerate([
    ["Sida ett: Inledning", "Göteborgs hamn är Nordens största.", "Här hälsar vi på älgar och ödlor.", "ÅÄÖ åäö éü"],
    ["Sida två: Sammanfattning", "Malmö, Örebro och Luleå besöktes.", "Kostnaden blev 4 567 kronor.", "Slut på dokumentet."]], start=1):
    c.setFont("DejaVu", 22); c.drawString(72, 760, lines[0])
    c.setFont("DejaVu", 12)
    y = 720
    for l in lines[1:]:
        c.drawString(72, y, l); y -= 20
    c.showPage()
c.save()
