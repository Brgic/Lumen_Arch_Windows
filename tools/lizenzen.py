"""Schreibt LIZENZEN.txt mit allen Bibliotheken, die in der .exe stecken."""
import json, pathlib, subprocess, sys

ziel = "x86_64-pc-windows-msvc"
m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", ziel]))
baum = subprocess.check_output(["cargo", "tree", "-p", "lumen-arch", "--target", ziel, "-e", "normal", "--prefix", "none", "-f", "{p}"], text=True)
drin = {tuple(z.split()[:2]) for z in baum.splitlines() if z.strip()}
kopf, texte = [], {}
for p in sorted(m["packages"], key=lambda p: p["name"]):
    if (p["name"], "v" + p["version"]) not in drin or p["name"].startswith("lumen-arch"):
        continue
    kopf.append(f'{p["name"]} {p["version"]}: {p["license"] or "siehe Text"}  {p["repository"] or ""}')
    ordner = pathlib.Path(p["manifest_path"]).parent
    for f in sorted(ordner.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            t = f.read_text("utf-8", "replace").strip().replace("\r\n", "\n")
            texte.setdefault(t, []).append(p["name"])
texte.setdefault(pathlib.Path("crates/gpu/src/RobotoFlex-OFL.txt").read_text("utf-8").strip(), []).append("Roboto Flex (Schrift)")
o = ["Lumen Arch verwendet diese Bibliotheken.", "Quelltext von acadrust (MPL-2.0) samt Änderung: https://github.com/Brgic/Lumen_Arch_Windows/tree/main/third_party/acadrust", "", *kopf]
for t, n in texte.items():
    o += ["", "=" * 78, ", ".join(n), "=" * 78, "", t]
pathlib.Path("LIZENZEN.txt").write_text("\n".join(o) + "\n", "utf-8")
print(len(kopf), "Bibliotheken,", len(texte), "Texte")
