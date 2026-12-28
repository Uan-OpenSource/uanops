#!/usr/bin/env python3
"""Writes the licences of other people's parts inside UanOps, for the packages: tools/notices.py <file>

Stops when a part has no licence text, so that nothing is passed on without one."""
import html, json, os, re, subprocess, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONTS = os.path.join(ROOT, "crates", "uanops-app", "assets", "fonts")
# Windows, Linux, and the helper for WSL that is inside the Windows program.
TARGETS = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "x86_64-unknown-linux-musl", "x86_64-apple-darwin", "aarch64-apple-darwin"]
LINE = "=" * 80


def read(*path):
    with open(os.path.join(*path), encoding="utf-8", errors="replace") as f:
        return f.read().strip()


def run(*cmd):
    return subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True).stdout


def packages():
    """What is built into the programs. Build tools and tests are not in them."""
    found = {}
    for target in TARGETS:
        meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target))
        by_id = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        todo, seen = list(meta["workspace_members"]), set()
        while todo:
            i = todo.pop()
            if i not in seen:
                seen.add(i)
                todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        found.update({i: by_id[i] for i in seen - set(meta["workspace_members"])})
    return sorted(found.values(), key=lambda p: (p["name"].lower(), p["version"]))


def texts_of(p):
    """All licence texts a package brings, so that whoever passes UanOps on has the same choice."""
    folder = os.path.dirname(p["manifest_path"])
    named = lambda f: re.match(r"(?i)(licen[cs]e|copying|notice|unlicense|copyright)", f) and os.path.isfile(os.path.join(folder, f))
    return [read(folder, f) for f in sorted(os.listdir(folder)) if named(f)]


def rust():
    """Rust's own library, and the packages in it, from the page that comes with the compiler."""
    doc = os.path.join(run("rustc", "--print", "sysroot").strip(), "share", "doc", "rust")
    text = html.unescape(re.sub(r"<[^>]+>", "", read(doc, "COPYRIGHT-library.html")))
    return re.sub(r"[ \t]+\n", "\n", re.sub(r"\n\s*\n\s*\n+", "\n\n", text))


def parts():
    all_of_them = packages()
    rune = next(p for p in all_of_them if p["name"] == "rune")
    home = os.path.dirname(os.path.dirname(os.path.dirname(rune["manifest_path"])))
    in_rune = [p for p in all_of_them if p["manifest_path"].startswith(home + os.sep)]
    yield "Rune, the window toolkit (" + ", ".join(p["name"] for p in in_rune) + ")", "MIT", read(home, "LICENSE")
    yield "Parts inside Rune", "see the text", read(home, "THIRD_PARTY_NOTICES.md")
    yield "windfoil-algorithm, for drawing text in Rune, changed there", "Apache-2.0", read(ROOT, "tools", "notices", "windfoil.txt")
    yield "Inter (font)", "OFL-1.1", read(FONTS, "Inter-LICENSE.txt")
    yield "JetBrains Mono (font)", "OFL-1.1", read(FONTS, "JetBrainsMono-LICENSE.txt")
    yield "IBM Plex Mono (font)", "OFL-1.1", read(home, "crates", "rune-text-fonts", "assets", "IBMPlexMono-LICENSE.txt")
    yield "musl, in the helper for WSL", "MIT", read(ROOT, "tools", "notices", "musl.txt")
    same = {}
    for p in all_of_them:
        texts = texts_of(p)
        if not p["license"] or (not texts and p not in in_rune):
            sys.exit(f"{p['name']} {p['version']} has no licence text. Add it under tools/notices/ and name it in tools/notices.py.")
        if texts:
            text = ("\n\n" + "-" * 80 + "\n\n").join(texts)
            same.setdefault((p["license"], re.sub(r"\s+", " ", text)), (text, []))[1].append(f"{p['name']} {p['version']}")
    for (licence, _), (text, names) in same.items():
        yield ", ".join(names), licence, text
    yield "Rust's standard library", "MIT OR Apache-2.0, and others for parts of it", rust()


out = ["UanOps contains the parts below, made by others. Each notice is about that part only.\n"
       "UanOps itself is under the GNU Affero General Public License, version 3: see LICENSE.txt.\n"]
out += [f"{LINE}\nPart: {name}\nLicence: {licence}\n\n{text.replace(LINE, '-' * 80)}\n" for name, licence, text in parts()]
with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(out).replace("\r\n", "\n").replace("\r", "\n"))
print(f"{len(out) - 1} notices")
