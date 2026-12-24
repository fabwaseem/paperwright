# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Large files for tools/speed.js, made up here: a 300 page contract in two versions, 1,000 pages, a pile of 50 files."""
import random, sys
from pathlib import Path
import pymupdf
out = Path(sys.argv[1]); random.seed(7)
W = "tenant landlord agent shall may keep repair notice written rent deposit property building garden stairs heating roof payment month year party agreement clause insurance access reasonable term date sum interest account service charge common parts window door key light water supply".split()
def clause(i): return f"{i}. " + " ".join(random.choice(W) for _ in range(random.randint(55, 90))).capitalize() + f" within {random.randint(5, 60)} days, up to £{random.randint(100, 9000):,}."
old = [clause(i + 1) for i in range(1500)]
new = list(old)
for i in range(20, 1480, 25): new[i] = new[i].replace(" days", " working days")
for i in range(33, 1480, 60): new[i] = new[i].replace("£", "£1")
for i in range(700, 400, -50): new.insert(i, clause(9000 + i))
new.append(new.pop(100))
def write(name, cl, per=5, size=9.5):
    d = pymupdf.open(); 
    for a in range(0, len(cl), per):
        p = d.new_page(); y = 60
        for c in cl[a:a + per]:
            p.insert_textbox(pymupdf.Rect(60, y, 535, y + 140), c, fontsize=size); y += 142
        p.insert_text((290, 820), str(a // per + 1), fontsize=8)
    d.save(out / name, deflate=True, garbage=3); print(name, len(d))
write("contract old.pdf", old); write("contract new.pdf", new, size=10)
write("thousand.pdf", [clause(i) for i in range(5000)])
here = Path(__file__).parent.parent / "src-tauri/tests/fixtures"
(out / "pile").mkdir(exist_ok=True)
for i in range(50):  # every file differs, as real ones do, so nothing is remembered from another file
    d = pymupdf.open(here / ("letter.pdf" if i % 5 == 0 else "lease.pdf"))
    for p in d: p.insert_text((60, 60), f"File {i} of the pile", fontsize=9)
    d.save(out / "pile" / f"tenant {i:02}.pdf")
