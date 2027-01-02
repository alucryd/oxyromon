# SPDX-License-Identifier: GPL-3.0-or-later
"""Linux, synthetic images only. Keep the build and every image on one filesystem."""
import csv
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ORE = HERE.parents[1]
ROOT = ORE.parents[1]
GROUPS = (256, 512, 1024)


def build(work):
    shutil.copytree(ORE / "src", work / "src")
    shutil.copy(ROOT / "Cargo.lock", work)
    manifest, dev = (ORE / "Cargo.toml").read_text().split("[dev-dependencies]")
    workspace = (ROOT / "Cargo.toml").read_text().split("[workspace.package]")[1].split("[features]")[0]
    (work / "Cargo.toml").write_text(
        manifest + '[dev-dependencies]\nrustix = { version = "1", features = ["time"] }\n'
        + f'test-support = {{ path = "{ORE.parent / "test-support"}", features = ["switch"] }}\n'
        + "[features]" + dev.split("[features]")[1]
        + "\n[workspace]\n[workspace.package]" + workspace
    )
    (work / "examples").mkdir()
    shutil.copy(HERE / "measure.rs", work / "examples")
    path = work / "src/format.rs"
    old = "Self::Stream => 1 << 20,"
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError("Check Profile::group_size before running this experiment")
    path.write_text(text.replace(old, """Self::Stream => match std::env::var("BENCH_KIB").as_deref() {
        Ok("256") => 1 << 18, Ok("512") => 1 << 19, _ => 1 << 20,
    },"""))
    subprocess.run(["cargo", "build", "--release", "--example", "measure", "--no-default-features",
                    "--features", "write", "--target-dir", "target"], cwd=work, check=True)
    return work / "target/release/examples/measure"


def main(work):
    exe = build(work)
    env = os.environ.copy()
    env.pop("BENCH_KIB", None)
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow("payload storage trace cache_mib ahead delay_us group_kib size_bytes duplicate_bytes "
                 "wall_ms cpu_ms requested_bytes mib_per_s source_bytes calls decodes "
                 "p50_us p95_us p99_us peak_kib".split())
    rng = random.Random(764)
    for payload in ("noise", "mixed"):
        for storage in ("standalone", "thin"):
            sizes = {}
            for group in GROUPS:
                path = work / f"{payload}-{storage}-{group}"
                path.mkdir()
                sizes[group] = subprocess.check_output(
                    [exe, "make", payload, storage], cwd=path, text=True,
                    env=dict(env, BENCH_KIB=str(group))).split()
            modes = [(32, 4, 0), (32, 4, 250), (32, 0, 0), (8, 4, 0)]
            for trace in ("sequential", "random", "local", "boot", "seek"):
                for mode in modes:
                    results = {g: [] for g in GROUPS}
                    jobs = list(GROUPS) * 3
                    rng.shuffle(jobs)
                    for group in jobs:
                        path = work / f"{payload}-{storage}-{group}"
                        # Read with the unmodified default. GNU time reports process peak KiB.
                        result = subprocess.run(
                            ["/usr/bin/time", "-f", "%M", exe, trace, storage, *map(str, mode)],
                            env=env, cwd=path, check=True, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE)
                        row = result.stdout.split()
                        results[group].append([float(v) if "." in v else int(v) for v in row]
                                              + [int(result.stderr)])
                    for group, rows in results.items():
                        out.writerow([payload, storage, trace, *mode, group, *sizes[group],
                                      *map(statistics.median, zip(*rows))])
                    sys.stdout.flush()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        main(Path(directory))
