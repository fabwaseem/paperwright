# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Independent look at a saved PDF for the end-to-end tests (MuPDF, a different engine than the app's).
Usage: read_pdf.py file [password]. Development only, never shipped."""
import json, sys
import pymupdf
d = pymupdf.open(sys.argv[1])
locked = bool(d.needs_pass)
if locked: d.authenticate(sys.argv[2] if len(sys.argv) > 2 else "")
r = {"locked": locked, "count": d.page_count}
if not d.is_encrypted:
    r["meta"] = {k: v for k, v in (d.metadata or {}).items() if v and k not in ("format", "encryption")}
    r["permissions"] = d.permissions
    r["files"] = d.embfile_count()
    r["pages"] = [{"text": p.get_text(), "rotation": p.rotation, "w": round(p.rect.width), "h": round(p.rect.height),
        "annots": [[a.type[1], a.info.get("content", "")] for a in p.annots()],
        "fields": {w.field_name: w.field_value for w in p.widgets()},
        "images": len(p.get_images())} for p in d]
print(json.dumps(r))
