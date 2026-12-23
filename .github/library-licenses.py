"""Writes the licences of every library a crate of the workspace is built
from, as each library ships them, one copy of a text to all that share it.

    python .github/library-licenses.py <crate> <target triple> <file>

A library that ships no licence's text is listed with what it declares.
"""
import collections, json, pathlib, re, subprocess, sys

crate, target, out = sys.argv[1:]
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--no-default-features",
     "--filter-platform", target, "--manifest-path", f"crates/{crate}/Cargo.toml"],
    check=True, capture_output=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
uses = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in meta["resolve"]["nodes"]}

reached, ahead = set(), [next(p["id"] for p in meta["packages"] if p["name"] == crate and p["source"] is None)]
while ahead:
    at = ahead.pop()
    if at not in reached:
        reached.add(at)
        ahead += uses[at]

NAMED = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)
texts, bare = collections.defaultdict(list), []
for p in sorted((packages[i] for i in reached), key=lambda p: (p["name"], p["version"])):
    if p["source"] is None:
        continue
    name = f'{p["name"]} {p["version"]}'
    folder = pathlib.Path(p["manifest_path"]).parent
    files = {f for f in folder.iterdir() if f.is_file() and NAMED.match(f.name) and f.suffix != ".rs"}
    if p["license_file"]:
        files.add((folder / p["license_file"]).resolve())
    found = {f.read_text("utf-8", "replace").strip().replace("\r\n", "\n") for f in files if f.is_file()} - {""}
    for text in found:
        texts[text].append(name)
    if not found:
        bare.append(f'{name}: {p["license"] or "no licence declared"}, {", ".join(p["authors"]) or "no author named"}, {p["repository"] or "no address"}')

RULE = "=" * 78
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("The program is built from the libraries named here, each under its own licence.\n")
    for text, names in sorted(texts.items(), key=lambda t: (-len(t[1]), t[1])):
        f.write(f"\n{RULE}\n{', '.join(names)}\n{RULE}\n\n{text}\n")
    if bare:
        f.write(f"\n{RULE}\nThese ship no text of the licence they declare\n{RULE}\n\n" + "\n".join(bare) + "\n")
print(f"{len({n for names in texts.values() for n in names}) + len(bare)} libraries, {len(texts)} texts, {len(bare)} with none")
