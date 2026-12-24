# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
"""Write THIRD-PARTY.md from what is really shipped: Rust crates, npm packages, fonts and PDFium."""
import collections, glob, hashlib, json, os, re, subprocess, sys

TARGETS = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin"]
meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", *[a for t in TARGETS for a in ("--filter-platform", t)]], cwd="src-tauri", capture_output=True, check=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
seen, todo = set(), [meta["resolve"]["root"]]
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
items = [(p["name"], p["version"], p["license"], os.path.dirname(p["manifest_path"])) for i, p in packages.items() if i in seen and i != meta["resolve"]["root"]]
npm = json.loads(subprocess.run("pnpm licenses list --prod --json", shell=True, capture_output=True, check=True).stdout)
for kind, ps in npm.items():
    items += [(p["name"], ", ".join(p["versions"]), kind, p["paths"][0]) for p in ps]
fonts = json.load(open("package.json", encoding="utf8"))["devDependencies"]
for name in fonts:
    if name.startswith("@expo-google-fonts/"):
        d = f"node_modules/{name}"
        items.append((name, json.load(open(d + "/package.json", encoding="utf8"))["version"], ("Apache-2.0" if "homemade" in name else "OFL-1.1") + " (font), MIT (package)", d))
bad = [i[:3] for i in items if not i[2] or (re.search(r"GPL", i[2]) and " OR " not in i[2])]
if bad:
    sys.exit(f"Licences to look at: {bad}")
print(sorted({i[2] for i in items}))
texts, users, bare = {}, collections.defaultdict(list), []
for name, version, kind, d in sorted(items):
    found = [f for f in glob.glob(d + "/*") if os.path.isfile(f) and re.search(r"licen[cs]e|copying|notice|copyright|unlicense", os.path.basename(f), re.I) and not f.endswith((".rs", ".js", ".html"))]
    for f in found:
        t = open(f, encoding="utf8", errors="replace").read().strip()
        k = hashlib.sha1(re.sub(r"\s+", " ", t).encode()).hexdigest()
        texts[k] = t
        users[k].append(f"{name} {version}")
    if not found:
        bare.append(f"{name} {version} ({kind})")
out = ["# Third-party software", "", "Paperwright itself is licensed under AGPL-3.0-only. It is built with the software below, for Windows, Linux and macOS together. Each part keeps its own licence, and each of these licences allows use in a program under the AGPL, version 3.", "",
       "**PDFium** (chromium/8179, BSD-3-Clause and Apache-2.0) is shipped unmodified, as built by https://github.com/bblanchon/pdfium-binaries. Its full notices are in `licences/pdfium.txt`.", "",
       "Crates under MPL-2.0 are used unmodified. Their source is at https://crates.io under the names and versions listed.", "", "## Parts", ""]
out += [f"- {n} {v}: {k}" for n, v, k, _ in sorted(items)]
if bare:
    out += ["", "These packages publish no separate licence file; the licence named above applies: " + ", ".join(bare) + "."]
out += ["", "## Licence texts"]
for k, t in sorted(texts.items(), key=lambda x: -len(users[x[0]])):
    out += ["", "### " + ", ".join(users[k]), "", "```text", t.replace("```", "'''"), "```"]
open("THIRD-PARTY.md", "w", encoding="utf8", newline="\n").write("\n".join(out) + "\n")
print(len(items), "parts,", len(texts), "texts,", len(bare), "without a file,", os.path.getsize("THIRD-PARTY.md") // 1024, "KB")
