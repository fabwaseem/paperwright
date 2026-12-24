# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Builds the synthetic PDFs used by the tests and screenshots. Needs reportlab, pypdf, Pillow.
All names and numbers are invented."""
import io, os, random, sys
from reportlab.pdfgen import canvas
from reportlab.lib.pagesizes import A4, letter
from reportlab.lib.utils import ImageReader
from reportlab.lib.colors import HexColor, black, white
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from PIL import Image, ImageDraw, ImageFont
import pypdf

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.dirname(here)
out = os.path.join(root, "src-tauri", "tests", "fixtures")
big = os.path.join(root, ".fixtures")
os.makedirs(out, exist_ok=True); os.makedirs(big, exist_ok=True)
noto = os.path.join(root, "node_modules", "@expo-google-fonts", "noto-sans")
pdfmetrics.registerFont(TTFont("Noto", os.path.join(noto, "400Regular", "NotoSans_400Regular.ttf")))
pdfmetrics.registerFont(TTFont("NotoB", os.path.join(noto, "700Bold", "NotoSans_700Bold.ttf")))

def pic(w, h, secret=True, mode="RGB"):
    im = Image.new(mode, (w, h), (240, 236, 226) if mode == "RGB" else 235)
    d = ImageDraw.Draw(im)
    for i in range(0, w, 12):
        d.line([(i, 0), (i, h)], fill=(180, 190, 185) if mode == "RGB" else 190)
    if secret:  # a solid magenta patch that must vanish
        d.rectangle([w // 4, h // 4, w // 2, h // 2], fill=(255, 0, 255) if mode == "RGB" else 20)
    return im

def tricky():
    p = os.path.join(out, "tricky.pdf")
    c = canvas.Canvas(p, pagesize=A4, pageCompression=1)
    c.setTitle("Tenancy file for Marta Quillfeather"); c.setAuthor("Marta Quillfeather"); c.setSubject("SSN 078-05-1120")
    # page 1: many ways to draw text
    c.bookmarkPage("p1"); c.addOutlineEntry("Marta Quillfeather", "p1")
    c.setFont("Helvetica", 12)
    c.drawString(72, 760, "Tenant: Marta Quillfeather, Flat 4")
    c.drawString(72, 740, "This line stays exactly as it is.")
    c.setFont("Noto", 12)
    c.drawString(72, 700, "Account ZX-99-4471 is overdue")
    c._code.append("BT /F1 12 Tf 72 670 Td [(Kern) 40 (ed SEC) -20 (RET-77) 15 ( tail)] TJ ET")
    c._code.append("BT /F1 12 Tf 14 TL 72 640 Td (first) Tj (HUSH-1 next) ' 2 1 (HUSH-2 last) \" ET")
    c._code.append("BT /F1 12 Tf 3 Tr 72 590 Td (INVISIBLE-55 layer) Tj ET")
    c._code.append("/Span <</ActualText (ACTUAL-88) >> BDC BT /F1 12 Tf 72 560 Td (glyphs) Tj ET EMC")
    c.saveState(); c.translate(400, 560); c.rotate(35); c.setFont("Times-Roman", 14); c.drawString(0, 0, "ROTATED-31 text"); c.restoreState()
    c.beginForm("inner"); c.setFont("Helvetica", 12); c.drawString(0, 0, "FORMTEXT-64 inside"); c.endForm()
    c.saveState(); c.translate(72, 520); c.doForm("inner"); c.restoreState()
    c.saveState(); c.translate(72, 490); c.doForm("inner"); c.restoreState()
    c.drawImage(ImageReader(pic(200, 160)), 72, 300, 200, 160)
    rgba = pic(100, 80).convert("RGBA"); rgba.putalpha(Image.linear_gradient("L").resize((100, 80)))
    c.drawImage(ImageReader(rgba), 320, 300, 200, 160, mask="auto")
    c.setLineWidth(1); c.rect(60, 280, 480, 200); c.line(60, 270, 540, 270)
    c.saveState(); c.setFillColor(HexColor("#aa3311")); c.circle(100, 240, 8, fill=1); c.restoreState()
    c.showPage()
    # page 2: the same name again, and a jpeg
    c.setFont("Helvetica", 12); c.drawString(72, 760, "Copy for Marta Quillfeather")
    b = io.BytesIO(); pic(400, 300).save(b, "JPEG", quality=90); b.seek(0)
    c.drawImage(ImageReader(b), 72, 400, 400, 300)
    c.showPage(); c.save()
    r = pypdf.PdfReader(p); w = pypdf.PdfWriter(clone_from=r)
    w.add_attachment("notes.txt", b"Marta Quillfeather private notes")
    w.add_js("app.alert('hi');")
    from pypdf.annotations import FreeText, Highlight
    w.add_annotation(0, FreeText(text="NOTE-12 call Marta", rect=(300, 750, 460, 775)))
    w.add_metadata({"/Keywords": "Quillfeather"})
    w.write(p)

def curves():
    """A scribbled signature that a mark cuts in half: must fall back to a picture."""
    p = os.path.join(out, "curves.pdf"); c = canvas.Canvas(p, pagesize=letter)
    c.setFont("Helvetica", 12); c.drawString(72, 700, "Signed by CURVE-19 below")
    path = c.beginPath(); path.moveTo(72, 600); random.seed(3); x = 72
    for _ in range(14):
        path.curveTo(x + 5, 600 + random.randint(-30, 40), x + 10, 600 + random.randint(-30, 40), x + 16, 600 + random.randint(-10, 10)); x += 16
    c.drawPath(path); c.save()

def form():
    p = os.path.join(out, "form.pdf"); c = canvas.Canvas(p, pagesize=A4); f = c.acroForm
    c.setTitle("Rental application")
    c.setFont("Helvetica-Bold", 18); c.drawString(60, 780, "Rental application")
    c.setFont("Helvetica", 10)
    def lab(y, t): c.drawString(60, y, t)
    lab(735, "Full name"); f.textfield(name="name", x=180, y=725, width=300, height=22, borderWidth=1, fontName="Helvetica", fontSize=11, forceBorder=True)
    lab(700, "Email"); f.textfield(name="email", x=180, y=690, width=300, height=22, borderWidth=1, fontName="Helvetica", fontSize=11, forceBorder=True)
    lab(665, "Move-in date"); f.textfield(name="movein", x=180, y=655, width=140, height=22, borderWidth=1, fontName="Helvetica", fontSize=11, maxlen=10, forceBorder=True)
    lab(630, "Property type"); f.choice(name="type", x=180, y=620, width=160, height=22, options=["Studio", "One bedroom", "Two bedroom"], value="Studio", borderWidth=1, forceBorder=True, fontName="Helvetica", fontSize=11)
    lab(595, "Has pets"); f.checkbox(name="pets", x=180, y=590, size=16, borderWidth=1, forceBorder=True)
    lab(565, "Employment")
    for i, v in enumerate(["Employed", "Student", "Other"]):
        f.radio(name="job", value=v, x=180 + i * 100, y=560, size=16, selected=(i == 0), borderWidth=1, forceBorder=True); c.drawString(200 + i * 100, 564, v)
    lab(530, "Notes"); f.textfield(name="notes", x=180, y=450, width=300, height=90, borderWidth=1, fieldFlags="multiline", fontName="Helvetica", fontSize=11, forceBorder=True)
    c.drawString(60, 380, "Signature"); c.line(180, 375, 480, 375)
    c.save()

def lease(p=os.path.join(out, "lease.pdf"), sign=False):
    """A realistic multi-page document for the interface."""
    c = canvas.Canvas(p, pagesize=A4); c.setTitle("Residential lease, 14 Alder Court")
    titles = ["Parties and property", "Term and rent", "Deposit", "Care of the property", "Ending the lease", "Schedule of contents"]
    body = ["The landlord lets the property to the tenant for the term stated below.", "Rent is payable in advance on the first day of each month by bank transfer.",
            "The tenant shall keep the interior of the property clean and in good order.", "The landlord shall keep the structure, roof and drains in repair.",
            "Notice must be given in writing and delivered to the address above.", "Either party may end this agreement with two months of written notice."]
    for i, t in enumerate(titles):
        c.bookmarkPage(f"s{i}"); c.addOutlineEntry(f"{i+1}. {t}", f"s{i}", 0)
        c.setFillColor(HexColor("#2b3a33")); c.setFont("NotoB", 9); c.drawString(64, 795, "RESIDENTIAL LEASE"); c.setFont("Noto", 9); c.drawRightString(531, 795, "14 Alder Court")
        c.setStrokeColor(HexColor("#9aa7a0")); c.setLineWidth(.6); c.line(64, 787, 531, 787)
        c.setFillColor(black); c.setFont("NotoB", 20); c.drawString(64, 745, f"{i+1}. {t}")
        y = 712; c.setFont("Noto", 11)
        if i == 0:
            for a, b in [("Landlord", "Harrow & Vane Lettings"), ("Tenant", "Marta Quillfeather"), ("Email", "marta.q@example.com"), ("Phone", "+44 20 7946 0123"), ("Property", "Flat 4, 14 Alder Court")]:
                c.setFont("NotoB", 11); c.drawString(64, y, a); c.setFont("Noto", 11); c.drawString(170, y, b); y -= 20
            y -= 10
        n = 0
        while y > 330:
            n += 1; c.setFont("NotoB", 11); c.drawString(64, y, f"{i+1}.{n}")
            c.setFont("Noto", 11)
            for k in range(3): c.drawString(100, y, body[(i + n + k) % 6]); y -= 17
            y -= 8
        if i == 1:
            rows = [("Item", "Amount", "Due"), ("Monthly rent", "1,450.00", "1st of month"), ("Deposit", "1,670.00", "On signing"), ("Parking", "60.00", "1st of month")]
            y = 300
            for r, row in enumerate(rows):
                c.setFont("NotoB" if r == 0 else "Noto", 10); c.line(64, y - 6, 531, y - 6)
                c.drawString(70, y, row[0]); c.drawRightString(360, y, row[1]); c.drawString(400, y, row[2]); y -= 22
        else:
            c.drawImage(ImageReader(photo(i)), 64, 110, 220, 165); c.setFont("Noto", 9); c.drawString(64, 96, f"Figure {i+1}. Condition at move-in.")
        c.setFont("Noto", 9); c.drawCentredString(297, 50, f"Page {i+1} of {len(titles) + sign}"); c.showPage()
    if sign:
        f = c.acroForm; c.bookmarkPage("s6"); c.addOutlineEntry("7. Signing", "s6", 0)
        c.setFillColor(HexColor("#2b3a33")); c.setFont("NotoB", 9); c.drawString(64, 795, "RESIDENTIAL LEASE"); c.setFont("Noto", 9); c.drawRightString(531, 795, "14 Alder Court")
        c.line(64, 787, 531, 787); c.setFillColor(black); c.setFont("NotoB", 20); c.drawString(64, 745, "7. Signing")
        c.setFont("Noto", 11); c.drawString(64, 712, "Fill in this page and sign below. The other pages need no changes.")
        t = dict(height=24, borderWidth=1, fontName="Helvetica", fontSize=11, borderColor=HexColor("#9aa7a0"), fillColor=white, textColor=black, forceBorder=True)
        for y, n, a in [(662, "tenant_name", "Full name"), (622, "tenant_email", "Email"), (582, "start_date", "Start date")]:
            c.drawString(64, y + 7, a); f.textfield(name=n, tooltip=a, x=190, y=y, width=180 if n == "start_date" else 341, **t)
        c.drawString(64, 549, "Pay rent by"); f.choice(name="pay_by", tooltip="Pay rent by", x=190, y=542, width=180, options=["Bank transfer", "Standing order", "Card"], value="Bank transfer", **t)
        for y, n, a in [(506, "inventory", "I have checked the schedule of contents"), (480, "pets", "I will keep a pet at the property")]:
            f.checkbox(name=n, tooltip=a, x=190, y=y, size=16, borderWidth=1, borderColor=HexColor("#9aa7a0"), fillColor=white, forceBorder=True); c.drawString(214, y + 3, a)
        for x, a in [(64, "Tenant"), (310, "Landlord")]:
            c.line(x, 360, x + 221, 360); c.setFont("Noto", 9); c.drawString(x, 346, a)
        c.drawCentredString(297, 50, f"Page 7 of 7"); c.showPage()
    c.save()

def sample():
    """The practice document that ships with the app."""
    lease(os.path.join(root, "src-tauri", "resources", "sample.pdf"), True)

def photo(seed):
    random.seed(seed); im = Image.new("RGB", (660, 495), (206, 214, 208)); d = ImageDraw.Draw(im)
    d.rectangle([0, 330, 660, 495], fill=(150, 126, 100)); d.rectangle([80 + seed * 20, 70, 260 + seed * 20, 240], fill=(236, 243, 246), outline=(90, 90, 90), width=6)
    d.line([170 + seed * 20, 70, 170 + seed * 20, 240], fill=(90, 90, 90), width=5); d.rectangle([380, 200, 580, 400], fill=(92, 112, 98)); d.rectangle([400, 220, 560, 300], fill=(112, 134, 118))
    return im

def scan():
    p = os.path.join(out, "scan.pdf"); im = Image.new("L", (1654, 2339), 250); d = ImageDraw.Draw(im)
    f = ImageFont.truetype(os.path.join(noto, "400Regular", "NotoSans_400Regular.ttf"), 44)
    for i, t in enumerate(["Meeting minutes", "The committee met on Tuesday evening.", "Repairs to the north roof were approved.", "Budget remaining: 12450 pounds.", "Next meeting is on the ninth of March."]):
        d.text((180, 220 + i * 110), t, font=f, fill=25)
    b = io.BytesIO(); im.save(b, "JPEG", quality=80); b.seek(0)
    c = canvas.Canvas(p, pagesize=A4); c.drawImage(ImageReader(b), 0, 0, A4[0], A4[1]); c.save()

def leaky():
    """A file somebody thinks is safe to send: boxes drawn over text, white text, and an older state still inside."""
    import pymupdf
    p = os.path.join(out, "leaky.pdf"); c = canvas.Canvas(p, pagesize=A4)
    c.setTitle("Reference letter"); c.setAuthor("Priya Raman")
    c.setFont("NotoB", 18); c.drawString(64, 760, "Reference for a tenant")
    c.setFont("Noto", 11)
    rows = ["Tenant: Marta Quillfeather", "Account: GB82 WEST 1234 5698 7654 32", "Rent was always paid on time.", "The flat was left clean and in good order.",
            "Previous rent: 1,310.00 a month", "This line stays. Ring Harrow & Vane with questions."]
    for i, t in enumerate(rows): c.drawString(64, 715 - i * 24, t)
    c.setFillColor(black)                                             # the classic mistake
    c.rect(106, 712, 132, 12, fill=1, stroke=0); c.rect(114, 688, 210, 12, fill=1, stroke=0)
    c.setFillColor(white); c.drawString(64, 560, "Internal: raise the deposit for this tenant")
    c.setFillColor(HexColor("#1d5c46")); c.rect(64, 500, 300, 26, fill=1, stroke=0)   # white on green can be seen
    c.setFillColor(white); c.setFont("NotoB", 11); c.drawString(72, 508, "Harrow & Vane Lettings")
    c.showPage(); c.setFillColor(black); c.setFont("Noto", 11); c.drawString(64, 760, "Second page with nothing to hide."); c.showPage(); c.save()
    d = pymupdf.open(p); pg = d[0]
    a = pg.add_rect_annot(pymupdf.Rect(60, 208, 300, 226)); a.set_colors(stroke=(0, 0, 0), fill=(0, 0, 0)); a.update()  # a black shape as a comment
    d.embfile_add("inventory.csv", b"room,item\nhall,mirror"); d.saveIncr(); d.close()
    d = pymupdf.open(p); pg = d[0]; pg.add_redact_annot(pg.search_for("Previous rent: 1,310.00 a month")[0]); pg.apply_redactions(); d.saveIncr(); d.close()

def letter_scan():
    """A letter that exists only as a picture, with a name and an account number."""
    im = Image.new("RGB", (1654, 2339), (250, 249, 245)); d = ImageDraw.Draw(im)
    f = ImageFont.truetype(os.path.join(noto, "400Regular", "NotoSans_400Regular.ttf"), 40)
    for i, t in enumerate(["To whom it may concern,", "Marta Quillfeather has worked with us since March.", "Salary goes to GB82 WEST 1234 5698 7654 32.", "Please write to office@example.com with questions.", "This line stays in the letter."]):
        d.text((170, 300 + i * 100), t, font=f, fill=(35, 35, 40))
    im = im.rotate(0.4, fillcolor=(250, 249, 245), resample=Image.BICUBIC)
    b = io.BytesIO(); im.save(b, "JPEG", quality=82); b.seek(0)
    c = canvas.Canvas(os.path.join(out, "letter.pdf"), pagesize=A4); c.drawImage(ImageReader(b), 0, 0, A4[0], A4[1]); c.save()

CLAUSES = [
    ("Parties", "This agreement is made between Harrow & Vane Lettings, the agent, and Marta Quillfeather, the tenant, for Flat 4, 12 Alder Row, Larkstead."),
    ("Rent", "The tenant shall pay rent of \u00a31,450 each month in advance. Payment is due on the first working day of the month by bank transfer. A late payment may carry a charge of 3% a year above the base rate."),
    ("Deposit", "A deposit of \u00a31,670 is held by an approved scheme for the length of the tenancy. The agent shall return the deposit within 10 days of the end of the tenancy, less any amount that both parties agree in writing."),
    ("Repairs", "The landlord keeps the roof, the drains and the heating in good repair. The tenant tells the agent about any damage as soon as it is seen. The agent may enter the flat to look at repairs after giving 24 hours of notice."),
    ("Ending", "Either party may end this agreement by giving two months of written notice. Notice can be sent by email to the addresses below. The agreement does not renew by itself."),
    ("Pets", "The tenant may keep one cat. Other animals need the written consent of the landlord, which is not refused without a good reason."),
    ("Neighbours", "The tenant keeps noise low between eleven at night and seven in the morning and leaves the shared stairs clear at all times."),
    ("Keys", "The tenant receives two sets of keys on 1 March 2027 and returns both sets on the last day of the tenancy."),
]
def contract(name, clauses, size, left, sign, code):
    """Text set by hand, so each draft breaks its lines and pages differently."""
    from reportlab.lib.utils import simpleSplit
    c = canvas.Canvas(os.path.join(out, name), pagesize=A4); c.setTitle("Tenancy agreement"); page = [0]
    def top():
        page[0] += 1; c.setFont("Noto", 8); c.setFillColor(HexColor("#555555")); c.drawString(left, 806, "Tenancy agreement, Flat 4"); c.drawRightString(A4[0] - left, 40, f"Page {page[0]}"); c.setFillColor(black)
    top(); y = 760; c.setFont("NotoB", 17); c.drawString(left, y, "Tenancy agreement"); y -= 34
    for r in range(3):
        for i, (h, t) in enumerate(clauses[r]):
            lines = simpleSplit(t, "Noto", size, A4[0] - 2 * left)
            if y - (len(lines) + 2) * size * 1.5 < 90: c.showPage(); top(); y = 760
            c.setFont("NotoB", size + 1); c.drawString(left, y, h); y -= size * 1.6; c.setFont("Noto", size)
            for l in lines: c.drawString(left, y, l); y -= size * 1.5
            y -= size
    c.showPage()                                                       # a signature page set the same way in every draft
    page[0] += 1; c.setFont("NotoB", 15); c.drawString(64, 760, "Signatures"); c.setFont("Noto", 11)
    for i, t in enumerate(["Signed for the landlord by the agent on the date below.", "The plan of the flat is attached and forms part of this agreement.", f"Reference {code}"]): c.drawString(64, 725 - i * 20, t)
    im = Image.new("RGB", (520, 260), (246, 246, 242)); d = ImageDraw.Draw(im); d.rectangle([20, 20, 500, 240], outline=(60, 70, 66), width=5)
    for x in sign: d.line([(x, 20), (x, 240)], fill=(60, 70, 66), width=5)
    c.drawImage(ImageReader(im), 64, 440, 260, 130)
    c.setLineWidth(0.8); c.line(64, 330, 260, 330); c.drawString(64, 314, "Harrow & Vane Lettings"); c.save()

def drafts():
    """Two drafts of one contract. What differs is listed in tests/sharing.rs."""
    more = [("Garden", "The shared garden is open to every tenant of the house. The tenant cuts the hedge behind Flat 4 twice a year and keeps the path free of leaves."),
            ("Bins", "Household waste goes out on Tuesday evening. Glass and paper go into the green bins behind the house, and nothing is left beside them."),
            ("Law", "This agreement follows the law of England. The parties try to settle any dispute between themselves before they go to a court.")]
    a = CLAUSES + more
    b = [(h, t.replace("\u00a31,450", "\u00a31,540").replace("within 10 days", "within 30 days").replace("The landlord keeps the roof, the drains", "The landlord keeps the roof")
            .replace("which is not refused without a good reason", "which may be refused").replace("Notice can be sent", "Notice cannot be sent").replace("1 March 2027", "1 April 2027")) for h, t in a]
    neighbours = b.pop(6); b.append(neighbours)                        # moved to the end, unchanged
    contract("draft-1.pdf", [a, [], []], 11, 64, [180, 340], "HV-2041")
    contract("draft-2.pdf", [b, [], []], 12.5, 80, [180, 260], "HV-2041")

def thousand():
    p = os.path.join(big, "thousand.pdf"); c = canvas.Canvas(p, pagesize=A4)
    for i in range(1000):
        if i % 50 == 0: c.bookmarkPage(f"c{i}"); c.addOutlineEntry(f"Chapter {i//50+1}", f"c{i}", 0)
        c.setFont("NotoB", 16); c.drawString(64, 780, f"Page {i+1}"); c.setFont("Noto", 10)
        for k in range(48): c.drawString(64, 750 - k * 14, f"Line {k+1} on page {i+1}: the quick brown fox jumps over the lazy dog, ref {i*48+k:06d}.")
        c.showPage()
    c.save()

def variants():
    r = pypdf.PdfReader(os.path.join(out, "lease.pdf"))
    import pymupdf; m = pymupdf.open(os.path.join(out, "lease.pdf")); m.save(os.path.join(out, "locked.pdf"), encryption=pymupdf.PDF_ENCRYPT_AES_256, user_pw="open sesame", owner_pw="owner key")
    w = pypdf.PdfWriter()
    for i, pg in enumerate(r.pages): pg.rotate(90 if i % 2 else 0); w.add_page(pg)
    w.write(os.path.join(out, "rotated.pdf"))
    d = open(os.path.join(out, "lease.pdf"), "rb").read(); open(os.path.join(out, "broken.pdf"), "wb").write(d[: len(d) // 2])

for f in (tricky, curves, form, lease, sample, scan, leaky, letter_scan, drafts, variants, thousand):
    if not sys.argv[1:] or f.__name__ in sys.argv[1:]: f()
print("ok", {n: os.path.getsize(os.path.join(out, n)) for n in os.listdir(out)})
