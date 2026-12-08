#!/usr/bin/env python3
"""Creates a synthetic test library (default: 1,200 files, mixed formats, nested folders)
from the fixtures in tests/fixtures/synthetic. Every file gets unique content so hashing,
grouping and previews behave like with real data.

Usage: scripts/gen-test-library.py <target-dir> [file-count]
"""
import random
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIX = ROOT / "tests" / "fixtures" / "synthetic"

WORDS = ["fuchs", "hase", "stern", "herz", "tanne", "box", "deckel", "halter", "schild",
         "rentier", "eule", "igel", "baum", "blume", "zahnrad", "gehäuse", "clip", "haken",
         "rahmen", "schachtel", "untersetzer", "lampe", "vase", "figur", "logo"]
FOLDERS = ["laser/weihnachten", "laser/tiere", "laser/schilder", "druck/ersatzteile",
           "druck/figuren", "cad/projekte/werkbank", "cad/projekte/regal", "fotos", "diverses",
           "laser/archiv/2023", "laser/archiv/2024", "druck/gcode"]


def svg(name: str, i: int) -> bytes:
    return (FIX / "svg" / "fuchs.svg").read_bytes().replace(b"Fuchs Schild", f"{name} {i}".encode())


def stl(name: str, i: int) -> bytes:
    text = (FIX / "stl" / "cube-ascii.stl").read_text()
    return text.replace("Wuerfel", f"{name}{i}").replace(" 20 ", f" {20 + i % 17} ").encode()


def gcode(name: str, i: int) -> bytes:
    src = random.choice(["prusaslicer.gcode", "orcaslicer.gcode", "cura.gcode"])
    return (FIX / "gcode" / src).read_bytes() + f"\n; {name} {i}\n".encode()


def appended(rel: str):
    def make(name: str, i: int) -> bytes:
        # Trailing bytes keep the files valid (ZIP/PNG/JPEG readers ignore them).
        return (FIX / rel).read_bytes() + f"\n{name}-{i}".encode()
    return make


def placeholder(name: str, i: int) -> bytes:
    return f"synthetic {name} {i}".encode()


KINDS = [
    (".svg", svg, 30), (".lbrn2", placeholder, 10), (".stl", stl, 15), (".3mf", appended("3mf/with-thumbnail.3mf"), 6),
    (".gcode", gcode, 8), (".FCStd", appended("freecad/with-thumbnail.FCStd"), 5), (".step", appended("step/bracket.step"), 4),
    (".png", appended("raster/photo.png"), 8), (".jpg", appended("raster/photo.jpg"), 8), (".pdf", placeholder, 3),
    (".txt", placeholder, 3),
]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    target = Path(sys.argv[1])
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 1200
    if target.exists():
        shutil.rmtree(target)
    random.seed(42)
    weights = [k[2] for k in KINDS]
    made = 0
    i = 0
    while made < count:
        i += 1
        folder = target / random.choice(FOLDERS)
        folder.mkdir(parents=True, exist_ok=True)
        stem = f"{random.choice(WORDS)}-{i:04d}"
        # Some designs consist of several files with the same stem.
        group = random.choices([1, 2, 3], weights=[70, 20, 10])[0]
        for ext, make, _ in random.sample(KINDS, k=group, counts=weights):
            path = folder / f"{stem}{ext}"
            if path.exists():
                continue
            path.write_bytes(make(stem, i))
            made += 1
    print(f"{made} files in {target}")


if __name__ == "__main__":
    main()
