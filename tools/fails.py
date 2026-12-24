# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
import sys; sys.stdout.reconfigure(encoding="utf8")
"""Short summary of an e2e log."""
import re,sys
t=open(".fixtures/e2e.log",encoding="utf8",errors="replace").read()
for l in t.splitlines():
    if re.match(r"\s+(x|ok)\s",l) or "1,000 pages:" in l or re.match(r"\s+\d+ (passed|failed)",l): print(l[:150])
seen=set()
for b in re.split(r"\n  \d+\) ",t)[1:]:
    L=[x for x in b.splitlines() if x.strip()]
    k="".join(x for x in L[1:3])
    if k in seen: print("## same:",L[0][:100]); continue
    seen.add(k)
    print("##",L[0][:110]); 
    print("\n".join(x[:260] for x in L[1:8] if "Call log" not in x)); print(next((x for x in L if x.strip().startswith(">")),""))
