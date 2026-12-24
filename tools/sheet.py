# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Join screenshots into one picture for review: sheet.py out.png a b c d (names in .fixtures/shots)."""
import sys
from PIL import Image
o,*n=sys.argv[1:]
import os
im=[Image.open(x if os.path.exists(x) else f".fixtures/shots/{x}.png").convert("RGB") for x in n]
im=[i.resize((1000,round(i.height*1000/i.width)),Image.LANCZOS) for i in im]
h=max(i.height for i in im); rows=(len(im)+1)//2
s=Image.new("RGB",(2010,(h+10)*rows),"red")
for k,i in enumerate(im): s.paste(i,((k%2)*1010,(k//2)*(h+10)))
s.save(f".fixtures/shots/{o}")
