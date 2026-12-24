# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Compare printed pages with their originals using a second PDF reader (development only).
usage: compare_print.py original.pdf printed.pdf page out.png"""
import sys
import pymupdf as fitz
from PIL import Image, ImageChops, ImageStat

a, b, n, out = fitz.open(sys.argv[1]), fitz.open(sys.argv[2]), int(sys.argv[3]) - 1, sys.argv[4]
p, q = a[n], b[n]
k = min(q.rect.width / p.rect.width, q.rect.height / p.rect.height)
z = 2.0
def pic(page, s):
    m = page.get_pixmap(matrix=fitz.Matrix(s, s))
    return Image.frombytes("RGB", (m.width, m.height), m.samples)
P, Q = pic(p, z * k), pic(q, z)
base = Image.new("RGB", Q.size, "white")
base.paste(P, ((Q.width - P.width) // 2, (Q.height - P.height) // 2))
g, h = base.convert("L"), Q.convert("L")
mean = lambda dx, dy: ImageStat.Stat(ImageChops.difference(ImageChops.offset(g, dx, dy), h)).mean[0]
best = min((mean(dx, dy), dx, dy) for dx in range(-3, 4) for dy in range(-3, 4))
print("paper", q.rect, "original", p.rect, "best shift at 144 dpi (mean, dx, dy):", best)
d = ImageChops.difference(base, Q)
w = Image.new("RGB", (Q.width * 3, Q.height))
[w.paste(x, (i * Q.width, 0)) for i, x in enumerate((base, Q, d))]
w.save(out)
