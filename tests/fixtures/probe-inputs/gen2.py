import json, base64, io, random
from PIL import Image, ImageDraw, ImageFilter
from reportlab.lib.pagesizes import A4
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from docx import Document
from docx.shared import Inches
W="/w"; FONT="/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
# scanned: page render from docling to=images -> image-only PDF
pg = json.load(open("/o/images.json"))["pages"][0]
im = Image.open(io.BytesIO(base64.b64decode(pg["png_base64"]))).convert("L").rotate(0.7, fillcolor=255, expand=False).convert("RGB")
im.save(f"{W}/scanned-1-page.pdf", "PDF", resolution=144.0)
# photo-like JPEG
random.seed(1)
ph = Image.new("RGB", (480, 320))
d = ImageDraw.Draw(ph)
for y in range(320):
    d.line((0, y, 480, y), fill=(80 + y//3, 140, 200 - y//3))
for _ in range(60):
    x, y, r = random.randint(0,480), random.randint(0,320), random.randint(5,40)
    d.ellipse((x-r,y-r,x+r,y+r), fill=(random.randint(0,255),random.randint(0,255),random.randint(0,255)))
ph = ph.filter(ImageFilter.GaussianBlur(3)); ph.save(f"{W}/photo.jpg", quality=85)
# PDF with text + diagram + photo
pdfmetrics.registerFont(TTFont("DejaVu", FONT))
c = canvas.Canvas(f"{W}/pdf-with-images.pdf", pagesize=A4)
c.setFont("DejaVu", 20); c.drawString(72, 770, "Rapport med bilder – Ödeshög")
c.setFont("DejaVu", 12); c.drawString(72, 745, "Nedan visas ett flödesschema och ett fotografi från sjön Vättern.")
c.drawImage(f"{W}/diagram.png", 72, 500, width=300, height=187.5)
c.drawString(72, 480, "Figur 1: Flödesschema från källa till mål.")
c.drawImage(f"{W}/photo.jpg", 72, 200, width=360, height=240)
c.drawString(72, 180, "Figur 2: Fotografi taget vid Vättern i gryningen.")
c.save()
# DOCX with JPEG photo
doc = Document(); doc.add_heading("Fotobilaga", 1); doc.add_picture(f"{W}/photo.jpg", width=Inches(4)); doc.add_paragraph("Bild: sjön i gryning."); doc.save(f"{W}/docx-with-jpeg.docx")
