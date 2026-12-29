"""Assemble les images de l'icône en un fichier .ico : python scripts/icons.py dossier_des_png
Le dossier contient 16.png, 20.png, 24.png, 32.png, 48.png, 64.png et 256.png."""
import pathlib
import struct
import sys

src = pathlib.Path(sys.argv[1])
# 32 en premier : Tauri prend la première image pour la fenêtre et l'horloge.
sizes = [32, 16, 20, 24, 48, 64, 256]
data = [(src / f"{n}.png").read_bytes() for n in sizes]
out, at = struct.pack("<HHH", 0, 1, len(sizes)), 6 + 16 * len(sizes)
for n, d in zip(sizes, data):
    out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), at)
    at += len(d)
pathlib.Path("src-tauri/icons/icon.ico").write_bytes(out + b"".join(data))
