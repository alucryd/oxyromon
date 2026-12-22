#!/usr/bin/env python3
"""Refresh the local oxyROMon diagram and offline Archify diagnosis from HEAD."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from difflib import SequenceMatcher
from functools import cache
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SITE = ROOT / ".archify/oxyromon"
SOURCES = SITE / "sources"
REVIEW = SITE / "review"
ARCHIFY = Path(
    os.environ.get("ARCHIFY_CLI", "~/.agents/skills/archify/bin/archify.mjs")
).expanduser().resolve()


def git(*args, cwd=ROOT):
    return subprocess.check_output(["git", *args], cwd=cwd, text=True)


@cache
def matching_lines(old, new, path):
    before, after = (git("show", f"{rev}:{path}").splitlines() for rev in (old, new))
    return SequenceMatcher(None, before, after, autojunk=False).get_matching_blocks()


def prepare_diagram(name, revision):
    """Move intact citations to their new lines without changing the reviewed JSON."""
    source = SOURCES / f"{name}.json"
    doc = json.loads(source.read_text())
    repo = doc["meta"]["repository"]
    old = repo["revision"]
    if old != revision:
        changed = git("diff", "--name-only", "--no-renames", old, revision).splitlines()
        for section, key in [("components", "sources"), ("connections", "citations")]:
            for item in doc[section]:
                for ref in item[key]:
                    path = ref["path"]
                    if path not in changed:
                        continue
                    if not git("ls-tree", revision, "--", path):
                        sys.exit(f"Review {source} ({item['id']}). Missing file {path}")
                    first, last = ref["line"], ref.get("end_line", ref["line"])
                    for i, j, length in matching_lines(old, revision, path):
                        if i < first and last <= i + length:
                            ref["line"] = first + j - i
                            ref["end_line"] = last + j - i
                            break
                    else:
                        sys.exit(f"Review {source} ({item['id']}) before refreshing. "
                                 f"{path}:{first}-{last} changed since {old[:10]}.")
        repo["revision"] = revision
    target = REVIEW / source.name
    target.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n")
    return target


def snapshot(revision, url):
    # Cargo build trees can contain symlinks outside the project. Give the
    # analyzer a clean Git checkout without copying target/ or private reports.
    checkout = REVIEW / "checkout"
    if not checkout.exists():
        git("clone", "--quiet", "--depth=1", ROOT.as_uri(), checkout)
        git("remote", "set-url", "origin", url, cwd=checkout)
    if git("status", "--porcelain", cwd=checkout):
        sys.exit(f"Unexpected local changes in {checkout}")
    if git("rev-parse", "HEAD", cwd=checkout).strip() != revision:
        git("fetch", "--quiet", "--depth=1", ROOT.as_uri(), revision, cwd=checkout)
        git("switch", "--quiet", "--detach", revision, cwd=checkout)
    return checkout


def archify(receipt, *args):
    print(f"Running {receipt.stem}…", flush=True)
    with receipt.open("w") as out:
        result = subprocess.run(["node", ARCHIFY, *args], cwd=REVIEW, stdout=out)
    if result.returncode:
        sys.exit(f"Archify failed. See {receipt}\n{receipt.read_text()[:1600]}")
    report = json.loads(receipt.read_text())
    if report.get("update", {}).get("noticeRequired"):
        print(report["update"]["noticeText"])
    if "summary" in report:
        print(report["summary"]["counts"], flush=True)


def publish(source, destination, *, overview=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=destination.parent, delete=False) as out:
        if overview:
            # Archify draws finding outlines 10px beyond each component.
            # Use the spare frame padding to keep both captions clear of them.
            style = b'<style>g[data-graph-role="structural-frame-label"] { transform: translateY(-11px) }</style>'
            out.write(source.read_bytes().replace(b"</head>", style + b"</head>", 1))
        else:
            with source.open("rb") as src:
                shutil.copyfileobj(src, out)
    os.replace(out.name, destination)


def main():
    if not ARCHIFY.is_file():
        sys.exit("Set ARCHIFY_CLI to the path of Archify's bin/archify.mjs")
    REVIEW.mkdir(parents=True, exist_ok=True)
    revision = git("rev-parse", "HEAD").strip()
    print(f"Building the architecture report for {revision[:10]}", flush=True)
    overview = prepare_diagram("architecture", revision)
    checkout = snapshot(revision, json.loads(overview.read_text())["meta"]["repository"]["url"])

    # Archify writes a plain architecture.html before analysis. Keep that
    # intermediate page and its build receipts away from the main entry point.
    receipts = Path(tempfile.mkdtemp(prefix="checks-", dir=REVIEW))
    archify(receipts / overview.name, "finalize", "architecture", overview,
            overview.with_suffix(".html"), "--repo-root", checkout,
            "--quality", "showcase", "--out-dir", receipts, "--json")

    reports = {}
    for part, args in [
        ("frontend", ["--config", SOURCES / "frontend-diagnosis.json"]),
        ("desktop", []),
        ("repo", ["--ir", overview, "--config", SOURCES / "grouped-diagnosis.json",
                  "--map", SOURCES / "module-map.json"]),
    ]:
        root = checkout if part == "repo" else checkout / part
        dest = REVIEW / "build" / part
        archify(receipts / f"{part}.json", "code-analysis", "prepare", root,
                "--language", "rust", "--locale", "en", "--out", dest, *args)
        reports[part] = dest / "analysis/repo.analysis.html"

    for data in reports["repo"].parent.glob("*.json"):
        publish(data, SITE / "analysis" / data.name)
    for part, report in reports.items():
        publish(report, SITE / f"analysis/{part}.analysis.html")
    publish(reports["repo"], SITE / "architecture.html", overview=True)
    print(SITE / "architecture.html")


if __name__ == "__main__":
    main()
