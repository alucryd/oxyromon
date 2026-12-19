# SPDX-License-Identifier: GPL-3.0-or-later
"""Issue 523. Run on Linux from any directory. Build only in a private copy."""
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ORE = HERE.parents[1]
ROOT = ORE.parents[1]


def replace(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError(f"Expected one {old!r} in {path.name}")
    path.write_text(text.replace(old, new))


def build(work, variant):
    # Use the same dependencies as the checkout without building the CLI.
    src = work / "src"
    shutil.copytree(ORE / "src", src, dirs_exist_ok=True)
    shutil.copy(ROOT / "Cargo.lock", work)
    manifest, rest = (ORE / "Cargo.toml").read_text().split("[dev-dependencies]")
    features = rest.split("[features]")[1]
    workspace = (ROOT / "Cargo.toml").read_text().split("[workspace.package]")[1].split("[features]")[0]
    workspace = "\n".join(line for line in workspace.splitlines()
                          if not line.startswith(("flate2 =", "tempfile =")))
    (work / "Cargo.toml").write_text(
        manifest
        + f'test-support = {{ path = "{ORE.parent / "test-support"}", features = ["switch"] }}\n'
        + "[features]\ntable = []\n" + features
        + "\n[workspace]\n[workspace.package]" + workspace
    )
    shutil.copy(HERE / "measure.rs", src / "writer")
    with (src / "writer.rs").open("a") as f:
        f.write("\npub mod measure;\n")
    with (src / "lib.rs").open("a") as f:
        f.write("\npub use writer::measure::run;\n")
    (src / "bin/measure.rs").write_text("fn main() { ore_rs::run(); }")
    if variant == "table":
        # Derive the experimental serde layout from the same structs.
        replace(src / "format.rs", "pub struct Media {", '''pub struct Media {
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            pub keys: Vec<(AreaKind, serde_bytes::ByteBuf)>,''')
        replace(src / "format.rs", "pub struct Area {", '''pub struct Area {
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub k: Option<u32>,''')
        for path in [src / "writer.rs", *(src / "writer").glob("*.rs")]:
            text = path.read_text().replace("media: Media {", "media: Media { keys: vec![],")
            path.write_text(text.replace("keyreq:", "k: None, keyreq:"))
        shutil.copy(HERE / "table.rs", src)
        with (src / "lib.rs").open("a") as f:
            f.write("\nmod table;\n")
        replace(src / "reader.rs", "let meta: Meta = from_cbor(&region(",
                "let meta: Meta = crate::table::decode(&region(")
    flags = "write,table" if variant == "table" else "write"
    subprocess.run(
        ["cargo", "build", "--release", "--bin", "measure", "--target-dir", "target",
         "--no-default-features", "--features", flags],
        cwd=work, check=True,
    )
    shutil.copy(work / "target/release/measure", work / variant)


def compare(work, source):
    inline, table = work / "inline", work / "table"
    output = work / "compact"
    subprocess.run([table, "prepare", source, output], check=True)
    results = {inline: [], table: []}
    checks = set()
    for i in range(5):
        pair = [(inline, source), (table, output)]
        for exe, path in pair[::1 if i % 2 == 0 else -1]:
            row = subprocess.check_output([exe, "read", path], text=True).split()
            checks.add(row.pop())
            results[exe].append(list(map(int, row)))
    if len(checks) != 1:
        raise ValueError("read mismatch")
    for exe, rows in results.items():
        print(exe.name, *map(statistics.median, zip(*rows)), flush=True)
    output.unlink()


def main(work):
    for variant in ("inline", "table"):
        build(work, variant)
    print("variant open_ns peak_KiB logical_ns decrypted_ns", flush=True)
    for arg in sys.argv[1:] or ["switch", "64", "512", "32768"]:
        if arg == "switch" or arg.isdecimal() or Path(arg).is_dir():
            source = work / "model"
            mode = "switch" if arg == "switch" else "model"
            subprocess.run([work / "inline", mode, arg, source], check=True)
            compare(work, source)
            source.unlink()
        else:
            # Measure both on the same filesystem, including for private
            # inputs on another volume or a network mount.
            source = work / "original"
            shutil.copyfile(arg, source)
            compare(work, source)
            source.unlink()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
