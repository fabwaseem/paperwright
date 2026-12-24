# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Second opinion on redacted files: reads them with MuPDF and pypdf, which share no code with Paperwright."""
import sys, os, re, pymupdf, pypdf
from pypdf.generic import *
out = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), ".fixtures", "out")
names = {"engine-tricky.pdf": ["Quillfeather"], "engine-rotated.pdf": ["Quillfeather", "Marta"], "engine-lease.pdf": ["tenant"],
         "redacted-removes_text_of_every_kind-tricky.pdf": ["ZX-99-4471", "SECRET-77", "HUSH-1", "HUSH-2", "INVISIBLE-55", "ROTATED-31"]}
bad = 0
for n, words in names.items():
    p = os.path.join(out, n)
    if not os.path.exists(p): print("missing", n); bad += 1; continue
    d = pymupdf.open(p); r = pypdf.PdfReader(p)
    a = [pg.get_text() for pg in d]; b = [pg.extract_text() for pg in r.pages]
    raw = b""
    for x in range(1, d.xref_length()):
        try: raw += d.xref_object(x).encode() + b"\n"
        except Exception: continue  # unused number
        if d.xref_is_stream(x):
            try: raw += d.xref_stream(x) + b"\n"
            except Exception: pass
    disk = open(p, "rb").read()
    for w in words:
        pages = range(1) if n.startswith("redacted") else range(len(a))
        hits = [w.lower() in re.sub(r"\s+", " ", t[i]).lower() for t in (a, b) for i in pages]
        lit = 0 if n.startswith("redacted") else sum(raw.lower().count(v) for v in (w.lower().encode(), w.lower().encode("utf-16-be"), w.encode().hex().encode()))
        ok = not any(hits) and not lit; bad += not ok
        print("ok  " if ok else "FAIL", n, w, "raw", lit)
    meta = {k: v for k, v in d.metadata.items() if v and k not in ("format", "encryption")}
    if n.startswith("engine"):
        ok = not meta and d.embfile_count() == 0 and disk.count(b"%%EOF") == 1; bad += not ok
        print("ok  " if ok else "FAIL", n, "metadata", meta, "attachments", d.embfile_count(), "revisions", disk.count(b"%%EOF"))
sys.exit(bad)
