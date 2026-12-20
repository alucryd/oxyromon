# SPDX-License-Identifier: GPL-3.0-or-later
"""Run the ORE file reuse comparison in private copies of the selected revisions."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
REVISIONS = ['ae9b021', 'f878c08', '42034a3', 'a7b414b', '3c590ab', '9f3881e']


def build(work, rev, *, tools=False):
    src = work / rev
    src.mkdir()
    with tempfile.TemporaryFile() as tar:
        subprocess.run(['git', 'archive', rev, 'Cargo.toml', 'Cargo.lock', 'crates', 'src/main.rs'],
                       cwd=ROOT, stdout=tar, check=True)
        tar.seek(0)
        subprocess.run(['tar', 'xf', '-'], stdin=tar, cwd=src, check=True)
    ore = src / 'crates/ore-rs'
    examples = ore / 'examples'
    examples.mkdir(exist_ok=True)
    shutil.copy(HERE / 'write.rs', examples)
    targets = ['write']
    if tools or rev == REVISIONS[-1]:
        shutil.copy(HERE / 'inspect.rs', examples)
        shutil.copy(HERE / 'stream.rs', examples / 'stream.inc')
        with (ore / 'src/reader.rs').open('a') as f:
            f.write((HERE / 'records.rs').read_text())
        targets.append('inspect')
    else:
        (examples / 'stream.inc').write_text('fn alloy(_: &[String], _: &Options) -> bool { false }')
    compile_examples(src, targets)


def compile_examples(src, targets):
    flags = [arg for name in targets for arg in ('--example', name)]
    subprocess.run(['cargo', 'build', '--locked', '--release', '--no-default-features',
                    '--features', 'write', '-p', 'oxyromon-rom-enclosure', *flags],
                   cwd=src, env=dict(os.environ, CARGO_TARGET_DIR=str(src / 'build'),
                                     CARGO_PROFILE_RELEASE_LTO='false',
                                     CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'), check=True)
    for name in targets:
        shutil.copy(src / 'build/release/examples' / name, src / name)


def scan(work):
    rev = REVISIONS[-1]
    build(work, rev)
    src = work / rev
    ore = src / 'crates/ore-rs'
    shutil.copy(HERE / 'scan.rs', ore / 'examples')
    subprocess.run([src / 'inspect', 'fixture', 'game.3ds', 'large', 'base'], cwd=work, check=True)
    subprocess.run([src / 'write', 'game.3ds', 'game.ore', 'thin'], cwd=work,
                   stdout=subprocess.DEVNULL, check=True)
    for label in [rev, 'working reader']:
        if label != rev:
            shutil.copy(HERE.parents[1] / 'src/reader.rs', ore / 'src')
        compile_examples(src, ['scan'])
        print(label, flush=True)
        subprocess.run([src / 'scan'], cwd=work, check=True)


def store_bytes(folder):
    files = list((folder / '.ore-store').iterdir())
    return (sum(p.stat().st_size for p in files),
            sum(p.stat().st_size for p in files if p.name.startswith('store.index')))


def segments(folder):
    # v3 store index. A folded segment disappears and all its groups
    # (everything after its 32-byte header) are copied to a new segment.
    store = folder / '.ore-store'
    with (store / 'store.index').open('rb') as index:
        header = index.read(56)
        assert header[:6] == b'ORSI\0\3'
        count = int.from_bytes(header[36:40], 'big')
        return {number: size for number, size, _ in
                struct.iter_unpack('>IQB', index.read(13 * count))}


def measure(folder, command, names):
    proc = subprocess.run(['/usr/bin/time', '-f', '%M', '-o', 'rss', *command],
                          cwd=folder, stdout=subprocess.PIPE, text=True, check=True)
    values = [*proc.stdout.split(), (folder / 'rss').read_text()]
    return dict(zip(names.split(), map(int, values), strict=True))


def trial(work, rev, case, variant, image, seed, mode='thin', recipe=()):
    inspector = work / REVISIONS[-1] / 'inspect'
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        folder = Path(tmp)
        seeds = []
        before = index = 0
        old = {}
        if mode != 'standalone':
            shutil.copytree(seed, folder, dirs_exist_ok=True)
            seeds = sorted(folder.glob('*.ore'))
            before, index = store_bytes(folder)
            old = segments(folder)
        ore = folder / 'output.ore'
        writer = measure(folder, [work / rev / 'write', image, ore, mode, *recipe],
                         'write_us read_bytes written_bytes writer_kib')
        if mode == 'rebuild':
            subprocess.run([inspector, 'manifest', image], check=True)
        after, final = store_bytes(folder) if seeds else (0, 0)
        new = segments(folder) if seeds else {}
        folded = sum(old[n] - 32 for n in old.keys() - new.keys())
        added = new.keys() - old.keys()
        groups = sum(new[n] - 32 for n in added) - folded
        footer = sum((folder / '.ore-store' / f'segment-{n:06}.ores').stat().st_size
                     - new[n] for n in added)
        reader = measure(folder, [inspector, ore, image, *seeds],
                         'areas records metadata file_index files open_us list_us cold_ns warm_ns '
                         'decode_us reused_records file_records reused_bytes unchanged_bytes '
                         'runs longest_run run_savings index_pages reader_kib')
        row = dict(rev=rev, case=case, variant=variant, mode=mode, image=image.stat().st_size,
                   ore=ore.stat().st_size, growth=after-before,
                   index_growth=final-index, index_bytes=final, folded=folded,
                   new_groups=groups, footer=footer, **writer, **reader)
        if rev in REVISIONS[2:]:
            assert reader['files'] and reader['file_index']
        assert reader['reused_bytes'] <= reader['unchanged_bytes']
        return row


def seed_store(work, rev, seed, images):
    seed.mkdir()
    for i, image in enumerate(images):
        subprocess.run([work / rev / 'write', image, f'{i}.ore', 'thin'],
                       cwd=seed, stdout=subprocess.DEVNULL, check=True)
        shutil.copy(image.with_suffix('.files'), seed / f'{i}.files')


def synthetic(work, revisions):
    inspector = work / REVISIONS[-1] / 'inspect'
    for case, ext in [('nds', 'nds'), ('3ds', '3ds'), ('vita', 'img'),
                      ('switch', 'nsp'), ('large', '3ds')]:
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            root = Path(tmp)
            for variant in ['base', 'move', 'edit']:
                folder = root / variant
                folder.mkdir()
                subprocess.run([inspector, 'fixture', folder / f'game.{ext}', case, variant], check=True)
            for rev in revisions:
                seed = root / rev
                seed_store(work, rev, seed, [root / 'base' / f'game.{ext}'])
                for variant in ['base', 'move', 'edit']:
                    image = root / variant / f'game.{ext}'
                    for mode in ['standalone', 'thin']:
                        yield trial(work, rev, case, variant, image, seed, mode)


def undub(work, revisions, recipe, cards):
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        images = []
        for i, source in enumerate(tomllib.loads(recipe.read_text())['inputs']):
            card = cards / (source['name'] + '.3ds')
            if card.parent != cards:
                raise ValueError('expected a card name without directories')
            with card.open('rb') as f:
                if hashlib.file_digest(f, 'sha1').hexdigest() != source['sha1']:
                    raise ValueError(f'wrong input card {i}')
            image = root / f'card{i}.3ds'
            image.symlink_to(card)
            images.append(image)
            subprocess.run([work / REVISIONS[-1] / 'inspect', 'manifest', image], check=True)
        output = root / 'game.3ds'
        for rev in reversed(revisions):
            seed = root / rev
            seed_store(work, rev, seed, images)
            if rev == REVISIONS[-1]:
                for mode in ['rebuild', 'stream']:
                    yield trial(work, rev, recipe.stem, 'undub', output, seed, mode, [recipe, *images])
            for mode in ['thin', 'standalone']:
                yield trial(work, rev, recipe.stem, 'undub', output, seed, mode)
            shutil.rmtree(seed)


def results(work, revisions, args):
    yield from synthetic(work, revisions)
    for recipe in args.recipe:
        yield from undub(work, [revisions[0], revisions[-1]], recipe.resolve(), args.cards.resolve())


def report(rows):
    writer = None
    for row in rows:
        if writer is None:
            writer = csv.DictWriter(sys.stdout, fieldnames=row.keys(), lineterminator='\n')
            writer.writeheader()
        writer.writerow(row)
        sys.stdout.flush()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scan', action='store_true', help='only compare sequential tree reads')
    parser.add_argument('--all', action='store_true', help='include intermediate writers')
    parser.add_argument('--cards', type=Path, help='directory of decrypted 3DS input cards')
    parser.add_argument('--recipe', type=Path, action='append', default=[])
    args = parser.parse_args()
    if args.recipe and not args.cards:
        parser.error('--recipe requires --cards')
    revisions = REVISIONS if args.all else [REVISIONS[0], REVISIONS[-1]]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        if args.scan:
            scan(work)
            raise SystemExit
        for rev in revisions:
            build(work, rev)
        report(results(work, revisions, args))
