# SPDX-License-Identifier: GPL-3.0-or-later
"""#533. Model and read compact STORE runs in a private ore-rs build."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'reuse'))
import run as reuse

REV = '6d978c6'


def invoke(exe, folder, *args):
    subprocess.run([exe, *args], cwd=folder, stdout=subprocess.DEVNULL, check=True)


def prepare(src, folder, image, seeds, recipe=None):
    folder.mkdir()
    writer = src / 'write'
    for i, card in enumerate(seeds):
        invoke(writer, folder, card, f'{i}.ore', 'thin')
    if recipe:
        invoke(writer, folder, image, 'game.ore', 'rebuild', recipe, *seeds)
        invoke(src / 'inspect', folder, 'manifest', image)
    else:
        invoke(writer, folder, image, 'game.ore', 'thin')


def real(src, root, recipe, cards):
    inputs = []
    for item in tomllib.loads(recipe.read_text())['inputs']:
        card = cards / (item['name'] + '.3ds')
        if card.parent != cards:
            raise ValueError('expected a card name')
        with card.open('rb') as f:
            if hashlib.file_digest(f, 'sha1').hexdigest() != item['sha1']:
                raise ValueError('wrong card')
        inputs.append(card)
    image = root / 'game.3ds'
    prepare(src, root / 'seeded', image, inputs, recipe)
    prepare(src, root / 'fresh', image, [])
    return image


def prototype(src):
    ore = src / 'crates/ore-rs'
    reader = ore / 'src/reader.rs'
    reader.write_text(reader.read_text() + '\n' + (HERE / 'prototype.rs').read_text())
    (ore / 'examples/compare.rs').write_text((HERE / 'compare.rs').read_text())
    reuse.compile_examples(src, ['compare'])


def pair(src, root, case, image):
    columns = ('index packed_index uncapped_saving pages records singles multi p95 longest '
               'dedup_breaks jumps splits area_ends generated_breaks file_ends file_crossings')
    for seed in ['fresh', 'seeded']:
        folder = root / seed
        exe = src / 'compare'
        invoke(exe, folder, 'check')
        stats = subprocess.check_output([exe, 'pack', image], cwd=folder, text=True)
        result = dict(case=case, store=seed)
        result.update(zip(columns.split(), map(int, stats.split()), strict=True))
        ends = ['dedup_breaks', 'jumps', 'splits', 'area_ends', 'generated_breaks']
        assert result['multi'] + result['singles'] == sum(result[name] for name in ends)
        digest = None
        samples = {}
        # Alternate order. Each process starts without decoded groups.
        for i in range(3):
            for ext in (['ore', 'runs'] if i % 2 == 0 else ['runs', 'ore']):
                path = folder / ('game.' + ext)
                result[ext] = path.stat().st_size
                output = subprocess.check_output(
                    ['/usr/bin/time', '-f', '%M', '-o', 'rss', exe, path],
                    cwd=folder, text=True).split()
                if digest is not None and digest != output[-1]:
                    raise ValueError('random read mismatch')
                digest = output[-1]
                for key, value in zip(['open_ns', 'cold_ns', 'warm_ns', 'rss_kib'],
                                      [*output[:-1], (folder / 'rss').read_text()], strict=True):
                    samples.setdefault(ext + '_' + key, []).append(int(value))
        assert result['ore'] - result['runs'] == result['index'] - result['packed_index']
        result.update((key, sorted(values)[1]) for key, values in samples.items())
        yield result


def synthetic(src, root):
    for case, ext in [('switch', 'nsp'), ('3ds', '3ds'), ('large', '3ds')]:
        for variant in ['base', 'move', 'edit', 'fragment']:
            if case != 'switch' and variant == 'fragment':
                continue
            folder = root / case / variant
            folder.mkdir(parents=True)
            image = folder / ('game.' + ext)
            invoke(src / 'inspect', folder, 'fixture', image, case, variant)
            prepare(src, folder / 'fresh', image, [])
            prepare(src, folder / 'seeded', image, [root / case / 'base' / image.name])
            yield from pair(src, folder, f'{case}-{variant}', image)


def results(src, work, args):
    yield from synthetic(src, work)
    for recipe in args.recipe:
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            root = Path(tmp)
            image = real(src, root, recipe.resolve(), args.cards.resolve())
            yield from pair(src, root, recipe.stem, image)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cards', type=Path)
    parser.add_argument('--recipe', type=Path, action='append', default=[])
    args = parser.parse_args()
    if args.recipe and not args.cards:
        parser.error('--recipe requires --cards')
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        reuse.build(work, REV, tools=True)
        prototype(work / REV)
        reuse.report(results(work / REV, work, args))
