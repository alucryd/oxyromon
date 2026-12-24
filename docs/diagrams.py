#!/usr/bin/env python3
"""Draw the documentation's diagrams with Archify, into docs/src/diagrams."""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

DOCS = Path(__file__).resolve().parent
OVERVIEW = DOCS.parent / ".archify/oxyromon/sources/architecture.json"
ARCHIFY = Path(
    os.environ.get("ARCHIFY_CLI", "~/.agents/skills/archify/bin/archify.mjs")
).expanduser().resolve()


def node(script, *args, cwd):
    result = subprocess.run(
        ["node", ARCHIFY.parent / script, *args], cwd=cwd, capture_output=True, text=True
    )
    if result.returncode:
        sys.exit(f"{script} failed\n{result.stdout}{result.stderr}")


def main():
    if not ARCHIFY.is_file():
        sys.exit("Set ARCHIFY_CLI to the path of Archify's bin/archify.mjs")
    output = DOCS / "src/diagrams"
    output.mkdir(exist_ok=True)
    for source in [OVERVIEW, *sorted((DOCS / "diagrams").glob("*.json"))]:
        diagram = json.loads(source.read_text())
        # an image lists every detail below the drawing: the page has its own text
        for component in diagram["components"]:
            component.pop("detail", None)
        # line references are checked by archify.py, and would tie images to a commit
        diagram["meta"].pop("repository", None)
        for item in diagram["components"] + diagram["connections"]:
            item.pop("sources", None)
            item.pop("citations", None)
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "in.json").write_text(json.dumps(diagram))
            node("archify.mjs", "deliver", "architecture", "in.json", "out.html",
                 "--quality", "showcase", "--no-update-notice", cwd=tmp)
            node("export-svg.mjs", "out.html", "out.svg", "auto", cwd=tmp)
            svg = Path(tmp, "out.svg").read_text()
        # keep the one font face the English labels use
        svg = re.sub(
            r"@font-face\s*{[^}]*}",
            lambda face: face[0] if "U+0000-00FF" in face[0] else "",
            svg,
        )
        target = output / f"{source.stem}.svg"
        target.write_text(svg)
        print(target.relative_to(DOCS.parent))


if __name__ == "__main__":
    main()
