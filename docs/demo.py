"""Start a disposable screenshot library. Run from the repository root.

    python docs/demo.py target/debug/oxyromon

Use a server build. Capture at 1440 × 900, 100% zoom, dark theme. Select
Game Boy, then Signal Lake (USA), or Glass Harbor for an incomplete game.
Ctrl-C removes the temporary library. No real games or settings are used.
"""

import hashlib
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zlib

SYSTEMS = {
    "Nintendo - Game Boy": "gb",
    "Atari - 2600": "a26",
    "Atari - Lynx": "lnx",
    "NEC - PC Engine": "pce",
    "Nintendo - Game Boy Advance": "gba",
    "Nintendo - Nintendo 64": "z64",
    "Nintendo - Super Nintendo": "sfc",
    "Sega - Game Gear": "gg",
    "Sega - Mega Drive": "md",
    "SNK - Neo Geo Pocket": "ngp",
}
GAMES = [
    "Afterglow (Japan)", "Amber Circuit (USA)", "Blue Hour (Europe)",
    "Copper Ridge (USA)", "Drift Rally (World)", "Glass Harbor (USA)",
    "Night Ferry (Japan)", "Orbit Club (World)", "Signal Lake (Europe)",
    "Signal Lake (USA)", "Sky Atlas (World)", "Sunset Relay (USA)",
    "Tidal Loop (USA)", "Velvet Station (Europe)", "Winter Arcade (Japan)",
]


def populate(root, run):
    inbox = root / "inbox"
    inbox.mkdir()
    rng = random.Random(42)
    for index, (system, ext) in enumerate(SYSTEMS.items()):
        dat = ET.Element("datafile")
        header = ET.SubElement(dat, "header")
        for key, value in dict(name=system, description=system, version="20260101",
                               date="20260101", author="oxyROMon").items():
            ET.SubElement(header, key).text = value
        for number, name in enumerate(GAMES[:len(GAMES) - index % 6]):
            game = ET.SubElement(dat, "game", name=name)
            ET.SubElement(game, "description").text = name
            for part in (["", " - Audio"] if name.startswith("Glass") else [""]):
                payload = rng.randbytes(65536 + number * 8192) + bytes(49152)
                filename = f"{name}{part}.{ext}"
                ET.SubElement(game, "rom", name=filename, size=str(len(payload)),
                              crc=f"{zlib.crc32(payload):08x}", status="verified",
                              md5=hashlib.md5(payload).hexdigest(),
                              sha1=hashlib.sha1(payload).hexdigest())
                if (index == 1 or (number + index) % 5 != 3) and (not part or index):
                    source = "dump_01.gb" if filename == "Signal Lake (USA).gb" else filename
                    (inbox / source).write_bytes(payload)
        path = root / f"{system}.dat"
        ET.ElementTree(dat).write(path, encoding="utf-8", xml_declaration=True)
        run("import-dats", path)
    (inbox / "unknown.gb").write_bytes(b"no matching entry")
    run("import-roms", "--unattended", "skip", inbox)
    assert (inbox / "unknown.gb").exists()
    assert (root / "roms/Nintendo - Game Boy/Signal Lake (USA).gb").exists()
    run("convert-roms", "--all", "--format", "ZIP")


def main():
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        env = os.environ.copy()
        for key in ["data", "rom", "tmp"]:
            folder = root / (key if key != "rom" else "roms")
            folder.mkdir()
            env[f"OXYROMON_{key.upper()}_DIRECTORY"] = str(folder)

        def run(*args):
            subprocess.run([binary, *args], env=env, check=True)

        populate(root, run)
        run("server", "--port", "18084")


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
